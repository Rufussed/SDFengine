//! The same simulation on the graphics chip, where the browser has WebGPU. The steps themselves are in
//! `water.wgsl`, and `web/water-gpu.js` runs them. This side keeps the walls up to date there, and takes
//! in what comes back: enough to draw the water, and to push on things.
//!
//! Results take a frame or two to arrive. Until then the game goes on, so what moves in the meantime
//! only counts for the next step.

use super::{
    CALM, Cell, DT, EVEN, Flip, GAP, GRAVITY, LIVELY, MAX_SPEED, PER_CELL, RATE, SHORE, SPREAD_OUT,
    walls::Walls,
};
use bevy::math::{UVec3, Vec3};
use half::f16;

/// Loose particles that come back, at most.
const MAX_LOOSE: usize = 4096;
/// Numbers in front of the results.
const TOTALS: usize = 4;
/// Buffers, by their binding number in the shader.
const WALLS: u32 = 5;
const DISTANCES: u32 = 6;
const MOTION: u32 = 7;
/// Bits in the flags of a cell. See `walls` in the shader.
const FILLED: u32 = 24;
const NEAR: u32 = 25;

/// How far the graphics chip is.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub enum State {
    Starting,
    Ready,
    /// A step is on its way.
    Busy,
    /// Its results are here.
    Done,
    /// It can't do this, and why.
    Failed(String),
}

/// What came back from the last step.
pub struct Gpu {
    results: Vec<u32>,
    /// Loose particles: where, and how fast.
    pub loose: Vec<(Vec3, Vec3)>,
    /// How many particles are left.
    pub count: usize,
}

impl Gpu {
    /// Hands over all of the water. The walls follow with the first step.
    pub fn start(flip: &Flip) -> Self {
        let mut particles = Vec::with_capacity(flip.positions.len() * 8);
        for (p, v) in flip.positions.iter().zip(&flip.velocities) {
            particles.extend([p.x, p.y, p.z, 1.0, v.x, v.y, v.z, 0.0]);
        }
        js::start(include_str!("water.wgsl"), flip.dims, &particles, MAX_LOOSE);
        Self {
            results: vec![0; TOTALS + flip.cells.len() * 2 + MAX_LOOSE * 6],
            loose: Vec::new(),
            count: flip.positions.len(),
        }
    }

    pub fn state(&self) -> State {
        js::state()
    }

    /// Starts on a step.
    pub fn step(&self, settings: &[u32; 16], walls: &mut Walls) {
        send_walls(walls);
        js::step(settings, super::pressure::ROUNDS);
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        js::stop();
    }
}

impl Flip {
    /// Takes in what a step came to. Returns the average and the highest speed, in metres per second.
    pub(super) fn take_results(&mut self, gpu: &mut Gpu) -> (f32, f32) {
        js::take(&mut gpu.results);
        self.read_results(gpu)
    }

    fn read_results(&mut self, gpu: &mut Gpu) -> (f32, f32) {
        let (totals, results) = gpu.results.split_at(TOTALS);
        let (cells, loose) = results.split_at(self.cells.len() * 2);
        for (i, cell) in cells.chunks_exact(2).enumerate() {
            self.density[i] = f16::from_bits(cell[0] as u16).to_f32();
            self.speed[i] = f16::from_bits((cell[0] >> 16) as u16).to_f32();
            self.pressure[i] = f32::from_bits(cell[1]);
            self.cells[i] = if self.walls.fills(i) {
                Cell::Wall
            } else {
                Cell::Air
            };
        }
        let count = (totals[3] as usize).min(MAX_LOOSE);
        gpu.loose.clear();
        gpu.loose.extend(loose.chunks_exact(6).take(count).map(|p| {
            let at = |k: usize| f32::from_bits(p[k]);
            (
                Vec3::new(at(0), at(1), at(2)),
                Vec3::new(at(3), at(4), at(5)),
            )
        }));
        gpu.count = totals[0] as usize;
        let speed = |total: u32| total as f32 / 1024.0;
        (speed(totals[1]) / gpu.count.max(1) as f32, speed(totals[2]))
    }
}

/// `Settings` in the shader.
pub fn settings(flip: &Flip) -> [u32; 16] {
    let UVec3 { x, y, z } = flip.dims;
    let numbers = [
        flip.cell,
        DT,
        GRAVITY / flip.cell * DT,
        MAX_SPEED / flip.cell,
        CALM + (LIVELY - CALM) * flip.liveliness(),
        GAP,
        PER_CELL,
        SHORE,
        SPREAD_OUT,
        EVEN,
        RATE,
    ];
    let mut settings = [0; 16];
    settings[..4].copy_from_slice(&[x, y, z, flip.positions.len() as u32]);
    settings[4..15].copy_from_slice(&numbers.map(f32::to_bits));
    settings[15] = MAX_LOOSE as u32;
    settings
}

/// Passes on the parts of the walls that changed since the last time.
fn send_walls(walls: &mut Walls) {
    let changes = walls.take_changes();
    let mut packed = Vec::new();
    let cells = walls.cells;
    for part in &changes.cells {
        send(WALLS, cells, *part, 2, &mut packed, |i, packed| {
            packed.extend(pack_cell(walls, i));
        });
    }
    for part in &changes.points {
        send(
            DISTANCES,
            walls.points,
            *part,
            1,
            &mut packed,
            |i, packed| {
                packed.push(walls.distance[i].to_bits());
            },
        );
    }
    if let Some(part) = changes.motion {
        send(MOTION, cells, part, 4, &mut packed, |i, packed| {
            packed.extend(walls.motion[i].extend(0.0).to_array().map(f32::to_bits));
        });
    }
}

/// How open the faces of a cell are, its flags, and its room.
fn pack_cell(walls: &Walls, i: usize) -> [u32; 2] {
    let mut packed = u32::from(walls.fills(i)) << FILLED | u32::from(walls.is_near(i)) << NEAR;
    for axis in 0..3 {
        // The smallest opening there is stays more than nothing.
        packed |= ((walls.opening(axis, i) * 255.0).round() as u32) << (8 * axis);
    }
    [packed, walls.room(i).to_bits()]
}

/// Writes a box out of a grid to a buffer, layer by layer. Whole rows go along, so that each layer is
/// in one piece. `words` is how many numbers `pack` makes of each entry.
fn send(
    buffer: u32,
    size: UVec3,
    (from, to): (UVec3, UVec3),
    words: usize,
    packed: &mut Vec<u32>,
    pack: impl Fn(usize, &mut Vec<u32>),
) {
    for y in from.y..to.y {
        let row = |z: u32| (size.x * (z + size.z * y)) as usize;
        packed.clear();
        for i in row(from.z)..row(to.z) {
            pack(i, packed);
        }
        if !packed.is_empty() {
            js::write(buffer, row(from.z) * words * 4, packed);
        }
    }
}

/// The page's side, in `web/water-gpu.js`.
#[cfg(target_arch = "wasm32")]
mod js {
    use super::State;
    use bevy::math::UVec3;
    use wasm_bindgen::prelude::wasm_bindgen;

    #[wasm_bindgen(module = "/web/water-gpu.js")]
    extern "C" {
        fn water_start(code: &str, x: u32, y: u32, z: u32, particles: &[f32], max_loose: u32);
        fn water_stop();
        fn water_state() -> String;
        fn water_problem() -> String;
        fn water_write(buffer: u32, at: u32, data: &[u32]);
        fn water_step(settings: &[u32], rounds: u32);
        fn water_take(into: &mut [u32]);
    }

    pub fn start(code: &str, size: UVec3, particles: &[f32], max_loose: usize) {
        water_start(code, size.x, size.y, size.z, particles, max_loose as u32);
    }

    pub fn stop() {
        water_stop();
    }

    pub fn state() -> State {
        match water_state().as_str() {
            "starting" => State::Starting,
            "ready" => State::Ready,
            "busy" => State::Busy,
            "done" => State::Done,
            _ => State::Failed(water_problem()),
        }
    }

    pub fn write(buffer: u32, at: usize, data: &[u32]) {
        water_write(buffer, at as u32, data);
    }

    pub fn step(settings: &[u32], rounds: usize) {
        water_step(settings, rounds as u32);
    }

    pub fn take(into: &mut [u32]) {
        water_take(into);
    }
}

/// There is no WebGPU outside of a browser.
#[cfg(not(target_arch = "wasm32"))]
mod js {
    use super::State;
    use bevy::math::UVec3;

    pub fn start(_: &str, _: UVec3, _: &[f32], _: usize) {}
    pub fn stop() {}
    pub fn state() -> State {
        State::Failed("this isn't a browser".into())
    }
    pub fn write(_: u32, _: usize, _: &[u32]) {}
    pub fn step(_: &[u32], _: usize) {}
    pub fn take(_: &mut [u32]) {}
}
