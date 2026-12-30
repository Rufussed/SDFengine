//! The same simulation on the graphics chip. The steps themselves are in `water.wgsl`, and `gpu/chip.rs`
//! runs them. This side keeps the walls up to date there, and takes in what comes back: enough to draw
//! the water, and to push on things.
//!
//! Results take a few frames to arrive, on any device. The next steps don't wait for them, so several
//! are on their way at once. What the water does to things comes that much late.
//!
//! Only the tiles close to water are worked on, and only wet cells come back.

#[cfg(feature = "gpu")]
mod chip;
#[cfg(not(feature = "gpu"))]
#[path = "gpu/no_chip.rs"]
mod chip;
#[cfg(all(test, feature = "gpu"))]
mod tests;

pub use chip::Chip;

use super::{
    CALM, DT, EVEN, Flip, GAP, GRAVITY, LIVELY, MAX_SPEED, PER_CELL, RATE, SHORE, SPREAD_OUT,
    SURPRISE, reach,
    tiles::TILE,
    walls::{FINE, Walls, all},
};
use chip::Tank;
use glam::{UVec3, Vec3};
use half::f16;

/// Loose particles that come back, at most.
const MAX_LOOSE: usize = 4096;
/// Numbers for each particle.
const PARTICLE_WORDS: usize = 8;
/// Steps that can be on their way at once. Results take a few frames to come back, however
/// fast the graphics chip is, and water that waited for them would play in slow motion.
const IN_FLIGHT: usize = 4;
/// Numbers for each of the loose ones, and for each wet cell.
const LOOSE_WORDS: usize = 6;
const WET_WORDS: usize = 3;
/// Numbers in front of the results.
const TOTALS: usize = 8;
/// Tiles of walls that are sent at a time, at most, the numbers for each cell of one, and in all.
const MAX_PATCHES: usize = 512;
const CELL_WORDS: usize = 6;
const PATCH: usize = 4 + TILE.pow(3) as usize * (CELL_WORDS + FINE.pow(3) as usize);
/// Bits in the flags of a cell. See `walls` in the shader.
const FILLED: u32 = 24;
const NEAR: u32 = 25;
const DRAINS: u32 = 26;
/// Particles that sources can add in a step, at most.
pub const MAX_NEW: usize = 4096;

/// How far the graphics chip is.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub enum State {
    Starting,
    /// It has as many steps to do as it can take.
    Busy,
    Ready,
    /// It can't do this, and why.
    Failed(String),
}

/// The water on the graphics chip, and what came back from the last step.
pub struct Gpu {
    tank: Tank,
    results: Vec<u32>,
    /// The cells that were wet, by their indices.
    wet: Vec<usize>,
    /// The highest speed in the last results, in metres per second.
    highest: f32,
    /// Whether there were any yet. Until then, `wet` has all the cells that may be.
    has_results: bool,
    /// Loose particles: where, and how fast.
    pub loose: Vec<(Vec3, Vec3)>,
    /// How many particles are left.
    pub count: usize,
}

impl Gpu {
    /// Hands over all of the water. The walls follow with the first step.
    pub fn start(flip: &Flip, chip: &Chip) -> Self {
        let there = flip.positions.iter().zip(&flip.velocities);
        let mut particles: Vec<f32> = there.flat_map(|(&p, &v)| pack_particle(p, v)).collect();
        // The rest are places for water that comes from sources later.
        particles.resize(flip.capacity() * PARTICLE_WORDS, 0.0);
        let sizes = [MAX_LOOSE, max_wet(flip), MAX_PATCHES * PATCH];
        Self {
            tank: Tank::new(chip, flip.dims, &particles, sizes),
            results: vec![0; TOTALS + MAX_LOOSE * LOOSE_WORDS + max_wet(flip) * WET_WORDS],
            wet: flip.busy.cells().collect(),
            highest: 0.0,
            has_results: false,
            loose: Vec::new(),
            count: flip.positions.len(),
        }
    }

    pub fn state(&mut self) -> State {
        self.tank.state()
    }

    /// Whether the results of a step are here.
    pub fn has_landed(&self) -> bool {
        self.tank.landed()
    }

    /// Starts on a step, which only works on these tiles. `new` is the water that comes in: where, and how
    /// fast.
    pub fn step(
        &mut self,
        settings: &[u32; 20],
        walls: &mut Walls,
        tiles: &[u32],
        new: &[(Vec3, Vec3)],
    ) {
        send_walls(&self.tank, walls);
        let new = new.iter().take(MAX_NEW);
        let new: Vec<f32> = new.flat_map(|&(p, v)| pack_particle(p, v)).collect();
        self.tank
            .step(settings, tiles, &new, super::pressure::ROUNDS);
    }
}

impl Flip {
    /// Takes in what a step came to. Returns the average and the highest speed, in metres per second.
    pub(super) fn take_results(&mut self, gpu: &mut Gpu) -> (f32, f32) {
        gpu.tank.take(&mut gpu.results);
        self.read_results(gpu)
    }

    fn read_results(&mut self, gpu: &mut Gpu) -> (f32, f32) {
        let (totals, results) = gpu.results.split_at(TOTALS);
        let speed = |total: u32| total as f32 / 1024.0;
        let (loose, cells) = results.split_at(MAX_LOOSE * LOOSE_WORDS);
        for i in gpu.wet.drain(..) {
            self.density[i] = 0.0;
            self.speed[i] = 0.0;
            self.pressure[i] = 0.0;
        }
        for cell in cells.chunks_exact(WET_WORDS).take(totals[6] as usize) {
            let i = cell[0] as usize;
            self.density[i] = f16::from_bits(cell[1] as u16).to_f32();
            self.speed[i] = f16::from_bits((cell[1] >> 16) as u16).to_f32();
            self.pressure[i] = f32::from_bits(cell[2]);
            gpu.wet.push(i);
        }
        let wet = gpu.wet.iter().map(|&i| self.walls.place(i));
        let wet = wet.chain(self.outlet_cells());
        gpu.highest = speed(totals[2]).max(self.sources.fastest());
        gpu.has_results = true;
        self.busy.update(wet, self.reach_of(gpu, 0));
        let count = (totals[3] as usize).min(MAX_LOOSE);
        gpu.loose.clear();
        gpu.loose
            .extend(loose.chunks_exact(LOOSE_WORDS).take(count).map(|p| {
                let at = |k: usize| f32::from_bits(p[k]);
                (
                    Vec3::new(at(0), at(1), at(2)),
                    Vec3::new(at(3), at(4), at(5)),
                )
            }));
        gpu.count = totals[0] as usize;
        (speed(totals[1]) / gpu.count.max(1) as f32, gpu.highest)
    }

    /// Makes room for all that can happen before the first results are here.
    pub(super) fn make_way(&mut self) {
        let wet = self.positions.iter().map(|p| p.as_uvec3());
        let wet = wet.chain(self.outlet_cells());
        let speed = (self.sources.fastest() + SURPRISE) / self.cell;
        self.busy.update(wet, reach(speed * (IN_FLIGHT + 1) as f32));
    }

    /// How far the water can get in the steps that are on their way, and the next one.
    fn reach_of(&self, gpu: &Gpu, flying: u32) -> u32 {
        reach((gpu.highest + SURPRISE) / self.cell * (flying + 1) as f32)
    }

    /// Makes room for what the water did since the last results.
    pub(super) fn look_ahead(&mut self, gpu: &Gpu) {
        let flying = gpu.tank.flying() as u32;
        if flying > 0 && gpu.has_results {
            let wet = gpu.wet.iter().map(|&i| self.walls.place(i));
            let wet = wet.chain(self.outlet_cells());
            self.busy.update(wet, self.reach_of(gpu, flying));
        }
    }
}

/// `Particle` in the shader.
fn pack_particle(p: Vec3, v: Vec3) -> [f32; PARTICLE_WORDS] {
    [p.x, p.y, p.z, 1.0, v.x, v.y, v.z, 0.0]
}

/// `Settings` in the shader.
pub fn settings(flip: &Flip, new: usize) -> [u32; 20] {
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
    let mut settings = [0; 20];
    settings[..4].copy_from_slice(&[x, y, z, flip.capacity() as u32]);
    settings[4..15].copy_from_slice(&numbers.map(f32::to_bits));
    settings[15] = MAX_LOOSE as u32;
    settings[16] = max_wet(flip) as u32;
    settings[17] = new.min(MAX_NEW) as u32;
    settings
}

/// The most cells that can have any water in them. Each particle counts for the 8 around it.
fn max_wet(flip: &Flip) -> usize {
    (flip.capacity() * 8).min(flip.density.len())
}

/// Passes on the walls in the tiles that changed since the last time.
fn send_walls(tank: &Tank, walls: &mut Walls) {
    let changed: Vec<usize> = walls.changes.iter().collect();
    walls.changes.clear();
    for tiles in changed.chunks(MAX_PATCHES) {
        let mut words = vec![0; tiles.len() * PATCH];
        for (&tile, patch) in tiles.iter().zip(words.chunks_exact_mut(PATCH)) {
            pack_tile(walls, tile, patch);
        }
        tank.patch(tiles.len(), &words);
    }
}

/// Everything about the walls in one tile, as `Patch` in the shader. What is past the edge of the grid
/// stays 0.
fn pack_tile(walls: &Walls, tile: usize, patch: &mut [u32]) {
    let (from, to) = walls.tiling.cells_of(tile);
    let (head, rest) = patch.split_at_mut(4);
    head[..3].copy_from_slice(&from.to_array());
    let (cells, points) = rest.split_at_mut(TILE.pow(3) as usize * CELL_WORDS);
    for n in all(from, to) {
        let (i, at) = (walls.cell(n), n - from);
        let slot = (at.x + TILE * (at.z + TILE * at.y)) as usize * CELL_WORDS;
        let motion = walls.motion[i].extend(0.0).to_array().map(f32::to_bits);
        cells[slot..slot + 4].copy_from_slice(&motion);
        cells[slot + 4..slot + 6].copy_from_slice(&pack_cell(walls, i));
    }
    let from = from * FINE;
    for n in all(from, to * FINE) {
        let (i, at) = (walls.point(n), n - from);
        let side = TILE * FINE;
        points[(at.x + side * (at.z + side * at.y)) as usize] = walls.distance[i].to_bits();
    }
}

/// How open the faces of a cell are, its flags, and its room.
fn pack_cell(walls: &Walls, i: usize) -> [u32; 2] {
    let mut packed = u32::from(walls.fills(i)) << FILLED | u32::from(walls.is_near(i)) << NEAR;
    packed |= u32::from(walls.drains(i)) << DRAINS;
    for axis in 0..3 {
        // The smallest opening there is stays more than nothing.
        packed |= ((walls.opening(axis, i) * 255.0).round() as u32) << (8 * axis);
    }
    [packed, walls.room(i).to_bits()]
}
