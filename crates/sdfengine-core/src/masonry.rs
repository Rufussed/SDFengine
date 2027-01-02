//! Dry-stacked walls of separate blocks, such as those of a castle. Objects are blocks if they have
//! `friction` of their own.
//!
//! Blocks that were never disturbed are *laid*: they stay where they are and cost nothing, but nothing
//! fuses them either. Each only rests on its neighbours, held by weight and friction.
//!
//! A heavy hit does three things, all in [`World::strike`]. It cracks the block that it lands on, along
//! two planes that cross on the line of the shot. The cracks end at the edges of the block. It hands its
//! momentum to whatever is right behind the hit. And what it pushes slides, until friction under the
//! weight above has used up that energy, or until it is out of the wall and falls.
//!
//! After every change, the forces between the blocks nearby are worked out (see [`Trial`]). Whatever they
//! can't hold up comes loose, and is an ordinary body from then on. Once that finds nothing more, all blocks
//! are checked together, because those nearby may have leaned on some further away.

use crate::{
    chunks,
    impact::sides,
    maths,
    physics::{Body, Contact, Effect, World, friction_between},
    piece::{Bounds, Piece},
    timing,
};
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::{PI, TAU};

const GRAVITY: f32 = 9.81;
/// Stands for the ground or a solid in a joint, in place of an id.
const FIXED: u32 = u32::MAX;
/// Two blocks touch if their sides are no further apart than this, or overlap by no more, in metres.
const FLAT: f32 = 0.15;
/// Distance between the spots at which a joint is checked for material, in metres.
const SPACING: f32 = 0.25;
/// What is set into a hole touches its sides from this distance, in metres.
const NOTCH: f32 = 0.08;
/// Points of a joint belong to the same side if the ways out there are this alike, as a cosine.
const SAME_SIDE: f32 = 0.9;
/// A direction is blocked if a neighbour lies that way, to at least this cosine.
const FACING: f32 = 0.5;

/// Hits slower than this don't crack a block...
const CRACK_SPEED: f32 = 10.0;
/// ...nor do they crack bits smaller than this, in cubic metres.
const LEAST_CRACKED: f32 = 1.5;
/// Cracks that are twice as big as usual get this far into the blocks around the one that is hit, in metres, three times
/// as big ones twice as far, and so on. But no more blocks than this crack at once, to keep phones fast.
const SPREADS: f32 = 2.0;
const MOST_IN_REACH: usize = 12;
/// How far from its nearest point to its middle such a block cracks. At the very edge, only a sliver would come off.
const CRACKS_INSIDE: f32 = 0.4;
/// How fast smaller bits jump out of the wall when they are hit, in metres per second.
const JUMP: f32 = 3.0;
/// The angle between the two cracks is at least this, in radians.
const LEAST_ANGLE: f32 = 0.2 * PI;
/// Rubble that hits the wall faster than this shoves it.
const SHOVE_SPEED: f32 = 4.0;
/// Anything that would slide less than this stays where it is, in metres.
const LEAST_SLIDE: f32 = 0.02;
/// Something falls out of the wall once less than this share of its joints still touch.
const LEAST_GRIP: f32 = 0.35;

/// How far to the side of a change blocks are checked, in metres.
const REACH: f32 = 13.0;
/// How often a trial goes over all joints, and how much of that is done in one step.
const ROUNDS: usize = 160;
const ROUNDS_PER_STEP: usize = 20;
/// The same for a trial of all the blocks there are. It has more to do, but nobody is waiting for it.
const ROUNDS_PER_STEP_OF_ALL: usize = 5;
/// While a lightsaber cuts all the time, the joints are only worked out again once in so many steps.
const BLADE_PAUSE: u32 = 20;
/// What still moves faster than this at the end isn't held, where 1 is free fall.
const HELD: f32 = 0.12;

/// Everything about the laid blocks that has to be remembered.
#[derive(Default)]
pub struct Masonry {
    joints: Vec<Joint>,
    /// Ids of blocks whose joints have to be worked out again.
    changed: Vec<u32>,
    /// Where the wall was changed since it was last checked.
    shaken: Vec<Vec3>,
    /// Whether anything was changed since all blocks were last checked together.
    is_unsure: bool,
    slides: Vec<Slide>,
    trial: Option<Trial>,
    /// Whether a lightsaber cut any since the joints were last worked out, and for how many steps those wait.
    is_sliced: bool,
    pause: u32,
}

impl Masonry {
    /// Takes note that a laid block has a new shape or place, or is gone.
    pub fn note_change(&mut self, id: u32, at: Vec3) {
        self.changed.push(id);
        self.shake(at);
    }

    /// Takes note that the last changes are the work of a lightsaber, so that there are more to come.
    pub fn note_blade(&mut self) {
        self.is_sliced = true;
    }

    /// Has the blocks around a place checked. That starts once any trial that is running for other places is
    /// done, or nothing would fall for as long as someone keeps shooting. One of all blocks is in no hurry,
    /// so it makes way and starts over later.
    fn shake(&mut self, at: Vec3) {
        self.shaken.push(at);
        self.is_unsure = true;
        self.trial.take_if(|trial| trial.is_of_all);
    }
}

/// Where two blocks touch, or a block and the ground.
struct Joint {
    ids: [u32; 2],
    /// Points from the second towards the first.
    normal: Vec3,
    /// The outermost points of it, in the world. Each stands for the same part of the joint.
    points: Vec<Vec3>,
    /// The force at each point: along the normal, and along two directions across it. The unit is the
    /// weight of a mass of 1.
    forces: Vec<Vec3>,
    /// Of the whole joint, in square metres.
    area: f32,
    friction: f32,
}

impl Joint {
    fn new(ids: [u32; 2], normal: Vec3, found: &[Vec3], area: f32, friction: f32) -> Self {
        let points = outermost(found, normal);
        let forces = vec![Vec3::ZERO; points.len()];
        Self {
            ids,
            normal,
            points,
            forces,
            area,
            friction,
        }
    }

    /// How hard its sides are pressed together.
    fn pressure(&self) -> f32 {
        self.forces.iter().map(|f| f.x.max(0.0)).sum::<f32>() / self.area
    }

    fn press(&mut self, pressure: f32) {
        let force = pressure * self.area / self.points.len() as f32;
        self.forces.fill(Vec3::X * force);
    }

    /// The way out of one of the two bodies, if it is one of them.
    fn out_of(&self, id: u32) -> Option<Vec3> {
        match self.ids {
            [a, _] if a == id => Some(-self.normal),
            [_, b] if b == id => Some(self.normal),
            _ => None,
        }
    }
}

/// A block, or a bit of one, on its way through the wall.
struct Slide {
    id: u32,
    dir: Vec3,
    speed: f32,
    /// How much friction slows it down, in metres per second squared, for as long as all of it grips.
    drag: f32,
    /// The area of its joints when it started.
    area: f32,
}

/// A heavy thing that hits a wall.
pub struct Strike {
    pub point: Vec3,
    pub dir: Vec3,
    pub mass: f32,
    pub speed: f32,
    pub radius: f32,
    /// How many times as big as usual its cracks are, to the side, up and along its way. Without that, it only shoves
    /// what it hits.
    pub cracks: Option<Vec3>,
}

/// Whether the blocks around a change still hold each other up. This solves for the forces at all their
/// joints: those push but never pull, and friction limits how much they hold sideways. It takes many
/// rounds, spread over several steps. Speeds are in units of what free fall gains, so they really are
/// accelerations. Blocks further away count as fixed. It has copies of all that it needs, so the wall can
/// change again in the meantime. That gets a trial of its own.
struct Trial {
    /// Whether it is about all blocks, and not only those around some changes.
    is_of_all: bool,
    blocks: Vec<Tried>,
    joints: Vec<TriedJoint>,
    rows: Vec<Row>,
    rounds: usize,
}

struct Tried {
    id: u32,
    position: Vec3,
    velocity: Vec3,
    spin: Vec3,
    inv_mass: f32,
    inv_inertia: Mat3,
    /// Distance from its middle to its furthest corner.
    radius: f32,
}

/// What a trial found out about a joint.
struct TriedJoint {
    ids: [u32; 2],
    /// Tells it from others between the same two blocks, and from those that they had before a change.
    points: Vec<Vec3>,
    forces: Vec<Vec3>,
}

/// One point of a joint.
struct Row {
    joint: usize,
    point: usize,
    blocks: [Option<usize>; 2],
    arms: [Vec3; 2],
    axes: [Vec3; 3],
    /// The mass that a push along each axis has to move.
    masses: Vec3,
    friction: f32,
}

impl Body {
    /// Whether it is a block, or a bit of one, that is still in its place in a wall.
    pub fn is_laid(&self) -> bool {
        self.anchored && self.friction.is_some()
    }
}

impl World {
    /// Works out the joints of freshly built walls, and lets go of what nothing holds up.
    pub fn lay_blocks(&mut self) {
        let laid = self.bodies.iter().filter(|b| b.is_laid());
        self.masonry.changed = laid.map(|b| b.id).collect();
        if self.masonry.changed.is_empty() {
            return;
        }
        self.renew_joints();
        self.guess_forces();
        self.masonry.is_unsure = true;
        while self.masonry.is_unsure {
            self.finish_trial();
        }
    }

    /// Assumes that each block passes on the weight above it evenly. That is nearly right in an
    /// undamaged wall, so the first trial has little left to do.
    fn guess_forces(&mut self) {
        let mut order: Vec<usize> = (0..self.bodies.len())
            .filter(|&i| self.bodies[i].is_laid())
            .collect();
        order.sort_by(|&a, &b| {
            let height = |i: usize| self.bodies[i].position.y;
            height(b).total_cmp(&height(a))
        });
        let mut load: crate::collections::HashMap<u32, f32> = Default::default();
        for i in order {
            let id = self.bodies[i].id;
            let total = load.get(&id).copied().unwrap_or(0.0) + self.bodies[i].piece.mass;
            let joints = &mut self.masonry.joints;
            let below = |j: &Joint| j.out_of(id).is_some_and(|out| out.y < -0.7);
            let area: f32 = joints.iter().filter(|j| below(j)).map(|j| j.area).sum();
            for joint in joints.iter_mut().filter(|j| below(j)) {
                joint.press(total / area);
                let other = joint.ids[(joint.ids[0] == id) as usize];
                *load.entry(other).or_default() += total * joint.area / area;
            }
        }
    }

    /// Moves what is sliding, and checks what was changed.
    pub fn step_masonry(&mut self, dt: f32) {
        let _time = timing::span("breaking: stone walls");
        self.masonry.pause = self.masonry.pause.saturating_sub(1);
        if self.masonry.pause == 0 {
            self.renew_joints();
            if std::mem::take(&mut self.masonry.is_sliced) {
                self.masonry.pause = BLADE_PAUSE;
            }
        }
        self.advance_slides(dt);
        self.go_on_with_trial();
    }

    /// Finds the joints of blocks that changed once more.
    fn renew_joints(&mut self) {
        let changed = std::mem::take(&mut self.masonry.changed);
        if changed.is_empty() {
            return;
        }
        let involved = |ids: &[u32; 2]| changed.iter().any(|id| ids.contains(id));
        let (old, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.masonry.joints)
            .into_iter()
            .partition(|j| involved(&j.ids));
        self.masonry.joints = kept;
        let laid: Vec<(&Body, Bounds)> = (self.bodies.iter().filter(|b| b.is_laid()))
            .map(|b| (b, b.bounds()))
            .collect();
        let mut fresh = Vec::new();
        for (n, &(a, (lo, hi))) in laid.iter().enumerate() {
            let is_new = changed.contains(&a.id);
            if is_new {
                fresh.extend(self.ground_joint(a));
            }
            for &(b, (other_lo, other_hi)) in &laid[n + 1..] {
                let apart = (lo - FLAT).cmpgt(other_hi).any() || (other_lo - FLAT).cmpgt(hi).any();
                if !apart && (is_new || changed.contains(&b.id)) {
                    fresh.extend(joints_between(a, b));
                }
            }
        }
        // Until the next trial, what still touches is pressed together as hard as before.
        for joint in &mut fresh {
            let near = |j: &&Joint| {
                let known = j.ids.iter().any(|id| joint.ids.contains(id));
                known && j.normal.dot(joint.normal).abs() > 0.9
            };
            let middle = joint.points[0];
            let distance = |j: &Joint| j.points[0].distance_squared(middle);
            let closest = old
                .iter()
                .filter(near)
                .min_by(|a, b| distance(a).total_cmp(&distance(b)));
            joint.press(closest.map_or(0.0, Joint::pressure));
        }
        self.masonry.joints.extend(fresh);
    }

    /// The joint between a block and whatever fixed thing it stands on.
    fn ground_joint(&self, body: &Body) -> Option<Joint> {
        let points: Vec<Vec3> = (body.piece.shell.iter())
            .map(|&p| body.to_world(p))
            .filter(|&p| {
                let on_solid = |s: &crate::solid::Solid| {
                    let (distance, normal) = s.surface(p);
                    distance.abs() < FLAT && normal.y > 0.7
                };
                (self.ground && p.y < FLAT) || self.solids.iter().any(on_solid)
            })
            .collect();
        if points.is_empty() {
            return None;
        }
        let (lo, hi) = extent(&points);
        let area = ((hi.x - lo.x) * (hi.z - lo.z)).max(SPACING * SPACING);
        let ids = [body.id, FIXED];
        Some(Joint::new(ids, Vec3::Y, &points, area, body.friction()))
    }

    /// Hits a wall. Returns how much momentum that took.
    pub fn strike(&mut self, strike: &Strike) -> f32 {
        let distance = |b: &Body| b.piece.distance(b.to_local(strike.point));
        let struck = (0..self.bodies.len())
            .filter(|&i| self.bodies[i].is_laid())
            .min_by(|&a, &b| distance(&self.bodies[a]).total_cmp(&distance(&self.bodies[b])));
        let Some(struck) = struck else {
            return 0.0;
        };
        if let Some(scale) = strike.cracks.filter(|_| strike.speed > CRACK_SPEED) {
            let around = self.in_reach(strike, scale, self.bodies[struck].id);
            let body = &self.bodies[struck];
            if body.piece.mass >= LEAST_CRACKED {
                self.crack_across(struck, strike.point, strike.dir);
            } else {
                // Too small to break again, so it jumps out, and what is behind it breaks instead.
                let bit = body.id;
                if let Some((next, point)) = self.next_behind(bit, strike) {
                    self.crack_across(next, point, strike.dir);
                }
                self.release(bit, strike.dir.with_y(0.0) * -JUMP);
            }
            for (id, point) in around {
                if let Some(index) = self.bodies.iter().position(|b| b.id == id && b.is_laid()) {
                    self.crack_across(index, point, strike.dir);
                }
            }
        }
        self.renew_joints();

        // What is right behind the hit takes the blow, each by how much of it is there.
        let mut touched = self.behind(strike);
        let total: f32 = touched.iter().map(|(_, share)| share).sum();
        if total <= 0.0 {
            return 0.0;
        }
        let mass: f32 = touched
            .iter()
            .filter_map(|(id, _)| self.laid(*id))
            .map(|b| b.piece.mass)
            .sum();
        // They go on together, as after any collision without a bounce.
        let passed = strike.mass * strike.speed * mass / (mass + strike.mass);
        // Always in the same order, whatever the bodies are.
        touched.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        for (id, share) in touched {
            self.shove(id, strike.dir * passed * share / total, strike.speed, 3);
        }
        self.masonry.shake(strike.point);
        passed
    }

    /// The blocks around the one that is hit which crack as well if the cracks are bigger than usual, the nearest first,
    /// and where each does.
    fn in_reach(&self, strike: &Strike, scale: Vec3, struck: u32) -> Vec<(u32, Vec3)> {
        let reach = (scale - 1.0).max(Vec3::ZERO) * SPREADS;
        if reach == Vec3::ZERO {
            return Vec::new();
        }
        let [side, up] = sides(strike.dir);
        let laid = self.bodies.iter();
        let laid = laid
            .filter(|b| b.is_laid() && b.id != struck)
            .filter(|b| !b.unbreakable && b.piece.mass >= LEAST_CRACKED);
        let mut found: Vec<(f32, u32, Vec3)> = laid
            .filter_map(|b| {
                let (middle, half) = (b.piece.box_centre(), b.piece.size() * 0.5);
                let nearest = (b.to_local(strike.point)).clamp(middle - half, middle + half);
                let away = b.to_world(nearest) - strike.point;
                let away = Vec3::new(away.dot(side), away.dot(up), away.dot(strike.dir));
                let share = (away / (reach + FLAT)).length();
                let inside = nearest.lerp(middle, CRACKS_INSIDE);
                (share < 1.0).then(|| (share, b.id, b.to_world(inside)))
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.truncate(MOST_IN_REACH);
        found.into_iter().map(|(_, id, at)| (id, at)).collect()
    }

    fn laid(&self, id: u32) -> Option<&Body> {
        self.bodies.iter().find(|b| b.id == id && b.is_laid())
    }

    /// The first thing behind a small bit that is big enough to crack, and where the line of the shot gets
    /// into it.
    fn next_behind(&self, bit: u32, strike: &Strike) -> Option<(usize, Vec3)> {
        (1..=12).find_map(|n| {
            let p = strike.point + strike.dir * (n as f32 * 0.2);
            let is_here = |b: &Body| {
                b.is_laid()
                    && b.id != bit
                    && b.piece.mass >= LEAST_CRACKED
                    && b.piece.distance(b.to_local(p)) < 0.0
            };
            Some((self.bodies.iter().position(is_here)?, p))
        })
    }

    /// The laid blocks in the way of a strike, and how much of each.
    fn behind(&self, strike: &Strike) -> Vec<(u32, f32)> {
        const DEPTHS: [f32; 3] = [0.2, 0.5, 0.8];
        let (u, v) = strike.dir.any_orthonormal_pair();
        let bounds: Vec<_> = (self.bodies.iter().filter(|b| b.is_laid()))
            .map(|b| (b, b.piece.size().length() * 0.5))
            .filter(|(b, size)| {
                b.position.distance(strike.point) < size * 2.0 + strike.radius + 1.0
            })
            .collect();
        let mut found: Vec<(u32, f32)> = Vec::new();
        for depth in DEPTHS {
            for ring in 0..4 {
                let radius = strike.radius * (ring as f32 + 0.5) / 4.0;
                let count = 4 * (2 * ring + 1);
                for n in 0..count {
                    let angle = (n as f32 + 0.5) / count as f32 * TAU;
                    let p = strike.point
                        + strike.dir * depth
                        + (u * maths::cos(angle) + v * maths::sin(angle)) * radius;
                    let here = |b: &Body| b.piece.distance(b.to_local(p)) < 0.0;
                    let Some((body, _)) = bounds.iter().find(|(b, _)| here(b)) else {
                        continue;
                    };
                    match found.iter_mut().find(|(id, _)| *id == body.id) {
                        Some((_, share)) => *share += 1.0,
                        None => found.push((body.id, 1.0)),
                    }
                }
            }
        }
        found
    }

    /// Cracks one block along two planes that cross on the line of the shot. The cracks are as rough as
    /// the block breaks, but the same all the way along that line, so that bits can slide out.
    fn crack_across(&mut self, index: usize, point: Vec3, dir: Vec3) {
        let old = self.bodies.swap_remove(index);
        let roll = random(old.id, old.version) * PI;
        let between = LEAST_ANGLE + random(old.id, old.version + 1000) * (PI - 2.0 * LEAST_ANGLE);
        let (u, v) = dir.any_orthonormal_pair();
        let back = old.rotation.inverse();
        let (at, grain) = (old.to_local(point), back * dir);
        // Dust from one of them is enough.
        self.effects.push(Effect::Crack {
            tower: old.tower,
            point,
            normal: u * maths::cos(roll) + v * maths::sin(roll),
            reach: old.piece.size().min_element() * 0.5,
            // Two planes with two sides each.
            chunks: chunks::count_for(4.0 * maths::powi(old.piece.size().min_element(), 2)),
        });
        let mut chunks = vec![(old.piece.clone(), Vec3::ZERO)];
        for angle in [roll, roll + between] {
            let normal = u * maths::cos(angle) + v * maths::sin(angle);
            let halve = |(piece, com): (Piece, Vec3)| {
                let halves = piece
                    .crack_along(at - com, back * normal, grain)
                    .into_iter();
                halves.map(move |(half, shift)| (half, com + shift))
            };
            chunks = chunks.into_iter().flat_map(halve).collect();
        }
        self.replace(old, chunks, &mut Vec::new());
    }

    /// Gives a laid block some momentum. It passes on what it can't use itself to `depth` more.
    fn shove(&mut self, id: u32, momentum: Vec3, most: f32, depth: u32) {
        let Some(body) = self.laid(id) else {
            return;
        };
        let mass = body.piece.mass;
        let joints = || {
            let joints = self.masonry.joints.iter();
            joints.filter_map(|j| Some((j, j.out_of(id)?)))
        };
        // Other bits of the same block may be able to get out of the way. Whole neighbours can't.
        let mut free = momentum;
        let mut onwards: Vec<(u32, Vec3)> = Vec::new();
        for (joint, out) in joints() {
            let into = free.dot(out);
            if out.dot(momentum.normalize_or_zero()) < FACING || into <= 0.0 {
                continue;
            }
            free -= out * into;
            let other = joint.ids[(joint.ids[0] == id) as usize];
            if self.laid(other).is_some_and(|b| b.tower == body.tower) {
                onwards.push((other, out * into));
            }
        }
        // Never up or down, as long as anything is above it.
        let covered = joints().any(|(_, out)| out.y > 0.7);
        if covered {
            free.y = 0.0;
        }
        let dir = free.normalize_or_zero();
        let gripping = || joints().filter(|(_, out)| out.dot(dir).abs() < FACING);
        let area: f32 = gripping().map(|(j, _)| j.area).sum();
        let grip: f32 = gripping()
            .map(|(j, _)| j.pressure() * j.area * j.friction)
            .sum();

        let speed = (free.length() / mass).min(most);
        if speed > 0.0 {
            let drag = grip * GRAVITY / mass;
            if !covered {
                // Nothing holds it down, so it is off.
                self.release(id, dir * speed);
            } else if speed * speed > 2.0 * drag * LEAST_SLIDE {
                self.start_slide(Slide {
                    id,
                    dir,
                    speed,
                    drag,
                    area,
                });
            }
        }
        if depth > 0 {
            for (other, momentum) in onwards {
                self.shove(other, momentum, most, depth - 1);
            }
        }
    }

    fn start_slide(&mut self, slide: Slide) {
        self.masonry.slides.retain(|s| s.id != slide.id);
        self.masonry.slides.push(slide);
    }

    /// Lets go of a laid block. From then on it is a body like any other.
    fn release(&mut self, id: u32, velocity: Vec3) {
        let Some(i) = self.bodies.iter().position(|b| b.id == id && b.is_laid()) else {
            return;
        };
        let body = &mut self.bodies[i];
        body.anchored = false;
        body.velocity = velocity;
        let (cluster, position, (lo, hi)) = (body.cluster, body.position, body.bounds());
        self.wake_cluster(cluster);
        self.wake_near(lo, hi);
        self.changed.push((lo, hi));
        self.masonry.slides.retain(|s| s.id != id);
        self.masonry.joints.retain(|j| !j.ids.contains(&id));
        self.masonry.shake(position);
    }

    fn advance_slides(&mut self, dt: f32) {
        for mut slide in std::mem::take(&mut self.masonry.slides) {
            let Some(body) = self.laid(slide.id) else {
                continue;
            };
            // What still touches it now.
            let (lo, hi) = body.bounds();
            let joints: Vec<Joint> = (self.bodies.iter())
                .filter(|b| b.is_laid() && b.id != slide.id)
                .filter(|b| {
                    let (other_lo, other_hi) = b.bounds();
                    (lo - FLAT).cmple(other_hi).all() && (other_lo - FLAT).cmple(hi).all()
                })
                .flat_map(|b| joints_between(body, b))
                .chain(self.ground_joint(body))
                .collect();
            let along = |j: &&Joint| j.normal.dot(slide.dir).abs() < FACING;
            let area: f32 = joints.iter().filter(along).map(|j| j.area).sum();
            let blocked = joints.iter().any(|j| -j.normal.dot(slide.dir) > FACING);
            let grip = (area / slide.area.max(1e-3)).min(1.0);
            let (id, position, cluster) = (slide.id, body.position, body.cluster);
            slide.speed -= slide.drag * grip * dt;
            if grip < LEAST_GRIP && slide.speed > 0.0 {
                self.release(id, slide.dir * slide.speed);
            } else if slide.speed <= 0.0 || blocked {
                self.masonry.note_change(id, position);
            } else {
                // Along with any ice cream on it.
                for body in self.bodies.iter_mut().filter(|b| b.cluster == cluster) {
                    body.position += slide.dir * slide.speed * dt;
                }
                self.wake_near(lo, hi);
                self.changed.push((lo, hi));
                self.masonry.slides.push(slide);
            }
        }
    }

    /// Lets rubble that slams into a wall shove it. Stones that bounced off the ground still crack it.
    /// Returns whether it cracked anything, which puts the contacts out of date.
    pub fn batter(&mut self, contacts: &[Contact]) -> bool {
        let _time = timing::span("breaking: stone walls");
        let mut strikes: Vec<(u32, u32, Strike)> = Vec::new();
        for contact in contacts {
            let Some(b) = contact.b else { continue };
            let (a, b) = (&self.bodies[contact.a], &self.bodies[b]);
            let (loose, wall, dir) = match (a.is_laid(), b.is_laid()) {
                (false, true) => (a, b, -contact.normal),
                (true, false) => (b, a, contact.normal),
                _ => continue,
            };
            let speed = self.closing_speed(contact);
            if speed < SHOVE_SPEED || dir.y.abs() > 0.8 {
                continue;
            }
            let is_stone = loose.is_stone();
            let strike = Strike {
                point: contact.point,
                dir: if is_stone {
                    loose.velocity.normalize_or(dir)
                } else {
                    dir
                },
                mass: loose.piece.mass,
                speed,
                radius: if is_stone { loose.radius } else { 0.5 },
                cracks: is_stone.then(|| loose.stone.unwrap_or_default().cracks),
            };
            let pair = |s: &&mut (u32, u32, Strike)| (s.0, s.1) == (loose.id, wall.id);
            match strikes.iter_mut().find(pair) {
                Some(known) if known.2.speed >= speed => {}
                Some(known) => known.2 = strike,
                None => strikes.push((loose.id, wall.id, strike)),
            }
        }
        for (_, _, strike) in &strikes {
            self.strike(strike);
        }
        strikes.iter().any(|(_, _, strike)| strike.cracks.is_some())
    }

    /// Goes on with the running trial for one step, or starts one if anything changed.
    fn go_on_with_trial(&mut self) {
        let Some(mut trial) = self.take_trial() else {
            return;
        };
        let rounds = if trial.is_of_all {
            ROUNDS_PER_STEP_OF_ALL
        } else {
            ROUNDS_PER_STEP
        };
        trial.go_round(rounds);
        if trial.rounds < ROUNDS {
            self.masonry.trial = Some(trial);
        } else {
            self.let_go(trial);
        }
    }

    /// Does all that is left of the running trial, or of the next one, at once.
    fn finish_trial(&mut self) {
        if let Some(mut trial) = self.take_trial() {
            let rounds = ROUNDS - trial.rounds;
            trial.go_round(rounds);
            self.let_go(trial);
        }
    }

    /// Lets go of whatever isn't held at the end of a trial.
    fn let_go(&mut self, trial: Trial) {
        // The next one starts from these forces.
        let mut found: crate::collections::HashMap<[u32; 2], Vec<TriedJoint>> = Default::default();
        for joint in trial.joints {
            found.entry(joint.ids).or_default().push(joint);
        }
        for joint in &mut self.masonry.joints {
            let tried = found.get(&joint.ids).into_iter().flatten();
            if let Some(same) = tried.into_iter().find(|t| t.points == joint.points) {
                joint.forces.clone_from(&same.forces);
            }
        }
        for block in trial.blocks {
            if block.velocity.length() + block.spin.length() * block.radius > HELD {
                self.release(block.id, Vec3::ZERO);
            }
        }
    }

    /// The running trial, or a new one if there is anything to check: first the blocks around changes, and
    /// then all of them.
    fn take_trial(&mut self) -> Option<Trial> {
        if let Some(trial) = self.masonry.trial.take() {
            return Some(trial);
        }
        if self.masonry.pause > 0 && !self.masonry.changed.is_empty() {
            // The joints aren't up to date.
            return None;
        }
        let shaken = std::mem::take(&mut self.masonry.shaken);
        if shaken.is_empty() && !std::mem::take(&mut self.masonry.is_unsure) {
            return None;
        }
        Some(self.start_trial(shaken))
    }

    /// Starts to check the blocks around these places, or all of them if there are none.
    fn start_trial(&self, shaken: Vec<Vec3>) -> Trial {
        let blocks: Vec<Tried> = (self.bodies.iter())
            .filter(|b| b.is_laid())
            .filter(|b| {
                let beside = |p: &Vec3| (b.position - p).with_y(0.0).length() < REACH;
                shaken.is_empty() || shaken.iter().any(beside)
            })
            .map(|b| {
                let turn = Mat3::from_quat(b.rotation);
                Tried {
                    id: b.id,
                    position: b.position,
                    velocity: Vec3::NEG_Y,
                    spin: Vec3::ZERO,
                    inv_mass: 1.0 / b.piece.mass,
                    inv_inertia: turn * b.piece.inv_inertia * turn.transpose(),
                    radius: b.piece.size().length() * 0.5,
                }
            })
            .collect();
        let index: crate::collections::HashMap<u32, usize> =
            blocks.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        let mut trial = Trial {
            is_of_all: shaken.is_empty(),
            blocks,
            joints: Vec::new(),
            rows: Vec::new(),
            rounds: 0,
        };
        for j in &self.masonry.joints {
            let sides = j.ids.map(|id| index.get(&id).copied());
            if sides != [None, None] {
                trial.add_joint(j, sides);
            }
        }
        trial
    }
}

impl Trial {
    fn add_joint(&mut self, j: &Joint, blocks: [Option<usize>; 2]) {
        let joint = self.joints.len();
        let (u, v) = j.normal.any_orthonormal_pair();
        let axes = [j.normal, u, v];
        for (point, (&at, &force)) in j.points.iter().zip(&j.forces).enumerate() {
            let arms = blocks.map(|b| b.map_or(Vec3::ZERO, |b| at - self.blocks[b].position));
            let masses = axes.map(|axis| {
                let give = |side: usize| {
                    let block = &self.blocks[blocks[side]?];
                    let lever = arms[side].cross(axis);
                    Some(block.inv_mass + lever.dot(block.inv_inertia * lever))
                };
                1.0 / (give(0).unwrap_or(0.0) + give(1).unwrap_or(0.0))
            });
            let row = Row {
                joint,
                point,
                blocks,
                arms,
                axes,
                masses: masses.into(),
                friction: j.friction,
            };
            // Start from the forces of the last time.
            row.push(&mut self.blocks, force);
            self.rows.push(row);
        }
        self.joints.push(TriedJoint {
            ids: j.ids,
            points: j.points.clone(),
            forces: j.forces.clone(),
        });
    }

    /// Corrects the force at every point, forwards and then backwards, this many times.
    fn go_round(&mut self, rounds: usize) {
        let Self {
            blocks,
            rows,
            joints,
            ..
        } = self;
        for _ in 0..rounds {
            for row in rows.iter() {
                row.solve(blocks, &mut joints[row.joint].forces[row.point]);
            }
            for row in rows.iter().rev() {
                row.solve(blocks, &mut joints[row.joint].forces[row.point]);
            }
        }
        self.rounds += rounds;
    }
}

impl Row {
    fn push(&self, blocks: &mut [Tried], force: Vec3) {
        let force = self.axes[0] * force.x + self.axes[1] * force.y + self.axes[2] * force.z;
        for (side, sign) in [(0, 1.0), (1, -1.0)] {
            if let Some(b) = self.blocks[side] {
                let block = &mut blocks[b];
                block.velocity += force * sign * block.inv_mass;
                block.spin += block.inv_inertia * self.arms[side].cross(force * sign);
            }
        }
    }

    fn solve(&self, blocks: &mut [Tried], force: &mut Vec3) {
        let speed = |side: usize| {
            self.blocks[side].map_or(Vec3::ZERO, |b| {
                blocks[b].velocity + blocks[b].spin.cross(self.arms[side])
            })
        };
        let apart = speed(0) - speed(1);
        let wanted = *force - Vec3::from(self.axes.map(|axis| apart.dot(axis))) * self.masses;
        // Pushes as hard as it has to, but never pulls.
        let normal = wanted.x.max(0.0);
        let limit = self.friction * normal;
        let across = wanted.with_x(0.0).clamp_length_max(limit);
        let new = across.with_x(normal);
        self.push(blocks, new - *force);
        *force = new;
    }
}

fn extent(points: &[Vec3]) -> Bounds {
    let first = (points[0], points[0]);
    points
        .iter()
        .fold(first, |(lo, hi), &p| (lo.min(p), hi.max(p)))
}

/// Up to four points that are furthest out in a joint.
fn outermost(points: &[Vec3], normal: Vec3) -> Vec<Vec3> {
    let (u, v) = if normal.y.abs() > 0.7 {
        (Vec3::X, Vec3::Z)
    } else {
        (normal.cross(Vec3::Y).normalize(), Vec3::Y)
    };
    let mut found: Vec<Vec3> = Vec::with_capacity(4);
    for corner in [u + v, u - v, -u + v, -u - v] {
        let far = |p: &&Vec3, q: &&Vec3| p.dot(corner).total_cmp(&q.dot(corner));
        if let Some(&p) = points.iter().max_by(far)
            && !found.contains(&p)
        {
            found.push(p);
        }
    }
    found
}

fn joints_between(a: &Body, b: &Body) -> Vec<Joint> {
    // Bits of the same block meet at a crack. If they don't, they may still be segments of a long one.
    let cracked = (a.tower == b.tower).then(|| crack_joint(a, b)).flatten();
    if let Some(joint) = cracked.or_else(|| face_joint(a, b)) {
        return vec![joint];
    }
    if a.tower != b.tower && (a.has_opening || b.has_opening) {
        return notch_joints(a, b);
    }
    Vec::new()
}

/// Joins things with sides that touch in other ways than along those of their boxes: something that is set
/// into a block, such as a window, or the wedge-shaped blocks of a round tower. There is one joint for each
/// way that those sides face.
fn notch_joints(a: &Body, b: &Body) -> Vec<Joint> {
    // The points of the shells keep to the corners, which are cut off on many blocks. So those of meshes
    // are looked at more closely.
    let is_mesh = a.piece.skin.is_some() || b.piece.skin.is_some();
    if is_mesh {
        let share = |body: &Body| 0.5 * maths::powi(body.piece.cell, 2);
        return sides_that_touch(a, b, share, |piece, near| {
            piece.surface_points(near).collect()
        });
    }
    // As in `crack_joint`.
    let share = |_: &Body| 0.5 * maths::powi(a.piece.shell_spacing(), 2);
    sides_that_touch(a, b, share, |piece, _| piece.shell.to_vec())
}

/// `share` is the part of a joint that each point on the side of a body stands for, in square metres. Both
/// sides have some, so it is half of the space between them.
fn sides_that_touch(
    a: &Body,
    b: &Body,
    share: impl Fn(&Body) -> f32,
    points_of: impl Fn(&Piece, Bounds) -> Vec<Vec3>,
) -> Vec<Joint> {
    // Sides that face about the same way, by the sum of the ways out of the second body.
    let mut sides: Vec<(Vec3, Vec<Vec3>, f32)> = Vec::new();
    for (one, other, sign) in [(a, b, 1.0), (b, a, -1.0)] {
        let (middle, half) = (other.piece.box_centre(), other.piece.size() * 0.5 + NOTCH);
        // The box of the other one, as this one sees it.
        let reach = Mat3::from_quat(one.rotation.inverse() * other.rotation).abs() * half;
        let centre = one.to_local(other.to_world(middle));
        for p in points_of(&one.piece, (centre - reach, centre + reach)) {
            let p = one.to_world(p);
            let at = other.to_local(p);
            if (at - middle).abs().cmpgt(half).any() {
                continue;
            }
            if other.piece.distance(at).abs() < NOTCH {
                let rise = |axis: Vec3| {
                    let step = axis * NOTCH;
                    other.piece.distance(at + step) - other.piece.distance(at - step)
                };
                let rise = Vec3::new(rise(Vec3::X), rise(Vec3::Y), rise(Vec3::Z));
                // Not at an edge, where the way out could be anything.
                if rise.length() < 1.4 * NOTCH {
                    continue;
                }
                let out = other.rotation * rise.normalize() * sign;
                let alike = |(sum, ..): &&mut (Vec3, Vec<Vec3>, f32)| {
                    sum.normalize_or_zero().dot(out) > SAME_SIDE
                };
                match sides.iter_mut().find(alike) {
                    Some((sum, points, area)) => {
                        *sum += out;
                        *area += share(one);
                        points.push(p);
                    }
                    None => sides.push((out, vec![p], share(one))),
                }
            }
        }
    }
    let joint = |(sum, points, area): &(Vec3, Vec<Vec3>, f32)| {
        if points.len() < 3 {
            return None;
        }
        let (ids, friction) = ([a.id, b.id], friction_between(a, b));
        Some(Joint::new(ids, sum.normalize(), points, *area, friction))
    };
    sides.iter().filter_map(joint).collect()
}

/// Joins two blocks where their flat sides touch.
fn face_joint(a: &Body, b: &Body) -> Option<Joint> {
    // The part of a's box that b's box reaches, in a's own space.
    let turn: Quat = a.rotation.inverse() * b.rotation;
    let half = Mat3::from_quat(turn).abs() * (b.piece.size() * 0.5);
    let middle = a.to_local(b.to_world(b.piece.box_centre()));
    let lo = (middle - half).max(a.piece.min);
    let hi = (middle + half).min(a.piece.min + a.piece.size());
    let span = hi - lo;
    let thin = span.min_position();
    let (u, v) = ((thin + 1) % 3, (thin + 2) % 3);
    if span[thin].abs() > FLAT || span[u].min(span[v]) < 0.05 {
        return None;
    }
    let mut out = Vec3::ZERO;
    out[thin] = (middle - a.piece.box_centre())[thin].signum();
    let steps = [u, v].map(|axis| (span[axis] / SPACING).ceil() as u32);
    let mut points = Vec::new();
    for i in 0..steps[0] {
        for j in 0..steps[1] {
            let mut p = (lo + hi) * 0.5;
            p[u] = lo[u] + span[u] * (i as f32 + 0.5) / steps[0] as f32;
            p[v] = lo[v] + span[v] * (j as f32 + 0.5) / steps[1] as f32;
            let in_a = a.piece.distance(p - out * FLAT) < 0.0;
            if in_a && b.piece.distance(b.to_local(a.to_world(p + out * FLAT))) < 0.0 {
                points.push(a.to_world(p));
            }
        }
    }
    if points.is_empty() {
        return None;
    }
    let share = span[u] * span[v] / (steps[0] * steps[1]) as f32;
    let area = share * points.len() as f32;
    let friction = friction_between(a, b);
    let ids = [a.id, b.id];
    Some(Joint::new(ids, a.rotation * -out, &points, area, friction))
}

/// Joins two bits of a block along the crack between them.
fn crack_joint(a: &Body, b: &Body) -> Option<Joint> {
    let mut normal = Vec3::ZERO;
    let mut points = Vec::new();
    for (one, other, sign) in [(a, b, 1.0), (b, a, -1.0)] {
        for &p in one.piece.shell.iter() {
            let p = one.to_world(p);
            if let Some(out) = other.piece.touches_cut(other.to_local(p)) {
                normal += other.rotation * out * sign;
                points.push(p);
            }
        }
    }
    let count = points.len() as f32;
    if points.is_empty() || normal.length() < 0.3 * count {
        return None;
    }
    // Each point on either side stands for a square between the nodes that they were picked from.
    let area = count * 0.5 * maths::powi(a.piece.shell_spacing(), 2);
    let ids = [a.id, b.id];
    Some(Joint::new(
        ids,
        normal.normalize(),
        &points,
        area,
        friction_between(a, b),
    ))
}

/// A number from 0 to 1 that is different for every block, but the same whenever that is repeated.
fn random(id: u32, n: u32) -> f32 {
    let mut h = id.wrapping_mul(0x9E37_79B1) ^ n.wrapping_mul(0x85EB_CA77) ^ 0x27d4_eb2f;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bonds::Bonds,
        level::{BoxShape, Cut},
        structure::Block,
        substance::Substance,
        surface_style::SurfaceStyles,
        trebuchet::Stone,
    };
    use std::sync::Arc;

    const DT: f32 = 1.0 / 60.0;
    const SIZE: Vec3 = Vec3::new(4.0, 2.0, 2.0);
    const HIGH: usize = 8;

    /// A straight wall along x, 32 m long. Every other layer starts and ends with half a block.
    fn blocks(friction: f32) -> Vec<Block> {
        let block = |layer: usize, from: f32, to: f32| Block {
            shape: BoxShape {
                centre: Vec3::new((from + to) * 0.5, (layer as f32 + 0.5) * SIZE.y, 0.0),
                size: SIZE.with_x(to - from),
                rotation: Quat::IDENTITY,
                round: false,
            },
            mesh: None,
            keep_skin: false,
            opaque: true,
            substance: Substance::Concrete,
            density: None,
            style: SurfaceStyles::default(),
            hinge: None,
            unbreakable: false,
            attached_to: None,
            elastic: None,
            cell: 0.2,
            strength: None,
            crumble: None,
            flammable: 0.0,
            is_leafy: false,
            friction: Some(friction),
            surface_friction: None,
            imprint: None,
            bonds: Bonds::default(),
            inset: false,
        };
        let blocks = (0..HIGH)
            .flat_map(|layer| {
                let shift = (layer % 2) as f32 * SIZE.x * 0.5;
                let end = move |n: usize| (n as f32 * SIZE.x - shift).clamp(0.0, 32.0) - 16.0;
                (0..8 + layer % 2).map(move |n| block(layer, end(n), end(n + 1)))
            })
            .collect();
        blocks
    }

    fn wall(friction: f32) -> World {
        let mut world = World::default();
        world.build(&blocks(friction), &[]);
        world
    }

    /// Something in the wall, all the way through it.
    fn window(centre: Vec3, size: Vec3) -> Block {
        let mut window = blocks(0.0).swap_remove(0);
        window.shape.centre = centre;
        window.shape.size = size;
        window.substance = Substance::Glass;
        window.friction = None;
        window.inset = true;
        window
    }

    #[test]
    fn bigger_cracks_go_on_into_the_blocks_around() {
        let cracked = |cracks: Vec3| {
            let mut world = wall(0.6);
            let strike = Strike {
                point: Vec3::new(2.0, 9.0, 1.0),
                dir: Vec3::NEG_Z,
                mass: 8.0,
                speed: 40.0,
                radius: 1.0,
                cracks: Some(cracks),
            };
            let before = world.bodies.len();
            world.strike(&strike);
            world.bodies.len() - before
        };
        let usual = cracked(Vec3::ONE);
        assert!((2..=3).contains(&usual), "{usual}");
        let wide = cracked(Vec3::new(2.5, 1.0, 1.0));
        assert!(wide >= usual + 4, "{wide}");
        assert!(cracked(Vec3::splat(2.5)) > wide);
        assert_eq!(cracked(Vec3::splat(0.5)), usual);
    }

    #[test]
    fn a_hit_elsewhere_does_not_leave_blocks_hanging() {
        // One end of the wall loses its foot, and the other end is hit before that has been checked.
        let shoot = |world: &mut World, x: f32| {
            let mut shot = world.launch(Vec3::new(x, 2.0, 30.0), Vec3::NEG_Z, 3.0, 60.0);
            while !shot.finished() {
                world.advance_shot(&mut shot, 5.0);
            }
        };
        let mut world = wall(0.6);
        shoot(&mut world, -14.0);
        run(&mut world, 2.0 * DT);
        shoot(&mut world, 14.0);
        run(&mut world, 3.0);
        // So checking all of it once more finds nothing that isn't held.
        assert_eq!(count_unheld(&mut world), 0);
    }

    /// How many more laid blocks a fresh check of all of them lets go of.
    fn count_unheld(world: &mut World) -> usize {
        let laid = |world: &World| world.bodies.iter().filter(|b| b.is_laid()).count();
        let before = laid(world);
        world.masonry.is_unsure = true;
        while world.masonry.is_unsure {
            world.finish_trial();
        }
        before - laid(world)
    }

    #[test]
    fn blocks_fall_while_someone_keeps_shooting() {
        let mut world = wall(0.6);
        for n in 0..8 {
            let x = n as f32 * 4.0 - 14.0;
            let mut shot = world.launch(Vec3::new(x, 1.0, 30.0), Vec3::NEG_Z, 3.0, 60.0);
            while !shot.finished() {
                world.advance_shot(&mut shot, 5.0);
            }
        }
        // Hits come faster than a check takes.
        for _ in 0..90 {
            world.masonry.shake(Vec3::new(-15.0, 15.0, 0.0));
            run(&mut world, 4.0 * DT);
        }
        let hangs = |b: &Body| b.is_laid() && b.position.y > 4.0;
        assert!(!world.bodies.iter().any(hangs));
    }

    #[test]
    fn a_window_takes_its_place_in_the_wall() {
        // One that notches blocks above, below and beside it, and one that cuts a block in two.
        for (at, size) in [
            (Vec3::new(0.0, 7.0, 0.0), Vec3::new(1.6, 3.0, 2.0)),
            (Vec3::new(0.0, 7.0, 0.0), Vec3::new(1.2, 2.0, 0.4)),
        ] {
            let mut all = blocks(0.6);
            all.push(window(at, size));
            let mut world = World::default();
            world.build(&all, &[]);
            let pane = all.len() as u32 - 1;
            let mass: f32 = world.bodies.iter().map(|b| b.piece.mass).sum();
            let mass_of = |i| {
                let of = world.bodies.iter().filter(|b| b.tower == i);
                of.map(|b| b.piece.mass).sum::<f32>()
            };
            let expected = 32.0 * 16.0 * 2.0 - size.element_product() + mass_of(pane);
            // Counted in whole nodes, which is only roughly right.
            assert!((mass - expected).abs() < 4.0, "{mass} not {expected}");
            run(&mut world, 3.0);
            assert!(world.bodies.iter().all(Body::is_laid));
        }
    }

    #[test]
    fn a_hole_can_leave_two_pieces_of_a_block() {
        let shape = window(Vec3::new(0.0, 7.0, 0.0), Vec3::new(1.2, 2.0, 3.0)).shape;
        let mut world = World::default();
        world.build(&blocks(0.6), &[Cut { shape, mesh: None }]);
        assert_eq!(world.bodies.len(), 8 * HIGH + HIGH / 2 + 1);
        run(&mut world, 3.0);
        assert!(world.bodies.iter().all(Body::is_laid));
        // And one that is too wide for the blocks over it.
        let wide = BoxShape {
            size: Vec3::new(12.0, 2.0, 3.0),
            ..shape
        };
        let mut world = World::default();
        let cut = Cut {
            shape: wide,
            mesh: None,
        };
        world.build(&blocks(0.6), &[cut]);
        // Three blocks are gone altogether.
        assert_eq!(world.bodies.len(), 8 * HIGH + HIGH / 2 - 3);
        assert!(!world.bodies.iter().all(Body::is_laid));
    }

    fn run(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            world.step(DT);
        }
    }

    /// Throws a stone straight at a spot on the wall, from close by.
    fn hit(world: &mut World, x: f32, y: f32) {
        let mut stone = Stone::lob(Vec3::new(x, y, 8.0), Vec3::NEG_Z);
        while !stone.finished() {
            world.advance_stone(&mut stone, DT);
        }
        run(world, 3.0);
    }

    fn loose(world: &World) -> f32 {
        let blocks = world.bodies.iter().filter(|b| !b.is_stone());
        blocks.filter(|b| !b.is_laid()).map(|b| b.piece.mass).sum()
    }

    #[test]
    fn a_wall_stands_until_it_is_hit() {
        let mut world = wall(0.6);
        assert_eq!(world.bodies.len(), 8 * HIGH + HIGH / 2);
        run(&mut world, 2.0);
        assert!(world.bodies.iter().all(Body::is_laid));
        // The weight above ends up on the ground.
        let ground = world.masonry.joints.iter().filter(|j| j.ids[1] == FIXED);
        let force: f32 = ground.flat_map(|j| &j.forces).map(|f| f.x).sum();
        let weight: f32 = world.bodies.iter().map(|b| b.piece.mass).sum();
        assert!((force / weight - 1.0).abs() < 0.02, "{force} of {weight}");
    }

    #[test]
    fn a_hit_cracks_only_the_block_it_lands_on_into_wedges() {
        let mut world = wall(0.6);
        // Splinters would fade before they are counted.
        world.fade_rule = crate::fade::FadeRule::under(0.0);
        hit(&mut world, 0.2, 7.0);
        let broken: Vec<&Body> = world.bodies.iter().filter(|b| b.version > 0).collect();
        // Up to four wedges. The stone follows them out, and may break some of them again.
        assert!((2..=8).contains(&broken.len()), "{} bits", broken.len());
        assert!(broken.iter().all(|b| b.tower == broken[0].tower));
        let volume: f32 = broken.iter().map(|b| b.piece.mass).sum();
        assert!((volume - 16.0).abs() < 1.0, "{volume} m3 left");
    }

    #[test]
    fn the_weight_above_holds_a_block_in_place() {
        // A block in the top layer flies off at once. Further down it takes longer.
        let mut world = wall(0.6);
        hit(&mut world, 0.2, 15.0);
        assert!(loose(&world) > 10.0, "{}", loose(&world));
        let mut world = wall(0.6);
        hit(&mut world, 0.2, 3.0);
        assert!(loose(&world) < 10.0, "{}", loose(&world));
    }

    #[test]
    fn friction_can_be_tuned() {
        let after = |friction| {
            let mut world = wall(friction);
            for _ in 0..3 {
                hit(&mut world, 0.2, 5.0);
            }
            loose(&world)
        };
        let (slippery, rough) = (after(0.1), after(1.5));
        assert!(slippery > rough + 5.0, "{slippery} and {rough}");
    }

    #[test]
    fn momentum_goes_from_the_stone_into_the_wall() {
        let mut world = wall(0.0);
        let mut stone = Stone::lob(Vec3::new(0.2, 15.0, 4.0), Vec3::NEG_Z);
        let before = crate::trebuchet::usual().piece().mass * crate::balls::lob_speed();
        while !stone.finished() {
            world.advance_stone(&mut stone, DT);
        }
        let of = |b: &Body| -b.velocity.z * b.piece.mass;
        let moving: f32 = world.bodies.iter().map(of).sum();
        // What slides isn't a moving body yet.
        let slides = world.masonry.slides.iter();
        let sliding: f32 = slides
            .map(|s| -s.dir.z * s.speed * world.laid(s.id).unwrap().piece.mass)
            .sum();
        let after = moving + sliding;
        assert!((after / before - 1.0).abs() < 0.05, "{before} to {after}");
    }

    /// Round towers of wedge-shaped blocks, floors on ledges, doorways, a pointed arch, and doors.
    #[test]
    fn the_castle_of_the_ninth_scene_stands_and_stones_open_its_doors() {
        let bytes = include_bytes!("../tests/data/castle.glb");
        let mut level = crate::level::Level::from_glb(bytes).unwrap();
        assert!(level.problems.is_empty(), "{:?}", level.problems);
        // They would be white if the file had lost them.
        assert!(level.carvables.iter().all(|c| c.color.max_element() < 0.6));
        let mut world = World::from_level(&mut level);
        // Copies of a block share its grid, whichever way they are turned.
        let grids = world.bodies.iter().map(|b| Arc::as_ptr(&b.piece.grid));
        let grids: crate::collections::HashSet<_> = grids.collect();
        assert!(grids.len() * 5 < world.bodies.len(), "{}", grids.len());
        run(&mut world, 2.0);
        let is_door = |b: &&Body| b.unbreakable;
        assert!(world.bodies.iter().all(|b| b.is_laid() != is_door(&b)));
        let doors: Vec<u32> = world.bodies.iter().filter(is_door).map(|b| b.id).collect();
        assert_eq!(doors.len(), 2);
        // The blocks of a tower wedge each other in.
        let turned = |j: &&Joint| {
            let side = j.normal.abs();
            j.normal.y.abs() < 0.1 && side.max_element() < 0.95
        };
        let count = world.masonry.joints.iter().filter(turned).count();
        assert!(count > 200, "{count}");

        // How far each is open, in degrees.
        let open = |world: &World| -> Vec<f32> {
            let doors = doors
                .iter()
                .map(|id| world.bodies.iter().find(|b| b.id == *id).unwrap());
            let turned = |b: &Body| maths::acos((b.rotation * Vec3::Z).z).to_degrees();
            doors.map(turned).collect()
        };
        let hit = |world: &mut World| {
            let mut stone = Stone::lob(Vec3::new(0.0, 4.0, 26.0), Vec3::NEG_Z);
            while !stone.finished() {
                world.advance_stone(&mut stone, DT);
            }
            run(world, 2.0);
        };
        hit(&mut world);
        let first = open(&world);
        assert!(first.iter().all(|a| (2.0..35.0).contains(a)), "{first:?}");
        for _ in 0..7 {
            hit(&mut world);
        }
        let last = open(&world);
        assert!(last.iter().all(|a| (45.0..115.0).contains(a)), "{last:?}");
        // Nothing else gets through them either.
        let mut shot = world.launch(Vec3::new(0.0, 4.0, 60.0), Vec3::NEG_Z, 3.0, 100.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
        assert!(world.bodies.iter().filter(is_door).all(|b| b.version == 0));
    }

    #[test]
    fn a_wall_without_its_foot_comes_down() {
        let mut world = wall(0.6);
        for n in 0..9 {
            let from = Vec3::new(n as f32 * 4.0 - 16.0, 1.0, 40.0);
            let mut shot = world.launch(from, Vec3::NEG_Z, 3.0, 100.0);
            while !shot.finished() {
                world.advance_shot(&mut shot, 5.0);
            }
        }
        run(&mut world, 8.0);
        let laid = world.bodies.iter().filter(|b| b.is_laid());
        let highest = laid.map(|b| b.position.y).fold(0.0, f32::max);
        assert!(highest < 6.0, "still up at {highest}");
    }
}
