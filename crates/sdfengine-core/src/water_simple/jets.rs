//! Jets: water that shoots out of a hole under pressure.
//!
//! In the grid, water can only go to the next cell. Where it bursts out into open space, it leaves
//! the grid and flies on as separate drops, each with a speed of its own, so that a jet arcs. The
//! deeper the hole lies under the surface, the faster. Where drops land, their water goes back into
//! the grid, except for what splashes on.

use super::{GRAVITY, MAX_SPRAY, RATE, Surroundings, Water};
use crate::{physics::Effect, water_jets::Drop};
use glam::{IVec3, Vec3};

/// A hole has to be this far under the surface to make a jet, in metres.
pub const LEAST_HEAD: f32 = 0.6;
/// Water flies into a cell that is less full than this, and flows into any other.
pub const EXPOSED: f32 = 0.4;
/// Holes lose some of the speed that the depth should give.
const NOZZLE: f32 = 0.92;
/// Drops in the air, at most. The rest of the water falls straight down.
const MAX_DROPS: usize = 1800;
/// Moves between the drops of a cell. It grows as the air fills up, and then each drop is bigger.
const INTERVAL: u32 = 2;
/// Every this many drops in the air add one move to that.
const CROWD: usize = 500;
/// What splashes on after a landing: the share of the water, and of its speed along what it hit and
/// away from that.
const SPLASH: f32 = 0.4;
const SLIDE: f32 = 0.55;
const BOUNCE: f32 = 0.18;
/// Drops smaller than this don't splash, in cubic metres. Nor do slower ones, in metres per second.
const SMALLEST: f32 = 0.03;
const SLOWEST: f32 = 4.0;
/// Pressure is remembered in steps of this, in metres of depth.
const STEP: f32 = 0.125;
/// Depth that is lost to friction per metre of pipe, and per move once nothing keeps it up.
const FRICTION: f32 = 0.25;

impl Water {
    /// Depth that presses on a cell. Under a ceiling, such as in a hole through a wall, there is no
    /// water above to tell, so there it is what was passed on from where the water came from.
    pub(super) fn pressure(&mut self, i: usize, around: &Surroundings) -> f32 {
        let head = self.head(i, around);
        let top = i + head as usize * self.layer();
        head + f32::from(self.push[top]) * STEP
    }

    /// Passes pressure on into a cell under a ceiling.
    pub(super) fn pass_on(&mut self, to: usize, head: f32, around: &Surroundings) {
        let above = self.above(to);
        if above.is_some_and(|above| !self.is_joined(to, above, around)) {
            let push = ((head - FRICTION).max(0.0) / STEP) as u8;
            self.push[to] = self.push[to].max(push);
        }
    }

    /// Pressure dies away unless it is passed on again and again.
    pub(super) fn relax(&mut self, i: usize) {
        self.push[i] = self.push[i].saturating_sub((FRICTION / STEP) as u8);
    }

    /// Whether there is any use in launching another drop.
    pub(super) fn has_room_in_the_air(&self) -> bool {
        self.drops.len() < MAX_DROPS
    }

    /// How many moves' worth of water the next drop out of a cell holds, or `None` if it isn't its
    /// turn yet.
    pub(super) fn next_drop(&self, i: usize) -> Option<f32> {
        let interval = INTERVAL + (self.drops.len() / CROWD) as u32;
        let turn = self.cell(i).element_sum() + self.ticks;
        turn.is_multiple_of(interval).then_some(interval as f32)
    }

    /// Shoots water sideways into a cell. `head` is how deep it was under the surface.
    pub(super) fn launch(
        &mut self,
        into: usize,
        out: Vec3,
        head: f32,
        volume: f32,
        around: &Surroundings,
    ) {
        let speed = (2.0 * GRAVITY * head).sqrt() * NOZZLE;
        let wobble = Vec3::from_array(std::array::from_fn(|_| self.fraction() - 0.5));
        // The hole can be anywhere in the cell. The drop starts right at the cell's near side.
        let middle = self.corner(into) + around.middle_of_opening(self.corner(into));
        let near = self.corner(into) + 0.5 - out * 0.45;
        let along = out.abs();
        self.drops.push(Drop {
            position: middle * (1.0 - along) + near * along + wobble * 0.1,
            velocity: (out + wobble * 0.08) * speed,
            volume,
            age: 0.0,
        });
    }

    fn fraction(&mut self) -> f32 {
        self.chance(1);
        (self.random >> 8) as f32 / (1 << 24) as f32
    }

    /// Moves all the drops, and lands those that hit something.
    pub(super) fn fly(&mut self, around: &Surroundings, spray: &mut Vec<Effect>) {
        let dt = 1.0 / RATE;
        let drops = std::mem::take(&mut self.drops);
        for mut drop in drops {
            drop.age += dt;
            drop.velocity.y -= GRAVITY * dt;
            // In steps of under a cell, so that it can't pass through a wall.
            let steps = (drop.velocity.length() * dt / 0.5).ceil().max(1.0);
            let mut flying = true;
            for _ in 0..steps as u32 {
                let next = drop.position + drop.velocity * dt / steps;
                let Some(to) = self.cell_at(next) else {
                    // It has left the scene.
                    flying = false;
                    break;
                };
                if self.capacity(to, around) == 0.0 || !self.can_fly(drop.position, to, around) {
                    flying = self.land(&mut drop, next, spray);
                    break;
                }
                drop.position = next;
                if self.amount[to] > 0.5 {
                    self.put(to, drop.volume);
                    self.splash(&drop, Vec3::Y, spray);
                    flying = false;
                    break;
                }
            }
            if flying {
                self.drops.push(drop);
            }
        }
    }

    /// Whether nothing solid is between a drop and a cell close to it. It goes there along one axis after
    /// the other.
    fn can_fly(&mut self, from: Vec3, to: usize, around: &Surroundings) -> bool {
        let Some(mut at) = self.cell_at(from) else {
            return true;
        };
        let (mut cell, to) = (self.cell(at), self.cell(to));
        for axis in [0, 2, 1] {
            if cell[axis] != to[axis] {
                cell[axis] = to[axis];
                let next = self.index(cell);
                if !self.is_joined(at, next, around) {
                    return false;
                }
                at = next;
            }
        }
        true
    }

    /// The cell at a point in the world, if it is in the grid.
    fn cell_at(&self, p: Vec3) -> Option<usize> {
        let cell = (p - self.origin).floor().as_ivec3();
        let inside = cell.cmpge(IVec3::ZERO).all() && cell.cmplt(self.dims.as_ivec3()).all();
        inside.then(|| self.index(cell.as_uvec3()))
    }

    /// Leaves the water of a drop that hit something in the cell in front of that. Returns whether
    /// part of it splashes on.
    fn land(&mut self, drop: &mut Drop, hit: Vec3, spray: &mut Vec<Effect>) -> bool {
        let Some(at) = self.cell_at(drop.position) else {
            return false;
        };
        // The side of the cell that it went through, which is what it bounces off.
        let crossed = (hit - self.origin).floor() - (drop.position - self.origin).floor();
        let normal = if crossed.y != 0.0 {
            Vec3::Y * -crossed.y
        } else {
            (-crossed).normalize_or(Vec3::Y)
        };
        self.splash(drop, normal, spray);
        let splashes = drop.volume > SMALLEST && drop.velocity.length() > SLOWEST;
        let kept = if splashes { drop.volume * SPLASH } else { 0.0 };
        self.put(at, drop.volume - kept);
        drop.volume = kept;
        let into = drop.velocity.dot(normal);
        drop.velocity = (drop.velocity - normal * into) * SLIDE - normal * into * BOUNCE;
        splashes
    }

    /// Throws up some spray, now and then.
    fn splash(&mut self, drop: &Drop, normal: Vec3, spray: &mut Vec<Effect>) {
        let speed = drop.velocity.length();
        if speed > SLOWEST && spray.len() < MAX_SPRAY && self.chance(12) {
            let along = drop.velocity - normal * drop.velocity.dot(normal);
            spray.push(Effect::Spray {
                point: drop.position,
                velocity: normal * (speed * 0.25).min(6.0) + along * 0.4,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::flow;
    use super::*;
    use crate::bullets::Hole;
    use crate::structure::tests::from_glb;

    /// Bores a rifle hole through the front of the right tank of `roof-tanks.glb` and returns how far in front
    /// of the wall the jet gets on its way down by 10 m, and how fast its drops start.
    fn jet(height: f32) -> (f32, f32) {
        let (mut world, level) = from_glb(include_bytes!("../../tests/data/tanks.glb"));
        let mut water = Water::new(&level.water, &world).unwrap();
        for _ in 0..6 {
            let mut bullet = world.launch_bullet(
                Vec3::new(45.3, height, 60.0),
                Vec3::NEG_Z,
                500.0,
                Hole::default(),
            );
            while !bullet.finished() {
                world.advance_bullet(&mut bullet, 2.0);
            }
        }
        let before = water.volume();
        flow(&mut world, &mut water, 4.0);
        assert!(water.volume() > before * 0.95);
        let speeds = water.drops.iter().map(|d| d.velocity.z);
        let reach = water.drops.iter().map(|d| d.position.z);
        println!("{} drops", water.drops.len());
        (reach.fold(0.0, f32::max) - 15.0, speeds.fold(0.0, f32::max))
    }

    #[test]
    fn a_deeper_hole_makes_a_longer_jet() {
        let (low, fast) = jet(103.6);
        let (high, slow) = jet(106.6);
        println!("low {low} m, {fast} m/s; high {high} m, {slow} m/s");
        // The water stands at 108.5 m, so about 9 m/s and 6 m/s.
        assert!(low > 5.0 && fast > 6.0, "{low} {fast}");
        assert!(fast > slow && slow > 2.5, "{fast} {slow}");
        assert!(low > 0.0 && high > 0.0);
    }
}
