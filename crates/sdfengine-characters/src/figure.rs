//! Where the limbs of the one who walks are: the same [`LIMBS`] as those of a ragdoll, held by the legs, hips and arms
//! of a [`Stance`]. The game draws them there.

use crate::{
    arms::{self, Arm},
    boot, hanging,
    lab::Stance,
    ragdoll::{ARMS, FEET, FORE_ARMS, HANDS, HEAD, HIPS, LEGS, LIMBS, SHOULDERS, SPINE2, UP_LEGS},
    strides::Strides,
};
use glam::{Mat3, Quat, Vec3};

/// How high the hips and knees of a ragdoll are that stands, in metres.
const HIP: f32 = 1.02;
const KNEE: f32 = 0.52;
/// How much of the lean of the torso the head goes along with. It stays more upright.
const NODS: f32 = 0.4;

/// How much of it the head goes along with now. Whoever leans back to pull keeps it upright.
pub(crate) fn nods(stance: &Stance) -> f32 {
    NODS * (1.0 - (-stance.heaves).max(0.0))
}

/// A shoulder is this much closer to the chest than where the arm turns, or it would hardly touch that, in metres.
const SINKS: f32 = 0.02;

/// Where the middle of a limb is in the world, and how it is turned.
pub type Place = (Vec3, Quat);

/// A limb between two joints, which lies along its y axis.
fn between(a: Vec3, b: Vec3) -> Place {
    let way = (b - a).normalize_or(Vec3::Y);
    ((a + b) * 0.5, Quat::from_rotation_arc(Vec3::Y, way))
}

/// A limb that hangs from a joint and points to the next one. `high` is how high that joint is in a ragdoll that
/// stands.
fn hangs(limb: usize, high: f32, from: Vec3, to: Vec3) -> Place {
    let way = (to - from).normalize_or(Vec3::NEG_Y);
    let at = from + way * (high - LIMBS[limb].at.y);
    (at, Quat::from_rotation_arc(Vec3::NEG_Y, way))
}

/// The thighs, shins and feet, for the right and the left leg, with the number of each in [`LIMBS`].
pub fn legs(stance: &Stance) -> [(usize, Place); 6] {
    let of = |n: usize| {
        let leg = &stance.legs[n];
        // The origin of a boot is its middle.
        let foot = leg.ankle + leg.turn * (boot::MIDDLE - boot::ANKLE);
        [
            (UP_LEGS[n], hangs(UP_LEGS[n], HIP, leg.hip, leg.knee)),
            (LEGS[n], hangs(LEGS[n], KNEE, leg.knee, leg.ankle)),
            (FEET[n], (foot, leg.turn)),
        ]
    };
    let ([a, b, c], [d, e, f]) = (of(0), of(1));
    [a, b, c, d, e, f]
}

/// The hips, the chest and the head. `facing` turns from the player, who looks along -z, to the world.
pub fn torso(stance: &Stance, facing: Quat) -> [(usize, Place); 3] {
    let feet = stance.at - Vec3::Y;
    // The hips turn to where the legs go, and the torso leans that way but keeps facing ahead.
    let hips = Quat::from_rotation_y(stance.hips) * Quat::from_rotation_z(LIMBS[HIPS].lies);
    let leans = |limb: usize, share: f32| {
        let at = feet + Strides::leaned(stance.lean, LIMBS[limb].at);
        let turn = Quat::IDENTITY.slerp(stance.lean, share) * facing;
        (limb, (at, turn))
    };
    [(HIPS, (feet + LIMBS[HIPS].at, hips)), leans(SPINE2, 1.0), {
        // Thrown forward or back, the head goes further than the chest.
        let (limb, (at, turn)) = leans(HEAD, nods(stance));
        let ahead = facing * Vec3::NEG_Z;
        let nods = hanging::leans(stance.bend, ahead)[1] * facing;
        (limb, (at, turn.slerp(nods, stance.bend.abs())))
    }]
}

/// The same part of the other arm, or any other limb itself.
pub fn swapped(limb: usize) -> usize {
    let pairs = [SHOULDERS, ARMS, FORE_ARMS, HANDS];
    let pair = pairs.into_iter().find(|pair| pair.contains(&limb));
    pair.map_or(limb, |[a, b]| a + b - limb)
}

/// The shoulder, the upper arm, the forearm and the hand of the left (0) or the right (1) arm. In [`LIMBS`] those are the other
/// way around. `facing` turns from the
/// player to wherever the arm is given.
pub fn arm(n: usize, arm: &Arm, facing: Quat) -> [(usize, Place); 4] {
    let along = (arm.hand - arm.elbow).normalize_or(Vec3::NEG_Y);
    let fingers = (arm.palm - arm.hand).normalize_or(along);
    // The back of the hand turns along when the wrist bends.
    let side = if n == 0 { -1.0 } else { 1.0 };
    let usual = Quat::from_rotation_arc(along, fingers) * arms::back_of_hand(along, facing, side);
    let back = arm.back.reject_from(fingers).try_normalize();
    let back = back.unwrap_or(usual);
    let turn = Quat::from_mat3(&Mat3::from_cols(back, fingers, back.cross(fingers)));
    [
        (
            SHOULDERS[1 - n],
            (arm.shoulder - facing * Vec3::X * side * SINKS, facing),
        ),
        (ARMS[1 - n], between(arm.shoulder, arm.elbow)),
        (FORE_ARMS[1 - n], between(arm.elbow, arm.hand)),
        (HANDS[1 - n], (arm.palm, turn)),
    ]
}
