//! What the hands of the one who walks hold on to, and how they push and pull that.
//!
//! Each hand looks for the closest surface in front of its own shoulder, as far as the arm reaches, and stays on that place
//! of it, also while it moves. The palm lies flat on it, or only the finger tips touch what is too far away for that.
//! `heave.rs` says how the body leans, and `arms.rs` where the elbows go. The force is level, whatever the surface is like.

use crate::{
    arms::{BONE, back_of_hand},
    ragdoll::{HAND_HALF, PALM},
    strides::ease,
};
use glam::{Quat, Vec3};
use sdfengine_core::rapier::rapier3d::prelude::*;
use sdfengine_core::{
    physics::Body,
    rapier::{BODY, Engine, push::Strength},
};

/// How many times as hard as they push by walking into something, unless something else is asked for.
pub const SHOVES: f32 = 10.0;
/// How fast somebody gets on at most who pushes, and who pulls, and how fast they step on the spot if it doesn't move, in
/// metres a second.
const FASTEST: [f32; 2] = [2.5, 1.5];
const STRAINS: f32 = 1.3;
/// Only what goes at least this much towards the hold or away from it pushes or pulls, as a share of full speed.
const LEAST: f32 = 0.25;
/// From the shoulder to what the hand is on, in metres: to push, and to pull. The body keeps that distance, and makes up for
/// this share of what is missing in a second. What is low has to be closer, but this far away at least, so that there is room
/// for the legs.
const KEEPS: [f32; 2] = [0.5, 0.57];
const LEAST_KEEPS: [f32; 2] = [0.2, 0.58];
const MAKES_UP: f32 = 6.0;
/// From the wrist to the finger tips, and how far that gets from the shoulder, in metres.
const TIPS: f32 = PALM + HAND_HALF + 0.04;
pub(crate) const REACH: f32 = 2.0 * BONE + TIPS - 0.02;
/// What a hand is on already can be this much further away until it lets go, in metres.
const SLACK: f32 = 0.05;
/// A wrist and the middle of a palm that lies flat are this far from the surface, in metres.
const WRIST_OFF: f32 = 0.06;
const PALM_OFF: f32 = 0.035;
/// Between these distances from the shoulder to the wrist, in metres, the palm lifts off until only the finger tips touch.
const LIFTS: [f32; 2] = [0.58, 0.63];
/// How long a hand takes to get there or back, in seconds.
const TAKES: f32 = 0.18;
/// Where a hand looks, as angles to each side, up and down from straight ahead, in radians, and how far apart those are. Then it
/// looks more closely around the best one, so many times.
const ASIDE: i32 = 3;
const UP: i32 = 2;
const DOWN: i32 = 4;
const APART: f32 = 0.3;
const CLOSER: usize = 4;
/// Somebody stoops for what is lower than their shoulders by more than this, in metres, and all the way for this much more.
const LOW: f32 = 0.25;
const LOWER: f32 = 0.3;
/// A surface has to face them by so much, and not be the top of something: the parts of its normal towards them and up.
const FACES: f32 = 0.3;
const STEEP: f32 = 0.7;
/// A hand keeps this far from an edge above it, and from the other hand, in metres.
const FROM_EDGE: f32 = 0.07;
const FROM_OTHER: f32 = 0.1;

/// Things this close to each other touch, in metres, and at most so many that touch each other are kept awake.
const TOUCHES: f32 = 0.05;
const MOST_STIRRED: usize = 40;

/// A place on a surface.
#[derive(Clone, Copy)]
struct Grip {
    /// The body that it is on, its version, and the place and the way out as that sees it. Without one it can't move.
    on: Option<(u32, u32, Vec3, Vec3)>,
    at: Vec3,
    out: Vec3,
    /// How fast it goes.
    velocity: Vec3,
}

#[derive(Clone, Copy, Default)]
struct Hand {
    grip: Option<Grip>,
    /// Where it was last, and how far it is on its way there, from 0 to 1.
    last: Option<Grip>,
    share: f32,
}

/// How a hand lies on something.
pub(crate) struct Laid {
    pub wrist: Vec3,
    /// From the wrist to the middle of the hand, and where the back of it faces.
    pub fingers: Vec3,
    pub back: Vec3,
    /// How much of that counts, from 0 to 1.
    pub share: f32,
}

/// The left hand and the right one.
#[derive(Default)]
pub(crate) struct Grasp {
    /// Whether each of them is to hold on to something.
    pub wants: [bool; 2],
    hands: [Hand; 2],
}

fn find(bodies: &[Body], id: u32) -> Option<&Body> {
    bodies.iter().find(|body| body.id == id)
}

fn fastest(effort: f32) -> f32 {
    FASTEST[usize::from(effort < 0.0)]
}

impl Grip {
    /// Where a ray from the shoulder meets something that can be held.
    fn hit(
        queries: &QueryPipeline,
        bodies: &[Body],
        from: Vec3,
        way: Vec3,
        front: Vec3,
    ) -> Option<Self> {
        let (handle, hit) = queries.cast_ray_and_get_normal(&Ray::new(from, way), REACH, false)?;
        let (at, out) = (from + way * hit.time_of_impact, hit.normal);
        if hit.time_of_impact < 1e-3 || out.y.abs() > STEEP || out.dot(front) > -FACES {
            return None;
        }
        let data = queries.colliders.get(handle)?.user_data;
        let on = if data & !0xFFFF_FFFF == BODY {
            let body = find(bodies, data as u32)?;
            if body.is_fading() || body.foliage.is_some() {
                return None;
            }
            let local = body.rotation.inverse();
            Some((body.id, body.version, body.to_local(at), local * out))
        } else if data == 0 {
            // Something soft, or another player.
            return None;
        } else {
            None
        };
        Some(Self {
            on,
            at,
            out,
            velocity: Vec3::ZERO,
        })
    }

    /// The closest place in front of a shoulder. `facing` turns from the player, who looks along -z, to the world.
    fn closest(
        queries: &QueryPipeline,
        bodies: &[Body],
        shoulder: Vec3,
        facing: Quat,
    ) -> Option<Self> {
        let front = facing * Vec3::NEG_Z;
        let look = |aside: f32, up: f32| {
            let way = facing * Quat::from_rotation_y(aside) * Quat::from_rotation_x(up);
            Self::hit(queries, bodies, shoulder, way * Vec3::NEG_Z, front)
        };
        let far = |grip: &Self| grip.at.distance_squared(shoulder);
        let mut best: Option<(Self, f32, f32)> = None;
        let look_at = |aside: f32, up: f32, best: &mut Option<(Self, f32, f32)>| {
            if let Some(grip) = look(aside, up)
                // So that it doesn't wander off over something that is the same all over.
                && best.as_ref().is_none_or(|best| far(&grip) < far(&best.0) - 1e-5)
            {
                *best = Some((grip, aside, up));
            }
        };
        look_at(0.0, 0.0, &mut best);
        for aside in -ASIDE..=ASIDE {
            for up in -DOWN..=UP {
                look_at(aside as f32 * APART, up as f32 * APART, &mut best);
            }
        }
        let mut step = APART;
        for _ in 0..CLOSER {
            step *= 0.5;
            let (_, aside, up) = best?;
            for (x, y) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                look_at(aside + x * step, up + y * step, &mut best);
            }
        }
        let (grip, ..) = best?;
        // Not half over the edge of something low.
        let towards = |up: f32| {
            let way = (grip.at + Vec3::Y * up - shoulder).normalize_or(front);
            let other = Self::hit(queries, bodies, shoulder, way, front)?;
            ((other.at - grip.at).dot(grip.out).abs() < 0.03).then_some(other)
        };
        if towards(FROM_EDGE).is_none()
            && let Some(lower) = towards(-FROM_EDGE)
        {
            return Some(lower);
        }
        Some(grip)
    }

    /// Goes to where the place is now. Returns whether it is still there.
    fn follow(&mut self, bodies: &[Body]) -> bool {
        let Some((id, version, on, out)) = self.on else {
            return true;
        };
        let body = find(bodies, id).filter(|b| b.version == version && !b.is_fading());
        let Some(body) = body else { return false };
        (self.at, self.out) = (body.to_world(on), body.rotation * out);
        self.velocity = if body.asleep || body.anchored {
            Vec3::ZERO
        } else {
            body.velocity_at(self.at)
        };
        true
    }

    /// How a hand lies there whose arm comes from this shoulder.
    fn lay(&self, shoulder: Vec3, facing: Quat, side: f32) -> (Vec3, Vec3, Vec3) {
        let arm = (self.at - shoulder).normalize_or(facing * Vec3::NEG_Z);
        // Fingers up, and outwards on something low, as a wrist only bends so far.
        let outwards = facing * Vec3::X * side;
        let fingers = Vec3::Y * (0.6 + arm.y) + outwards * 0.25;
        let fingers = fingers.reject_from(self.out).normalize_or(outwards);
        let tilt = (WRIST_OFF - PALM_OFF) / PALM;
        let fingers = (fingers - self.out * tilt).normalize_or(fingers);
        let wrist = self.at + self.out * PALM_OFF - fingers * PALM;
        let [near, far] = LIFTS;
        let lifted = ease((wrist.distance(shoulder) - near) / (far - near));
        let back = self.out.lerp(back_of_hand(arm, facing, side), lifted);
        let wrist = wrist.lerp(self.at - arm * TIPS, lifted);
        (wrist, fingers.lerp(arm, lifted).normalize_or(arm), back)
    }
}

impl Grasp {
    /// Finds something for each hand, or goes along with what it is on. What they can't reach from where their shoulders are,
    /// they may still reach if those come down by `stoops`. Lets go of everything unless they `can` hold on.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        queries: &QueryPipeline,
        bodies: &[Body],
        shoulders: [Vec3; 2],
        stoops: f32,
        facing: Quat,
        can: bool,
        dt: f32,
    ) {
        let front = facing * Vec3::NEG_Z;
        let mut other: Option<Vec3> = None;
        for ((hand, shoulder), wants) in self.hands.iter_mut().zip(shoulders).zip(self.wants) {
            let wants = wants && can;
            let low = shoulder - Vec3::Y * stoops;
            let held = hand.grip.take().filter(|_| wants);
            let mut grip = held.and_then(|mut grip| {
                let is_there = grip.follow(bodies);
                let way = grip.at - shoulder;
                let is_near =
                    |at: Vec3| at.distance(shoulder).min(at.distance(low)) < REACH + SLACK;
                let is_ahead = way.dot(front) > 0.0 && grip.out.dot(front) < -0.5 * FACES;
                (is_there && is_ahead && is_near(grip.at)).then_some(grip)
            });
            if grip.is_none() && wants {
                let from = |shoulder| Grip::closest(queries, bodies, shoulder, facing);
                grip = from(shoulder).or_else(|| from(low));
            }
            let is_free = |grip: &Grip| other.is_none_or(|at| at.distance(grip.at) > FROM_OTHER);
            hand.grip = grip.filter(is_free);
            other = hand.grip.map(|grip| grip.at).or(other);
            let to = if hand.grip.is_some() { 1.0 } else { 0.0 };
            hand.share += (to - hand.share).clamp(-dt / TAKES, dt / TAKES);
            hand.last = hand.grip.or(hand.last).filter(|_| hand.share > 0.0);
        }
    }

    /// Lets go at once, as they fall over or are put elsewhere.
    pub fn let_go(&mut self) {
        self.hands = Default::default();
    }

    fn grips(&self) -> impl Iterator<Item = &Grip> {
        self.hands.iter().filter_map(|hand| hand.grip.as_ref())
    }

    /// Whether either hand is on this body.
    pub fn is_on(&self, id: u32) -> bool {
        self.grips()
            .any(|grip| grip.on.is_some_and(|on| on.0 == id))
    }

    /// How hard somebody pushes who wants to `go` somewhere, from -1 to pull with all they have to 1. 0 if they hold nothing.
    pub fn effort(&self, go: Vec3, front: Vec3) -> f32 {
        let along = go.dot(front).clamp(-1.0, 1.0);
        let is_enough = along.abs() > LEAST && self.grips().next().is_some();
        if is_enough { along } else { 0.0 }
    }

    /// How fast the body can go, so that it stays at the right distance from what it holds. `ground` is how fast what is
    /// under their feet goes.
    pub fn leads(&self, shoulders: [Vec3; 2], front: Vec3, effort: f32, ground: Vec3) -> Vec3 {
        let pulls = usize::from(effort < 0.0);
        let (keeps, least) = (KEEPS[pulls], LEAST_KEEPS[pulls]);
        let (mut sum, mut count) = (Vec3::ZERO, 0.0);
        for (hand, shoulder) in self.hands.iter().zip(shoulders) {
            let Some(grip) = &hand.grip else { continue };
            let gap = grip.at - shoulder;
            let level = (keeps * keeps - gap.y * gap.y).max(0.0).sqrt().max(least);
            sum += grip.velocity - ground + (gap - front * level) * MAKES_UP;
            count += 1.0;
        }
        (sum / f32::max(count, 1.0))
            .with_y(0.0)
            .clamp_length_max(fastest(effort))
    }

    /// How fast the legs go, along `front`: at least a little, also if nothing moves.
    pub fn treads(&self, front: Vec3, effort: f32, ground: Vec3) -> f32 {
        let count = self.grips().count().max(1) as f32;
        let goes = (self.grips()).map(|grip| (grip.velocity - ground).dot(front));
        let goes = goes.sum::<f32>() / count * effort.signum();
        effort.signum() * goes.clamp(STRAINS * effort.abs(), fastest(effort))
    }

    /// Pushes or pulls whatever they hold along `front` with up to `newtons`, both hands together. What is in `but` they
    /// can't move, as they stand on it. Returns how much of that they used, as an impulse.
    #[allow(clippy::too_many_arguments)]
    pub fn heave(
        &self,
        engine: &mut Engine,
        bodies: &[Body],
        front: Vec3,
        effort: f32,
        ground: Vec3,
        newtons: f32,
        but: Option<u32>,
        dt: f32,
    ) -> f32 {
        let way = front * effort.signum();
        let speed = fastest(effort) * effort.abs() + ground.dot(way);
        let count = self.grips().count().max(1) as f32;
        let mut used = 0.0;
        for grip in self.grips() {
            let Some(body) = grip.on.and_then(|on| find(bodies, on.0)) else {
                continue;
            };
            if body.asleep || body.anchored || Some(body.cluster) == but {
                continue;
            }
            let rigid = engine.rigid_of(body);
            let Some(rigid) = rigid.and_then(|handle| engine.rapier.bodies.get_mut(handle)) else {
                continue;
            };
            // Something low is pushed at its middle, or it would only fall over.
            let at = grip.at.with_y(grip.at.y.min(rigid.center_of_mass().y));
            let fresh = Strength::fresh(newtons / count, dt);
            let mut strength = fresh;
            strength.heave(rigid, at, way, speed);
            used += fresh.spent_until(&strength);
        }
        used
    }

    /// How far to stoop for what they hold, from 0 to 1, if their shoulders are this high while they don't.
    pub fn low(&self, shoulders: f32) -> f32 {
        let lowest = self.grips().map(|grip| grip.at.y).reduce(f32::min);
        lowest.map_or(0.0, |y| ((shoulders - LOW - y) / LOWER).clamp(0.0, 1.0))
    }

    /// The bodies that move if what they hold does, as far as they are `light` enough: that, what touches it, what touches
    /// that, and so on. Whatever sleeps among those would be in the way like a wall.
    pub fn stirs(&self, bodies: &[Body], light: impl Fn(u32) -> bool) -> Vec<u32> {
        let mut found: Vec<&Body> = Vec::new();
        let held = self.grips().filter_map(|grip| find(bodies, grip.on?.0));
        for body in held {
            let is_new = found.iter().all(|known| known.id != body.id);
            if is_new && !body.anchored && light(body.id) {
                found.push(body);
            }
        }
        let mut next = 0;
        while let Some(body) = found.get(next).copied() {
            next += 1;
            let (lo, hi) = body.bounds();
            for other in bodies.iter().filter(|other| !other.anchored) {
                if found.len() >= MOST_STIRRED {
                    break;
                }
                let (other_lo, other_hi) = other.bounds();
                let touches =
                    (lo - TOUCHES).cmple(other_hi).all() && (hi + TOUCHES).cmpge(other_lo).all();
                if touches && found.iter().all(|known| known.id != other.id) && light(other.id) {
                    found.push(other);
                }
            }
        }
        found.iter().map(|body| body.id).collect()
    }

    /// How the left (0) or the right hand lies on what it holds after this step, if it does or just did.
    pub fn laid(&self, n: usize, shoulder: Vec3, facing: Quat, dt: f32) -> Option<Laid> {
        let hand = &self.hands[n];
        let mut grip = hand.last?;
        grip.at += grip.velocity * dt;
        let side = if n == 0 { -1.0 } else { 1.0 };
        let (wrist, fingers, back) = grip.lay(shoulder, facing, side);
        Some(Laid {
            wrist,
            fingers,
            back,
            share: ease(hand.share),
        })
    }
}
