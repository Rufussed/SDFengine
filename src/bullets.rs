//! Rounds from the autoRifle. Unlike the ultraCanon's balls they stop inside what they hit, and only
//! then is their hole cut. Drawing and firing them is up to `rifle.rs`.

use crate::{
    holes::{DEPTH, Hole, LENGTH},
    physics::{Body, Effect, World},
};
use bevy::math::Vec3;

pub struct Bullet {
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

impl World {
    /// Prepares a round. As for the balls, solids that stop it are known from the start.
    pub fn launch_bullet(&self, origin: Vec3, dir: Vec3, range: f32) -> Bullet {
        let stop = self.first_solid(origin, dir, 0.0, range);
        Bullet {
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
            && let Some((contact, effect)) = self.first_contact(start, bullet.dir, distance)
        {
            self.effects.push(effect);
            bullet.embedding = true;
            let end = bullet.travelled + contact + DEPTH;
            if end < bullet.range {
                bullet.range = end;
                bullet.stopped_by = None;
            }
        }
        bullet.travelled = (bullet.travelled + distance).min(bullet.range);
        if !bullet.finished() {
            return;
        }
        if bullet.embedding {
            self.cut_hole(Hole::ending_at(bullet.nose(), bullet.dir));
        }
        if let Some(normal) = bullet.stopped_by {
            self.effects.push(Effect::Chip {
                tower: None,
                point: bullet.nose(),
                out: normal,
                glass: false,
            });
        }
    }

    /// The nearest carvable material along a line, and what hitting it looks like.
    fn first_contact(&self, start: Vec3, dir: Vec3, reach: f32) -> Option<(f32, Effect)> {
        let (contact, body) = self
            .bodies
            .iter()
            .filter_map(|body| Some((body.first_material(start, dir, reach)?, body)))
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let point = start + dir * contact;
        let effect = Effect::Chip {
            tower: Some(body.tower),
            point,
            out: -dir,
            glass: body.piece.on_outside(body.to_local(point)),
        };
        Some((contact, effect))
    }

    /// Subtracts a hole from every body that has material in its way.
    fn cut_hole(&mut self, hole: Hole) {
        let hit = |body: &Body| body.first_material(hole.start, hole.dir, LENGTH).is_some();
        let targets: Vec<u32> = self
            .bodies
            .iter()
            .filter(|b| hit(b))
            .map(|b| b.id)
            .collect();
        for id in targets {
            // Breaking one body moves the others about in the list.
            let Some(index) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            self.carve(index, &mut Vec::new(), |body| {
                let local = Hole {
                    start: body.to_local(hole.start),
                    dir: body.rotation.inverse() * hole.dir,
                };
                // Even a hole too small to weaken the piece has to be drawn.
                body.version += 1;
                body.piece.carve_hole(local)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{holes::MAX_HOLES, solid::Solid, solid::tests::box_triangles};

    /// One tower whose front face is at z = 6.
    fn world() -> World {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.0);
        world
    }

    /// Fires along -z and returns where the round's nose ended up.
    fn fire(world: &mut World, x: f32, y: f32) -> Vec3 {
        let mut bullet = world.launch_bullet(Vec3::new(x, y, 80.0), Vec3::NEG_Z, 1000.0);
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
        assert_eq!(body.piece.holes().count(), 1);
        assert!(body.version > 0, "it has to be drawn again");
        let chips = |e: &&Effect| matches!(e, Effect::Chip { glass: true, .. });
        assert_eq!(world.effects.iter().filter(chips).count(), 1);
    }

    #[test]
    fn a_second_round_in_the_same_hole_goes_deeper() {
        let mut world = world();
        fire(&mut world, 1.2, 30.3);
        let nose = fire(&mut world, 1.2, 30.3);
        assert!((nose.z - (6.0 - 2.0 * DEPTH)).abs() < 0.1, "{nose}");
    }

    #[test]
    fn rounds_take_away_as_much_as_their_volume_on_average() {
        let mut world = world();
        let before = world.bodies[0].piece.mass;
        // Spread so that they don't line up with the grid.
        for i in 0..200 {
            let i = i as f32;
            let (x, y) = ((i * 0.618).fract(), (i * 0.382_7).fract());
            fire(&mut world, x * 10.0 - 5.0, y * 40.0 + 10.0);
        }
        assert_eq!(world.bodies.len(), 1);
        let each = (before - world.bodies[0].piece.mass) / 200.0;
        let expected = std::f32::consts::PI * 0.01 * (2.0 + 0.2 / 3.0);
        assert!((each / expected - 1.0).abs() < 0.4, "{each} of {expected}");
        assert_eq!(world.bodies[0].piece.holes().count(), MAX_HOLES);
    }

    #[test]
    fn rounds_fly_through_a_cannon_hole_and_miss_past_the_edge() {
        let mut world = world();
        let mut ball = world.launch(Vec3::new(0.0, 30.0, 80.0), Vec3::NEG_Z, 3.0, 1000.0);
        while !ball.finished() {
            world.advance_shot(&mut ball, 5.0);
        }
        assert_eq!(fire(&mut world, 0.0, 30.0).z, -920.0);
        assert_eq!(fire(&mut world, 6.5, 30.0).z, -920.0);
        assert_eq!(world.bodies[0].piece.holes().count(), 0);
    }

    #[test]
    fn indestructible_things_stop_rounds() {
        let mut world = world();
        let wall = box_triangles(Vec3::new(-9.0, 0.0, 9.0), Vec3::new(9.0, 60.0, 10.0));
        world.solids.push(Solid::from_triangles(&wall).unwrap());
        assert!((fire(&mut world, 0.0, 30.0).z - 10.0).abs() < 1e-3);
        assert_eq!(world.bodies[0].piece.holes().count(), 0);
    }

    #[test]
    fn holes_stay_put_when_a_tower_breaks_up() {
        let mut world = world();
        fire(&mut world, 1.2, 10.3);
        fire(&mut world, 1.2, 50.3);
        for x in [-6.0, -1.5, 2.5] {
            let mut ball = world.launch(Vec3::new(x, 30.0, 80.0), Vec3::NEG_Z, 3.0, 1000.0);
            while !ball.finished() {
                world.advance_shot(&mut ball, 5.0);
            }
        }
        assert_eq!(world.bodies.len(), 2);
        for body in &world.bodies {
            // Each half keeps only its own hole, in the place where it was shot.
            let [hole] = body.piece.holes().collect::<Vec<_>>()[..] else {
                panic!("{} holes", body.piece.holes().count());
            };
            let tip = body.position + body.rotation * hole.tip();
            let nearest = if tip.y < 30.0 { 10.3 } else { 50.3 };
            let expected = Vec3::new(1.2, nearest, 6.0 - DEPTH);
            assert!(tip.distance(expected) < 0.05, "{tip}");
        }
    }
}
