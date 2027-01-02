//! Makes sure that nothing goes on sleeping in the air.
//!
//! Bodies that came to rest are asleep and cost nothing. Most of what takes their support away wakes them at
//! once, but not everything does: whatever they lie on may also creep out from under them, too slowly to
//! notice. So a few of them are looked at in every step, in turn, and those that nothing carries wake up.
//!
//! What is stuck between its neighbours may be carried by them, unless they are only stuck as well: a row or
//! a ring of blocks can hold on to each other in the middle of the air. So there also has to be a way from
//! one thing to the next that ends at something fixed. If there is none, all of them wake up together,
//! because one alone would still be held by the others that sleep.

use crate::{
    physics::{Body, Contact, World},
    piece::points_within,
    timing,
};
use glam::Vec3;

/// How many sleeping things are looked at in one step.
const CHECKS_PER_STEP: usize = 4;
/// Something carries a body if it pushes it up at least this much, as the height of a direction.
const CARRIES: f32 = 0.3;
/// Things are lowered by this much to see what they lie on, as they may just not touch it. In metres.
const LOWERED: f32 = 0.05;
/// Two sides hold what is stuck between them if they push against each other, to at least this cosine.
const OPPOSITE: f32 = -0.7;
/// Things that are no further apart than this may lean on each other, in metres.
const CLOSE: f32 = 0.06;

impl World {
    /// Looks at the next few sleeping things, and wakes those that hang in the air.
    pub(crate) fn wake_hanging(&mut self) {
        let _time = timing::span("physics: waking what hangs");
        let mut clusters: Vec<u32> = (self.bodies.iter())
            .filter(|b| b.asleep && !b.anchored)
            .map(|b| b.cluster)
            .collect();
        clusters.sort_unstable();
        clusters.dedup();
        let next = clusters.partition_point(|&cluster| cluster <= self.last_looked_at);
        let count = clusters.len().min(CHECKS_PER_STEP);
        for n in 0..count {
            let cluster = clusters[(next + n) % clusters.len()];
            self.last_looked_at = cluster;
            self.shift_cluster(cluster, -LOWERED);
            let is_held_up = self.is_held_up(cluster);
            self.shift_cluster(cluster, LOWERED);
            if !is_held_up {
                self.wake_cluster(cluster);
                continue;
            }
            for hanging in self.hangs_with(cluster) {
                self.wake_cluster(hanging);
            }
        }
    }

    fn shift_cluster(&mut self, cluster: u32, up: f32) {
        for body in self.bodies.iter_mut().filter(|b| b.cluster == cluster) {
            body.position.y += up;
        }
    }

    /// Whether anything outside a cluster carries it.
    fn is_held_up(&self, cluster: u32) -> bool {
        let mut pushes: Vec<Vec3> = Vec::new();
        let members = (0..self.bodies.len()).filter(|&i| self.bodies[i].cluster == cluster);
        for i in members {
            // Doors hang on their hinges and limbs on each other, which has nothing to do with what they
            // touch.
            if self.is_door(self.bodies[i].id) || self.is_linked(self.bodies[i].id) {
                return true;
            }
            for push in self.pushes_on(i) {
                let stuck = |other: &Vec3| other.dot(push) < OPPOSITE;
                if push.y > CARRIES || pushes.iter().any(stuck) {
                    return true;
                }
                pushes.push(push);
            }
        }
        false
    }

    /// The clusters that lean on each other in the air together with this one. None if anything fixed is
    /// among them, however far away.
    fn hangs_with(&self, cluster: u32) -> Vec<u32> {
        let mut found = vec![cluster];
        let mut next = 0;
        while let Some(&cluster) = found.get(next) {
            next += 1;
            for body in self.bodies.iter().filter(|b| b.cluster == cluster) {
                if body.anchored
                    || self.is_door(body.id)
                    || self.is_grounded(body)
                    || self.leans_on_elastic(body)
                    || self.leans_on_strings(body)
                {
                    return Vec::new();
                }
                for id in self.linked_to(body.id) {
                    let other = self.bodies.iter().find(|b| b.id == id);
                    if let Some(other) = other.filter(|b| !found.contains(&b.cluster)) {
                        found.push(other.cluster);
                    }
                }
                let (lo, hi) = body.bounds();
                for other in &self.bodies {
                    let (other_lo, other_hi) = other.bounds();
                    let is_near =
                        (lo - CLOSE).cmple(other_hi).all() && (other_lo - CLOSE).cmple(hi).all();
                    if is_near && !found.contains(&other.cluster) && are_close(body, other) {
                        found.push(other.cluster);
                    }
                }
            }
        }
        found
    }

    /// The directions in which everything outside its own cluster pushes a body.
    fn pushes_on(&self, a: usize) -> Vec<Vec3> {
        let body = &self.bodies[a];
        if self.is_grounded(body) || self.leans_on_elastic(body) || self.leans_on_strings(body) {
            return vec![Vec3::Y];
        }
        let mut found = Vec::new();
        for s in 0..self.solids.len() {
            self.against_solid(a, s, &mut found);
        }
        let (lo, hi) = body.bounds();
        for (b, other) in self.bodies.iter().enumerate() {
            let (other_lo, other_hi) = other.bounds();
            let is_near = lo.cmple(other_hi).all() && other_lo.cmple(hi).all();
            if is_near && other.cluster != body.cluster {
                self.against_body(a, b, &mut found);
            }
        }
        // Contacts push their first body along their normal, and the second one the other way.
        let push = |c: &Contact| if c.a == a { c.normal } else { -c.normal };
        found.iter().map(push).collect()
    }
}

/// Whether two bodies touch, or nearly do.
fn are_close(a: &Body, b: &Body) -> bool {
    let has_point_in = |a: &Body, b: &Body| {
        // The box around `b`, turned into the space of `a`.
        let (lo, hi) = b.bounds();
        let (middle, half) = (a.to_local((lo + hi) * 0.5), (hi - lo) * 0.5 + CLOSE);
        let turn = glam::Mat3::from_quat(a.rotation).transpose();
        let half =
            turn.x_axis.abs() * half.x + turn.y_axis.abs() * half.y + turn.z_axis.abs() * half.z;
        points_within(
            &a.piece.shell,
            &a.piece.shell_groups,
            (middle - half, middle + half),
        )
        .any(|p| b.piece.distance(b.to_local(a.to_world(p))) < CLOSE)
    };
    has_point_in(a, b) || has_point_in(b, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::Piece;
    use glam::Quat;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn what_sleeps_in_the_air_falls_and_what_lies_on_something_sleeps_on() {
        let mut world = World::default();
        let size = Vec3::new(4.0, 2.0, 2.0);
        // Two on top of each other on the ground, and two more in the air.
        for (x, y) in [(0.0, 1.0), (0.3, 3.0), (20.0, 11.0), (20.3, 13.0)] {
            world.add_cuboid(Vec3::new(x, y, 0.1 * y), Quat::IDENTITY, size);
        }
        for body in &mut world.bodies {
            (body.asleep, body.anchored, body.part) = (true, false, None);
        }
        for _ in 0..30 {
            world.step(DT);
        }
        let lies = |world: &World, x: f32| {
            let there = world
                .bodies
                .iter()
                .filter(|b| (b.position.x - x).abs() < 5.0);
            there.filter(|b| b.asleep).count()
        };
        assert_eq!((lies(&world, 0.0), lies(&world, 20.0)), (2, 0));
        for _ in 0..300 {
            world.step(DT);
        }
        assert!(world.bodies.iter().all(|b| b.position.y < 4.0));
    }

    /// A block in a closed box that fits it exactly, both asleep. The block lies on the floor of the box, and
    /// the box hangs on the block by its ceiling, so each seems to be carried by the other.
    fn box_and_block(world: &mut World, up: f32) {
        let mut outer = Piece::cuboid(Vec3::splat(6.0));
        assert!(outer.carve_box(Vec3::ZERO, Quat::IDENTITY, Vec3::splat(0.98)));
        for piece in [outer, Piece::cuboid(Vec3::splat(2.0))] {
            let i = world.place(piece, Vec3::Y * up, Quat::IDENTITY, true);
            (world.bodies[i].anchored, world.bodies[i].part) = (false, None);
        }
    }

    #[test]
    fn things_that_only_hold_each_other_fall() {
        let mut world = World::default();
        box_and_block(&mut world, 13.0);
        assert!((0..2).all(|i| world.is_held_up(world.bodies[i].cluster)));
        for _ in 0..90 {
            world.step(DT);
        }
        assert!(world.bodies.iter().all(|b| b.position.y < 6.0));
    }

    #[test]
    fn things_that_hold_each_other_on_top_of_something_sleep_on() {
        let mut world = World::default();
        world.add_cuboid(Vec3::Y * 5.0, Quat::IDENTITY, Vec3::splat(10.0));
        box_and_block(&mut world, 13.0);
        for _ in 0..90 {
            world.step(DT);
        }
        assert!(world.bodies[1..].iter().all(|b| b.asleep));
    }
}
