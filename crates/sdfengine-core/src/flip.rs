//! `water-complex`: water as a real simulation, where `water_simple.rs` only follows a few rules. The method is called FLIP, for fluid-implicit-particle.
//!
//! Particles carry the water and its momentum. For each step, their speeds are averaged on a grid of
//! cells, where the pressure is worked out that keeps water from being squeezed. The particles
//! then get what the pressure changed. Jets, waves and connected chambers that level out all follow
//! from that, without any rules of their own. The same pressure pushes on everything that it touches,
//! and walls that move raise it, so tanks and their water carry each other along.
//!
//! The cells can have any size, which the scene chooses: smaller ones show more, but take more time.
//! In here, all lengths are in cells and all speeds in cells per second, unless something says
//! otherwise.
//!
//! Water can also come in while it runs, and be taken out again. See `flip/sources.rs`. `flip/pool.rs` has
//! small simulations for water that isn't part of the scene, such as balls of it that burst.
//!
//! `flip/walls.rs` knows where the solid things are, and `flip/pressure.rs` works on the grid.

mod gpu;
mod grid;
mod pool;
mod pressure;
mod sources;
mod tiles;
mod walls;

use crate::collections::HashMap;
use crate::{
    maths,
    physics::World,
    solid::Solid,
    springs::Source,
    water_surface::{SIDE, Sample},
};
use glam::{IVec3, UVec3, Vec2, Vec3};
pub use gpu::Chip;
use gpu::{Gpu, State};
use grid::{Face, corners};
pub use pool::Pool;
use pressure::{EVEN, SPREAD_OUT};
use sources::Sources;
use tiles::{Busy, Set};
use walls::Walls;

/// Steps per second.
pub const RATE: f32 = 30.0;
const DT: f32 = 1.0 / RATE;
/// In metres per second squared.
const GRAVITY: f32 = 9.81;
/// Mass of a cubic metre, compared to concrete.
pub(crate) const DENSITY: f32 = 0.42;
/// Share of the way that the weight on each body goes towards its new value per step.
const LOAD_CHANGE: f32 = 0.2;
/// Particles along each side of a full cell.
const PER_SIDE: u32 = 2;
/// Particles in a full cell.
pub const PER_CELL: f32 = (PER_SIDE * PER_SIDE * PER_SIDE) as f32;
/// How far the grid goes on past the things in the scene, to the sides and upwards. In big scenes there
/// is less room at the sides, but at least as much as upwards.
const MARGIN: f32 = 24.0;
const HEADROOM: f32 = 8.0;
/// How far down the grid goes where the ground ends within it, in cells, so that water can be seen to pour over the edge.
const DROP: f32 = 16.0;
/// Water runs off along an uneven line, which is up to this far inside the edge of the grid.
const SHORE: f32 = 6.0;
/// The room at the sides stops here in number of cells, unless the scene itself takes more...
const ENOUGH_CELLS: f32 = 400_000.0;
/// ...which can't go past this, because each takes about 150 bytes, and as much again on the graphics
/// chip.
const MAX_CELLS: f32 = 1_300_000.0;
/// How much of their own momentum particles keep, from 0 to 1. The rest they take from the average
/// around them, which calms them down. The less there is going on, the calmer they get.
const LIVELY: f32 = 0.95;
const CALM: f32 = 0.5;
/// The most that they keep in a pool, where a ball would otherwise come apart into single drops as it bursts.
const LIVELY_POOL: f32 = 0.7;
/// Average speed at which the water is as lively as it gets, in metres per second.
const BUSY_SPEED: f32 = 0.6;
/// Water that is slower than this on average for this many steps goes to sleep...
const SLEEP_SPEED: f32 = 0.06;
/// ...unless any of it is faster than this, or drops would stop in mid-air. Both in metres per second.
const STILL_FALLING: f32 = 0.5;
const SLEEP_STEPS: u32 = 30;
/// Particles stay this far away from walls.
const GAP: f32 = 0.12;
/// How much faster water can get within a step, more or less, in metres per second.
const SURPRISE: f32 = 6.0;
/// No particle gets faster than this, in metres per second.
const MAX_SPEED: f32 = 40.0;

/// How far from the water things matter for the next step, in cells: as far as it can fly at this speed
/// in cells per second, and what the cells there depend on.
fn reach(speed: f32) -> u32 {
    (speed * DT).ceil() as u32 + 3
}

/// The part of the world to simulate around a box, if that isn't too big: its lowest cell, and its size in
/// cells.
fn find_room((lo, hi): (Vec3, Vec3), cell: f32) -> Option<(Vec3, Vec3)> {
    let area = |margin: f32| {
        let lowest = (lo / cell - Vec3::new(margin, 2.0, margin)).floor();
        let size = (hi / cell + Vec3::new(margin, HEADROOM, margin)).ceil() - lowest;
        (lowest, size)
    };
    let fits = |limit: f32| {
        let margins = (HEADROOM as u32..=MARGIN as u32).rev();
        let mut areas = margins.map(|margin| area(margin as f32));
        areas.find(|(_, size)| size.element_product() <= limit)
    };
    fits(ENOUGH_CELLS).or_else(|| fits(MAX_CELLS))
}

/// The box around a scene, and further down if it stands on a platform with an edge that water gets to.
fn with_drop((lo, hi): (Vec3, Vec3), world: &World, cell: f32) -> (Vec3, Vec3) {
    let middle = (lo + hi) * 0.5;
    let floors = world.solids.iter().filter_map(|solid| {
        let slab = solid.slab()?;
        (slab.spans(middle) && slab.top <= lo.y + 1.5 * cell).then_some((slab.top, solid))
    });
    let Some((top, floor)) = floors.max_by(|a, b| a.0.total_cmp(&b.0)) else {
        return (lo, hi);
    };
    // Where water runs off otherwise.
    let far = (MARGIN - SHORE) * cell;
    let ends = floor.min.x > lo.x - far
        || floor.min.z > lo.z - far
        || floor.max.x < hi.x + far
        || floor.max.z < hi.z + far;
    let down = if ends { top - DROP * cell } else { lo.y };
    (lo.with_y(lo.y.min(down)), hi)
}

/// A cell of the grid.
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Air,
    Water,
    Wall,
}

pub struct Flip {
    /// Size of a cell in metres.
    pub cell: f32,
    /// Lowest corner of the grid in the world.
    pub origin: Vec3,
    pub dims: UVec3,
    /// Counted from the lowest corner.
    pub positions: Vec<Vec3>,
    pub velocities: Vec<Vec3>,
    walls: Walls,
    cells: Vec<Cell>,
    /// Particles per cell, spread out over the cells around each, relative to a full cell.
    density: Vec<f32>,
    /// Average speed of the water in each cell.
    speed: Vec<f32>,
    pressure: Vec<f32>,
    /// The parts of the grid with water in them. All the others are empty.
    busy: Busy,
    /// Speed across the faces of the cells on their low x, y and z sides.
    faces: [Vec<Face>; 3],
    /// What the water did to each body in the last step: an impulse, and its moment about the origin
    /// of the world. Both are in the units of `physics.rs`.
    pushes: HashMap<u32, (Vec3, Vec3)>,
    /// Average speed of all the water, in metres per second.
    average: f32,
    still_for: u32,
    /// Set if the graphics chip does the work. Then `positions` and `velocities` only say how the water
    /// started out.
    gpu: Option<Gpu>,
    /// Where water keeps coming in.
    sources: Sources,
    /// Water that was added, and waits for the next step: where it is, and how fast.
    arrivals: Vec<(Vec3, Vec3)>,
    /// What was added but is less than a particle, in cubic metres.
    spare: f32,
    /// What only a pool keeps track of.
    pool: Option<pool::Edges>,
}

impl Flip {
    /// Fills the open parts of these spaces with water. `cell` is the size of its cells in metres.
    pub fn new(spaces: &[Solid], world: &World, cell: f32) -> Result<Self, &'static str> {
        Self::with_sources(spaces, &[], &[], world, cell)
    }

    /// The same, with sources that keep adding water, and meshes that take it away where it
    /// touches them.
    pub fn with_sources(
        spaces: &[Solid],
        sources: &[Source],
        removers: &[Vec<[Vec3; 3]>],
        world: &World,
        cell: f32,
    ) -> Result<Self, &'static str> {
        let sources = Sources::new(sources, world, cell)?;
        let spaces_of = |solids: &[Solid]| -> Vec<_> {
            solids.iter().map(|solid| (solid.min, solid.max)).collect()
        };
        let corners = removers.iter().filter_map(|mesh| {
            let boxes = mesh.iter().flatten().map(|&p| (p, p));
            boxes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        });
        let wet = [spaces_of(spaces), corners.collect(), sources.bounds()].concat();
        let bodies = world.bodies.iter().map(|b| b.bounds());
        let around = |boxes: &mut dyn Iterator<Item = (Vec3, Vec3)>| {
            boxes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        };
        let all = around(&mut bodies.chain(wet.iter().copied()))
            .ok_or("There is nowhere to put the water")?;
        let all = with_drop(all, world, cell);
        let mut room = find_room(all, cell);
        if let (None, false, Some(least)) = (room, sources.is_empty(), around(&mut wet.into_iter()))
        {
            // Sources want small cells, which rarely fill a whole scene. So it goes as far as it can
            // from where the water comes and goes.
            room = (0..=32).rev().find_map(|part| {
                let part = part as f32 / 32.0;
                find_room((least.0.lerp(all.0, part), least.1.lerp(all.1, part)), cell)
            });
        }
        let (lowest, size) = room.ok_or("The scene is too big to simulate its water")?;
        let (origin, dims) = (lowest * cell, size.as_uvec3());
        let mut flip = Self::empty(origin, dims, cell, world, sources);
        flip.walls.add_drains(removers);
        for space in spaces {
            flip.fill(space, world);
        }
        flip.set_limit();
        flip.sort_into_cells();
        flip.walls.refresh(world, &flip.busy.near);
        flip.sort_into_cells();
        Ok(flip)
    }

    /// A grid without any water in it.
    fn empty(origin: Vec3, dims: UVec3, cell: f32, world: &World, sources: Sources) -> Self {
        let count = dims.element_product() as usize;
        Self {
            cell,
            origin,
            dims,
            positions: Vec::new(),
            velocities: Vec::new(),
            walls: Walls::new(origin, dims, cell, world),
            cells: vec![Cell::Air; count],
            density: vec![0.0; count],
            speed: vec![0.0; count],
            pressure: vec![0.0; count],
            busy: Busy::new(dims),
            faces: std::array::from_fn(|_| vec![Face::default(); count]),
            pushes: HashMap::default(),
            average: 0.0,
            still_for: 0,
            gpu: None,
            sources,
            arrivals: Vec::new(),
            spare: 0.0,
            pool: None,
        }
    }

    fn fill(&mut self, space: &Solid, world: &World) {
        let step = 1.0 / PER_SIDE as f32;
        let to_steps = |p: Vec3| (p - self.origin) / (self.cell * step);
        let lo = to_steps(space.min).floor().as_ivec3();
        let hi = to_steps(space.max).ceil().as_ivec3();
        let mut tiles = Set::new(self.walls.tiling);
        let cells = |n: IVec3| n.max(IVec3::ZERO).as_uvec3() / PER_SIDE;
        for tile in self.walls.tiling.around(cells(lo), cells(hi) + 2) {
            tiles.insert(tile);
        }
        self.walls.refresh(world, &tiles);
        for y in lo.y..hi.y {
            for z in lo.z..hi.z {
                for x in lo.x..hi.x {
                    let p = (IVec3::new(x, y, z).as_vec3() + 0.5) * step;
                    let inside = space.surface(self.to_world(p)).0 < 0.0;
                    if inside && self.walls.distance(p) > GAP {
                        self.positions.push(p);
                        self.velocities.push(Vec3::ZERO);
                    }
                }
            }
        }
    }

    fn to_world(&self, p: Vec3) -> Vec3 {
        self.origin + p * self.cell
    }

    fn index(&self, cell: UVec3) -> usize {
        (cell.x + self.dims.x * (cell.z + self.dims.z * cell.y)) as usize
    }

    pub fn is_asleep(&self) -> bool {
        self.still_for >= SLEEP_STEPS
    }

    /// Moves the water by one step, and lets it push on the bodies. Returns whether anything changed.
    pub fn step(&mut self, world: &mut World, changed: &[(Vec3, Vec3)]) -> bool {
        let sips = self.walls.start_sipping();
        if self.walls.update(world, changed, &self.busy.near) || sips {
            self.still_for = 0;
        }
        let new = self.pour(world, self.positions.len());
        if self.is_asleep() || self.positions.is_empty() && new.is_empty() {
            return false;
        }
        self.fly();
        for (position, velocity) in new {
            self.positions.push(position);
            self.velocities.push(velocity);
        }
        self.sort_into_cells();
        self.to_grid();
        self.press();
        self.from_grid();
        self.push(world);
        true
    }

    /// Lets the graphics chip do the work from now on, if it can. A [`Chip`] takes the `gpu` feature.
    pub fn move_to_gpu(&mut self, chip: &Chip) {
        self.make_way();
        self.gpu = Some(Gpu::start(self, chip));
    }

    pub fn is_on_gpu(&self) -> bool {
        self.gpu.is_some()
    }

    /// Whether the graphics chip has enough to do, or isn't ready yet. Then there is no use in
    /// calling [`Self::step_on_gpu`]. Fails if it can't do this at all: the processor takes over then.
    pub fn is_gpu_busy(&mut self) -> Result<bool, String> {
        match self.gpu.as_mut().map(Gpu::state) {
            Some(State::Failed(problem)) => {
                self.gpu = None;
                Err(problem)
            }
            state => Ok(matches!(state, Some(State::Starting | State::Busy))),
        }
    }

    /// Takes in what the graphics chip did, and starts on the next step. Returns how many steps came in.
    pub fn step_on_gpu(&mut self, world: &mut World, changed: &[(Vec3, Vec3)]) -> u32 {
        let Some(mut gpu) = self.gpu.take() else {
            return 0;
        };
        let mut steps = 0;
        while gpu.has_landed() {
            let (average, highest) = self.take_results(&mut gpu);
            self.average = average;
            self.count_stillness(highest > STILL_FALLING);
            self.press_on_walls();
            self.push(world);
            steps += 1;
        }
        self.look_ahead(&gpu);
        let sips = self.walls.start_sipping();
        if self.walls.update(world, changed, &self.busy.near) || sips {
            self.still_for = 0;
        }
        if !self.is_asleep() {
            let new = self.pour(world, gpu.count);
            let settings = gpu::settings(self, new.len());
            gpu.step(&settings, &mut self.walls, self.busy.near.list(), &new);
        }
        self.gpu = Some(gpu);
        steps
    }

    /// How many particles there are.
    pub fn count(&self) -> usize {
        self.gpu
            .as_ref()
            .map_or(self.positions.len(), |gpu| gpu.count)
    }

    /// How much is going on, from 0 to 1.
    fn liveliness(&self) -> f32 {
        (self.average / BUSY_SPEED).min(1.0)
    }

    /// Keeps track of how long the water has been still, which decides whether it can sleep.
    fn count_stillness(&mut self, falling: bool) {
        let calm = self.average < SLEEP_SPEED && !falling && self.sources.is_empty();
        self.still_for = if calm { self.still_for + 1 } else { 0 };
    }

    /// Passes on what the pressure does to the bodies.
    fn push(&mut self, world: &mut World) {
        if self.pool.is_some() {
            return self.push_from_pool(world);
        }
        for body in &mut world.bodies {
            let down = self.pushes.get(&body.id).map_or(0.0, |push| -push.0.y);
            let load = (down / (GRAVITY * DT)).max(0.0);
            body.water_load += (load - body.water_load) * LOAD_CHANGE;
        }
        let pushes = self.pushes.iter();
        world.push(
            pushes.map(|(&id, &(impulse, moment))| (id, impulse, moment)),
            DT,
        );
    }

    /// Moves every particle by its own speed, and keeps it out of the walls.
    fn fly(&mut self) {
        let hi = self.dims.as_vec3() - 1.01;
        let mut n = 0;
        while n < self.positions.len() {
            let velocity = &mut self.velocities[n];
            *velocity = velocity.clamp_length_max(MAX_SPEED / self.cell);
            let mut p = self.positions[n];
            // Fast ones go a cell at a time, or they would jump through walls.
            let hops = (velocity.length() * DT).ceil().max(1.0);
            let mut gone = false;
            for _ in 0..hops as u32 {
                p += *velocity * DT / hops;
                gone = p.cmplt(Vec3::ONE).any() || p.cmpgt(hi).any();
                gone = gone || self.walls.drains(self.walls.cell(p.as_uvec3()));
                if gone {
                    break;
                }
                if self.walls.near(p) {
                    let distance = self.walls.distance(p);
                    if distance < GAP {
                        let normal = self.walls.away(p);
                        let towards = (*velocity - self.walls.motion(p)).dot(normal);
                        *velocity -= normal * towards.min(0.0);
                        if let Some(pool) = &mut self.pool {
                            *velocity += pool.hit(&self.walls, p, normal * towards.min(0.0));
                        }
                        p += normal * (GAP - distance);
                        p = p.clamp(Vec3::ONE, hi);
                    }
                }
            }
            // Beyond the grid or in a remover, it is gone.
            let is_past = match &mut self.pool {
                Some(pool) if gone && !self.walls.drains(self.walls.cell(p.as_uvec3())) => {
                    pool.left.push((p, self.velocities[n]));
                    true
                }
                Some(_) => gone,
                None => gone || self.is_past_shore(p),
            };
            if is_past {
                self.positions.swap_remove(n);
                self.velocities.swap_remove(n);
                continue;
            }
            // Only now, so that the pressure gets to stop it before it moves anything.
            self.velocities[n].y -= GRAVITY / self.cell * DT;
            self.positions[n] = p;
            n += 1;
        }
    }

    /// Whether a point is past the line where water runs off. It winds, and rounds the corners.
    fn is_past_shore(&self, p: Vec3) -> bool {
        const CORNER: f32 = 12.0;
        let half = Vec2::new(self.dims.x as f32, self.dims.z as f32) * 0.5;
        let p = Vec2::new(p.x, p.z);
        let out = (p - half).abs() - (half - CORNER);
        if out.max_element() < CORNER - SHORE {
            return false;
        }
        let edge = out.max(Vec2::ZERO).length() + out.max_element().min(0.0) - CORNER;
        let wave = maths::sin(p.x * 0.31)
            + maths::sin(p.y * 0.37 + 1.0)
            + maths::sin(p.x * 0.83 - p.y * 0.71);
        edge > -1.0 - (SHORE - 1.0) * (0.5 + wave / 6.0)
    }

    /// Finds the parts of the grid that there is anything to do in.
    fn find_busy(&mut self) {
        let wet = self.positions.iter().map(|p| p.as_uvec3());
        let fastest = self.velocities.iter().map(|v| v.length_squared());
        let fastest = fastest.fold(0.0, f32::max).sqrt();
        let fastest = fastest.max(self.sources.fastest() / self.cell);
        let wet = wet.chain(self.outlet_cells());
        self.busy.update(wet, reach(fastest + SURPRISE / self.cell));
    }

    /// Finds out which cells have water in them, how much, and how fast it is.
    fn sort_into_cells(&mut self) {
        self.find_busy();
        for row in self.busy.rows() {
            for i in row.clone() {
                self.cells[i] = if self.walls.fills(i) {
                    Cell::Wall
                } else {
                    Cell::Air
                };
            }
            self.density[row.clone()].fill(0.0);
            self.speed[row].fill(0.0);
        }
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
        for i in self.busy.cells() {
            if self.density[i] > 0.0 {
                self.speed[i] /= self.density[i];
                // Next to a wall, there is less room for particles.
                self.density[i] /= PER_CELL * self.walls.room(i).max(0.2);
            }
        }
    }

    /// Lets the particles take over what changed on the grid.
    fn from_grid(&mut self) {
        let lively = if self.pool.is_some() {
            LIVELY_POOL
        } else {
            LIVELY
        };
        let keep = CALM + (lively - CALM) * self.liveliness();
        for (&p, velocity) in self.positions.iter().zip(&mut self.velocities) {
            for axis in 0..3 {
                let Some((new, change)) = grid::read(&self.faces[axis], p, axis, self.dims) else {
                    continue;
                };
                velocity[axis] = keep * (velocity[axis] + change) + (1.0 - keep) * new;
            }
        }
        let sum: f32 = self.velocities.iter().map(|v| v.length()).sum();
        self.average = self.cell * sum / self.velocities.len().max(1) as f32;
        let limit = maths::powi(STILL_FALLING / self.cell, 2);
        let falling = self.velocities.iter().any(|v| v.length_squared() > limit);
        self.count_stillness(falling);
    }

    /// Whether so little water is around a particle that the surface leaves it out.
    fn is_loose(&self, p: Vec3) -> bool {
        // Right on top of something, even a little water shows up as a puddle.
        let below = self.index(p.as_uvec3()) - (self.dims.x * self.dims.z) as usize;
        if self.walls.fills(below) {
            return false;
        }
        corners(p - 0.5, self.dims)
            .into_iter()
            .all(|(i, _)| self.density[i] < 0.5)
    }

    /// Whether a point in the world is under water.
    pub fn covers(&self, p: Vec3) -> bool {
        let p = (p - self.origin) / self.cell;
        if p.min_element() < 0.0 || p.cmpge(self.dims.as_vec3()).any() {
            return false;
        }
        let cell = self.index(p.as_uvec3());
        !self.walls.fills(cell) && self.density[cell] >= 0.5
    }

    /// Takes away the cell of water at a point in the world. Returns whether there was any. What burns does this,
    /// see `fire.rs`.
    pub fn use_up(&mut self, p: Vec3) -> bool {
        /// How full a cell has to be to put anything out.
        const ENOUGH: f32 = 0.15;
        let p = (p - self.origin) / self.cell;
        if p.min_element() < 0.0 || p.cmpge(self.dims.as_vec3()).any() {
            return false;
        }
        let cell = self.index(p.as_uvec3());
        let is_wet = !self.walls.fills(cell) && self.density[cell] >= ENOUGH;
        if is_wet {
            self.walls.sip(cell);
        }
        is_wet
    }

    /// The particles that fly on their own: where they are in the world, and how fast.
    pub fn loose(&self) -> impl Iterator<Item = (Vec3, Vec3)> {
        let picked = self.gpu.iter().flat_map(|gpu| gpu.loose.iter().copied());
        let ours = self
            .positions
            .iter()
            .copied()
            .zip(self.velocities.iter().copied());
        ours.filter(|(p, _)| self.gpu.is_none() && self.is_loose(*p))
            .chain(picked)
            .map(|(p, v)| (self.to_world(p), v * self.cell))
    }

    /// What the cells of a chunk and those around it look like, or `None` if there is no water in
    /// them. `start` is the lowest cell.
    pub fn samples(&self, start: IVec3) -> Option<Vec<Sample>> {
        let side = SIDE as i32;
        let (lo, hi) = (start.max(IVec3::ZERO), (start + side).max(IVec3::ZERO));
        if !self.busy.is_wet(lo.as_uvec3(), hi.as_uvec3()) {
            return None;
        }
        // Walls also depend on the cells beside them, so this takes one more on each side.
        let near = Nearby::new(self, start - 1);
        let mut samples = Vec::with_capacity(SIDE.pow(3));
        let mut wet = false;
        for y in 1..=SIDE {
            for z in 1..=SIDE {
                for i in near.row(y, z) {
                    let sample = self.sample(&near, i);
                    wet |= sample.wet;
                    samples.push(sample);
                }
            }
        }
        wet.then_some(samples)
    }

    /// Looks at one of the cells of a block.
    fn sample(&self, near: &Nearby, i: usize) -> Sample {
        let density = near.density[i];
        if density == 0.0 {
            return Sample::default();
        }
        let above = near.density[i + Nearby::UP];
        if density > 0.0 {
            return Sample {
                density,
                wall: false,
                wet: true,
                foam: ((self.speed[near.cells[i]] * self.cell - 2.5) / 9.0).clamp(0.0, 0.9),
                depth: if above > 0.0 {
                    0.0
                } else {
                    self.depth(near.cells[i])
                },
            };
        }
        // Walls go on where the water leaves off, so that the surface runs straight up to them.
        let density = if above > 0.0 {
            1.0
        } else {
            let corner = i - Nearby::BACK - 1;
            let around = (0..3).flat_map(|z| {
                let row = corner + z * Nearby::BACK;
                &near.density[row..row + 3]
            });
            let wet = around.filter(|density| **density > 0.0);
            let (sum, count) = wet.fold((0.0, 0.0), |(sum, n), d| (sum + d, n + 1.0));
            sum / f32::max(count, 1.0)
        };
        Sample {
            density,
            wall: true,
            ..Sample::default()
        }
    }

    /// How deep the water is below a cell at its surface, in metres.
    fn depth(&self, cell: usize) -> f32 {
        let layer = (self.dims.x * self.dims.z) as usize;
        let column = (0..=cell / layer).map(|n| cell - n * layer);
        let wet = column.take_while(|&i| !self.walls.fills(i) && self.density[i] > WET);
        // Past that many, it is dark anyway.
        let depth: f32 = wet.take(64).map(|i| self.density[i].min(1.0)).sum();
        depth * self.cell
    }
}

/// How dense cells have to be to count as wet when they are drawn.
const WET: f32 = 0.02;

/// A block of cells, looked up once, as each gets looked at many times.
struct Nearby {
    /// How much water there is in each: 0 for hardly any, and -1 for walls.
    density: Vec<f32>,
    /// Their indices, if they are in the grid.
    cells: Vec<usize>,
}

impl Nearby {
    const SIDE: usize = SIDE + 2;
    /// Steps from a cell to the ones behind and above it.
    const BACK: usize = Self::SIDE;
    const UP: usize = Self::SIDE * Self::SIDE;

    fn new(flip: &Flip, start: IVec3) -> Self {
        let mut near = Self {
            density: vec![0.0; Self::SIDE.pow(3)],
            cells: vec![0; Self::SIDE.pow(3)],
        };
        let dims = flip.dims.as_ivec3();
        // The part of each axis that is in the grid.
        let from = (-start).max(IVec3::ZERO);
        let to = (dims - start).min(IVec3::splat(Self::SIDE as i32));
        for y in from.y..to.y {
            for z in from.z..to.z {
                for x in from.x..to.x {
                    let n = IVec3::new(x, y, z);
                    let cell = flip.index((start + n).as_uvec3());
                    let i = x as usize + Self::BACK * z as usize + Self::UP * y as usize;
                    near.cells[i] = cell;
                    near.density[i] = if flip.walls.fills(cell) {
                        -1.0
                    } else if flip.density[cell] > WET {
                        flip.density[cell]
                    } else {
                        0.0
                    };
                }
            }
        }
        near
    }

    /// The cells in one row of a block, without the ones at the ends.
    fn row(&self, y: usize, z: usize) -> std::ops::Range<usize> {
        let first = 1 + Self::BACK * z + Self::UP * y;
        first..first + SIDE
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        piece::Piece,
        solid::tests::{box_triangles, hexagon},
        structure::tests::{from_glb, run, shoot},
    };
    use glam::Quat;

    fn scene() -> (World, Flip) {
        let (world, level) = from_glb(include_bytes!("../tests/data/water-chambers.glb"));
        let flip = Flip::new(&level.water, &world, 1.0).unwrap();
        (world, flip)
    }

    /// Runs both for some seconds, and returns the average and the longest time per step of the
    /// water, in milliseconds.
    pub fn flow(world: &mut World, flip: &mut Flip, seconds: f32) -> (f32, f32) {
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
    fn water_pours_over_the_edge_of_a_platform() {
        let mut world = World::default();
        world.ground = false;
        world.solids = vec![Solid::from_triangles(&hexagon(12.0, 3.0)).unwrap()];
        let block = box_triangles(Vec3::new(-6.0, 0.0, -6.0), Vec3::new(6.0, 5.0, 6.0));
        let block = Solid::from_triangles(&block).unwrap();
        let mut flip = Flip::new(&[block], &world, 1.0).unwrap();
        let mut furthest = 0.0_f32;
        for _ in 0..12 {
            flow(&mut world, &mut flip, 0.25);
            for &p in &flip.positions {
                let at = flip.to_world(p);
                furthest = furthest.min(at.y);
                // It falls past the platform and not through it.
                assert!(
                    at.y > -0.5 || at.y < -2.5 || at.with_y(0.0).length() > 10.0,
                    "{at}"
                );
            }
        }
        assert!(furthest < -14.0, "seen to fall to {furthest}");
    }

    #[test]
    fn added_water_raises_what_is_there_and_wakes_it() {
        let (mut world, mut flip) = scene();
        flow(&mut world, &mut flip, 6.0);
        assert!(flip.is_asleep());
        let before = flip.positions.len();
        // In small parts, as when drops fall in.
        for _ in 0..100 {
            flip.add(Vec3::new(-14.0, 15.0, 0.0), Vec3::NEG_Y * 40.0, 0.1);
        }
        flow(&mut world, &mut flip, 1.0);
        let added = flip.positions.len() - before;
        assert!((76..=80).contains(&added), "{added}");
    }

    #[test]
    fn a_fire_uses_up_a_cell_of_water_once() {
        let (mut world, mut flip) = scene();
        flow(&mut world, &mut flip, 1.0);
        let before = flip.positions.len();
        let at = Vec3::new(-14.0, 8.0, 0.0);
        assert!(flip.use_up(at) && flip.use_up(at) && !flip.use_up(at + Vec3::X * 16.0));
        flow(&mut world, &mut flip, 1.0);
        let used = before - flip.positions.len();
        assert!((3..=24).contains(&used), "{used}");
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
        // The chamber is wet up to there, and the next one is dry.
        assert!(flip.covers(Vec3::new(-14.0, 8.0, 0.0)));
        assert!(!flip.covers(Vec3::new(-14.0, top + 2.0, 0.0)));
        assert!(!flip.covers(Vec3::new(2.0, 8.0, 0.0)));
        assert!(!flip.covers(Vec3::splat(-1e4)));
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

    /// Five small tanks on blocks, with cells of half a metre.
    fn small_tanks() -> (World, Flip) {
        let (world, level) = from_glb(include_bytes!("../tests/data/small-tanks.glb"));
        let flip = Flip::new(&level.water, &world, level.water_cell).unwrap();
        (world, flip)
    }

    /// Particles higher up than this, in metres.
    fn above(flip: &Flip, height: f32) -> usize {
        let heights = flip.positions.iter().map(|&p| flip.to_world(p).y);
        heights.filter(|y| *y > height).count()
    }

    #[test]
    fn small_tanks_hold_their_water() {
        let (mut world, mut flip) = small_tanks();
        assert_eq!(flip.cell, 0.5);
        // 5 x 4 x 5 m each, with 64 particles in every cubic metre.
        assert!(flip.positions.len().abs_diff(5 * 100 * 64) < 50);
        let all = flip.positions.len();
        let (average, longest) = flow(&mut world, &mut flip, 4.0);
        println!(
            "{average:.1} ms, longest {longest:.1} ms, {} cells",
            flip.cells.len()
        );
        assert_eq!(world.bodies.iter().filter(|b| b.anchored).count(), 10);
        assert_eq!(above(&flip, 4.4), all);
        assert_eq!(flip.positions.len(), all);
        assert!(flip.is_asleep(), "{}", flip.average);
    }

    #[test]
    fn a_small_tank_that_falls_takes_its_water_along() {
        let (mut world, mut flip) = small_tanks();
        // The highest tank. Its stand is shot away right under it.
        let high = above(&flip, 10.6);
        shoot(&mut world, Vec3::new(0.0, 5.0, 60.0), Vec3::NEG_Z);
        for tenth in 1..=30 {
            let (average, longest) = flow(&mut world, &mut flip, 0.1);
            if tenth % 5 == 0 {
                let tank = world
                    .bodies
                    .iter()
                    .max_by(|a, b| a.position.y.total_cmp(&b.position.y));
                println!(
                    "{:.1} s: {} of {high} up there, {} left, highest body at {:.1}, {average:.1} ms, longest {longest:.1} ms",
                    tenth as f32 / 10.0,
                    above(&flip, 10.6),
                    flip.positions.len(),
                    tank.map_or(0.0, |b| b.position.y),
                );
            }
        }
        assert!(above(&flip, 10.6) < high / 4);
        assert!(flip.positions.iter().all(|p| p.is_finite()));
    }

    fn cuboid(min: Vec3, max: Vec3) -> Solid {
        Solid::from_triangles(&box_triangles(min, max)).unwrap()
    }

    /// A loose tank of 6 x 5 x 6 m with 4 m of water in it, in mid-air.
    fn loose_tank(height: f32) -> (World, Flip) {
        let mut world = World::default();
        let mut piece = Piece::with_cell(Vec3::new(6.0, 5.0, 6.0), 0.25);
        piece.carve_box(Vec3::Y * 0.5, Quat::IDENTITY, Vec3::new(2.5, 2.5, 2.5));
        let mut chunks = piece.split(0.0).chunks;
        let (piece, middle) = chunks.remove(0);
        world.place(
            piece,
            middle + Vec3::Y * (height + 2.5),
            Quat::IDENTITY,
            false,
        );
        let space = cuboid(
            Vec3::new(-2.5, height + 0.5, -2.5),
            Vec3::new(2.5, height + 4.5, 2.5),
        );
        let flip = Flip::new(&[space], &world, 0.5).unwrap();
        (world, flip)
    }

    fn momentum(world: &World, flip: &Flip) -> Vec3 {
        let bodies = world.bodies.iter().map(|b| b.velocity * b.piece.mass);
        let particle = DENSITY * maths::powi(flip.cell, 4) / PER_CELL;
        let water = flip.velocities.iter().sum::<Vec3>() * particle;
        bodies.sum::<Vec3>() + water
    }

    #[test]
    fn water_weighs_as_much_as_it_should() {
        let (mut world, mut flip) = loose_tank(0.0);
        flow(&mut world, &mut flip, 1.0);
        let weight = 100.0 * DENSITY;
        let load = world.bodies[0].water_load;
        println!(
            "{load:.1} instead of {weight:.1}, tank {:.1}",
            world.bodies[0].piece.mass
        );
        assert!((load / weight - 1.0).abs() < 0.1);
        assert!(world.bodies[0].position.x.abs() < 0.05);
    }

    #[test]
    fn a_tank_and_its_water_fall_together() {
        let (mut world, _) = loose_tank(12.0);
        // Something lower down, so that there is room to fall.
        world.place(
            Piece::with_cell(Vec3::ONE, 0.25),
            Vec3::new(6.0, 0.5, 0.0),
            Quat::IDENTITY,
            true,
        );
        let space = cuboid(Vec3::new(-2.5, 12.5, -2.5), Vec3::new(2.5, 16.5, 2.5));
        let mut flip = Flip::new(&[space], &world, 0.5).unwrap();
        let mass = world.bodies[0].piece.mass + 100.0 * DENSITY;
        flow(&mut world, &mut flip, 1.0);
        let tank = world.bodies[0].velocity.y;
        let total = momentum(&world, &flip).y / mass;
        let water = flip.velocities.iter().map(|v| v.y).sum::<f32>() * flip.cell;
        println!("water {:.2} m/s", water / flip.positions.len() as f32);
        println!("tank {tank:.2} m/s, all of it {total:.2} m/s");
        assert!((tank + GRAVITY).abs() < 1.0, "{tank}");
        assert!((total + GRAVITY).abs() < 0.7, "{total}");
        assert_eq!(flip.positions.iter().filter(|p| !p.is_finite()).count(), 0);
    }

    #[test]
    fn water_goes_along_with_a_tank_that_is_shoved() {
        let (mut world, mut flip) = loose_tank(0.0);
        flow(&mut world, &mut flip, 0.5);
        for tenth in 1..=12 {
            // Held at a steady speed, on its way to the right.
            for _ in 0..3 {
                world.bodies[0].velocity = Vec3::X * 4.0;
                world.bodies[0].spin = Vec3::ZERO;
                flow(&mut world, &mut flip, 1.0 / RATE);
            }
            let tank = world.bodies[0].position.x;
            let side = |sign: f32| {
                let near = flip.positions.iter().map(|&p| flip.to_world(p));
                let near =
                    near.filter(|p| ((p.x - tank) * sign - 2.0).abs() < 0.5 && p.z.abs() < 2.0);
                near.map(|p| p.y).fold(0.0, f32::max)
            };
            let inside = flip.positions.iter().map(|&p| flip.to_world(p));
            let inside = inside.filter(|p| (p.x - tank).abs() < 3.0).count();
            println!(
                "{tenth}: x {tank:.1}, back {:.1} m, front {:.1} m, {inside} inside",
                side(-1.0),
                side(1.0)
            );
            if tenth == 3 {
                // It piles up against the wall that pushes it.
                assert!(side(-1.0) > side(1.0) + 0.5);
            }
        }
    }

    #[test]
    fn a_tank_that_tilts_spills_over_its_lower_side() {
        let (mut world, mut flip) = loose_tank(4.0);
        let all = flip.positions.len();
        for tenth in 1..=20 {
            for _ in 0..3 {
                // Turned about its middle, by hand.
                world.bodies[0].velocity = Vec3::ZERO;
                world.bodies[0].spin = Vec3::NEG_Z * 0.5;
                flow(&mut world, &mut flip, 1.0 / RATE);
            }
            let body = &world.bodies[0];
            let count = |test: &dyn Fn(Vec3) -> bool| {
                let local = flip
                    .positions
                    .iter()
                    .map(|&p| body.to_local(flip.to_world(p)));
                local.filter(|&p| test(p)).count()
            };
            let middle = body.piece.box_centre();
            let inside = count(&|p| (p - middle).abs().max_element() < 3.0);
            let below = count(&|p| p.y - middle.y < -2.6 && (p.x.abs() < 2.0));
            println!(
                "{tenth}: {:.2} rad, {inside} of {all} inside, {below} below, right {}, at {:.2}",
                body.rotation.to_scaled_axis().length(),
                count(&|p| p.x > 3.0),
                body.position
            );
            if tenth == 20 {
                // By now it leans by a radian, and the water that is out went over the side.
                assert!((all / 2..all * 9 / 10).contains(&inside), "{inside}");
                assert!(below < all / 50, "{below}");
            }
        }
    }

    /// A block with a source on one side, one metre above a remover that is 4 m wide.
    pub fn spring(
        litres_per_minute: f32,
        side: impl Into<Option<Vec3>>,
        speed: f32,
    ) -> (World, Flip) {
        let mut world = World::default();
        let middle = Vec3::new(0.0, 1.5, 0.0);
        world.place(
            Piece::with_cell(Vec3::ONE, 0.1),
            middle,
            Quat::IDENTITY,
            true,
        );
        world.bodies[0].anchored = true;
        let source = Source {
            triangles: box_triangles(middle - 0.5, middle + 0.5),
            side: side.into(),
            litres_per_minute,
            speed: Some(speed),
            carvable: true,
        };
        let pit = box_triangles(Vec3::new(-2.0, -0.2, -2.0), Vec3::new(2.0, 0.2, 2.0));
        let flip = Flip::with_sources(&[], &[source], &[pit], &world, 0.1).unwrap();
        (world, flip)
    }

    #[test]
    fn a_source_pours_as_much_as_it_should_and_a_remover_takes_it_away() {
        let (mut world, mut flip) = spring(6000.0, Vec3::X, 2.0);
        // 100 litres per second, and a particle has an eighth of a litre. Nothing is far enough down yet.
        flow(&mut world, &mut flip, 0.3);
        let count = flip.positions.len();
        assert!((225..=240).contains(&count), "{count}");
        let speed = flip.velocities.iter().map(|v| v.x).sum::<f32>() / count as f32 * flip.cell;
        assert!((1.6..2.4).contains(&speed), "{speed}");
        flow(&mut world, &mut flip, 2.0);
        let before = flip.positions.len();
        flow(&mut world, &mut flip, 2.0);
        let after = flip.positions.len();
        println!("{before} and then {after} particles");
        // As much goes as comes, and none gets past the remover.
        assert!(before.abs_diff(after) < before / 5);
        assert!(after < 1000, "{after}");
        assert!(flip.positions.iter().all(|&p| flip.to_world(p).y > 0.0));
        assert!(!flip.is_asleep());
    }

    #[test]
    fn a_whole_surface_pours_and_a_bent_remover_catches_it() {
        let (mut world, _) = spring(1000.0, None, 1.0);
        world.ground = false; // It would be above the remover.
        let source = Source {
            triangles: box_triangles(Vec3::new(-0.5, 1.0, -0.5), Vec3::new(0.5, 2.0, 0.5)),
            side: None,
            litres_per_minute: 6000.0,
            speed: Some(1.0),
            carvable: true,
        };
        // Two flat sides that make a V, open at the top.
        let (deep, far) = (Vec3::new(0.0, -1.0, 0.0), 3.0);
        let side = |x: f32| {
            let [a, b] = [-far, far].map(|z| deep.with_z(z));
            let [c, d] = [far, -far].map(|z| Vec3::new(x, 0.5, z));
            [[a, b, c], [a, c, d]]
        };
        let pit = [side(-far), side(far)].concat();
        let mut flip = Flip::with_sources(&[], &[source], &[pit], &world, 0.1).unwrap();
        flow(&mut world, &mut flip, 0.2);
        let count = flip.positions.len();
        assert!((140..=160).contains(&count), "{count}");
        let places: Vec<Vec3> = flip.positions.iter().map(|&p| flip.to_world(p)).collect();
        for (axis, middle) in [(0, 0.0), (1, 1.5), (2, 0.0)] {
            for sign in [-1.0, 1.0] {
                let beyond = places.iter().filter(|p| (p[axis] - middle) * sign > 0.5);
                let beyond = beyond.count();
                assert!(beyond > count / 12, "{beyond} on axis {axis}");
            }
        }
        flow(&mut world, &mut flip, 3.0);
        println!("{} particles", flip.positions.len());
        assert!(flip.positions.len() < 1500);
        let low = |p: &Vec3| flip.to_world(*p).y < -1.2;
        assert_eq!(flip.positions.iter().filter(|p| low(p)).count(), 0);
    }

    #[test]
    fn a_source_that_is_cut_away_runs_dry() {
        let (mut world, mut flip) = spring(6000.0, Vec3::Y, 1.0);
        flow(&mut world, &mut flip, 1.0);
        assert!(!flip.sources.is_empty());
        // The balls of the ultraCanon are bigger than all of it.
        shoot(&mut world, Vec3::new(0.0, 1.5, 20.0), Vec3::NEG_Z);
        flow(&mut world, &mut flip, 4.0);
        assert!(flip.sources.is_empty());
        assert!(flip.positions.len() < 50, "{}", flip.positions.len());
    }

    #[test]
    fn sources_go_along_with_what_they_are_on() {
        let (mut world, mut flip) = spring(6000.0, Vec3::Y, 1.0);
        world.bodies[0].position.x = 1.0;
        world.bodies[0].rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        flow(&mut world, &mut flip, 0.1);
        // What was the top faces -x now.
        let places: Vec<Vec3> = flip.positions.iter().map(|&p| flip.to_world(p)).collect();
        assert!(places.len() > 50);
        assert!(places.iter().all(|p| (0.2..0.52).contains(&p.x)));
    }

    #[test]
    fn a_big_scene_is_only_simulated_around_its_sources() {
        let (mut world, _) = spring(1000.0, Vec3::Y, 1.0);
        let far = Vec3::new(60.0, 0.5, 60.0);
        world.place(Piece::with_cell(Vec3::ONE, 0.25), far, Quat::IDENTITY, true);
        let source = Source {
            triangles: box_triangles(Vec3::new(-0.5, 1.0, -0.5), Vec3::new(0.5, 2.0, 0.5)),
            side: None,
            litres_per_minute: 1000.0,
            speed: None,
            carvable: true,
        };
        assert!(Flip::new(&[], &world, 0.1).is_err());
        let flip = Flip::with_sources(&[], &[source], &[], &world, 0.1).unwrap();
        assert!(flip.dims.as_vec3().element_product() <= MAX_CELLS);
        assert!(!flip.outlet_cells().is_empty());
    }

    #[test]
    fn a_flood_shoves_a_loose_block() {
        let mut world = World::default();
        let piece = Piece::with_cell(Vec3::ONE, 0.25);
        world.place(piece, Vec3::new(4.0, 0.5, 0.0), Quat::IDENTITY, true);
        let space = cuboid(Vec3::new(-4.0, 0.0, -2.0), Vec3::new(1.0, 8.0, 2.0));
        let mut flip = Flip::new(&[space], &world, 0.5).unwrap();
        flow(&mut world, &mut flip, 2.0);
        let moved = world.bodies[0].position.x - 4.0;
        println!("shoved by {moved:.1} m");
        assert!((0.5..8.0).contains(&moved));
    }

    #[test]
    fn a_tank_on_a_carved_out_stand_tilts_and_spills() {
        let (mut world, mut flip) = small_tanks();
        flow(&mut world, &mut flip, 1.2);
        let high = above(&flip, 10.6);
        // Takes most of the stand of the highest tank, but not all of it.
        shoot(&mut world, Vec3::new(2.2, 5.5, 60.0), Vec3::NEG_Z);
        let mut most = 0.0f32;
        for fifth in 1..=25 {
            let (average, _) = flow(&mut world, &mut flip, 0.2);
            let tank = world.bodies.iter().find(|b| b.tower == 1).unwrap();
            let tilt = maths::acos((tank.rotation * Vec3::Y).y.clamp(-1.0, 1.0)).to_degrees();
            most = most.max(tilt);
            println!(
                "{:.1} s: tilt {tilt:.0}, at {:.1}, {} of {high} up there, {average:.1} ms",
                fifth as f32 / 5.0,
                tank.position,
                above(&flip, 10.6)
            );
        }
        assert!(most > 20.0, "{most}");
    }

    #[test]
    fn water_stays_awake_while_some_of_it_falls() {
        let (mut world, mut flip) = small_tanks();
        shoot(&mut world, Vec3::new(2.2, 5.5, 60.0), Vec3::NEG_Z);
        // Most of it is still within a few seconds, but the tilted tank drips for much longer.
        flow(&mut world, &mut flip, 9.0);
        let speeds = flip.velocities.iter().map(|v| v.length() * flip.cell);
        let falling = speeds.filter(|v| *v > STILL_FALLING).count();
        println!("average {:.3}, {falling} falling", flip.average);
        assert!(flip.average < SLEEP_SPEED);
        assert!(falling > 20);
        assert!(!flip.is_asleep());
    }

    /// Three buildings with a round tank on each, the middle one narrower and behind the others. The
    /// scene has simple water, but its size makes it a good test for this kind too.
    fn big_tanks() -> (World, Flip) {
        let (world, level) = from_glb(include_bytes!("../tests/data/tanks.glb"));
        let flip = Flip::new(&level.water, &world, 2.0).unwrap();
        (world, flip)
    }

    /// Particles between two places in the world.
    fn between(flip: &Flip, lo: Vec3, hi: Vec3) -> usize {
        let places = flip.positions.iter().map(|&p| flip.to_world(p));
        places
            .filter(|p| p.cmpgt(lo).all() && p.cmplt(hi).all())
            .count()
    }

    #[test]
    fn big_tanks_stand_and_hold_their_water() {
        let (mut world, mut flip) = big_tanks();
        let all = flip.positions.len();
        // Two tanks 26 m wide inside and one of 14 m, with 5.5 m of water. Places right by the walls
        // stay empty.
        let volume = std::f32::consts::PI * (2.0 * 13.0 * 13.0 + 7.0 * 7.0) * 5.5;
        let filled = all as f32 / PER_CELL * maths::powi(flip.cell, 3) / volume;
        assert!((0.87..1.02).contains(&filled), "{filled}");
        flow(&mut world, &mut flip, 3.0);
        assert!(world.bodies.iter().all(|b| b.anchored));
        assert_eq!(above(&flip, 97.0), all);
        assert!(flip.is_asleep());
    }

    /// The tank on the glass tower drops by 9 m, and lands upright and in one piece.
    #[test]
    fn a_big_tank_that_lands_upright_keeps_its_water() {
        let (mut world, mut flip) = big_tanks();
        for x in [-7.0, -1.0, 5.0] {
            shoot(&mut world, Vec3::new(x, 40.0, 100.0), Vec3::NEG_Z);
        }
        let tank = |world: &World| {
            let near = |b: &&crate::physics::Body| {
                b.is_concrete() && b.position.distance(Vec3::new(0.0, 100.0, -30.0)) < 20.0
            };
            world.bodies.iter().find(near).unwrap().bounds()
        };
        let before = tank(&world);
        let count = between(&flip, before.0, before.1);
        let (average, longest) = flow(&mut world, &mut flip, 1.6);
        let after = tank(&world);
        let left = between(&flip, after.0, after.1);
        println!(
            "from {:.1} to {:.1} m, {left} of {count} left, {average:.1} ms, longest {longest:.1} ms",
            before.0.y, after.0.y
        );
        assert!(after.0.y < before.0.y - 5.0);
        assert!(left as f32 > count as f32 * 0.9);
    }

    #[test]
    fn water_runs_down_through_the_floors_of_a_building() {
        let (mut world, mut flip) = big_tanks();
        // Down through the tank, the roof and several floors, beside the core.
        let dir = Vec3::new(0.0, -1.0, -0.2).normalize();
        shoot(&mut world, Vec3::new(35.0, 130.0, 10.0), dir);
        let (average, longest) = flow(&mut world, &mut flip, 12.0);
        println!("{average:.1} ms, longest {longest:.1} ms");
        let on_floors = |from: f32, to: f32| {
            between(
                &flip,
                Vec3::new(20.0, from, -25.0),
                Vec3::new(70.0, to, 25.0),
            )
        };
        for y in (0..110).step_by(10) {
            println!("from {y} m: {}", on_floors(y as f32, y as f32 + 10.0));
        }
        assert!(on_floors(60.0, 90.0) > 50);
        assert!(on_floors(0.0, 10.0) > 50);
    }

    /// What goes on far away from any water doesn't concern it.
    #[test]
    fn a_shot_far_from_the_water_lets_it_sleep() {
        let (mut world, mut flip) = big_tanks();
        flow(&mut world, &mut flip, 3.0);
        shoot(&mut world, Vec3::new(65.0, 20.0, 100.0), Vec3::NEG_Z);
        flow(&mut world, &mut flip, 0.5);
        assert!(flip.is_asleep());
    }
}
