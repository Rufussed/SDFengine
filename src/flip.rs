//! Water as a real simulation, to compare with the rules in `water.rs`. The method is called FLIP,
//! for fluid-implicit-particle.
//!
//! Particles carry the water and its momentum. For each step, their speeds are averaged on a grid of
//! 1 m cells, where the pressure is worked out that keeps water from being squeezed. The particles
//! then get what the pressure changed. Jets, waves and connected chambers that level out all follow
//! from that, without any rules of their own.
//!
//! `flip/walls.rs` knows where the solid things are, and `flip/pressure.rs` works on the grid.

mod grid;
mod pressure;
mod walls;

use crate::{
    physics::World,
    solid::Solid,
    water_surface::{SIDE, Sample},
};
use bevy::math::{IVec3, UVec3, Vec3};
use grid::{Face, corners};
use walls::Walls;

/// Steps per second.
pub const RATE: f32 = 30.0;
const DT: f32 = 1.0 / RATE;
const GRAVITY: f32 = 9.81;
/// Particles along each side of a full cell.
const PER_SIDE: u32 = 2;
/// Particles in a full cell.
pub const PER_CELL: f32 = (PER_SIDE * PER_SIDE * PER_SIDE) as f32;
/// How far the grid goes on past the things in the scene, in metres.
const MARGIN: f32 = 10.0;
/// More than this wouldn't run on a phone.
const MAX_CELLS: f32 = 400_000.0;
/// How much of their own momentum particles keep, from 0 to 1. The rest they take from the average
/// around them, which calms them down. The less there is going on, the calmer they get.
const LIVELY: f32 = 0.95;
const CALM: f32 = 0.5;
/// Average speed at which the water is as lively as it gets, in metres per second.
const BUSY_SPEED: f32 = 0.6;
/// Water that is slower than this on average for this many steps goes to sleep.
const SLEEP_SPEED: f32 = 0.06;
const SLEEP_STEPS: u32 = 30;
/// Particles stay this far away from walls, in metres.
const GAP: f32 = 0.12;
/// No particle gets faster than this, in metres per second.
const MAX_SPEED: f32 = 40.0;

/// A cell of the grid.
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Air,
    Water,
    Wall,
}

/// Everything is in metres from the lowest corner of the grid, which is also in cells.
pub struct Flip {
    pub origin: Vec3,
    pub dims: UVec3,
    pub positions: Vec<Vec3>,
    pub velocities: Vec<Vec3>,
    walls: Walls,
    cells: Vec<Cell>,
    /// Particles per cell, spread out over the cells around each, relative to a full cell.
    density: Vec<f32>,
    /// Average speed of the water in each cell.
    speed: Vec<f32>,
    pressure: Vec<f32>,
    /// Speed across the faces of the cells on their low x, y and z sides.
    faces: [Vec<Face>; 3],
    /// Average speed of all the water.
    average: f32,
    still_for: u32,
}

impl Flip {
    /// Fills the open parts of these spaces with water.
    pub fn new(spaces: &[Solid], world: &World) -> Result<Self, &'static str> {
        let bodies = world.bodies.iter().map(|b| b.bounds());
        let (lo, hi) = bodies
            .chain(spaces.iter().map(|space| (space.min, space.max)))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            .ok_or("There is nowhere to put the water")?;
        let origin = (lo - Vec3::new(MARGIN, 2.0, MARGIN)).floor();
        let size = (hi + MARGIN).ceil() - origin;
        if size.element_product() > MAX_CELLS {
            return Err("The scene is too big to simulate its water");
        }
        let dims = size.as_uvec3();
        let count = dims.element_product() as usize;
        let mut flip = Self {
            origin,
            dims,
            positions: Vec::new(),
            velocities: Vec::new(),
            walls: Walls::new(origin, dims, world),
            cells: vec![Cell::Air; count],
            density: vec![0.0; count],
            speed: vec![0.0; count],
            pressure: vec![0.0; count],
            faces: std::array::from_fn(|_| vec![Face::default(); count]),
            average: 0.0,
            still_for: 0,
        };
        for space in spaces {
            flip.fill(space);
        }
        flip.sort_into_cells();
        Ok(flip)
    }

    fn fill(&mut self, space: &Solid) {
        let step = 1.0 / PER_SIDE as f32;
        let lo = ((space.min - self.origin) / step).floor().as_ivec3();
        let hi = ((space.max - self.origin) / step).ceil().as_ivec3();
        for y in lo.y..hi.y {
            for z in lo.z..hi.z {
                for x in lo.x..hi.x {
                    let p = (IVec3::new(x, y, z).as_vec3() + 0.5) * step;
                    let inside = space.surface(p + self.origin).0 < 0.0;
                    if inside && self.walls.distance(p) > GAP {
                        self.positions.push(p);
                        self.velocities.push(Vec3::ZERO);
                    }
                }
            }
        }
    }

    fn index(&self, cell: UVec3) -> usize {
        (cell.x + self.dims.x * (cell.z + self.dims.z * cell.y)) as usize
    }

    pub fn is_asleep(&self) -> bool {
        self.still_for >= SLEEP_STEPS
    }

    /// Moves the water by one step. Returns whether anything changed.
    pub fn step(&mut self, world: &World, changed: &[(Vec3, Vec3)]) -> bool {
        if self.walls.update(world, changed) {
            self.still_for = 0;
        }
        if self.is_asleep() || self.positions.is_empty() {
            return false;
        }
        self.fly();
        self.sort_into_cells();
        self.to_grid();
        self.press();
        self.from_grid();
        true
    }

    /// Moves every particle by its own speed, and keeps it out of the walls.
    fn fly(&mut self) {
        let hi = self.dims.as_vec3() - 1.01;
        let mut n = 0;
        while n < self.positions.len() {
            let velocity = &mut self.velocities[n];
            *velocity = velocity.clamp_length_max(MAX_SPEED);
            let mut p = self.positions[n] + *velocity * DT;
            // Beyond the grid, it is gone.
            if p.cmplt(Vec3::splat(1.0)).any() || p.cmpgt(hi).any() {
                self.positions.swap_remove(n);
                self.velocities.swap_remove(n);
                continue;
            }
            if self.walls.near(p) {
                let distance = self.walls.distance(p);
                if distance < GAP {
                    let normal = self.walls.away(p);
                    p += normal * (GAP - distance);
                    p = p.clamp(Vec3::ONE, hi);
                    *velocity -= normal * velocity.dot(normal).min(0.0);
                }
            }
            // Only now, so that the pressure gets to stop it before it moves anything.
            velocity.y -= GRAVITY * DT;
            self.positions[n] = p;
            n += 1;
        }
    }

    /// Finds out which cells have water in them, how much, and how fast it is.
    fn sort_into_cells(&mut self) {
        for i in 0..self.cells.len() {
            self.cells[i] = if self.walls.fills(i) {
                Cell::Wall
            } else {
                Cell::Air
            };
        }
        self.density.fill(0.0);
        self.speed.fill(0.0);
        for (&p, velocity) in self.positions.iter().zip(&self.velocities) {
            let i = self.index(p.as_uvec3());
            if self.cells[i] == Cell::Air {
                self.cells[i] = Cell::Water;
            }
            let speed = velocity.length();
            for (i, weight) in self.walls.spread(p) {
                self.density[i] += weight;
                self.speed[i] += weight * speed;
            }
        }
        for i in 0..self.density.len() {
            if self.density[i] > 0.0 {
                self.speed[i] /= self.density[i];
                // Next to a wall, there is less room for particles.
                self.density[i] /= PER_CELL * self.walls.room(i).max(0.2);
            }
        }
    }

    /// Lets the particles take over what changed on the grid.
    fn from_grid(&mut self) {
        let keep = CALM + (LIVELY - CALM) * (self.average / BUSY_SPEED).min(1.0);
        for (&p, velocity) in self.positions.iter().zip(&mut self.velocities) {
            for axis in 0..3 {
                let Some((new, change)) = grid::read(&self.faces[axis], p, axis, self.dims) else {
                    continue;
                };
                velocity[axis] = keep * (velocity[axis] + change) + (1.0 - keep) * new;
            }
        }
        let sum: f32 = self.velocities.iter().map(|v| v.length()).sum();
        self.average = sum / self.velocities.len().max(1) as f32;
        self.still_for = if self.average < SLEEP_SPEED {
            self.still_for + 1
        } else {
            0
        };
    }

    /// Whether so little water is around a particle that the surface leaves it out.
    fn is_loose(&self, p: Vec3) -> bool {
        corners(p - 0.5, self.dims)
            .into_iter()
            .all(|(i, _)| self.density[i] < 0.5)
    }

    /// The particles that fly on their own: where they are in the world, and how fast.
    pub fn loose(&self) -> impl Iterator<Item = (Vec3, Vec3)> {
        self.positions
            .iter()
            .zip(&self.velocities)
            .filter(|(p, _)| self.is_loose(**p))
            .map(|(&p, &v)| (p + self.origin, v))
    }

    /// What the cells of a chunk and those around it look like, or `None` if there is no water in
    /// them. `start` is the lowest cell.
    pub fn samples(&self, start: IVec3) -> Option<Vec<Sample>> {
        let side = SIDE as i32;
        let mut samples = Vec::with_capacity(SIDE * SIDE * SIDE);
        let mut wet = false;
        for y in 0..side {
            for z in 0..side {
                for x in 0..side {
                    let sample = self.sample(start + IVec3::new(x, y, z));
                    wet |= sample.wet;
                    samples.push(sample);
                }
            }
        }
        wet.then_some(samples)
    }

    /// The cell with this index, if it is in the grid.
    fn cell_at(&self, cell: IVec3) -> Option<usize> {
        let inside = cell.cmpge(IVec3::ZERO).all() && cell.cmplt(self.dims.as_ivec3()).all();
        inside.then(|| self.index(cell.as_uvec3()))
    }

    /// How much water there is in a cell, if it isn't a wall.
    fn wetness(&self, cell: IVec3) -> Option<f32> {
        let i = self.cell_at(cell)?;
        (self.cells[i] != Cell::Wall && self.density[i] > 0.02).then(|| self.density[i])
    }

    fn sample(&self, cell: IVec3) -> Sample {
        let Some(i) = self.cell_at(cell) else {
            return Sample::default();
        };
        if self.cells[i] != Cell::Wall {
            let Some(density) = self.wetness(cell) else {
                return Sample::default();
            };
            let deep = self.wetness(cell - IVec3::Y).is_some_and(|d| d > 0.5);
            return Sample {
                density,
                wall: false,
                wet: true,
                foam: ((self.speed[i] - 2.5) / 9.0).clamp(0.0, 0.9),
                depth: if deep { 1.0 } else { density.min(1.0) },
            };
        }
        // Walls go on where the water leaves off, so that the surface runs straight up to them.
        let density = if self.wetness(cell + IVec3::Y).is_some() {
            1.0
        } else {
            let near =
                (0..9).filter_map(|k| self.wetness(cell + IVec3::new(k % 3 - 1, 0, k / 3 - 1)));
            let (sum, count) = near.fold((0.0, 0.0), |(sum, n), d| (sum + d, n + 1.0));
            sum / f32::max(count, 1.0)
        };
        Sample {
            density,
            wall: true,
            ..Sample::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::tests::{from_glb, run, shoot};

    fn scene() -> (World, Flip) {
        let (world, level) = from_glb(include_bytes!("../assets/scenes/scene5.glb"));
        let flip = Flip::new(&level.water, &world).unwrap();
        (world, flip)
    }

    /// Runs both for some seconds, and returns the average and the longest time per step of the
    /// water, in milliseconds.
    fn flow(world: &mut World, flip: &mut Flip, seconds: f32) -> (f32, f32) {
        let (mut total, mut longest) = (0.0, 0.0f32);
        let steps = (seconds * RATE) as usize;
        for _ in 0..steps {
            run(world, DT);
            let changed = std::mem::take(&mut world.changed);
            let start = std::time::Instant::now();
            flip.step(world, &changed);
            let took = start.elapsed().as_secs_f32() * 1000.0;
            total += took;
            longest = longest.max(took);
        }
        (total / steps as f32, longest)
    }

    /// Water in the chamber between two walls, as particles and as its average depth in metres.
    fn chamber(flip: &Flip, left: f32, right: f32) -> (usize, f32) {
        let inside = |p: &&Vec3| (left..right).contains(&(p.x + flip.origin.x));
        let count = flip.positions.iter().filter(inside).count();
        (count, count as f32 / PER_CELL / ((right - left) * 16.0))
    }

    #[test]
    fn a_full_chamber_stays_full_and_falls_asleep() {
        let (mut world, mut flip) = scene();
        let count = flip.positions.len();
        assert!(count.abs_diff(16 * 16 * 17 * 8) < 10, "{count}");
        for second in 0..6 {
            let (average, longest) = flow(&mut world, &mut flip, 1.0);
            let top = flip.positions.iter().map(|p| p.y).fold(0.0, f32::max) + flip.origin.y;
            println!(
                "{second}: top {top:.2}, asleep {}, {average:.1} ms, longest {longest:.1} ms",
                flip.is_asleep()
            );
        }
        let top = flip.positions.iter().map(|p| p.y).fold(0.0, f32::max) + flip.origin.y;
        assert_eq!(flip.positions.len(), count);
        assert!((16.0..18.0).contains(&top), "{top}");
        assert!(flip.is_asleep());
    }

    #[test]
    fn a_hole_makes_a_jet_and_the_chambers_level_out() {
        let (mut world, mut flip) = scene();
        let count = flip.positions.len();
        let down = Vec3::new(1.0, -1.0, 0.0).normalize();
        shoot(&mut world, Vec3::new(-15.0, 14.0, 0.0), down);
        flow(&mut world, &mut flip, 0.6);
        // The hole is about 12 m under the surface, so the water should leave it at about 15 m/s.
        let inside = |p: &Vec3| (-3.5..0.0).contains(&(p.x + flip.origin.x));
        let jet = flip.positions.iter().zip(&flip.velocities);
        let speeds: Vec<f32> = jet.filter(|(p, _)| inside(p)).map(|(_, v)| v.x).collect();
        let speed = speeds.iter().sum::<f32>() / speeds.len() as f32;
        println!("{} particles in the jet, {speed:.1} m/s", speeds.len());
        assert!(speed > 6.0);
        for second in (0..30).step_by(3) {
            let (average, longest) = flow(&mut world, &mut flip, 3.0);
            println!(
                "{second:2} s: {:.2} and {:.2} m, {} left, asleep {}, {average:.1} ms, longest {longest:.1} ms",
                chamber(&flip, -22.0, -6.0).1,
                chamber(&flip, -4.0, 8.0).1,
                flip.positions.len(),
                flip.is_asleep(),
            );
        }
        let (left, right) = (chamber(&flip, -22.0, -6.0).1, chamber(&flip, -4.0, 8.0).1);
        assert!((left - right).abs() < 0.5, "{left} {right}");
        assert!(flip.positions.len() as f32 > count as f32 * 0.97);
    }
}
