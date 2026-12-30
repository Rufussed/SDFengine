//! `water-simple`: water as cells of 1 m that are more or less full. It follows a few rules instead of
//! simulating forces, which makes it cheap enough for big scenes. `flip.rs` has `water-complex`.
//!
//! Only cells that can change are worked on. Water falls if there is space below it, and otherwise
//! spreads sideways into emptier cells. A cell with nowhere to go falls asleep, so
//! still water costs nothing. It wakes when the water beside it moves, or something near it breaks.
//!
//! The one thing that does push water up is the pressure of higher water it is connected to. That is
//! in `water_simple/pressure.rs`. It also makes jets where water bursts out of a hole: `water_simple/jets.rs`.
//!
//! `water_simple/surface.rs` turns the cells into a mesh, and `water_view.rs` puts that on screen.

use crate::collections::HashMap;
use crate::{
    physics::{Body, Effect, World},
    solid::Solid,
    water_jets::Drop,
    water_surface::CHUNK,
};
use glam::{IVec3, UVec3, Vec2, Vec3, Vec3Swizzles};

/// Water moves this often per second. A cell falls at most 1 m each time, so this is also the speed
/// at which it falls, in metres per second.
pub const RATE: f32 = 30.0;
const GRAVITY: f32 = 9.81;
/// How far the water can spread past the buildings before it is gone, in metres.
const MARGIN: f32 = 45.0;
/// Every cell takes 9 bytes, wet or dry.
const MAX_CELLS: u32 = 12_000_000;
/// Cells that are worked on at a time. When there are more, they take turns, so that a flood slows
/// down instead of the game.
const MAX_BUSY: usize = 20_000;
/// A layer thinner than this doesn't spread. It dries up at this speed, or a flood would go on
/// covering ever more ground. In metres, and metres per move.
const FILM: f32 = 0.1;
const DRYING: f32 = 0.002;
/// Smaller amounts than this don't move, so that water comes to rest.
const LEAST_FLOW: f32 = 0.004;
/// Depth that adds to the speed of an outflow, at most, in metres.
const MAX_HEAD: usize = 10;
/// Falling concrete with more water in it than this goes on holding it, in cubic metres.
const VESSEL: f32 = 20.0;
/// How many cells further the surface of deep water flows at a time, taking turns. Only going from
/// cell to cell, a tank would take minutes to level out, because deep water moves at all depths.
const STRIDES: [usize; 4] = [1, 3, 1, 6];
/// Share of a cell's water that leaves the grid at its edge per move.
const DRAIN: f32 = 0.12;
/// Things that move slower than this hold back water, in metres per second...
const STILL: f32 = 1.0;
/// ...and it only takes notice once they have moved this far, in metres.
const NOTICEABLE: f32 = 0.25;
/// Bursts of spray per move, at most.
const MAX_SPRAY: usize = 6;
/// The surface in a chunk depends on cells this far outside it.
const LOOKS: u32 = 3;
/// Stands in for how open a cell is until somebody needs to know.
const UNKNOWN: u8 = u8::MAX;
/// A cell is tested for solid material at this many points.
const SAMPLES: u8 = 8;

mod jets;
mod pressure;
mod surface;

pub struct Water {
    /// World position of the lowest corner of the grid.
    pub origin: Vec3,
    /// Cells along each axis. x varies fastest, then z, then y, so lower cells come first.
    pub dims: UVec3,
    /// How many of a cell's `SAMPLES` are in the open, or `UNKNOWN`.
    open: Vec<u8>,
    /// Water in each cell, in cubic metres.
    amount: Vec<f32>,
    /// How much a cell's water is moving, for drawing foam.
    stir: Vec<u8>,
    /// Cells to work on next, and whether each cell is among them.
    awake: Vec<u32>,
    is_awake: Vec<bool>,
    /// Chunks that look different from when they were last drawn.
    dirty: Vec<bool>,
    /// The bodies that hold back water, with their bounds when that was last looked at.
    walls: HashMap<u32, (Vec3, Vec3)>,
    /// The concrete that is on the move. For what has water in it, this is how far it has gone
    /// sideways, along x and z, since that water last went along by a cell.
    vessels: HashMap<u32, Option<Vec2>>,
    /// Pressure passed on to cells that have a ceiling and not water above them. See
    /// `water_simple/jets.rs`.
    push: Vec<u8>,
    /// Water in the air.
    pub drops: Vec<Drop>,
    /// Which cells the search for connected water has been to. See `water_simple/pressure.rs`.
    visited: pressure::Visited,
    ticks: u32,
    random: u32,
}

/// What the water needs to know about the world while it moves.
struct Surroundings<'a> {
    world: &'a World,
    walls: Vec<(&'a Body, (Vec3, Vec3))>,
}

/// Whether a body is at rest, and so holds back water. Following everything that moves would cost too
/// much, so of that only what has water in it does. See [`Water::find_vessels`].
fn is_still(body: &Body) -> bool {
    body.anchored || body.asleep || body.velocity.length() < STILL
}

impl<'a> Surroundings<'a> {
    fn new(world: &'a World, vessels: &HashMap<u32, Option<Vec2>>) -> Self {
        let holds = |b: &&Body| is_still(b) || matches!(vessels.get(&b.id), Some(Some(_)));
        let walls = world.bodies.iter().filter(holds);
        Self {
            world,
            walls: walls.map(|b| (b, b.bounds())).collect(),
        }
    }

    /// How many of the samples in the cell with this lowest corner are in the open.
    fn openness(&self, corner: Vec3) -> u8 {
        self.open_samples(corner).len() as u8
    }

    /// The samples in the cell with this lowest corner that are in the open.
    fn open_samples(&self, corner: Vec3) -> Vec<Vec3> {
        let near = |lo: Vec3, hi: Vec3| lo.cmplt(corner + 1.0).all() && hi.cmpgt(corner).all();
        let walls = self.walls.iter().filter(|(_, (lo, hi))| near(*lo, *hi));
        let walls: Vec<&Body> = walls.map(|(body, _)| *body).collect();
        let solids = self.world.solids.iter().filter(|s| near(s.min, s.max));
        let solids: Vec<&Solid> = solids.collect();
        (0..SAMPLES)
            .map(|i| {
                let side = |bit: u8| if i >> bit & 1 == 0 { 0.25 } else { 0.75 };
                corner + Vec3::new(side(0), side(1), side(2))
            })
            .filter(|&p| {
                !(self.world.ground && p.y < 0.0
                    || solids.iter().any(|solid| solid.surface(p).0 < 0.0)
                    || walls.iter().any(|b| b.piece.holds_water(b.to_local(p))))
            })
            .collect()
    }

    /// The middle of the open part of a cell, relative to its lowest corner.
    fn middle_of_opening(&self, corner: Vec3) -> Vec3 {
        let open: Vec<Vec3> = self.open_samples(corner);
        open.iter().sum::<Vec3>() / f32::max(open.len() as f32, 1.0) - corner
    }
}

impl Water {
    /// Fills the open parts of these spaces with water. There has to be at least one.
    pub fn new(spaces: &[Solid], world: &World) -> Result<Self, &'static str> {
        let bounds = world.bodies.iter().map(Body::bounds);
        let (lo, hi) = bounds
            .chain(spaces.iter().map(|space| (space.min, space.max)))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            .ok_or("There is nowhere to put the water")?;
        // One layer more below, for the ground, and above.
        let margin = Vec3::new(MARGIN, 1.0, MARGIN);
        let origin = (lo - margin).floor();
        let dims = (hi + margin).ceil() - origin;
        if dims.element_product() > MAX_CELLS as f32 {
            return Err("The scene is too big to have water in it");
        }
        let dims = dims.as_uvec3();
        let cells = dims.element_product() as usize;
        let chunks = dims.map(|d| d.div_ceil(CHUNK));
        let mut water = Self {
            origin,
            dims,
            open: vec![UNKNOWN; cells],
            amount: vec![0.0; cells],
            stir: vec![0; cells],
            awake: Vec::new(),
            is_awake: vec![false; cells],
            dirty: vec![false; chunks.element_product() as usize],
            walls: HashMap::default(),
            vessels: HashMap::default(),
            push: vec![0; cells],
            drops: Vec::new(),
            visited: pressure::Visited::new(cells),
            ticks: 0,
            random: 0x2545_F491,
        };

        let around = Surroundings::new(world, &water.vessels);
        for (body, bounds) in &around.walls {
            water.walls.insert(body.id, *bounds);
        }
        for space in spaces {
            water.for_cells(space.min, space.max, |water, i| {
                let corner = water.corner(i);
                let fill = (space.max.y - corner.y).clamp(0.0, 1.0);
                let middle = corner + Vec3::new(0.5, fill * 0.5, 0.5);
                if space.surface(middle).0 < 0.0 {
                    water.amount[i] = fill * water.capacity(i, &around);
                    water.look_around(i, &around);
                    water.touch(i);
                }
            });
        }
        Ok(water)
    }

    fn layer(&self) -> usize {
        (self.dims.x * self.dims.z) as usize
    }

    pub fn index(&self, cell: UVec3) -> usize {
        (cell.x + self.dims.x * (cell.z + self.dims.z * cell.y)) as usize
    }

    fn cell(&self, i: usize) -> UVec3 {
        let i = i as u32;
        let (x, i) = (i % self.dims.x, i / self.dims.x);
        UVec3::new(x, i / self.dims.z, i % self.dims.z)
    }

    /// World position of a cell's lowest corner.
    fn corner(&self, i: usize) -> Vec3 {
        self.origin + self.cell(i).as_vec3()
    }

    /// The cells to the sides. `None` is outside the grid, where water disappears.
    fn sides(&self, i: usize) -> [Option<usize>; 4] {
        let cell = self.cell(i);
        let row = self.dims.x as usize;
        [
            (cell.x > 0).then(|| i - 1),
            (cell.x + 1 < self.dims.x).then(|| i + 1),
            (cell.z > 0).then(|| i - row),
            (cell.z + 1 < self.dims.z).then(|| i + row),
        ]
    }

    fn above(&self, i: usize) -> Option<usize> {
        Some(i + self.layer()).filter(|&i| i < self.amount.len())
    }

    /// Calls a function for each cell that overlaps a box in the world.
    fn for_cells(&mut self, lo: Vec3, hi: Vec3, mut act: impl FnMut(&mut Self, usize)) {
        let last = self.dims.as_ivec3();
        let lo = (lo - self.origin).floor().as_ivec3().max(IVec3::ZERO);
        let hi = (hi - self.origin).ceil().as_ivec3().min(last);
        for y in lo.y..hi.y {
            for z in lo.z..hi.z {
                for x in lo.x..hi.x {
                    let i = self.index(IVec3::new(x, y, z).as_uvec3());
                    act(self, i);
                }
            }
        }
    }

    /// The most water that fits in a cell.
    fn capacity(&mut self, i: usize, around: &Surroundings) -> f32 {
        if self.open[i] == UNKNOWN {
            self.open[i] = around.openness(self.corner(i));
        }
        f32::from(self.open[i]) / f32::from(SAMPLES)
    }

    /// Makes sure that it is known how open the cells around this one are, for drawing it.
    fn look_around(&mut self, i: usize, around: &Surroundings) {
        let below = i.checked_sub(self.layer());
        let sides = self.sides(i).into_iter();
        for near in sides.chain([below, self.above(i)]).flatten() {
            self.capacity(near, around);
        }
    }

    /// Marks a cell's chunk to be drawn again, and the ones close to it.
    fn touch(&mut self, i: usize) {
        let cell = self.cell(i);
        let chunks = self.dims.map(|d| d.div_ceil(CHUNK));
        let lo = cell.saturating_sub(UVec3::splat(LOOKS)) / CHUNK;
        let hi = (cell + LOOKS).min(self.dims - 1) / CHUNK;
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    self.dirty[(x + chunks.x * (z + chunks.z * y)) as usize] = true;
                }
            }
        }
    }

    fn wake(&mut self, i: usize) {
        if !self.is_awake[i] && self.amount[i] > 0.0 {
            self.is_awake[i] = true;
            self.awake.push(i as u32);
        }
    }

    /// Wakes the water that could flow into a cell.
    fn wake_around(&mut self, i: usize) {
        for near in self.sides(i).into_iter().chain([self.above(i)]).flatten() {
            self.wake(near);
        }
    }

    fn chance(&mut self, one_in: u32) -> bool {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        (self.random >> 8).is_multiple_of(one_in)
    }

    /// Moves the water once. `changed` lists the parts of the world where something was cut.
    pub fn step(&mut self, world: &World, changed: &[(Vec3, Vec3)]) -> Vec<Effect> {
        self.find_vessels(world);
        let around = Surroundings::new(world, &self.vessels);
        self.notice(&around, changed);
        self.ticks += 1;

        let mut awake = std::mem::take(&mut self.awake);
        let turns = awake.len().div_ceil(MAX_BUSY).max(1) as u32;
        // From the bottom up, so that what is above can move into the space that comes free.
        awake.sort_unstable();
        if self.ticks % 2 == 0 {
            // Going the other way every other time keeps the water from favouring one side.
            let layer = self.layer() as u32;
            for row in awake.chunk_by_mut(|a, b| a / layer == b / layer) {
                row.reverse();
            }
        }
        let mut spray = Vec::new();
        self.fly(&around, &mut spray);
        for &i in &awake {
            let i = i as usize;
            self.is_awake[i] = false;
            let block = self.cell(i) / 4;
            if turns > 1 && !(block.element_sum() + self.ticks).is_multiple_of(turns) {
                self.wake(i);
            } else {
                self.flow(i, &around, &mut spray);
            }
        }
        if self.ticks.is_multiple_of(pressure::EVERY) {
            self.equalise(&awake, &around);
        }
        spray
    }

    /// Finds the falling things that have water in them, like a tank whose tower was shot away. Each
    /// is looked at once, when it starts to move or breaks off.
    fn find_vessels(&mut self, world: &World) {
        let before = std::mem::take(&mut self.vessels);
        for body in &world.bodies {
            if is_still(body) || !body.is_concrete() {
                continue;
            }
            let known = before.get(&body.id).copied();
            let mut drift = known.unwrap_or_else(|| {
                (self.water_within(body.bounds()) > VESSEL).then_some(Vec2::ZERO)
            });
            if let Some(drift) = &mut drift {
                self.take_along(body, drift);
            }
            self.vessels.insert(body.id, drift);
        }
    }

    /// Moves the water in a vessel sideways with it, by whole cells so that it doesn't get smeared
    /// out. Water has no speed of its own here, so the walls would pass through it otherwise. Down it
    /// goes by itself.
    fn take_along(&mut self, body: &Body, drift: &mut Vec2) {
        let middle = body.to_world(body.piece.box_centre());
        *drift += body.velocity_at(middle).xz() / RATE;
        // Nothing outruns a cell per move by much, and it would leave its water behind if it did.
        let step = drift.round().clamp(Vec2::NEG_ONE, Vec2::ONE);
        if step == Vec2::ZERO {
            return;
        }
        *drift = (*drift - step).clamp(Vec2::NEG_ONE, Vec2::ONE);
        let half = body.piece.size() * 0.5;
        let (lo, hi) = body.bounds();
        let mut taken = Vec::new();
        self.for_cells(lo, hi, |water, i| {
            let from_middle = body.rotation.inverse() * (water.corner(i) + 0.5 - middle);
            if water.amount[i] > 0.0 && from_middle.abs().cmple(half).all() {
                taken.push((i, std::mem::take(&mut water.amount[i])));
                water.touch(i);
                water.wake_around(i);
            }
        });
        for (i, amount) in taken {
            let to = self.cell(i).as_ivec3() + IVec3::new(step.x as i32, 0, step.y as i32);
            // Past the edge of the grid, it is gone.
            if to.cmpge(IVec3::ZERO).all() && to.cmplt(self.dims.as_ivec3()).all() {
                let to = self.index(to.as_uvec3());
                self.put(to, amount);
            }
        }
    }

    /// The water in the cells that have their middle in this box.
    fn water_within(&mut self, (lo, hi): (Vec3, Vec3)) -> f32 {
        let mut sum = 0.0;
        self.for_cells(lo + 0.5, hi - 0.5, |water, i| sum += water.amount[i]);
        sum
    }

    /// Finds out what broke, moved or came to rest since last time.
    fn notice(&mut self, around: &Surroundings, changed: &[(Vec3, Vec3)]) {
        let walls: HashMap<u32, (Vec3, Vec3)> = around
            .walls
            .iter()
            .map(|(body, bounds)| {
                let near = |before: &&(Vec3, Vec3)| {
                    let moved = (bounds.0 - before.0).abs().max((bounds.1 - before.1).abs());
                    moved.max_element() < NOTICEABLE
                };
                let before = self.walls.get(&body.id).filter(near);
                (body.id, *before.unwrap_or(bounds))
            })
            .collect();
        let mut areas = changed.to_vec();
        for (id, now) in &walls {
            match self.walls.get(id) {
                Some(before) if before == now => {}
                Some(before) => areas.extend([*before, *now]),
                None => areas.push(*now),
            }
        }
        areas.extend(
            self.walls
                .iter()
                .filter(|(id, _)| !walls.contains_key(*id))
                .map(|(_, bounds)| *bounds),
        );
        self.walls = walls;
        for (lo, hi) in areas {
            self.for_cells(lo, hi, |water, i| water.open[i] = UNKNOWN);
            self.for_cells(lo - 1.0, hi + 1.0, |water, i| {
                if water.amount[i] > 0.0 {
                    water.wake(i);
                    water.touch(i);
                }
            });
        }
    }

    fn put(&mut self, i: usize, amount: f32) {
        self.amount[i] += amount;
        self.touch(i);
        self.wake(i);
    }

    /// Puts water into a cell, and into the ones above that once it is full. Returns what found no
    /// room.
    fn fill_up(&mut self, mut i: usize, mut amount: f32, around: &Surroundings) -> f32 {
        loop {
            let capacity = self.capacity(i, around);
            let some = amount.min((capacity - self.amount[i]).max(0.0));
            if some > 0.0 {
                self.put(i, some);
                amount -= some;
            }
            match self.above(i) {
                Some(above) if amount > 1e-4 && capacity > 0.0 => i = above,
                _ => return amount,
            }
        }
    }

    /// Depth of the water from the top of this cell up, as far as it matters.
    fn head(&self, i: usize) -> f32 {
        let layer = self.layer();
        let above = (1..=MAX_HEAD).map(|n| i + n * layer);
        let filled = |&i: &usize| i < self.amount.len() && self.amount[i] > 0.5;
        above.take_while(filled).count() as f32
    }

    /// Lets the water in one cell go where it can.
    fn flow(&mut self, i: usize, around: &Surroundings, spray: &mut Vec<Effect>) {
        let start = self.amount[i];
        let capacity = self.capacity(i, around);
        self.look_around(i, around);
        let mut left = start;
        let pressed = self.push[i] > 0;

        if left > capacity + 1e-3 {
            // Something came down on it, or into it, or the wall of a tilting tank pushes it aside.
            // What finds no room above or beside it stays, unless all of the space was taken.
            let mut extra = left - capacity;
            for near in self.sides(i).into_iter().chain([self.above(i)]).flatten() {
                extra = self.fill_up(near, extra, around);
            }
            left = capacity + if capacity > 0.0 { extra } else { 0.0 };
        }

        let corner = self.corner(i);
        let middle = corner + 0.5;
        let mut falling = false;
        // What left to the sides, even if it was replaced from above.
        let mut flowed = 0.0;
        if let Some(below) = i.checked_sub(self.layer()) {
            let room = self.capacity(below, around) - self.amount[below];
            if room > 1e-3 {
                let falls = left.min(room);
                left -= falls;
                let into_water = self.amount[below] > 0.3;
                if falls > 0.0 {
                    self.put(below, falls);
                }
                falling = room - falls > 1e-3;
                if into_water && falls > 0.1 && spray.len() < MAX_SPRAY && self.chance(60) {
                    spray.push(Effect::Spray {
                        point: corner + Vec3::new(0.5, 0.2, 0.5),
                        velocity: Vec3::Y * 5.0,
                    });
                }
            } else if left < FILM && self.open[below] == 0 {
                left -= DRYING;
                falling = true;
            }
        } else {
            left = 0.0;
        }

        if !falling && left > 0.0 && capacity > 0.0 {
            let before = left;
            left = self.spread(i, left, capacity, middle, around, spray);
            flowed = before - left;
            left += self.draw_from_above(i, flowed);
        }

        self.relax(i);

        let moved = start - left;
        if left < 1e-3 {
            left = 0.0;
        }
        self.amount[i] = left;
        let stir = (moved.max(flowed) * 500.0) as u8;
        if moved.abs() > 1e-5 || flowed > 0.0 || pressed || self.stir[i] != stir {
            self.stir[i] = stir;
            self.touch(i);
            self.wake(i);
        }
        if moved > 1e-5 {
            self.wake_around(i);
        }
    }

    /// Refills a cell under water from the surface right above it. Letting the gap rise cell by cell
    /// would come to the same, but far slower. Returns how much came down.
    fn draw_from_above(&mut self, i: usize, wanted: f32) -> f32 {
        if wanted <= 0.0 {
            return 0.0;
        }
        let layer = self.layer();
        let mut found = 0.0;
        let depth = self.head(i) as usize;
        for n in (1..=depth).rev() {
            let above = i + n * layer;
            let taken = self.amount[above].min(wanted - found);
            if taken > 0.0 {
                found += taken;
                self.amount[above] -= taken;
                self.touch(above);
                self.wake(above);
                self.wake_around(above);
            }
        }
        found
    }

    /// Whether a cell lies on top of deeper water.
    fn is_over_water(&self, i: usize) -> bool {
        i.checked_sub(self.layer())
            .is_some_and(|below| self.amount[below] > 0.5)
    }

    /// Goes on from a cell in one of the four directions, up to `stride` cells in all, for as long as
    /// that is open and over water.
    fn far_side(&mut self, near: usize, k: usize, stride: usize, around: &Surroundings) -> usize {
        let mut at = near;
        for _ in 1..stride {
            match self.sides(at)[k] {
                Some(next) if self.is_over_water(next) && self.capacity(next, around) > 0.9 => {
                    at = next;
                }
                _ => break,
            }
        }
        at
    }

    /// Shares water with the emptier cells to the sides. Returns how much is left.
    fn spread(
        &mut self,
        i: usize,
        mut left: f32,
        capacity: f32,
        middle: Vec3,
        around: &Surroundings,
        spray: &mut Vec<Effect>,
    ) -> f32 {
        let level = left / capacity;
        let head = self.pressure(i);
        let mut sides = self.sides(i);
        if head == 0.0 && self.is_over_water(i) {
            let stride = STRIDES[self.ticks as usize % STRIDES.len()];
            for (k, side) in sides.iter_mut().enumerate() {
                *side = side.map(|near| self.far_side(near, k, stride, around));
            }
        }
        // How much lower the water to each side stands, and how much of a cell is open there.
        let lower = sides.map(|side| match side {
            None => (level * DRAIN, 1.0),
            Some(side) => {
                let open = self.capacity(side, around);
                let drop = level - self.amount[side] / open.max(0.01);
                (if open > 0.0 { drop.max(0.0) } else { 0.0 }, open)
            }
        });
        let count = lower.iter().filter(|(drop, _)| *drop > 0.0).count();
        if count == 0 {
            return left;
        }
        for (k, (side, (drop, open))) in sides.into_iter().zip(lower).enumerate() {
            // Speed of an outflow this deep under the surface, by Torricelli's law.
            let speed = (2.0 * GRAVITY * (head + drop)).sqrt();
            let opening = capacity.min(open);
            // Water under pressure is replaced from above at once, so more of it can go.
            let keeps = if head > 0.0 { 0.1 } else { 1.0 };
            let share = drop / (count as f32 + keeps);
            let out = [Vec3::NEG_X, Vec3::X, Vec3::NEG_Z, Vec3::Z][k];
            if let Some(side) = side
                && head > jets::LEAST_HEAD
                && self.amount[side] < jets::EXPOSED * open
                && self.has_room_in_the_air()
            {
                // It bursts out. The cell saves up for a drop, so it has to stay awake.
                self.wake(i);
                if let Some(moves) = self.next_drop(i) {
                    let volume = opening * share.min(speed / RATE * moves);
                    left -= volume;
                    self.launch(side, out, head + drop * 0.5, volume, around);
                }
                continue;
            }
            let flows = opening * share.min(speed / RATE);
            if drop <= 0.0 || flows < LEAST_FLOW {
                continue;
            }
            left -= flows;
            let Some(side) = side else { continue };
            self.put(side, flows);
            self.pass_on(side, head, around);
            let over_edge = side
                .checked_sub(self.layer())
                .is_some_and(|b| self.capacity(b, around) > 0.0 && self.amount[b] < 0.3);
            if over_edge && flows > 0.03 && spray.len() < MAX_SPRAY && self.chance(8) {
                spray.push(Effect::Spray {
                    point: middle + out * 0.8,
                    velocity: out * speed,
                });
            }
        }
        left
    }

    /// Takes the numbers of the chunks that have to be drawn again, up to a limit.
    pub fn take_dirty(&mut self, limit: usize) -> Vec<usize> {
        let count = self.dirty.len();
        // Starts somewhere else each time, so that none of them has to wait forever.
        let start = self.ticks as usize * 7919 % count;
        let numbers = (0..count).map(|n| (start + n) % count);
        let dirty: Vec<usize> = numbers.filter(|&n| self.dirty[n]).take(limit).collect();
        for &n in &dirty {
            self.dirty[n] = false;
        }
        dirty
    }

    /// The lowest cell of a chunk.
    pub fn chunk_start(&self, chunk: usize) -> UVec3 {
        let chunks = self.dims.map(|d| d.div_ceil(CHUNK));
        let n = chunk as u32;
        let (x, n) = (n % chunks.x, n / chunks.x);
        UVec3::new(x, n / chunks.z, n % chunks.z) * CHUNK
    }

    /// What a cell looks like. Anything outside the grid is a wall.
    pub fn look(&self, cell: IVec3) -> Look {
        if cell.cmplt(IVec3::ZERO).any() || cell.cmpge(self.dims.as_ivec3()).any() {
            return Look::Wall;
        }
        let i = self.index(cell.as_uvec3());
        match self.open[i] {
            0 => Look::Wall,
            _ if self.amount[i] <= 0.0 => Look::Dry,
            UNKNOWN => Look::Wall,
            open => Look::Wet {
                level: (self.amount[i] * f32::from(SAMPLES) / f32::from(open)).min(1.0),
                stir: f32::from(self.stir[i]) / 255.0,
            },
        }
    }

    /// Whether a point in the world is under water.
    pub fn covers(&self, p: Vec3) -> bool {
        let p = p - self.origin;
        let cell = p.floor().as_ivec3();
        match self.look(cell) {
            Look::Wet { level, .. } => p.y.fract() < level || self.look(cell + IVec3::Y).is_wet(),
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn volume(&self) -> f32 {
        let flying = self.drops.iter().map(|d| &d.volume);
        self.amount
            .iter()
            .chain(flying)
            .map(|&a| f64::from(a))
            .sum::<f64>() as f32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Wall,
    Dry,
    Wet {
        /// How high the water stands in the cell, from 0 to 1.
        level: f32,
        /// How much it is moving, from 0 to 1.
        stir: f32,
    },
}

impl Look {
    pub fn is_wet(self) -> bool {
        matches!(self, Self::Wet { .. })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::bullets::Hole;
    use crate::structure::tests::{from_glb, run, shoot};

    /// The middle of the tank on the glass tower.
    const TANK: Vec3 = Vec3::new(0.0, 100.0, -30.0);

    /// Bounds of what is left of that tank.
    fn tank(world: &World) -> (Vec3, Vec3) {
        let near = |b: &&Body| b.is_concrete() && b.position.distance(TANK) < 25.0;
        let tanks = world.bodies.iter().filter(near);
        tanks.map(Body::bounds).next().unwrap()
    }

    /// Two skyscrapers of 100 m and a solid glass tower of 96 m, each with a full tank on its roof. Not the
    /// scene in the game, so that its sizes can change.
    fn scene() -> (World, Water) {
        let (world, level) = from_glb(include_bytes!("../tests/data/tanks.glb"));
        let water = Water::new(&level.water, &world).unwrap();
        (world, water)
    }

    /// Runs both for some seconds. Returns the time that the water took per move, on average, and
    /// the longest, in milliseconds.
    pub fn flow(world: &mut World, water: &mut Water, seconds: f32) -> (f32, f32) {
        let (mut total, mut longest) = (0.0, 0.0f32);
        let moves = (seconds * RATE) as usize;
        for _ in 0..moves {
            run(world, 1.0 / RATE);
            let changed = std::mem::take(&mut world.changed);
            let start = std::time::Instant::now();
            water.step(world, &changed);
            let took = start.elapsed().as_secs_f32() * 1000.0;
            total += took;
            longest = longest.max(took);
        }
        (total / moves as f32, longest)
    }

    pub fn wet_in(water: &mut Water, lo: Vec3, hi: Vec3) -> f32 {
        let mut sum = 0.0;
        water.for_cells(lo, hi, |water, i| sum += water.amount[i]);
        sum
    }

    #[test]
    fn full_tanks_are_still() {
        let (mut world, mut water) = scene();
        assert!(water.covers(TANK));
        assert!(!water.covers(TANK + Vec3::Y * 20.0));
        assert!(!water.covers(Vec3::splat(-1e4)));
        let volume = water.volume();
        // Two tanks 26 m wide inside and one of 14 m, with 5.5 m of water.
        let expected = std::f32::consts::PI * (2.0 * 13.0 * 13.0 + 7.0 * 7.0) * 5.5;
        assert!(
            (volume / expected - 1.0).abs() < 0.02,
            "{volume} {expected}"
        );
        flow(&mut world, &mut water, 1.0);
        assert_eq!(water.volume(), volume);
        assert!(water.awake.is_empty());
    }

    #[test]
    fn a_hole_in_the_wall_empties_a_tank_down_to_the_hole() {
        let (mut world, mut water) = scene();
        // Across the tank of the skyscraper on the right.
        let (lo, hi) = (Vec3::new(30.0, 103.0, -15.0), Vec3::new(60.0, 110.0, 15.0));
        let before = wet_in(&mut water, lo, hi);
        shoot(&mut world, Vec3::new(45.0, 107.0, 100.0), Vec3::NEG_Z);
        for second in (0..60).step_by(5) {
            let (average, longest) = flow(&mut world, &mut water, 5.0);
            println!(
                "{second:2} s: {:6.0} m3 in the tank, {:6.0} in all, {:5} awake, {average:.1} ms, longest {longest:.1} ms",
                wet_in(&mut water, lo, hi),
                water.volume(),
                water.awake.len(),
            );
        }
        // The hole starts a little under 104 m, so less than 1 of the 5.5 m stays.
        // That takes over a minute, as it would in earnest.
        let left = wet_in(&mut water, lo, hi) / before;
        assert!((0.08..0.5).contains(&left), "{left}");
    }

    #[test]
    fn water_runs_down_through_the_floors_of_a_building() {
        let (mut world, mut water) = scene();
        // Down through the tank, the roof and several floors, beside the core.
        let dir = Vec3::new(0.0, -1.0, -0.2).normalize();
        shoot(&mut world, Vec3::new(35.0, 130.0, 10.0), dir);
        flow(&mut world, &mut water, 25.0);
        for y in (0..100).step_by(5) {
            let floor = Vec3::new(20.0, y as f32 + 1.0, -25.0);
            let wet = wet_in(&mut water, floor, floor + Vec3::new(50.0, 4.0, 50.0));
            println!("floor at {y} m: {wet:.0} m3");
        }
        let inside = |water: &mut Water, from, to| {
            wet_in(
                water,
                Vec3::new(20.0, from, -25.0),
                Vec3::new(70.0, to, 25.0),
            )
        };
        assert!(inside(&mut water, 61.0, 65.0) > 10.0);
        assert!(inside(&mut water, 1.0, 5.0) > 10.0);
    }

    #[test]
    fn a_rifle_hole_only_leaks() {
        let (mut world, mut water) = scene();
        // The tank of the skyscraper on the right.
        let (lo, hi) = (Vec3::new(30.0, 103.0, -15.0), Vec3::new(60.0, 110.0, 15.0));
        let volume = wet_in(&mut water, lo, hi);
        let mut bullet = world.launch_bullet(
            Vec3::new(45.0, 106.4, 50.0),
            Vec3::NEG_Z,
            500.0,
            Hole::default(),
        );
        while !bullet.finished() {
            world.advance_bullet(&mut bullet, 2.0);
        }
        flow(&mut world, &mut water, 10.0);
        let lost = volume - wet_in(&mut water, lo, hi);
        assert!((1.0..200.0).contains(&lost), "{lost}");
    }

    #[test]
    fn a_falling_tank_spills_and_the_flood_comes_to_rest() {
        let (mut world, mut water) = scene();
        let volume = water.water_within(tank(&world));
        for x in [-7.0, -1.0, 5.0] {
            shoot(&mut world, Vec3::new(x, 40.0, 100.0), Vec3::NEG_Z);
        }
        for second in (0..40).step_by(4) {
            let (average, longest) = flow(&mut world, &mut water, 4.0);
            println!(
                "{second:2} s: {:6.0} m3, {:5} awake, {average:.1} ms, longest {longest:.1} ms",
                water.volume(),
                water.awake.len(),
            );
        }
        // It ends up leaning, so what is above the lower side of its rim is gone. It isn't empty,
        // because its floor and walls are whole.
        let left = water.water_within(tank(&world)) / volume;
        assert!((0.3..0.95).contains(&left), "{left}");
        assert!(water.awake.len() < 1000, "{}", water.awake.len());
    }

    /// The tank on the glass tower drops by 9 m, and lands upright and in one piece.
    #[test]
    fn the_tanks_in_the_game_stand_and_leak_only_when_they_are_shot() {
        let (mut world, level) = from_glb(include_bytes!("../tests/data/scene4.glb"));
        let mut water = Water::new(&level.water, &world).unwrap();
        let tanks: Vec<_> = level.water.iter().map(|w| (w.min, w.max)).collect();
        let in_tanks = |water: &mut Water| -> f32 {
            tanks.iter().map(|&(lo, hi)| wet_in(water, lo, hi)).sum()
        };
        let full = in_tanks(&mut water);
        assert!(full > 1000.0, "{full}");
        flow(&mut world, &mut water, 3.0);
        assert!(world.bodies.iter().all(|b| b.anchored));
        assert!((in_tanks(&mut water) - full).abs() < 0.01 * full);
        // Through the wall of the first tank.
        shoot(
            &mut world,
            ((tanks[0].0 + tanks[0].1) * 0.5).with_z(150.0),
            Vec3::NEG_Z,
        );
        flow(&mut world, &mut water, 8.0);
        let left = in_tanks(&mut water);
        assert!(left < 0.95 * full, "{left} of {full}");
    }

    #[test]
    fn a_tank_that_lands_upright_keeps_its_water() {
        let (mut world, mut water) = scene();
        for x in [-7.0, -1.0, 5.0] {
            shoot(&mut world, Vec3::new(x, 40.0, 100.0), Vec3::NEG_Z);
        }
        let before = tank(&world);
        let volume = water.water_within(before);
        let (average, longest) = flow(&mut world, &mut water, 2.0);
        println!("{average:.1} ms, longest {longest:.1} ms");
        let after = tank(&world);
        assert!(after.0.y < before.0.y - 5.0, "{after:?}");
        let left = water.water_within(after) / volume;
        assert!(left > 0.97, "{left}");
    }
}
