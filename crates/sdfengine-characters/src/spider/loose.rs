//! What becomes of her when her feet don't hold her any more. Then she is a single loose body, in whatever pose she has.
//! Nothing but the physics moves that: she falls, tumbles, and can be pushed and rolled about. Her muscles only
//! hold the pose, and wave her legs until enough of them find something to hold on to.
//!
//! On her back there is nothing within their reach. So she rocks from side to side, more and more, until she tips over.

use super::{Place, grip::Grip, motion::Motion};
use glam::{Quat, Vec3};
use sdfengine_core::{
    links::Member,
    maths,
    physics::{Body, GRAVITY},
};
use std::f32::consts::TAU;

/// How quickly a part goes back to its place: this share of the way in a second. Her legs give when she lands on them.
const EAGER: f32 = 12.0;
/// The most that her muscles can change in a second, for the speed and the spin of a part.
const STRENGTH: (f32, f32) = (600.0, 4000.0);
/// She can't get hold of anything for this long after she was torn off, in seconds, nor while she goes by faster
/// than this, in metres a second, or spins faster, in radians a second.
const DAZED: f32 = 0.5;
const TOO_FAST: f32 = 4.0;
const TOO_QUICK: f32 = 4.0;
/// Something holds her up if that is at least this share of her weight, on average over so many seconds.
const LIES: f32 = 0.4;
const NOTICES: f32 = 0.3;
/// How often she rocks to and fro in a second, and how hard at last, as the distance from her middle at which her weight
/// would do that, in metres for the usual size. After all that time she only pushes to one side, harder and harder.
const ROCKS: f32 = 0.8;
const ROCKS_BY: f32 = 0.5;
const PUSHES_BY: f32 = 0.5;
/// She doesn't roll over any faster than this, in radians a second.
const ROLLS: f32 = 2.5;

#[derive(Default)]
pub(super) struct Loose {
    /// For how long she has been loose, and for how long she has lain on something, in seconds.
    time: f32,
    lies_for: f32,
    /// What holds her up, as a share of her weight.
    held_up: f32,
    dazed: f32,
}

impl Loose {
    /// She has just come loose, or was even torn off.
    pub fn start(torn: bool) -> Self {
        Self {
            dazed: if torn { DAZED } else { 0.0 },
            ..Self::default()
        }
    }

    /// Whether her feet could get hold of something, moving like that.
    pub fn can_catch(&self, motion: &Motion) -> bool {
        self.time >= self.dazed
            && motion.velocity.length() < TOO_FAST
            && motion.spin.length() < TOO_QUICK
    }

    /// Goes on by one step. Returns how hard she turns herself over, as a moment. `gets_up` is how long it takes her to
    /// do that, in seconds.
    pub fn rock(
        &mut self,
        grip: &Grip,
        motion: &Motion,
        body: Place,
        gets_up: f32,
        dt: f32,
    ) -> Vec3 {
        self.time += dt;
        let weight = motion.mass * GRAVITY.length();
        let up = grip.holds_up() / weight;
        self.held_up += (up.clamp(0.0, 2.0) - self.held_up) * (dt / NOTICES).min(1.0);
        if self.held_up < LIES {
            return Vec3::ZERO;
        }
        self.lies_for += dt;
        let (up, front) = (body.rotation * Vec3::Y, body.rotation * Vec3::Z);
        // The side on which she has the shorter way to go.
        let over = front.dot(up.cross(Vec3::Y));
        let side = if over < 0.0 { -1.0 } else { 1.0 };
        let share = self.lies_for / gets_up.max(0.1);
        let by = if share < 1.0 {
            ROCKS_BY * share * maths::sin(TAU * ROCKS * self.lies_for)
        } else {
            side * (ROCKS_BY + PUSHES_BY * (share - 1.0))
        };
        let spin = motion.spin.dot(front);
        if spin * by > 0.0 && spin.abs() > ROLLS {
            return Vec3::ZERO;
        }
        front * by * weight
    }
}

/// Where her body is, if her parts moved on by themselves: as close as possible to all of them at once. `was` is where
/// it was before, and `parts` has each body, and where that should be with her body there.
pub(super) fn fit(was: Place, parts: &[(&Body, Place)], motion: &Motion) -> Place {
    let mass = motion.mass;
    let middle = (parts.iter())
        .map(|(body, place)| place.translation * body.piece.mass)
        .sum::<Vec3>()
        / mass;
    let mut turn = Quat::IDENTITY;
    for _ in 0..3 {
        let off: Vec3 = (parts.iter())
            .map(|(body, place)| {
                let to = turn * (place.translation - middle);
                to.cross(body.position - motion.centre - to) * body.piece.mass
            })
            .sum();
        turn = Quat::from_scaled_axis(motion.inv_inertia * off) * turn;
    }
    let at = motion.centre + turn * (was.translation - middle);
    Place::from_parts(at, (turn * was.rotation).normalize())
}

/// Has her muscles move her parts from one pose to another, both given for where her body is now. They can't push her as
/// a whole, as they have nothing to push against: what she does as a whole stays as it was.
pub(super) fn drive(
    bodies: &mut [Body],
    held: &[(usize, Member)],
    (from, to): (&[Place], &[Place]),
    motion: &Motion,
    dt: f32,
) {
    for &(i, bone) in held {
        let body = &mut bodies[i];
        let [from, to] =
            [from, to].map(|places| places[bone.part] * Place::from_parts(bone.at, bone.turn));
        let turns = super::turn_between(from.rotation, to.rotation) / dt
            + super::turn_between(body.rotation, to.rotation) * EAGER;
        let moves =
            (to.translation - from.translation) / dt + (to.translation - body.position) * EAGER;
        let velocity = motion.at(body.position) + moves;
        let spin = motion.spin + turns;
        let (hard, twist) = STRENGTH;
        body.wake();
        body.velocity += (velocity - body.velocity).clamp_length_max(hard * dt);
        body.spin += (spin - body.spin).clamp_length_max(twist * dt);
    }
    let now = Motion::of(held.iter().map(|&(i, _)| &bodies[i]));
    push(
        bodies,
        held,
        &now,
        motion.velocity - now.velocity,
        motion.spin - now.spin,
    );
}

/// Changes how all of them move as a whole.
pub(super) fn push(
    bodies: &mut [Body],
    held: &[(usize, Member)],
    motion: &Motion,
    velocity: Vec3,
    spin: Vec3,
) {
    for &(i, _) in held {
        let body = &mut bodies[i];
        body.velocity += velocity + spin.cross(body.position - motion.centre);
        body.spin += spin;
    }
}
