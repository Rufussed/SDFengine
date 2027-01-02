//! Scoops of ice cream: balls that are lobbed, sink into the first thing they hit, and stay there.
//!
//! While it flies, a scoop is only a point with a speed. Once enough of it is inside something it
//! becomes a body like any other, a carvable sphere, which is welded to whatever it went into. From
//! then on it moves along with that, and falls when what it hangs on is gone. Scoops hold on to
//! each other too, so they pile up. They are made of white stone: a hard hit breaks them into a few pieces
//! of ordinary rubble. Drawing and firing them is up to `lobber.rs`.

use crate::collections::HashMap;
use crate::{
    balls::{Ball, lob_speed},
    chunks,
    impact::{LEAST_ANGLE, random},
    masonry::Strike,
    maths,
    physics::{BOUNCE, Body, CRACK_PAUSE, CRACK_SPEED, Contact, Effect, World},
    piece::{EVERYWHERE, Piece},
    structure::{Part, Weld},
    substance::Substance,
};
use glam::{Quat, Vec3};
use std::{f32::consts::PI, sync::OnceLock};

pub const RADIUS: f32 = 1.0;
/// As heavy as the blocks of a wall, where 1 is concrete.
const DENSITY: f32 = 1.0;
const GRAVITY: f32 = 9.81;
/// A scoop sticks once this share of its volume is inside other things...
const STICKS_AT: f32 = 0.3;
/// ...or where it is deepest, if it only grazes something but gets at least this far in.
const GRAZES_AT: f32 = 0.08;
/// Flying scoops are checked this often along their way, in metres.
const STRIDE: f32 = 0.15;
/// How far apart the points are that are looked at in a scoop, as a share of its radius.
const SPACING: f32 = 0.25;
/// When there are more scoops than this, the oldest one disappears, to keep phones fast.
const MAX_SCOOPS: usize = 300;
/// Whatever is at least this heavy breaks a scoop that it falls on, faster than this.
const SQUASHING_MASS: f32 = 2.0;
const SQUASHING_SPEED: f32 = 1.0;
/// From this crumbliness on, a scoop breaks along two planes, and from that on along a third one across them.
const BREAKS_TWICE: f32 = 0.2;
const BREAKS_ACROSS: f32 = 0.7;
/// How fast the bits of a broken scoop fly apart, in metres per second.
const BURST: f32 = 4.0;
/// Scoops that fell into nothing are gone below this height.
const ABYSS: f32 = -300.0;
/// The tower number of all scoops, which decides their colour.
pub const TOWER: u32 = u32::MAX;

/// The usual scoop.
pub fn usual() -> Ball {
    Ball {
        radius: RADIUS,
        density: DENSITY,
        speed: lob_speed(),
    }
}

/// A scoop in flight.
pub struct Scoop {
    pub ball: Ball,
    pub position: Vec3,
    pub velocity: Vec3,
    /// The share of it that was inside something when that was last checked.
    buried: f32,
    finished: bool,
}

impl Scoop {
    /// The usual one.
    pub fn lob(position: Vec3, dir: Vec3) -> Self {
        Self::launch(usual(), position, dir)
    }

    pub fn launch(ball: Ball, position: Vec3, dir: Vec3) -> Self {
        Self {
            ball,
            position,
            velocity: dir * ball.speed,
            buried: 0.0,
            finished: false,
        }
    }

    /// Whether it has stuck to something, or is gone.
    pub fn finished(&self) -> bool {
        self.finished
    }
}

/// Moves something that flies freely.
pub(crate) fn fall(position: &mut Vec3, velocity: &mut Vec3, dt: f32) {
    *position += *velocity * dt + Vec3::NEG_Y * (0.5 * GRAVITY * dt * dt);
    velocity.y -= GRAVITY * dt;
}

/// Points spread evenly through a ball with a radius of 1, relative to its centre.
fn samples() -> &'static [Vec3] {
    static SAMPLES: OnceLock<Vec<Vec3>> = OnceLock::new();
    SAMPLES.get_or_init(|| {
        let steps = (1.0 / SPACING) as i32;
        let line = || (-steps..=steps).map(|n| n as f32 * SPACING);
        let points = line().flat_map(|x| line().flat_map(move |y| line().map(move |z| (x, y, z))));
        points
            .map(Vec3::from)
            .filter(|p| p.length() <= 1.0)
            .collect()
    })
}

impl Body {
    pub fn is_scoop(&self) -> bool {
        self.part == Some(Part::Scoop)
    }
}

impl World {
    /// Moves a scoop through the air. Where it hits something, it goes in and becomes a body.
    pub fn advance_scoop(&mut self, scoop: &mut Scoop, dt: f32) {
        let strides = (scoop.velocity.length() * dt / STRIDE).ceil().max(1.0);
        let dt = dt / strides;
        for _ in 0..strides as u32 {
            if scoop.finished {
                return;
            }
            let before = scoop.position;
            fall(&mut scoop.position, &mut scoop.velocity, dt);
            let buried = self.share_inside(scoop.position, scoop.ball.radius);
            if self.touches_elastic(scoop.position, scoop.ball.radius)
                || self.touches_string(scoop.position, scoop.ball.radius)
            {
                // It bounces about like anything else there.
                self.add_scoop(scoop.ball, before, scoop.velocity);
                scoop.finished = true;
            } else if buried >= STICKS_AT {
                self.add_scoop(scoop.ball, scoop.position, scoop.velocity);
                scoop.finished = true;
            } else if buried < scoop.buried && scoop.buried >= GRAZES_AT {
                self.add_scoop(scoop.ball, before, scoop.velocity);
                scoop.finished = true;
            }
            scoop.buried = buried;
            scoop.finished |= scoop.position.y < ABYSS;
        }
    }

    /// The share of a scoop's volume that would be inside other things.
    fn share_inside(&self, centre: Vec3, radius: f32) -> f32 {
        let near: Vec<&Body> = self
            .bodies
            .iter()
            .filter(|b| b.piece.distance(b.to_local(centre)) < radius)
            .collect();
        if near.is_empty() && !self.touches_fixed(centre, radius) {
            return 0.0;
        }
        let inside = |p: &&Vec3| {
            let p = centre + **p * radius;
            self.touches_fixed(p, 0.0) || near.iter().any(|b| b.piece.distance(b.to_local(p)) < 0.0)
        };
        samples().iter().filter(inside).count() as f32 / samples().len() as f32
    }

    /// Whether the ground or an indestructible thing is closer to a point than this.
    pub(crate) fn touches_fixed(&self, p: Vec3, reach: f32) -> bool {
        (self.ground && p.y < reach) || self.solids.iter().any(|s| s.surface(p).0 < reach)
    }

    /// Whether a scoop, or what is left of it, still holds on to something indestructible.
    pub fn sticks_to_fixed(&self, scoop: &Body) -> bool {
        let points = scoop.piece.shell.iter().map(|&p| scoop.to_world(p));
        points.into_iter().any(|p| self.touches_fixed(p, 0.0))
    }

    /// Turns a scoop into a body, stuck to whatever it is in.
    fn add_scoop(&mut self, ball: Ball, position: Vec3, velocity: Vec3) {
        let scoops = (self.bodies.iter()).filter(|b| b.is_scoop() && !b.unbreakable);
        let ids: Vec<u32> = scoops.map(|b| b.id).collect();
        if ids.len() >= MAX_SCOOPS
            && let Some(&oldest) = ids.iter().min()
        {
            self.remove(oldest);
        }

        let i = self.place(ball.piece(), position, Quat::IDENTITY, false);
        let body = &mut self.bodies[i];
        (body.tower, body.radius) = (TOWER, ball.radius);
        body.part = Some(Part::Scoop);
        body.velocity = velocity;
        let id = body.id;
        body.spawned = Some(id);
        let founded = self.sticks_to_fixed(&self.bodies[i]);
        self.bodies[i].founded = founded;
        self.changed.push(self.bodies[i].bounds());
        self.grip(i);
        self.disturbed.push(id);
    }

    pub fn remove(&mut self, id: u32) {
        if let Some(i) = self.bodies.iter().position(|b| b.id == id) {
            let body = self.bodies.swap_remove(i);
            self.changed.push(body.bounds());
            self.pass_on_welds(id, &[]);
        }
    }

    /// Welds a scoop to every body that it overlaps.
    fn grip(&mut self, index: usize) {
        let scoop = &self.bodies[index];
        let welds: Vec<Weld> = self
            .bodies
            .iter()
            .filter(|b| {
                b.id != scoop.id && b.piece.distance(b.to_local(scoop.position)) < scoop.radius
            })
            .filter_map(|other| {
                let points: Vec<[Vec3; 2]> = samples()
                    .iter()
                    .map(|&p| p * scoop.radius)
                    .map(|p| [p, other.to_local(scoop.to_world(p))])
                    .map(|[p, q]| [scoop.piece.grip_point(p), other.piece.grip_point(q)])
                    .filter(|[p, q]| {
                        other.piece.distance(*q) <= 0.0
                            && scoop.piece.holds_at(*p)
                            && other.piece.holds_at(*q)
                    })
                    .collect();
                (!points.is_empty()).then(|| Weld::new([scoop.id, other.id], points))
            })
            .collect();
        self.welds.extend(welds);
    }

    /// Scoops that lost everything they were welded to may still be stuck in something else.
    pub fn renew_grips(&mut self) {
        let loose = |b: &Body| {
            b.is_scoop() && !b.founded && !self.welds.iter().any(|w| w.ids.contains(&b.id))
        };
        let loose: Vec<usize> = (0..self.bodies.len())
            .filter(|&i| loose(&self.bodies[i]))
            .collect();
        for i in loose {
            self.grip(i);
        }
    }

    /// Decides which cluster every scoop belongs to, once that is known for everything else, whose
    /// clusters are in `owners`. A scoop goes with what it is stuck in, or else stays on the ground, or
    /// else goes with the scoops it is stuck to.
    pub fn hang_scoops(&self, owners: &mut [u32]) {
        let bodies = &self.bodies;
        let index: HashMap<u32, usize> =
            bodies.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        // The other scoops that each one is stuck to, and its firmest hold on anything else.
        let mut beside: HashMap<usize, Vec<usize>> = HashMap::default();
        let mut firmest: HashMap<usize, (usize, usize)> = HashMap::default();
        for weld in &self.welds {
            let [Some(&a), Some(&b)] = weld.ids.map(|id| index.get(&id)) else {
                continue;
            };
            for (i, j) in [(a, b), (b, a)] {
                if !bodies[i].is_scoop() {
                    continue;
                }
                if bodies[j].is_scoop() {
                    beside.entry(i).or_default().push(j);
                } else {
                    let hold = firmest.entry(i).or_default();
                    *hold = (*hold).max((weld.strength(), j));
                }
            }
        }

        let mut found = vec![false; bodies.len()];
        let mut pending = Vec::new();
        let scoops: Vec<usize> = (0..bodies.len())
            .filter(|&i| bodies[i].is_scoop())
            .collect();
        for &i in &scoops {
            let owner = match firmest.get(&i) {
                Some(&(_, j)) => owners[j],
                None if bodies[i].founded => bodies[i].id,
                None => continue,
            };
            owners[i] = owner;
            found[i] = true;
            pending.push(i);
        }
        // Those on the ground come first, so that a pile stays there when a tower beside it falls.
        pending.sort_by_key(|&i| (owners[i] != bodies[i].id, bodies[i].id));
        let mut rest = scoops.into_iter();
        let mut next = 0;
        loop {
            if let Some(&i) = pending.get(next) {
                next += 1;
                for &j in beside.get(&i).into_iter().flatten() {
                    if !found[j] {
                        found[j] = true;
                        owners[j] = owners[i];
                        pending.push(j);
                    }
                }
            } else if let Some(i) = rest.by_ref().find(|&i| !found[i]) {
                // Nothing holds these, so one of them has to lead the others.
                owners[i] = bodies[i].id;
                found[i] = true;
                pending.push(i);
            } else {
                break;
            }
        }
    }

    /// Lets scoops sleep along with what they are stuck in. One of the glass towers doesn't wake up
    /// for a bit of ice cream.
    pub fn rest_scoops(&mut self) {
        let asleep: HashMap<u32, bool> = self
            .bodies
            .iter()
            .filter(|b| !b.is_scoop())
            .map(|b| (b.id, b.asleep))
            .collect();
        for body in self.bodies.iter_mut().filter(|b| b.is_scoop()) {
            if asleep.get(&body.cluster) == Some(&true) {
                body.asleep = true;
                body.velocity = Vec3::ZERO;
                body.spin = Vec3::ZERO;
            }
        }
    }

    /// Breaks a scoop that is hit by a trebuchet stone. Returns how much momentum that took.
    pub(crate) fn smash_scoop(&mut self, index: usize, strike: &Strike) -> f32 {
        let scoop = &self.bodies[index];
        let mass = scoop.piece.mass;
        let is_held = scoop.anchored || scoop.cluster != scoop.id;
        let (passed, velocity) = if is_held {
            // It takes the whole blow for what it is stuck to. The stone bounces off and the bits jump
            // out behind it. If it went on, it would ram them into the wall, which breaks a lot more than
            // the stone does without a scoop in its way.
            let passed = strike.mass * strike.speed * (1.0 + BOUNCE);
            (passed, strike.dir * -0.5 * BURST)
        } else {
            let passed = strike.mass * strike.speed * mass / (mass + strike.mass);
            (passed, scoop.velocity + strike.dir * passed / mass)
        };
        self.shatter(index, strike.point, strike.dir, velocity);
        passed
    }

    /// Breaks a scoop as stone breaks: along two planes that cross on a line through it. Something that crumbles hardly at
    /// all only breaks along one, and what crumbles easily also across that line. The bits are
    /// ordinary rubble, which doesn't stick to anything any more. They fly apart on top of `velocity`.
    fn shatter(&mut self, index: usize, point: Vec3, dir: Vec3, velocity: Vec3) {
        let mut old = self.bodies.swap_remove(index);
        let id = old.id;
        // What was stuck to it has to find a new hold, or fall.
        self.pass_on_welds(id, &[]);

        let roll = random(id, old.version) * PI;
        let between = LEAST_ANGLE + random(id, old.version + 1000) * (PI - 2.0 * LEAST_ANGLE);
        let (u, v) = dir.any_orthonormal_pair();
        let normals = [roll, roll + between].map(|a| u * maths::cos(a) + v * maths::sin(a));
        let crumble = old.crumble();
        let mut planes = vec![(normals[0], dir)];
        if crumble >= BREAKS_TWICE {
            planes.push((normals[1], dir));
        }
        if crumble >= BREAKS_ACROSS {
            planes.push((dir, u));
        }
        self.effects.push(Effect::Crack {
            tower: old.tower,
            point,
            normal: normals[0],
            reach: old.radius * 0.5,
            chunks: chunks::count_for(4.0 * maths::powi(old.radius, 2)),
        });
        // A grazing hit would only chip off dust, so the line runs closer to the middle.
        let back = old.rotation.inverse();
        let at = old.to_local(point) * 0.3;
        let mut whole = old.piece.clone();
        whole.carve_shape(EVERYWHERE, self.surroundings(&old));
        let mut chunks = vec![(whole, Vec3::ZERO)];
        for (normal, grain) in planes {
            let halve = |(piece, com): (Piece, Vec3)| {
                let halves = piece.crack_along(at - com, back * normal, back * grain);
                let halves = halves.into_iter();
                halves.map(move |(half, shift)| (half, com + shift))
            };
            chunks = chunks.into_iter().flat_map(halve).collect();
        }
        if chunks.is_empty() {
            // Too small to break, so it only comes loose.
            chunks.push((old.piece.clone(), Vec3::ZERO));
        }

        old.part = None;
        old.cluster = id;
        old.anchored = false;
        old.founded = false;
        old.velocity = velocity;
        old.spin = Vec3::ZERO;
        old.crack_pause = CRACK_PAUSE;
        let middle = old.position;
        let mut bits = vec![id];
        self.replace(old, chunks, &mut bits);
        for bit in self.bodies.iter_mut().filter(|b| bits.contains(&b.id)) {
            let aside = (bit.position - middle).reject_from_normalized(dir);
            bit.velocity += aside.normalize_or_zero() * BURST;
        }
    }

    /// The distance to everything that a scoop is stuck in, for points in its own space. What was
    /// inside that is crushed when the scoop breaks, or the bits would stay wedged in there.
    fn surroundings(&self, scoop: &Body) -> impl Fn(Vec3) -> f32 {
        const GAP: f32 = 0.02;
        let near = |b: &&Body| b.piece.distance(b.to_local(scoop.position)) < 2.0 * scoop.radius;
        let near: Vec<&Body> = self.bodies.iter().filter(near).collect();
        let ground = if self.ground { 0.0 } else { f32::NEG_INFINITY };
        move |p| {
            let p = scoop.to_world(p);
            let bodies = near.iter().map(|b| b.piece.distance(b.to_local(p)));
            let solids = self.solids.iter().map(|s| s.surface(p).0);
            bodies.chain(solids).fold(p.y - ground, f32::min) - GAP
        }
    }

    /// Breaks scoops that fall as hard as would crack stone, and those between something heavy and
    /// whatever that is falling on, or they would prop it up. `contacts` are those that involve scoops.
    /// Returns whether there were any. Stones are left to `impact.rs`.
    pub fn break_scoops(&mut self, contacts: &[Contact]) -> bool {
        if contacts.is_empty() {
            return false;
        }
        // Scoops don't weigh on each other, or a pile would crush itself.
        let mut masses: HashMap<u32, f32> = HashMap::default();
        for body in self.bodies.iter().filter(|b| !b.asleep && !b.is_scoop()) {
            *masses.entry(body.cluster).or_default() += body.piece.mass;
        }
        // Whether a body is pressing in this direction with enough weight behind it.
        let presses = |body: &Body, dir: Vec3, point: Vec3| {
            let mass = masses.get(&body.cluster).copied().unwrap_or(0.0);
            mass > SQUASHING_MASS && body.velocity_at(point).dot(dir) > SQUASHING_SPEED
        };
        // Each with the hardest hit on it, and how hard that was.
        let mut broken: Vec<(u32, Vec3, Vec3, f32)> = Vec::new();
        for contact in contacts {
            let a = &self.bodies[contact.a];
            let b = contact.b.map(|b| &self.bodies[b]);
            if a.is_stone() || b.is_some_and(Body::is_stone) {
                continue;
            }
            let speed = self.closing_speed(contact);
            let pressed = presses(a, -contact.normal, contact.point)
                || b.is_some_and(|b| presses(b, contact.normal, contact.point));
            for scoop in [Some(a), b].into_iter().flatten().filter(|b| b.is_scoop()) {
                let holds = speed < CRACK_SPEED * scoop.hardness_as(Substance::Concrete);
                if holds && !(pressed && speed > SQUASHING_SPEED) {
                    continue;
                }
                match broken.iter_mut().find(|(id, ..)| *id == scoop.id) {
                    Some(known) if known.3 >= speed => {}
                    Some(known) => *known = (scoop.id, contact.point, contact.normal, speed),
                    None => broken.push((scoop.id, contact.point, contact.normal, speed)),
                }
            }
        }
        for &(id, point, normal, _) in &broken {
            let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            if self.too_much_rubble() {
                // Only dust, to keep phones fast.
                self.effects.push(Effect::Crack {
                    tower: TOWER,
                    point,
                    normal,
                    reach: self.bodies[i].radius * 0.5,
                    chunks: chunks::count_for(4.0 * maths::powi(self.bodies[i].radius, 2)),
                });
                self.remove(id);
            } else {
                // It keeps going, except in the direction of the hit.
                let velocity = self.bodies[i].velocity.reject_from_normalized(normal);
                self.shatter(i, point, normal, velocity);
            }
        }
        !broken.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        solid::{Solid, tests::box_triangles},
        structure::tests::{run, shoot, skyscraper},
        trebuchet::Stone,
    };

    const DT: f32 = 1.0 / 60.0;

    /// One tower whose front face is at z = 6.
    fn world() -> World {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.0);
        world
    }

    /// Lobs a scoop, follows it until it sticks, and returns the highest point it reached.
    fn lob(world: &mut World, from: Vec3, dir: Vec3) -> f32 {
        let mut scoop = Scoop::lob(from, dir.normalize());
        let mut top = from.y;
        while !scoop.finished() {
            world.advance_scoop(&mut scoop, DT);
            top = top.max(scoop.position.y);
        }
        world.step(DT);
        top
    }

    fn scoops(world: &World) -> Vec<&Body> {
        world.bodies.iter().filter(|b| b.is_scoop()).collect()
    }

    #[test]
    fn a_scoop_is_a_round_ball_that_weighs_as_much_as_stone() {
        let piece = usual().piece();
        let volume = PI * 4.0 / 3.0 * maths::powi(RADIUS, 3);
        assert!((piece.mass / volume - 1.0).abs() < 0.05);
        let dir = Vec3::new(0.3, -0.7, 0.5).normalize();
        assert!((piece.distance(dir * 1.0)).abs() < 0.03);
    }

    #[test]
    fn small_and_big_scoops_stick_too() {
        for radius in [0.5, 3.0] {
            let mut world = world();
            let ball = Ball {
                radius,
                speed: 30.0,
                ..usual()
            };
            let mut scoop = Scoop::launch(ball, Vec3::new(0.0, 30.0, 20.0), Vec3::NEG_Z);
            while !scoop.finished() {
                world.advance_scoop(&mut scoop, DT);
            }
            run(&mut world, 1.0);
            let [scoop] = scoops(&world)[..] else {
                panic!("{radius}")
            };
            // Part of it is inside the front of the tower, at z = 6.
            let out = scoop.position.z - 6.0;
            assert!(out.abs() < radius && scoop.position.y > 20.0, "{out}");
        }
    }

    #[test]
    fn aimed_at_45_degrees_it_peaks_50_m_up() {
        let mut world = World::default();
        let top = lob(&mut world, Vec3::Y * 20.0, Vec3::new(0.0, 1.0, -1.0));
        assert!((top - 70.0).abs() < 0.5, "{top}");
        // It lands on the ground and stays there.
        run(&mut world, 1.0);
        let [scoop] = scoops(&world)[..] else {
            panic!()
        };
        assert!(scoop.anchored && scoop.asleep);
        let height = scoop.position.y;
        assert!((0.0..0.35).contains(&height), "{height}");
    }

    #[test]
    fn it_sinks_in_by_30_percent_and_stays() {
        let mut world = world();
        lob(&mut world, Vec3::new(1.0, 30.0, 20.0), Vec3::NEG_Z);
        let [scoop] = scoops(&world)[..] else {
            panic!()
        };
        // That is 27 cm from the centre of the ball to the wall.
        let out = scoop.position.z - 6.0;
        assert!((0.1..0.35).contains(&out), "{out}");
        assert_eq!(scoop.cluster, 0);
        let before = scoop.position;
        run(&mut world, 3.0);
        assert_eq!(scoops(&world)[0].position, before);
        assert!(
            world.bodies.iter().all(|b| b.asleep),
            "it shouldn't wake a tower"
        );
    }

    #[test]
    fn it_sticks_to_walls_and_the_ground_and_falls_once_shot_loose() {
        let mut world = world();
        lob(&mut world, Vec3::new(1.0, 30.0, 20.0), Vec3::NEG_Z);
        lob(&mut world, Vec3::new(9.0, 30.0, 20.0), Vec3::NEG_Z);
        let places = |world: &World| scoops(world).iter().map(|b| b.position).collect::<Vec<_>>();
        let before = places(&world);
        assert_eq!(before.len(), 2);
        run(&mut world, 3.0);
        assert_eq!(places(&world), before);
        // The one on the wall falls once it is shot loose.
        let at = before[0];
        shoot(&mut world, Vec3::new(40.0, at.y, 5.0), Vec3::NEG_X);
        run(&mut world, 6.0);
        assert!(
            world
                .bodies
                .iter()
                .all(|b| b.tower != TOWER || b.position.y < 5.0)
        );
    }

    #[test]
    fn grazing_a_corner_is_enough() {
        let mut world = world();
        lob(&mut world, Vec3::new(6.55, 30.0, 20.0), Vec3::NEG_Z);
        assert_eq!(scoops(&world)[0].cluster, 0);
        lob(&mut world, Vec3::new(8.0, 40.0, 20.0), Vec3::NEG_Z);
        assert!(scoops(&world)[1].founded, "a miss ends on the ground");
    }

    #[test]
    fn scoops_pile_up_on_each_other() {
        let mut world = world();
        for _ in 0..6 {
            lob(&mut world, Vec3::new(0.0, 30.0, 30.0), Vec3::NEG_Z);
        }
        let scoops = scoops(&world);
        assert_eq!(scoops.len(), 6);
        assert!(scoops.iter().all(|b| b.cluster == 0));
        let outermost = scoops.iter().map(|b| b.position.z).fold(0.0, f32::max);
        assert!(outermost > 10.0, "{outermost}");
    }

    #[test]
    fn a_pile_falls_when_its_hold_is_shot_away() {
        let mut world = world();
        for _ in 0..3 {
            lob(&mut world, Vec3::new(0.0, 30.0, 30.0), Vec3::NEG_Z);
        }
        // Past the outer scoops, through the innermost one and the wall behind it.
        let y = scoops(&world)
            .iter()
            .map(|b| b.position.y)
            .fold(0.0, f32::max);
        shoot(&mut world, Vec3::new(40.0, y, 5.0), Vec3::NEG_X);
        run(&mut world, 6.0);
        // Some break when they land.
        let fallen: Vec<&Body> = scoops(&world).into_iter().chain(bits(&world)).collect();
        assert!(!fallen.is_empty());
        for body in fallen {
            assert!(body.position.y < 5.0, "still up at {}", body.position);
            assert!(body.position.y > -1.1, "sank to {}", body.position);
        }
    }

    #[test]
    fn scoops_go_along_with_a_falling_tower_and_do_not_hold_it_up() {
        let mut world = world();
        // One touches both the ground and the tower.
        lob(
            &mut world,
            Vec3::new(0.0, 1.5, 20.0),
            Vec3::new(0.0, 0.02, -1.0),
        );
        lob(&mut world, Vec3::new(0.0, 50.0, 20.0), Vec3::NEG_Z);
        for x in [-6.0, -1.5, 2.5] {
            shoot(&mut world, Vec3::new(x, 15.0, 80.0), Vec3::NEG_Z);
        }
        world.step(DT);
        let high = scoops(&world).into_iter().find(|b| b.position.y > 40.0);
        let id = high.unwrap().cluster;
        let top = world.bodies.iter().find(|b| b.id == id).unwrap();
        assert!(!top.is_scoop() && top.position.y > 20.0);
        run(&mut world, 20.0);
        let height = world
            .bodies
            .iter()
            .map(|b| b.bounds().1.y)
            .fold(0.0, f32::max);
        assert!(height < 35.0, "still {height} m tall");
    }

    #[test]
    fn it_sticks_to_buildings_and_to_what_cannot_be_destroyed() {
        let mut world = skyscraper();
        let count = world.bodies.len();
        lob(&mut world, Vec3::new(3.0, 60.0, 90.0), Vec3::NEG_Z);
        run(&mut world, 1.0);
        assert_eq!(world.bodies.len(), count + 1);
        assert!(scoops(&world)[0].anchored);
        assert!(world.bodies.iter().all(|b| b.anchored));

        let mut world = World::default();
        let wall = box_triangles(Vec3::new(-9.0, 0.0, 0.0), Vec3::new(9.0, 60.0, 5.0));
        world.solids.push(Solid::from_triangles(&wall).unwrap());
        lob(&mut world, Vec3::new(0.0, 30.0, 20.0), Vec3::NEG_Z);
        run(&mut world, 1.0);
        assert!(scoops(&world)[0].anchored && scoops(&world)[0].position.y > 25.0);
    }

    /// What is left of broken scoops.
    fn bits(world: &World) -> Vec<&Body> {
        let is_bit = |b: &&Body| b.tower == TOWER && !b.is_scoop();
        world.bodies.iter().filter(is_bit).collect()
    }

    #[test]
    fn a_trebuchet_stone_breaks_a_scoop_into_pieces() {
        // Stuck to a tower, to a wall of a building, and to the ground.
        let mut on_ground = World::default();
        on_ground.add_scoop(usual(), Vec3::new(0.0, 0.3, 0.0), Vec3::ZERO);
        let mut on_tower = world();
        lob(&mut on_tower, Vec3::new(0.0, 30.0, 20.0), Vec3::NEG_Z);
        let mut on_building = skyscraper();
        lob(&mut on_building, Vec3::new(3.0, 60.0, 90.0), Vec3::NEG_Z);
        for mut world in [on_ground, on_tower, on_building] {
            run(&mut world, 0.5);
            let at = scoops(&world)[0].position;
            // Up to 40% of it was stuck in something. Small splinters are only dust.
            let volume = 0.6 * scoops(&world)[0].piece.mass;
            let from = at + Vec3::new(0.0, 2.0, 25.0);
            let mut stone = Stone::lob(from, (at + Vec3::Y * 2.4 - from).normalize());
            while !stone.finished() {
                world.advance_stone(&mut stone, DT);
            }
            assert!(scoops(&world).is_empty());
            let pieces = bits(&world);
            assert!((2..=5).contains(&pieces.len()), "{} pieces", pieces.len());
            let left: f32 = pieces.iter().map(|b| b.piece.mass).sum();
            assert!(left > 0.6 * volume, "{left} of {volume}");
            // What it was stuck to is none the worse for it.
            let others = world.bodies.iter().filter(|b| b.tower != TOWER);
            assert!(others.filter(|b| !b.is_stone()).all(|b| b.version == 0));
            // They come loose and end up lying somewhere, where the small ones fade.
            run(&mut world, 12.0);
            for bit in bits(&world) {
                assert!(bit.position.y < 5.0, "still up at {}", bit.position);
                assert!(bit.position.y > -0.5, "sank to {}", bit.position);
            }
        }
    }

    #[test]
    fn a_stone_that_was_already_lying_there_breaks_nothing() {
        let mut world = World::default();
        world.add_scoop(usual(), Vec3::new(0.0, 0.3, 0.0), Vec3::ZERO);
        let mut stone = Stone::lob(Vec3::new(0.0, 1.5, 8.0), Vec3::NEG_Z);
        // Rolling, not flying.
        stone.velocity = Vec3::NEG_Z * 5.0;
        while !stone.finished() {
            world.advance_stone(&mut stone, DT);
        }
        run(&mut world, 5.0);
        assert_eq!(scoops(&world).len(), 1);
        assert!(bits(&world).is_empty());
    }

    #[test]
    fn what_a_scoop_is_made_of_decides_whether_and_how_it_breaks() {
        use crate::{
            behaviour::{Change, Nature},
            ready::Ready,
        };
        let drop = |name: &str, height: f32| {
            let now = Nature::of_scoops().with(&Change::swapped(Ready::named(name)));
            let mut world = World::default();
            let mut scoop = Scoop::launch(usual(), Vec3::new(0.0, height, 0.0), Vec3::ZERO);
            scoop.velocity = Vec3::ZERO;
            world.add_scoop(scoop.ball, scoop.position, scoop.velocity);
            world.treat_thrown(TOWER, &now);
            let (whole, mass) = (scoops(&world).len(), scoops(&world)[0].piece.mass);
            assert_eq!(whole, 1);
            run(&mut world, 4.0);
            (scoops(&world).len(), bits(&world).len(), mass)
        };
        let (stone, glass) = (drop("concrete", 12.0), drop("glass", 12.0));
        assert_eq!(stone.0, 0, "stone breaks");
        assert_eq!(glass.0, 0, "glass breaks");
        let iron = drop("iron", 12.0);
        assert_eq!((iron.0, iron.1), (1, 0), "iron doesn't");
        assert!(iron.2 > 2.5 * stone.2, "it is heavy");
        assert_eq!(drop("concrete", 3.0).0, 1);
        assert_eq!(drop("glass", 3.0).0, 0);
    }

    #[test]
    fn a_hard_landing_breaks_a_scoop_and_a_soft_one_does_not() {
        for (height, breaks) in [(3.0, false), (30.0, true)] {
            let mut world = World::default();
            // Nothing holds it.
            world.add_scoop(usual(), Vec3::Y * height, Vec3::ZERO);
            run(&mut world, 6.0);
            assert_eq!(scoops(&world).is_empty(), breaks, "from {height} m");
            assert_eq!(bits(&world).len() >= 2, breaks, "from {height} m");
        }
    }

    #[test]
    fn the_oldest_scoop_makes_room() {
        let mut world = World::default();
        for i in 0..MAX_SCOOPS + 5 {
            world.add_scoop(usual(), Vec3::new(i as f32 * 3.0, 0.2, 0.0), Vec3::ZERO);
        }
        assert_eq!(scoops(&world).len(), MAX_SCOOPS);
        assert!(world.bodies.iter().all(|b| b.id >= 5));
    }
}
