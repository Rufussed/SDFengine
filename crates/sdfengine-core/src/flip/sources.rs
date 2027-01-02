//! Water that comes in while the simulation runs. `springs.rs` says where it comes out and how fast, and
//! this decides what there is room for. The removers that take it out again are among the walls.

use super::{DT, Flip, GAP, MAX_SPEED, PER_CELL, gpu::MAX_NEW};
use crate::{
    maths,
    physics::World,
    springs::{Source, Spring, by_id},
};
use glam::{UVec3, Vec3};

/// Particles that sources can add to those from the start. When all of them are there, the sources wait until
/// some water has run off or was taken away.
const MOST: usize = 150_000;
/// Sources also wait where the water in front of them is this dense, compared to a full cell.
const CROWDED: f32 = 1.5;
/// Particles that [`Flip::add`] can add to a scene without sources.
const MOST_ADDED: usize = 8192;
/// Water that is added is no faster than this, in metres per second. The graphics chip has to know in advance
/// how far it can get.
const ADDED_SPEED: f32 = 12.0;

/// All the sources of a scene.
#[derive(Default)]
pub struct Sources {
    springs: Vec<Spring>,
    /// The most particles there can be at once.
    limit: usize,
}

impl Sources {
    pub fn new(sources: &[Source], world: &World, cell: f32) -> Result<Self, &'static str> {
        let springs = sources.iter().map(|s| Spring::new(s, world, cell));
        Ok(Self {
            springs: springs.collect::<Result<_, _>>()?,
            limit: 0,
        })
    }

    /// Whether there are none, or none that are left.
    pub fn is_empty(&self) -> bool {
        self.springs.is_empty()
    }

    /// The boxes that their water starts out in.
    pub fn bounds(&self) -> Vec<(Vec3, Vec3)> {
        self.springs.iter().map(Spring::bounds).collect()
    }

    /// The highest speed that water comes out with, in metres per second.
    pub fn fastest(&self) -> f32 {
        self.springs.iter().map(|s| s.speed).fold(0.0, f32::max)
    }
}

impl Flip {
    /// Makes room for the water of the sources, once the water from the start is there.
    pub(super) fn set_limit(&mut self) {
        let more = if self.sources.is_empty() {
            MOST_ADDED
        } else {
            MOST
        };
        self.sources.limit = self.positions.len() + more;
    }

    /// Adds some water at a place in the world, with a speed in metres per second and a volume in cubic metres.
    /// It is there from the next step on.
    pub fn add(&mut self, at: Vec3, velocity: Vec3, volume: f32) {
        let particle = maths::powi(self.cell, 3) / PER_CELL;
        self.spare += volume;
        let count = (self.spare / particle).floor();
        self.spare -= count * particle;
        let velocity = velocity.clamp_length_max(ADDED_SPEED) / self.cell;
        let count = (count as usize).min(MAX_NEW.saturating_sub(self.arrivals.len()));
        for n in 0..count {
            // Those that come together spread out over a cell.
            let spread = Vec3::new(0.755, 0.570, 0.438) * n as f32;
            let place = (at - self.origin) / self.cell + spread - spread.round();
            self.arrivals.push((place, velocity));
        }
        if count > 0 {
            self.still_for = 0;
        }
    }

    /// The most particles there can be at once. This never changes, so that the graphics chip can set aside
    /// the memory.
    pub(super) fn capacity(&self) -> usize {
        self.sources.limit.max(self.positions.len())
    }

    /// The cells in which water comes out.
    pub(super) fn outlet_cells(&self) -> Vec<UVec3> {
        let places = self.sources.springs.iter().flat_map(Spring::places);
        let places = places.map(|p| (p - self.origin) / self.cell);
        let added = self.arrivals.iter().map(|&(place, _)| place);
        let places = places.chain(added);
        places
            .filter(|p| p.cmpge(Vec3::ONE).all() && p.cmplt(self.dims.as_vec3() - 1.0).all())
            .map(|p| p.as_uvec3())
            .collect()
    }

    /// The water that comes out of the sources in this step: where it is in the grid, and how fast. `count` is
    /// how many particles there are already.
    pub(super) fn pour(&mut self, world: &World, count: usize) -> Vec<(Vec3, Vec3)> {
        if self.sources.is_empty() && self.arrivals.is_empty() {
            return Vec::new();
        }
        let mut springs = std::mem::take(&mut self.sources.springs);
        let bodies = by_id(world);
        for spring in &mut springs {
            spring.follow(world, &bodies, self.cell);
        }
        springs.retain(|spring| !spring.is_dry());

        let room = (self.sources.limit.saturating_sub(count)).min(MAX_NEW);
        let hi = self.dims.as_vec3() - 1.01;
        let mut new = std::mem::take(&mut self.arrivals);
        new.retain(|&(p, _)| {
            let is_inside = p.cmpgt(Vec3::ONE).all() && p.cmplt(hi).all();
            is_inside && self.walls.distance(p) > GAP
        });
        let to_grid = |p: Vec3| (p - self.origin) / self.cell;
        let free = |p: Vec3| {
            let p = to_grid(p);
            p.cmpgt(Vec3::ONE).all()
                && p.cmplt(hi).all()
                && self.walls.distance(p) > GAP
                && self.density[self.index(p.as_uvec3())] < CROWDED
        };
        let particle = maths::powi(self.cell, 3) / PER_CELL;
        // Any closer, and the side itself would slow the water down on the grid.
        let ahead = 0.6 * self.cell;
        for spring in &mut springs {
            spring.pour(DT, particle, ahead, &bodies, free, |place, velocity| {
                let velocity = velocity.clamp_length_max(MAX_SPEED) / self.cell;
                new.push((to_grid(place), velocity));
            });
        }
        new.truncate(room);
        self.sources.springs = springs;
        new
    }
}
