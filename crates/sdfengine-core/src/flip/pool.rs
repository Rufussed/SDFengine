//! A small simulation around one place, for water that isn't part of the scene, such as a ball of it that
//! bursts there. It always runs on the processor, and goes away once its water has dried up.
//!
//! What leaves its grid isn't lost: [`Pool::take_left`] has it. And unlike the water of a scene, it can hit
//! things at full speed, so it also hands them the momentum that it loses there.

use super::{Flip, GAP, MAX_SPEED, PER_CELL, sources::Sources, walls::Walls};
use crate::{collections::HashMap, maths, physics::World, random::Random};
use glam::{UVec3, Vec3};

/// Size of the grid in cells.
const ROOM: UVec3 = UVec3::new(56, 40, 56);
/// How far from the bottom its middle is, in cells. Most of the water goes down.
const BELOW: f32 = 24.0;
/// Water is only added to a pool if it is this far inside, in cells.
const INSIDE: f32 = 8.0;
/// Particles in a pool, at most. Adding more takes away others.
const MOST: usize = 9000;
/// How long it takes to dry up, in seconds.
const DRIES_IN: f32 = 4.0;

/// For how many steps after a ball burst its water is turned aside where it hits something.
const BURSTS_FOR: u32 = 8;
/// How much of the speed that it loses there it gets back at most: along the wall, at the rim of the ball, and away
/// from the wall.
const ASIDE: f32 = 0.35;
const BACK: f32 = 0.1;

/// What a pool keeps track of where its water meets something. In cells, like all in `flip.rs`.
#[derive(Default)]
pub struct Edges {
    /// The water that left the grid in the last step: where, and how fast.
    pub left: Vec<(Vec3, Vec3)>,
    /// For each body that was hit: the speeds that particles lost there in all, the moment of that about the
    /// corner of the grid, and how many particles there were.
    hits: HashMap<u32, (Vec3, Vec3, f32)>,
    /// The ball that burst last: where, its radius, and how many steps ago.
    burst: (Vec3, f32, u32),
    random: Random,
}

impl Edges {
    /// A particle lost this speed where it hit a wall. Returns what it gets back.
    ///
    /// A ball that hits a wall is stopped by the pressure in its middle, which drives the water out to the sides
    /// about as fast as it came. All that happens in less than a step, so the grid can't know.
    pub(super) fn hit(&mut self, walls: &Walls, p: Vec3, lost: Vec3) -> Vec3 {
        if lost != Vec3::ZERO
            && let Some(body) = walls.owner_at(p)
        {
            let hit = self.hits.entry(body).or_default();
            hit.0 += lost;
            hit.1 += p.cross(lost);
            hit.2 += 1.0;
        }
        let (centre, radius, ago) = self.burst;
        if ago >= BURSTS_FOR || lost == Vec3::ZERO {
            return Vec3::ZERO;
        }
        // Lost speed points into the wall.
        let (inwards, speed) = (lost.normalize_or_zero(), lost.length());
        let out = p - centre + self.random.in_ball() * 0.3 * radius;
        let along = out.reject_from_normalized(inwards) / radius;
        // Some is thrown far, and most stays close.
        let aside = ASIDE * self.random.range(0.15, 1.0);
        let back = self.random.range(0.0, BACK);
        speed * (along.clamp_length_max(1.0) * aside - inwards * back * back / BACK)
    }
}

pub struct Pool {
    pub flip: Flip,
    /// Seconds until it starts to dry up.
    lasts: f32,
    /// Particles that dry up per second once it does, and those that are due.
    drying: f32,
    due: f32,
    random: Random,
}

impl Pool {
    /// An empty one around a place in the world. `cell` is the size of its cells in metres.
    pub fn new(around: Vec3, cell: f32, world: &World) -> Self {
        let mut lowest = (around / cell - ROOM.as_vec3() * 0.5).with_y(around.y / cell - BELOW);
        if world.ground {
            // Nothing is below the ground.
            lowest.y = lowest.y.max(-2.0);
        }
        let origin = lowest.floor() * cell;
        let mut flip = Flip::empty(origin, ROOM, cell, world, Sources::default());
        flip.pool = Some(Edges::default());
        Self {
            flip,
            lasts: 0.0,
            drying: 0.0,
            due: 0.0,
            random: Random::default(),
        }
    }

    /// Whether there is room for a ball of water.
    pub fn has_room(&self, centre: Vec3, radius: f32) -> bool {
        let p = (centre - self.flip.origin) / self.flip.cell;
        let margin = radius / self.flip.cell + INSIDE;
        // It may lie on the ground, which is just above the bottom of the grid.
        let lo = Vec3::new(margin, radius / self.flip.cell, margin);
        p.cmpge(lo).all() && p.cmple(ROOM.as_vec3() - margin).all()
    }

    /// Adds a ball of water that flies with this speed. It starts to dry up after `lasts` seconds.
    pub fn add_ball(
        &mut self,
        world: &World,
        (centre, radius): (Vec3, f32),
        velocity: Vec3,
        lasts: f32,
    ) {
        let flip = &mut self.flip;
        let step = 1.0 / super::PER_SIDE as f32;
        let middle = (centre - flip.origin) / flip.cell;
        let reach = radius / flip.cell;
        let lo = ((middle - reach) / step).floor().max(Vec3::ZERO).as_uvec3();
        let hi = ((middle + reach) / step).ceil().max(Vec3::ZERO).as_uvec3();
        let places = super::walls::all(lo, hi).map(|n| (n.as_vec3() + 0.5) * step);
        let places: Vec<Vec3> = places
            .filter(|p| p.distance(middle) < reach)
            .filter(|p| p.cmpgt(Vec3::ONE).all() && p.cmplt(ROOM.as_vec3() - 1.01).all())
            .collect();
        // The walls are only known where there was water before.
        let near = flip.positions.iter().chain(&places).map(|p| p.as_uvec3());
        flip.busy.update(near.collect::<Vec<_>>().into_iter(), 3);
        flip.walls.refresh(world, &flip.busy.near);

        let velocity = velocity.clamp_length_max(MAX_SPEED) / flip.cell;
        for place in places {
            if flip.walls.distance(place) > GAP {
                flip.positions.push(place);
                flip.velocities.push(velocity);
            }
        }
        if let Some(edges) = &mut flip.pool {
            edges.burst = (middle, reach, 0);
        }
        flip.sort_into_cells();
        flip.still_for = 0;
        self.lasts = lasts;
        self.drying = 0.0;
        self.dry(self.flip.positions.len().saturating_sub(MOST));
    }

    /// Moves it by one step of the water. Returns whether there is any left.
    pub fn step(&mut self, world: &mut World, changed: &[(Vec3, Vec3)]) -> bool {
        self.lasts -= super::DT;
        if self.lasts < 0.0 {
            if self.drying == 0.0 {
                self.drying = self.flip.positions.len() as f32 / DRIES_IN;
            }
            self.due += self.drying * super::DT;
            self.dry(self.due as usize);
            self.due = self.due.fract();
        }
        self.flip.step(world, changed);
        if let Some(edges) = &mut self.flip.pool {
            edges.burst.2 = edges.burst.2.saturating_add(1);
        }
        !self.flip.positions.is_empty()
    }

    /// Takes away this many particles, here and there.
    fn dry(&mut self, count: usize) {
        let flip = &mut self.flip;
        for _ in 0..count.min(flip.positions.len()) {
            let n = self.random.range(0.0, flip.positions.len() as f32) as usize;
            let n = n.min(flip.positions.len() - 1);
            flip.positions.swap_remove(n);
            flip.velocities.swap_remove(n);
        }
        if count > 0 {
            flip.still_for = 0;
        }
    }

    /// The volume of a particle in cubic metres.
    pub fn particle(&self) -> f32 {
        maths::powi(self.flip.cell, 3) / PER_CELL
    }

    /// The water that left the grid in the last step: where it is in the world, and how fast in metres per
    /// second.
    pub fn take_left(&mut self) -> Vec<(Vec3, Vec3)> {
        let pool = self.flip.pool.as_mut();
        let left = pool.map_or_else(Vec::new, |pool| std::mem::take(&mut pool.left));
        let to_world = |(p, v)| (self.flip.to_world(p), v * self.flip.cell);
        left.into_iter().map(to_world).collect()
    }

    /// Takes out the water that is at places in the world for which `is_there` holds.
    pub fn take_where(&mut self, is_there: impl Fn(Vec3) -> bool) -> Vec<(Vec3, Vec3)> {
        let flip = &mut self.flip;
        let mut taken = Vec::new();
        for n in (0..flip.positions.len()).rev() {
            let at = flip.to_world(flip.positions[n]);
            if is_there(at) {
                taken.push((at, flip.velocities[n] * flip.cell));
                flip.positions.swap_remove(n);
                flip.velocities.swap_remove(n);
            }
        }
        taken
    }
}

impl Flip {
    /// Hands the bodies what the water of a pool lost against them, as well as what its pressure does.
    pub(super) fn push_from_pool(&mut self, world: &mut World) {
        let hits = self
            .pool
            .as_mut()
            .map(|pool| std::mem::take(&mut pool.hits));
        let particle = super::DENSITY * maths::powi(self.cell, 3) / PER_CELL;
        let mut pushes = std::mem::take(&mut self.pushes);
        for (id, (lost, moment, count)) in hits.unwrap_or_default() {
            let Some(body) = world.bodies.iter().find(|body| body.id == id) else {
                continue;
            };
            let joined = world.bodies.iter().filter(|b| b.cluster == body.cluster);
            let mass: f32 = joined.map(|b| b.piece.mass).sum();
            // All of it arrives in one step. Something light can't get faster by that than the water is.
            let share = mass / (mass + particle * count);
            let impulse = lost * particle * self.cell * share;
            let moment = moment * particle * self.cell * self.cell * share;
            let push = pushes.entry(id).or_default();
            push.0 += impulse;
            push.1 += moment + self.origin.cross(impulse);
        }
        world.push(
            pushes
                .into_iter()
                .map(|(id, (push, moment))| (id, push, moment)),
            super::DT,
        );
    }
}
