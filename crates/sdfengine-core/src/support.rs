//! Makes sure that nothing goes on sleeping in the air.
//!
//! Bodies that came to rest are asleep and cost nothing. Most of what takes their support away wakes them at
//! once, but not everything does: whatever they lie on may also creep out from under them, too slowly to
//! notice. So a few of them are looked at in every step, in turn, and those that nothing carries wake up.

use crate::physics::{Contact, World};
use glam::Vec3;

/// How many sleeping things are looked at in one step.
const CHECKS_PER_STEP: usize = 4;
/// Something carries a body if it pushes it up at least this much, as the height of a direction.
const CARRIES: f32 = 0.3;
/// Things are lowered by this much to see what they lie on, as they may just not touch it. In metres.
const LOWERED: f32 = 0.05;
/// Two sides hold what is stuck between them if they push against each other, to at least this cosine.
const OPPOSITE: f32 = -0.7;

impl World {
    /// Looks at the next few sleeping things, and wakes those that hang in the air.
    pub(crate) fn wake_hanging(&mut self) {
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
            // Doors hang on their hinges, which has nothing to do with what they touch.
            if self.is_door(self.bodies[i].id) {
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

    /// The directions in which everything outside its own cluster pushes a body.
    fn pushes_on(&self, a: usize) -> Vec<Vec3> {
        let body = &self.bodies[a];
        if self.is_grounded(body) {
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
