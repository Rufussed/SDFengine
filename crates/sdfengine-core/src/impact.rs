//! What a trebuchet stone does to anything that isn't a block of a wall, such as a big sheet of glass.
//!
//! It breaks like thick glass that is hit by a bullet, in a pattern of limited size around the line of
//! the shot: two planes that cross on it, and a ring around it. Where the object is thinner than the
//! pattern is deep, the ring is knocked out in up to four wedges, which take on the stone's momentum.
//! Anything thicker only gets cracks at first. The next hit on the same spot breaks those bits out, which
//! leaves a crater. Scoops of the icecreamLobber always break; that is in `scoops.rs`.

use crate::{
    chunks,
    masonry::Strike,
    maths,
    physics::{CRACK_PAUSE, Contact, Effect, World},
    piece::Piece,
    timing,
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
pub(crate) const LEAST_ANGLE: f32 = 0.2 * PI;
/// Hits slower than this don't break anything.
const LEAST_SPEED: f32 = 10.0;
/// Nor do they break anything smaller than this, in units of the smallest piece there can be.
const LEAST_PIECES: f32 = 3.0;
/// If a shot only grazes the surface, with a cosine below this, the pattern goes straight in instead.
const GRAZING: f32 = 0.5;
/// Nothing breaks any more while this many loose things are moving, to keep phones fast. What lies still
/// costs little.
const MAX_MOVING: usize = 200;
/// If at least this share of the inside of the ring is gone already, it was cracked before.
const CRACKED: f32 = 0.1;
/// How fast bits jump out of a crater, in metres per second.
const OUT_OF_CRATER: f32 = 4.0;

/// Where the cracks go, in the space of the piece that is hit.
#[derive(Clone, Copy)]
pub struct Pattern {
    /// Where the surface was hit, and the way straight in.
    pub point: Vec3,
    pub inwards: Vec3,
    /// The line that everything is centred on.
    pub axis: Vec3,
    /// The directions across the two planes.
    pub normals: [Vec3; 2],
    /// The ways to the side and up, across the line. See [`sides`].
    pub sides: [Vec3; 2],
    /// How many times as big as usual all of it is: to the side, up, and into the surface.
    pub scale: Vec3,
}

impl Pattern {
    /// How deep the cracks go, in metres.
    pub fn depth(&self) -> f32 {
        DEPTH * self.scale.z
    }

    /// How many times as big as usual it is across the line of the shot. Exactly that if it is round.
    pub fn width(&self) -> f32 {
        let Vec3 { x, y, .. } = self.scale;
        if x == y { x } else { (x * y).sqrt() }
    }

    /// Where a point would be if the pattern were round, with the same area. Also how much faster than in reality the
    /// distance to its rim changes there.
    pub fn rounded(&self, p: Vec3) -> (Vec3, f32) {
        if self.scale.x == self.scale.y {
            return (p, 1.0);
        }
        let from = p - self.point;
        let [side, up] = self.sides;
        let by = [self.scale.x, self.scale.y].map(|scale| self.width() / scale);
        let (x, y) = (from.dot(side) * by[0], from.dot(up) * by[1]);
        let far = maths::hypot(x, y);
        let steepness = if far > 1e-4 {
            maths::hypot(x * by[0], y * by[1]) / far
        } else {
            1.0
        };
        let along = self.axis * from.dot(self.axis);
        (self.point + along + side * x + up * y, steepness)
    }

    /// How far a point is outside something round of this radius around the line of the shot, which is as much bigger and
    /// flatter as the pattern is. Negative inside.
    pub fn outside(&self, p: Vec3, radius: f32) -> f32 {
        let (p, steepness) = self.rounded(p);
        let radial = (p - self.point).reject_from_normalized(self.axis).length();
        (radial - radius * self.width()) / steepness
    }
}

/// The ways to the side and up for something that flies in this direction. Straight up or down, any will do.
pub(crate) fn sides(dir: Vec3) -> [Vec3; 2] {
    let side = dir.cross(Vec3::Y).normalize_or(Vec3::X);
    [side, side.cross(dir)]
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
        let is_hard = body.is_stone() || body.unbreakable;
        if strike.speed < LEAST_SPEED || is_hard || body.crack_pause > 0.0 {
            return 0.0;
        }
        if body.is_scoop() {
            return self.smash_scoop(i, strike);
        }
        if body.piece.mass < least {
            return self.knock_over(i, strike);
        }
        let moving = self.bodies.iter().filter(|b| !b.anchored && !b.asleep);
        if moving.count() >= MAX_MOVING {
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
        let scale = strike.cracks.unwrap_or(Vec3::ONE);
        let pattern = Pattern {
            point: body.to_local(strike.point),
            inwards: back * inwards,
            axis: back * axis,
            normals: [roll, roll + between].map(|a| back * (u * maths::cos(a) + v * maths::sin(a))),
            sides: sides(axis).map(|side| back * side),
            scale,
        };
        let ring = RING * pattern.width();
        let old = body.clone();
        let is_deep = old.piece.goes_on_behind(&pattern);
        let wedges = if is_deep && old.piece.share_gone(&pattern) < CRACKED {
            Vec::new()
        } else {
            old.piece.wedges(&pattern)
        };
        if !is_deep && wedges.is_empty() {
            // It would all turn to dust.
            return self.knock_over(i, strike);
        }
        self.effects.push(if old.is_concrete() {
            Effect::Crack {
                tower: old.tower,
                point: strike.point,
                normal: axis,
                reach: ring * 0.5,
                chunks: chunks::count_for(PI * ring * ring),
            }
        } else {
            Effect::Glass {
                tower: old.tower,
                point: strike.point,
                out: -inwards,
                radius: ring * 0.5,
                speed: 8.0,
                chunks: chunks::count_for(PI * ring * ring),
            }
        });

        self.crack_cost += old.piece.grid.len() as f32;
        self.bodies[i].crack_pause = CRACK_PAUSE;
        let wide = (REACH * scale.x.max(scale.y)).max(pattern.depth());
        let area = (strike.point - wide, strike.point + wide);
        self.carve(i, area, &mut Vec::new(), |body| {
            // Both have to be cut.
            let hole = !wedges.is_empty() && body.piece.carve_ring(&pattern);
            body.piece.carve_impact(&pattern) | hole
        });

        if is_deep {
            // They can't go any further in, so they jump out.
            for wedge in wedges {
                self.throw_out(&old, wedge, -inwards * OUT_OF_CRATER);
            }
            return 0.0;
        }
        // The wedges go on together with the stone, as after any collision without a bounce.
        let mass: f32 = wedges.iter().map(|(piece, _)| piece.mass).sum();
        let passed = strike.mass * strike.speed * mass / (mass + strike.mass);
        for wedge in wedges {
            self.throw_out(&old, wedge, strike.dir * passed / mass);
        }
        passed
    }

    /// Knocks something over that is too small to break. Returns how much momentum that took.
    fn knock_over(&mut self, index: usize, strike: &Strike) -> f32 {
        let body = &mut self.bodies[index];
        if !body.anchored {
            // The collision takes care of it.
            return 0.0;
        }
        body.anchored = false;
        body.founded = false;
        body.cluster = body.id;
        body.wake();
        let (id, mass) = (body.id, body.piece.mass);
        let passed = strike.mass * strike.speed * mass / (mass + strike.mass);
        body.velocity = strike.dir * passed / mass;
        let (lo, hi) = body.bounds();
        self.knock_loose(id);
        self.wake_near(lo, hi);
        self.changed.push((lo, hi));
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
        let _time = timing::span("breaking: trebuchet hits");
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
            if speed < LEAST_SPEED || other.is_laid() || other.unbreakable || other.is_prop() {
                continue;
            }
            let strike = Strike {
                point: contact.point,
                dir: (stone.velocity - other.velocity).normalize_or(inwards),
                mass: stone.piece.mass,
                speed,
                radius: stone.radius,
                cracks: Some(stone.stone.unwrap_or_default().cracks),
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
pub(crate) fn random(id: u32, n: u32) -> f32 {
    let mut h = id.wrapping_mul(0x9E37_79B1) ^ n.wrapping_mul(0x85EB_CA77) ^ 0x1656_67b1;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        physics::Body,
        structure::{Part, tests::skyscraper},
        trebuchet::{self, Make, RADIUS, Stone},
    };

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

    #[test]
    fn the_pattern_can_be_wider_than_high() {
        // Throws one at the glass, and measures what came out of it.
        let hole = |cracks: Vec3| {
            let mut world = skyscraper();
            let at = Vec3::new(8.0, 93.0, 50.0);
            let from = at + Vec3::Z * 25.0;
            let make = Make {
                cracks,
                ..Make::default()
            };
            let dir = (at - from).normalize();
            let mut stone = Stone::launch(trebuchet::usual(), make, from, dir);
            while !stone.finished() {
                world.advance_stone(&mut stone, DT);
            }
            let loose = world.bodies.iter();
            let loose = loose.filter(|b| !b.anchored && !b.is_stone());
            let (mut lo, mut hi, mut mass) = (Vec3::INFINITY, Vec3::NEG_INFINITY, 0.0);
            for body in loose {
                let (a, b) = body.bounds();
                (lo, hi, mass) = (lo.min(a), hi.max(b), mass + body.piece.mass);
            }
            (hi - lo, mass)
        };
        let (size, usual) = hole(Vec3::ONE);
        assert!((size.x - size.y).abs() < 1.5, "{size}");
        let (size, mass) = hole(Vec3::new(1.4, 0.5, 1.0));
        assert!((9.5..13.5).contains(&size.x), "{size}");
        assert!((3.0..6.0).contains(&size.y), "{size}");
        assert!((mass / usual - 0.7).abs() < 0.15, "{mass} of {usual}");
    }

    #[test]
    fn a_rounded_pattern_has_its_rim_where_it_should() {
        let axis = Vec3::NEG_Z;
        let pattern = Pattern {
            point: Vec3::ONE,
            inwards: axis,
            axis,
            normals: [Vec3::X, Vec3::Y],
            sides: sides(axis),
            scale: Vec3::new(2.0, 0.5, 1.0),
        };
        for (p, expected) in [
            (Vec3::X * 8.0, 0.0),
            (Vec3::Y * 2.0, 0.0),
            (Vec3::X * 9.0, 1.0),
        ] {
            let outside = pattern.outside(p + Vec3::ONE, RING);
            assert!((outside - expected).abs() < 1e-3, "{p}: {outside}");
        }
    }

    /// How deep the middle of a stone gets into anything else, at most. Negative if it stays outside.
    fn deepest(world: &World) -> f32 {
        let stones = world.bodies.iter().filter(|b| b.is_stone());
        let into = |s: &Body| {
            let others = world.bodies.iter().filter(|b| !b.is_stone());
            let touches = |b: &Body| b.piece.touches_ball(b.to_local(s.position), RADIUS);
            let nearest = others.filter_map(|b| touches(b).first().map(|t| -t.distance));
            nearest.fold(-RADIUS, f32::max)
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
    fn what_was_hit_before_breaks_again() {
        // Glass that still stands, thick things at the same spot, and a small bit that stands there.
        let mut world = skyscraper();
        let mut versions = Vec::new();
        for x in [-20.0, 0.0, 20.0] {
            let at = Vec3::new(x, 93.0, 50.0);
            throw(&mut world, at + Vec3::Z * 25.0, at);
            // The stone goes on, and breaks a floor as well.
            let is_sheet = |b: &Body| b.part == Some(Part::Cladding);
            let glass = |b: &&Body| b.anchored && b.version > 0 && is_sheet(b);
            versions.push(world.bodies.iter().find(glass).unwrap().version);
            for _ in 0..30 {
                world.step(DT);
            }
        }
        assert!(versions.is_sorted_by(|a, b| a < b), "{versions:?}");

        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(20.0, 40.0, 20.0), 0.0);
        world.add_tower(40.0, 0.0, Vec3::splat(1.8), 0.0);
        let (from, at) = (Vec3::new(0.0, 20.0, 30.0), Vec3::new(0.0, 21.0, 0.0));
        throw(&mut world, from, at);
        // Until the first stone is out of the way of the second.
        for _ in 0..120 {
            world.step(DT);
        }
        let before = world.bodies.len();
        throw(&mut world, from, at);
        // Without the stone.
        assert!(world.bodies.len() - before >= 4, "nothing came out");

        let small = world
            .bodies
            .iter()
            .find(|b| b.position.x > 30.0)
            .unwrap()
            .id;
        let place = body(&world, small).position;
        throw(&mut world, place + Vec3::Z * 25.0, place + Vec3::Y * 2.5);
        for _ in 0..60 {
            world.step(DT);
        }
        assert!(body(&world, small).position.distance(place) > 0.5);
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
