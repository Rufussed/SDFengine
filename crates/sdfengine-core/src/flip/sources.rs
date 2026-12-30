//! Water that comes in while the simulation runs. `springs.rs` says where it comes out and how fast, and
//! this decides what there is room for. The removers that take it out again are among the walls.

use super::{DT, Flip, GAP, MAX_SPEED, PER_CELL, gpu::MAX_NEW};
use crate::{
    physics::World,
    springs::{Source, Spring, by_id},
};
use glam::{UVec3, Vec3};

/// Particles that sources can add to those from the start. When all of them are there, the sources wait until
/// some water has run off or was taken away.
const MOST: usize = 150_000;
/// Sources also wait where the water in front of them is this dense, compared to a full cell.
const CROWDED: f32 = 1.5;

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
        if !self.sources.is_empty() {
            self.sources.limit = self.positions.len() + MOST;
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
        places
            .filter(|p| p.cmpge(Vec3::ONE).all() && p.cmplt(self.dims.as_vec3() - 1.0).all())
            .map(|p| p.as_uvec3())
            .collect()
    }

    /// The water that comes out of the sources in this step: where it is in the grid, and how fast. `count` is
    /// how many particles there are already.
    pub(super) fn pour(&mut self, world: &World, count: usize) -> Vec<(Vec3, Vec3)> {
        if self.sources.is_empty() {
            return Vec::new();
        }
        let mut springs = std::mem::take(&mut self.sources.springs);
        let bodies = by_id(world);
        for spring in &mut springs {
            spring.follow(world, &bodies, self.cell);
        }
        springs.retain(|spring| !spring.is_dry());

        let room = (self.sources.limit.saturating_sub(count)).min(MAX_NEW);
        let mut new = Vec::new();
        let to_grid = |p: Vec3| (p - self.origin) / self.cell;
        let hi = self.dims.as_vec3() - 1.01;
        let free = |p: Vec3| {
            let p = to_grid(p);
            p.cmpgt(Vec3::ONE).all()
                && p.cmplt(hi).all()
                && self.walls.distance(p) > GAP
                && self.density[self.index(p.as_uvec3())] < CROWDED
        };
        let particle = self.cell.powi(3) / PER_CELL;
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
