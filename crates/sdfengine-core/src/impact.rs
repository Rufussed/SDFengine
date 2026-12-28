//! What a trebuchet stone does to anything that isn't a block of a wall, such as a big sheet of glass.
//!
//! It breaks like thick glass that is hit by a bullet, in a pattern of limited size around the line of
//! the shot: two planes that cross on it, and a ring around it. Where the object is thinner than the
//! pattern is deep, the ring is knocked out in up to four wedges, which take on the stone's momentum.
//! Anything thicker only gets cracks, until enough of those meet for a bit to come loose.

use crate::{
    masonry::Strike,
    physics::{CRACK_PAUSE, Contact, Effect, World},
    piece::Piece,
};
use glam::Vec3;
use std::f32::consts::PI;

/// How deep the cracks go, in metres.
pub const DEPTH: f32 = 5.0;
/// How far the planes reach to either side of the line of the shot, in metres.
pub const REACH: f32 = 5.0;
/// Radius of the ring, in metres.
pub const RING: f32 = 4.0;
/// The angle between the two planes is at least this, in radians.
const LEAST_ANGLE: f32 = 0.2 * PI;
/// Hits slower than this don't break anything.
const LEAST_SPEED: f32 = 10.0;
/// Nor do they break anything smaller than this, in units of the smallest piece there can be.
const LEAST_PIECES: f32 = 2.0;
/// If a shot only grazes the surface, with a cosine below this, the pattern goes straight in instead.
const GRAZING: f32 = 0.5;
/// Nothing breaks any more once there are this many loose things, to keep phones fast.
const MAX_LOOSE: usize = 200;

/// Where the cracks go, in the space of the piece that is hit.
pub struct Pattern {
    /// Where the surface was hit, and the way straight in.
    pub point: Vec3,
    pub inwards: Vec3,
    /// The line that everything is centred on.
    pub axis: Vec3,
    /// The directions across the two planes.
    pub normals: [Vec3; 2],
}

impl World {
    /// Breaks a body where a stone hits it. `inwards` goes straight into its surface. Returns how much
    /// momentum went into the bits that came loose.
    pub fn impact(&mut self, id: u32, strike: &Strike, inwards: Vec3) -> f32 {
        let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
            return 0.0;
        };
        let body = &self.bodies[i];
        let least = LEAST_PIECES * body.piece.least_volume() * body.piece.density;
        let is_soft = body.is_scoop() || body.is_stone();
        if strike.speed < LEAST_SPEED
            || is_soft
            || body.piece.mass < least
            || body.crack_pause > 0.0
            || self.count_loose() >= MAX_LOOSE
        {
            return 0.0;
        }
        let axis = if strike.dir.dot(inwards) < GRAZING {
            inwards
        } else {
            strike.dir
        };
        let roll = random(body.id, body.version) * PI;
        let between = LEAST_ANGLE + random(body.id, body.version + 1000) * (PI - 2.0 * LEAST_ANGLE);
        let (u, v) = axis.any_orthonormal_pair();
        let back = body.rotation.inverse();
        let pattern = Pattern {
            point: body.to_local(strike.point),
            inwards: back * inwards,
            axis: back * axis,
            normals: [roll, roll + between].map(|a| back * (u * a.cos() + v * a.sin())),
        };
        let (old, wedges) = (body.clone(), body.piece.wedges(&pattern));
        self.effects.push(if old.is_concrete() {
            Effect::Crack {
                tower: old.tower,
                point: strike.point,
                normal: axis,
                reach: RING * 0.5,
            }
        } else {
            Effect::Glass {
                tower: old.tower,
                point: strike.point,
                out: -inwards,
                radius: RING * 0.5,
                speed: 8.0,
            }
        });

        self.crack_cost += old.piece.grid.len() as f32;
        self.bodies[i].crack_pause = CRACK_PAUSE;
        let wide = REACH.max(DEPTH);
        let area = (strike.point - wide, strike.point + wide);
        self.carve(i, area, &mut Vec::new(), |body| {
            // Both have to be cut.
            let hole = !wedges.is_empty() && body.piece.carve_ring(&pattern);
            body.piece.carve_impact(&pattern) | hole
        });

        // The wedges go on together with the stone, as after any collision without a bounce.
        let mass: f32 = wedges.iter().map(|(piece, _)| piece.mass).sum();
        let passed = strike.mass * strike.speed * mass / (mass + strike.mass);
        for wedge in wedges {
            self.throw_out(&old, wedge, strike.dir * passed / mass);
        }
        passed
    }

    /// Puts a bit that broke out of a body into the world, on its own, moving this much faster.
    fn throw_out(&mut self, old: &crate::physics::Body, wedge: (Piece, Vec3), faster: Vec3) {
        let mut body = old.clone();
        body.id = self.next_id();
        body.cluster = body.id;
        body.anchored = false;
        body.founded = false;
        body.velocity += faster;
        body.crack_pause = CRACK_PAUSE;
        self.replace(body, vec![wedge], &mut Vec::new());
    }

    /// Breaks whatever stones run into after their first hit, if that is still hard enough. Returns
    /// whether that broke anything, which puts the contacts out of date.
    pub fn stones_hit(&mut self, contacts: &[Contact]) -> bool {
        let mut hits = Vec::new();
        for contact in contacts {
            let Some(b) = contact.b else { continue };
            let (a, b) = (&self.bodies[contact.a], &self.bodies[b]);
            let (stone, other, inwards) = match (a.is_stone(), b.is_stone()) {
                (true, false) => (a, b, -contact.normal),
                (false, true) => (b, a, contact.normal),
                _ => continue,
            };
            let speed = self.closing_speed(contact);
            if speed < LEAST_SPEED || other.is_laid() {
                continue;
            }
            let strike = Strike {
                point: contact.point,
                dir: (stone.velocity - other.velocity).normalize_or(inwards),
                mass: stone.piece.mass,
                speed,
                radius: crate::trebuchet::RADIUS,
                cracks: true,
            };
            hits.push((stone.id, other.id, strike, inwards));
        }
        let mut broke = false;
        for (stone, other, strike, inwards) in hits {
            let passed = self.impact(other, &strike, inwards);
            broke = true;
            if let Some(stone) = self.bodies.iter_mut().find(|b| b.id == stone) {
                stone.velocity -= strike.dir * passed / strike.mass;
            }
        }
        broke
    }
}

/// A number from 0 to 1 that is different for every hit, but the same whenever that is repeated.
fn random(id: u32, n: u32) -> f32 {
    let mut h = id.wrapping_mul(0x9E37_79B1) ^ n.wrapping_mul(0x85EB_CA77) ^ 0x1656_67b1;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{physics::Body, structure::tests::skyscraper, trebuchet::Stone};

    const DT: f32 = 1.0 / 60.0;

    /// Throws a stone, and returns the id of what it becomes.
    fn throw(world: &mut World, from: Vec3, at: Vec3) -> u32 {
        let mut stone = Stone::lob(from, (at - from).normalize());
        for _ in 0..600 {
            if stone.finished() {
                break;
            }
            world.advance_stone(&mut stone, DT);
        }
        assert!(stone.finished());
        world
            .bodies
            .iter()
            .filter(|b| b.is_stone())
            .map(|b| b.id)
            .max()
            .unwrap()
    }

    fn body(world: &World, id: u32) -> &Body {
        world.bodies.iter().find(|b| b.id == id).unwrap()
    }

    /// How deep the middle of a stone gets into anything else, at most. Negative if it stays outside.
    fn deepest(world: &World) -> f32 {
        let stones = world.bodies.iter().filter(|b| b.is_stone());
        let into = |s: &Body| {
            let others = world.bodies.iter().filter(|b| !b.is_stone());
            others
                .map(|b| -b.piece.distance(b.to_local(s.position)))
                .fold(-1.0, f32::max)
        };
        stones.map(into).fold(-1.0, f32::max)
    }

    #[test]
    fn glass_breaks_only_around_the_hit() {
        let mut world = skyscraper();
        let at = Vec3::new(8.0, 93.0, 50.0);
        let before = world.bodies.len();
        throw(&mut world, at + Vec3::Z * 25.0, at);
        let wedges: Vec<&Body> = world
            .bodies
            .iter()
            .filter(|b| !b.anchored && !b.is_stone())
            .collect();
        assert!((3..=4).contains(&wedges.len()), "{} wedges", wedges.len());
        assert!(world.bodies.len() - before <= 5);
        // A round pane of 1 m thick.
        let volume: f32 = wedges.iter().map(|b| b.piece.mass).sum();
        assert!((40.0..58.0).contains(&volume), "{volume} m3");
        for wedge in wedges {
            assert!(wedge.position.distance(at) < RING + 1.0);
        }
        // The rest is whole further out than the planes go.
        let glass = world
            .bodies
            .iter()
            .find(|b| b.anchored && b.version > 0)
            .unwrap();
        for (x, y) in [(6.0, 0.0), (-6.0, 0.0), (0.0, 6.0), (0.0, -6.0), (5.0, 5.0)] {
            let p = glass
                .to_local(at + Vec3::new(x, y, 0.0))
                .with_z(glass.piece.box_centre().z);
            assert!(glass.piece.distance(p) < 0.0, "a hole at {x}, {y}");
        }
    }

    #[test]
    fn thick_things_only_crack() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(20.0, 40.0, 20.0), 0.0);
        let mass = world.bodies[0].piece.mass;
        throw(
            &mut world,
            Vec3::new(0.0, 20.0, 30.0),
            Vec3::new(0.0, 21.0, 0.0),
        );
        let tower = world.bodies.iter().find(|b| !b.is_stone()).unwrap();
        assert_eq!(world.bodies.len(), 2);
        assert!(tower.version > 0 && tower.piece.mass > 0.97 * mass);
        let solid = |p: Vec3| tower.piece.distance(tower.to_local(p)) < 0.0;
        assert!(solid(Vec3::new(0.0, 20.0, 10.0 - DEPTH - 1.0)));
        assert!(solid(Vec3::new(REACH + 1.0, 20.0, 9.0)));
    }

    #[test]
    fn stones_bounce_a_little_and_never_get_inside() {
        // Against the glass, a corner, a floor behind the glass, and a solid tower.
        let mut world = skyscraper();
        world.add_tower(0.0, 120.0, Vec3::new(20.0, 60.0, 20.0), 0.4);
        let mut depth = f32::NEG_INFINITY;
        for (from, at) in [
            (Vec3::new(8.0, 93.0, 90.0), Vec3::new(8.0, 95.0, 50.0)),
            (Vec3::new(8.0, 93.0, 90.0), Vec3::new(9.0, 95.0, 50.0)),
            (Vec3::new(8.0, 93.0, 90.0), Vec3::new(20.0, 91.0, 50.0)),
            (Vec3::new(70.0, 60.0, 70.0), Vec3::new(50.0, 62.0, 50.0)),
            (Vec3::new(3.0, 30.0, 90.0), Vec3::new(0.0, 31.0, 120.0)),
        ] {
            throw(&mut world, from, at);
            for _ in 0..240 {
                world.step(DT);
                depth = depth.max(deepest(&world));
            }
        }
        assert!(depth < -0.5, "a stone's middle got to {depth} m");
    }

    #[test]
    fn a_stone_bounces_back_and_comes_to_rest() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(20.0, 40.0, 20.0), 0.0);
        let id = throw(
            &mut world,
            Vec3::new(0.0, 5.0, 30.0),
            Vec3::new(0.0, 6.0, 10.0),
        );
        for _ in 0..5 {
            world.step(DT);
        }
        let back = body(&world, id).velocity.z;
        assert!((2.0..15.0).contains(&back), "bounced at {back} m/s");
        for _ in 0..60 * 30 {
            world.step(DT);
        }
        let stone = body(&world, id);
        assert!(
            stone.asleep,
            "still at {} and spinning {}",
            stone.velocity, stone.spin
        );
        assert!((stone.position.y - 1.0).abs() < 0.05, "{}", stone.position);
    }
}
