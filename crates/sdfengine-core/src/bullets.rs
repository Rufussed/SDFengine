//! Rounds from the autoRifle. Unlike the singularityLauncher's balls they stop inside what they hit, and only
//! then is their hole cut. Drawing and firing them is up to `rifle.rs`.

use crate::{
    chunks,
    physics::{Body, Effect, World},
};
use glam::Vec3;
use std::f32::consts::TAU;

/// The hole is a cylinder of this radius, in metres. It is only a little wider than a cell of a
/// piece's grid, so holes come out uneven. Much narrower ones could miss every node of it.
const HOLE_RADIUS: f32 = 0.35;
/// How deep a round goes after first contact, which is also how long the hole is.
const DEPTH: f32 = 2.0;
/// What a round leaves behind, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    /// Crates and ragdolls get smaller ones, in proportion. See `props.rs`.
    pub radius: f32,
    pub depth: f32,
}

impl Default for Hole {
    fn default() -> Self {
        Self {
            radius: HOLE_RADIUS,
            depth: DEPTH,
        }
    }
}

/// The hole is cut this much longer on the outside, so that a slanting hit leaves no lip.
const TAIL: f32 = 1.0;

pub struct Bullet {
    hole: Hole,
    origin: Vec3,
    pub dir: Vec3,
    /// Where its flight ends. Gets shorter once it hits something.
    range: f32,
    travelled: f32,
    /// Whether it is already boring into something.
    embedding: bool,
    /// Which way the indestructible surface faces that ends its flight, if there is one.
    stopped_by: Option<Vec3>,
}

impl Bullet {
    /// Where its nose is.
    pub fn nose(&self) -> Vec3 {
        self.origin + self.dir * self.travelled
    }

    pub fn finished(&self) -> bool {
        self.travelled >= self.range
    }
}

/// How hard a round pushes a door (for a prop see `props.rs`), in tonnes times metres per second.
const PUSH: f32 = 0.6;

/// In something elastic, the hole is only this share as wide.
const ELASTIC_HOLE: f32 = 0.3;
/// How far around the hit a round pushes that along, in metres, and how fast, in metres a second.
const ELASTIC_REACH: f32 = 0.6;
const ELASTIC_PUSH: f32 = 5.0;
/// It cuts the threads of nets that it passes closer than this, in metres, and flies on.
const CUTS_THREADS: f32 = 0.04;

impl World {
    /// Prepares a round. As for the balls, solids that stop it are known from the start.
    pub fn launch_bullet(&self, origin: Vec3, dir: Vec3, range: f32, hole: Hole) -> Bullet {
        let stop = self.first_solid(origin, dir, 0.0, range);
        Bullet {
            hole,
            origin,
            dir,
            range: stop.map_or(range, |(distance, _)| distance),
            travelled: 0.0,
            embedding: false,
            stopped_by: stop.map(|(_, normal)| normal),
        }
    }

    /// Moves a round forward. On first contact it goes on until it is fully embedded, and then it is
    /// subtracted from everything it went into.
    pub fn advance_bullet(&mut self, bullet: &mut Bullet, distance: f32) {
        if bullet.finished() {
            return;
        }
        let start = bullet.nose();
        let distance = distance.min(bullet.range - bullet.travelled);
        if !bullet.embedding
            && let Some((contact, effect)) =
                self.first_contact(start, bullet.dir, distance, bullet.hole)
        {
            self.effects.push(effect);
            bullet.embedding = true;
            let end = bullet.travelled + contact + bullet.hole.depth;
            if end < bullet.range {
                bullet.range = end;
                bullet.stopped_by = None;
            }
        }
        bullet.travelled = (bullet.travelled + distance).min(bullet.range);
        let (from, to) = (start, bullet.nose());
        let area = (from.min(to) - CUTS_THREADS, from.max(to) + CUTS_THREADS);
        self.cut_strings(area, |p, thickness| {
            let along = (p - from).dot(bullet.dir).clamp(0.0, from.distance(to));
            p.distance(from + bullet.dir * along) - CUTS_THREADS - thickness * 0.5
        });
        if !bullet.finished() {
            return;
        }
        if bullet.embedding {
            self.cut_hole(bullet.nose(), bullet.dir, bullet.hole);
        }
        if let Some(normal) = bullet.stopped_by {
            self.effects.push(Effect::Chip {
                tower: None,
                point: bullet.nose(),
                out: normal,
                glass: false,
                chunks: 0,
            });
        }
    }

    /// The nearest carvable material along a line, and what hitting it looks like if this is the hole.
    fn first_contact(
        &self,
        start: Vec3,
        dir: Vec3,
        reach: f32,
        hole: Hole,
    ) -> Option<(f32, Effect)> {
        let body = self
            .bodies
            .iter()
            .filter(|body| !body.unbreakable)
            .filter_map(|body| Some((body.first_material(start, dir, reach)?, body)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let elastic = self.first_elastic(start, dir, reach);
        if let Some((contact, tower)) = elastic
            && body.is_none_or(|(other, _)| contact < other)
        {
            let effect = Effect::Chip {
                tower: Some(tower),
                point: start + dir * contact,
                out: -dir,
                glass: false,
                chunks: 0,
            };
            return Some((contact, effect));
        }
        let (contact, body) = body?;
        let point = start + dir * contact;
        let effect = Effect::Chip {
            tower: Some(body.tower),
            point,
            out: -dir,
            glass: body.piece.on_outside(body.to_local(point)),
            chunks: chunks::count_for(TAU * hole.radius * hole.depth),
        };
        Some((contact, effect))
    }

    /// Subtracts the hole of a round that ended up at `end` from every body with material in its way.
    fn cut_hole(&mut self, end: Vec3, dir: Vec3, hole: Hole) {
        let length = hole.depth + TAIL;
        let start = end - dir * length;
        let thin = hole.radius * ELASTIC_HOLE;
        let area = (start.min(end) - hole.radius, start.max(end) + hole.radius);
        let bore = |p: Vec3, cell: f32| {
            let along = (p - start).dot(dir).clamp(0.0, length);
            p.distance(start + dir * along) - thin.max(cell)
        };
        self.cut_strings(area, bore);
        self.carve_elastics(area, bore, |elastic| {
            elastic.shake(end - dir * hole.depth, ELASTIC_REACH, dir * ELASTIC_PUSH);
        });
        let hit = |body: &Body| body.first_material(start, dir, length).is_some();
        let targets: Vec<u32> = self
            .bodies
            .iter()
            .filter(|b| !b.unbreakable && hit(b))
            .map(|b| b.id)
            .collect();
        for id in targets {
            // Breaking one body moves the others about in the list.
            let Some(index) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            let (radius, push) = (self.bodies[index].wound())
                .map_or((hole.radius, PUSH), |wound| {
                    (wound.hole * hole.radius / HOLE_RADIUS, wound.push)
                });
            let area = (start.min(end) - radius, start.max(end) + radius);
            self.carve(index, area, &mut Vec::new(), |body| {
                let (from, to) = (body.to_local(start), body.to_local(end));
                // Even if no node goes, the distances change, and those are drawn.
                body.version += 1;
                body.piece.carve_cylinder(from, to, radius)
            });
            // Where it came in, as it may have gone right through.
            let point = (self.bodies.iter().find(|b| b.id == id))
                .map_or(end, |b| end - dir * dir.dot(end - b.position));
            self.nudge(id, point, dir * push, 1.0 / 60.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::{Solid, tests::box_triangles};

    /// One tower whose front face is at z = 6.
    fn world() -> World {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.0);
        world
    }

    /// Fires along -z and returns where the round's nose ended up.
    fn fire(world: &mut World, x: f32, y: f32) -> Vec3 {
        let mut bullet =
            world.launch_bullet(Vec3::new(x, y, 80.0), Vec3::NEG_Z, 1000.0, Hole::default());
        while !bullet.finished() {
            world.advance_bullet(&mut bullet, 2.5);
        }
        bullet.nose()
    }

    #[test]
    fn a_round_stops_once_it_is_embedded() {
        let mut world = world();
        let nose = fire(&mut world, 1.2, 30.3);
        assert!((nose.z - (6.0 - DEPTH)).abs() < 0.03, "{nose}");
        assert_eq!(world.bodies.len(), 1);
        let body = &world.bodies[0];
        assert!(body.version > 0, "it has to be drawn again");
        let solid = |z| {
            let p = body.to_local(Vec3::new(1.2, 30.3, z));
            body.piece.penetration(p).is_some()
        };
        assert!(!solid(5.9) && !solid(4.5) && solid(3.0));
        let chips = |e: &&Effect| matches!(e, Effect::Chip { glass: true, .. });
        assert_eq!(world.effects.iter().filter(chips).count(), 1);
    }

    #[test]
    fn a_second_round_in_the_same_hole_goes_deeper() {
        let mut world = world();
        fire(&mut world, 1.0, 30.0);
        let nose = fire(&mut world, 1.0, 30.0);
        assert!((nose.z - (6.0 - 2.0 * DEPTH)).abs() < 0.5, "{nose}");
    }

    #[test]
    fn rounds_take_away_as_much_as_their_volume_on_average() {
        let mut world = world();
        let before = world.bodies[0].piece.mass;
        let mut removed = 0;
        // Spread so that they don't line up with the grid.
        for i in 0..40 {
            let i = i as f32;
            let (x, y) = ((i * 0.618).fract(), (i * 0.382_7).fract());
            let mass = world.bodies[0].piece.mass;
            fire(&mut world, x * 10.0 - 5.0, y * 40.0 + 10.0);
            removed += usize::from(world.bodies[0].piece.mass < mass);
        }
        assert_eq!(world.bodies.len(), 1);
        let each = (before - world.bodies[0].piece.mass) / 40.0;
        let expected = std::f32::consts::PI * HOLE_RADIUS * HOLE_RADIUS * DEPTH;
        assert!((each / expected - 1.0).abs() < 0.4, "{each} of {expected}");
        assert!(removed >= 38, "only {removed} of 40 left a hole");
    }

    #[test]
    fn rounds_fly_through_a_cannon_hole_and_miss_past_the_edge() {
        let mut world = world();
        let mut ball = world.launch(Vec3::new(0.0, 30.0, 80.0), Vec3::NEG_Z, 3.0, 1000.0);
        while !ball.finished() {
            world.advance_shot(&mut ball, 5.0);
        }
        let before = world.bodies[0].version;
        assert_eq!(fire(&mut world, 0.0, 30.0).z, -920.0);
        assert_eq!(fire(&mut world, 6.5, 30.0).z, -920.0);
        assert_eq!(world.bodies[0].version, before);
    }

    #[test]
    fn indestructible_things_stop_rounds() {
        let mut world = world();
        let wall = box_triangles(Vec3::new(-9.0, 0.0, 9.0), Vec3::new(9.0, 60.0, 10.0));
        world.solids.push(Solid::from_triangles(&wall).unwrap());
        assert!((fire(&mut world, 0.0, 30.0).z - 10.0).abs() < 1e-3);
        assert_eq!(world.bodies[0].version, 0);
    }
}
