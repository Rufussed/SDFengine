//! How a ragdoll that is on its feet holds its limbs. A pose says how each limb is turned, and the joints say
//! where that puts them, so nothing ever comes apart, not even halfway between two poses.

use crate::{
    enemies::ease,
    ragdoll::{
        ARMS, FEET, FORE_ARMS, HANDS, HEAD, HIPS, JOINTS, LEGS, LIMBS, SHOULDERS, SPINE2, UP_LEGS,
        boot_of,
    },
    strides::{ANKLE, Strides, bend, bend_leg},
};
use glam::{Mat3, Quat, Vec3};
use sdfengine_core::{links::Member, maths, physics::Body, snow::Boot};
use std::f32::consts::TAU;

const COUNT: usize = LIMBS.len();
/// The space between the lower foot and the ground, in metres.
const SOLE: f32 = 0.02;
/// How far a thigh goes back and forward from the belly, how far a knee bends, and an ankle, in radians. A little
/// less than the joints allow.
const THIGHS: [f32; 2] = [-1.78, 0.39];
const KNEES: [f32; 2] = [0.02, 2.15];
const ANKLES: [f32; 2] = [-0.78, 1.28];
/// How far the arms hang down from being stretched out, in radians. Close to what the shoulders allow.
const HANG: f32 = 1.3;

/// How far somebody turns who looks back, in radians: the chest from the hips, and the head from there. That is 85
/// degrees each, so they look almost straight behind them.
const LOOKS: [f32; 2] = [1.4835, 1.4835];

/// How somebody runs.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Gait {
    /// How far they are through their two steps, in turns.
    pub phase: f32,
    /// How much their limbs swing, up to 1. They stand if it is 0.
    pub share: f32,
    /// How far they look back over a shoulder: 1 for all the way to their left, -1 to their right.
    pub looks: f32,
}

/// The limbs of somebody who faces +z when nothing is turned, which is where the knees and elbows of a ragdoll
/// let it go.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pose {
    /// The middle of the belly, in the world.
    pub root: Vec3,
    /// How many times bigger than [`LIMBS`] they are.
    pub size: f32,
    /// How each of [`LIMBS`] is turned from how it is in a ragdoll that stands with its arms stretched out.
    pub turns: [Quat; COUNT],
}

/// How a limb lies in a ragdoll that isn't turned.
fn lies(limb: usize) -> Quat {
    Quat::from_rotation_z(LIMBS[limb].lies)
}

/// From the shoulder to the elbow and from there to the wrist, in metres.
const UPPER_ARM: f32 = 0.33;
const FORE_ARM: f32 = 0.32;
/// How far an elbow bends, in radians. A little less than the joint allows.
const ELBOW: f32 = 2.25;

/// The shoulders go along with the chest, and the hands with the forearms.
fn with_ends(mut turns: [Quat; COUNT]) -> [Quat; COUNT] {
    for n in 0..2 {
        turns[SHOULDERS[n]] = turns[SPINE2];
        turns[HANDS[n]] = turns[FORE_ARMS[n]];
    }
    turns
}

impl Pose {
    /// See [`lies`].
    pub fn lies(limb: usize) -> Quat {
        lies(limb)
    }

    /// Where the belly of these limbs is, and how all of them are turned as bodies.
    pub fn turns_of(bodies: &[Body], held: &[(usize, Member)]) -> Option<(Vec3, [Quat; COUNT])> {
        let mut turns = [None; COUNT];
        let mut belly = Vec3::ZERO;
        for &(i, part) in held {
            let body = &bodies[i];
            turns[part.part] = Some(body.rotation);
            if part.part == HIPS {
                belly = body.position - body.rotation * part.at;
            }
        }
        // Limbs that are gone don't matter, but need some direction.
        let chest = turns[SPINE2]?;
        Some((belly, turns.map(|turn| turn.unwrap_or(chest))))
    }

    /// How somebody braces themselves who falls: knees and back bent, and the arms in front of them.
    pub fn crouching() -> Self {
        let tilt = Quat::from_rotation_x;
        let mut turns = [Quat::IDENTITY; COUNT];
        turns[SPINE2] = tilt(0.35);
        turns[HEAD] = turns[SPINE2] * tilt(0.3);
        for (n, side) in [-1.0, 1.0].into_iter().enumerate() {
            turns[UP_LEGS[n]] = tilt(-0.9);
            turns[LEGS[n]] = tilt(0.3);
            turns[FEET[n]] = tilt(0.5);
            let arm = Quat::from_rotation_z(-side * 0.5) * Quat::from_rotation_y(-side * 0.8);
            turns[ARMS[n]] = turns[SPINE2] * arm;
            turns[FORE_ARMS[n]] = turns[ARMS[n]] * Quat::from_rotation_y(-side * 1.3);
        }
        Self {
            root: Vec3::ZERO,
            size: 1.0,
            turns: with_ends(turns),
        }
    }

    /// Between this pose and another one, with each limb in its own time: `order` says when it starts to move, and when it
    /// gets there, as shares of the whole time. What changes are the angles of the joints, so none of them bends the
    /// wrong way.
    pub fn limbs_towards(&self, to: &Self, share: f32, order: impl Fn(usize) -> [f32; 2]) -> Self {
        let shares: [f32; COUNT] = std::array::from_fn(|limb| {
            let [from, to] = order(limb);
            ease((share - from) / (to - from))
        });
        let mut pose = *self;
        pose.root = self.root.lerp(to.root, shares[HIPS]);
        pose.turns[HIPS] = self.turns[HIPS].slerp(to.turns[HIPS], shares[HIPS]);
        for joint in &JOINTS {
            let [one, two] = joint.limbs;
            let (from, limb) = if two == HIPS { (two, one) } else { (one, two) };
            let bent = |pose: &Self| pose.turns[from].inverse() * pose.turns[limb];
            let bent = bent(self).slerp(bent(to), shares[limb]);
            pose.turns[limb] = pose.turns[from] * bent;
        }
        pose
    }

    /// Lifts all of it by this share of what it takes to have nothing below the ground.
    pub fn above(self, ground: f32, share: f32) -> Self {
        self.above_without(&[], ground, share)
    }

    /// The same, whatever these limbs do.
    pub fn above_without(mut self, without: &[usize], ground: f32, share: f32) -> Self {
        let places = self.places();
        let counts = (0..COUNT).filter(|n| !without.contains(n));
        let lowest = counts.map(|n| {
            let (at, turn) = places[n];
            if LIMBS[n].is_boot() {
                return self.boot(n, places[n]).lowest().y;
            }
            let half = (turn * Vec3::Y).y.abs() * LIMBS[n].half;
            // Flat ones are thinner one way.
            let wide = Vec3::new(LIMBS[n].flat, 1.0, 1.0) * LIMBS[n].radius;
            let thick = (turn.inverse() * Vec3::Y * wide).length();
            at.y - (half + thick) * self.size
        });
        let lowest = lowest.fold(f32::MAX, f32::min);
        self.root.y += (ground + SOLE - lowest).max(0.0) * share;
        self
    }

    /// The pose that somebody is in whose limbs are turned like this in the world.
    pub fn of(root: Vec3, size: f32, rotations: [Quat; COUNT]) -> Self {
        let turns = std::array::from_fn(|n| rotations[n] * lies(n).inverse());
        Self { root, size, turns }
    }

    /// Somebody who runs or stands on these feet. `yaw` is the way they face.
    pub fn running(strides: &Strides, yaw: f32, gait: Gait) -> Self {
        let size = strides.size;
        let Gait {
            phase,
            share,
            looks,
        } = gait;
        let faces = Quat::from_rotation_y(yaw);
        let tilt = Quat::from_rotation_x;
        let mut turns = [faces; COUNT];
        let look = LOOKS.map(|angle| Quat::from_rotation_y(angle * looks));
        turns[HIPS] = faces * tilt(0.1 * share);
        turns[SPINE2] = turns[HIPS] * look[0] * tilt(0.18 * share);
        turns[HEAD] = turns[SPINE2] * look[1] * tilt(-0.18 * share * (1.0 - looks.abs()));
        for (n, side) in [-1.0, 1.0].into_iter().enumerate() {
            let angle = (phase + 0.5 * n as f32) * TAU;
            // The arms go the other way.
            let arm = turns[SPINE2] * tilt(share * 0.9 * maths::sin(angle));
            turns[ARMS[n]] = arm * Quat::from_rotation_z(-side * HANG);
            let elbow = Quat::from_rotation_y(-side * (0.15 + 1.3 * share));
            turns[FORE_ARMS[n]] = turns[ARMS[n]] * elbow;
        }
        let lift = LIMBS[HIPS].at.y * size - strides.crouch();
        let mut pose = Self {
            root: strides.at + strides.sits_back() + Vec3::Y * (lift + SOLE),
            size,
            turns: with_ends(turns),
        };
        let soles = strides.soles();
        for (n, sole) in soles.into_iter().enumerate() {
            let ankle = sole + Vec3::Y * (ANKLE * size + SOLE);
            pose.put_foot(n, ankle, strides.tilt(n), faces, 0.1 * share);
        }
        pose
    }

    /// Bends a leg so that its ankle gets to this place. `toes` is how far they point down, and `leans` how far the
    /// belly is tilted forward.
    pub fn put_foot(&mut self, n: usize, ankle: Vec3, toes: f32, faces: Quat, leans: f32) {
        let joint = JOINTS
            .iter()
            .find(|joint| joint.limbs == [HIPS, UP_LEGS[n]]);
        let at = joint.map_or(Vec3::ZERO, |joint| Vec3::from_array(joint.at));
        let hip = self.root + self.turns[HIPS] * (at - LIMBS[HIPS].at) * self.size;
        let (knee, ankle) = bend(hip, ankle, faces * Vec3::Z, self.size);
        let way = faces.inverse() * (ankle - hip);
        // The leg leans to the side as a whole, and bends in that plane.
        let [least, most] = if n == 0 { [-0.45, 0.18] } else { [-0.18, 0.45] };
        let aside = Quat::from_rotation_z(maths::atan2(way.x, -way.y).clamp(least, most));
        let tilt = |part: Vec3| {
            let part = aside.inverse() * (faces.inverse() * part);
            -maths::atan2(part.z, -part.y)
        };
        let thigh = (tilt(knee - hip) - leans).clamp(THIGHS[0], THIGHS[1]) + leans;
        let shin = thigh + (tilt(ankle - knee) - thigh).clamp(KNEES[0], KNEES[1]);
        self.turns[UP_LEGS[n]] = faces * aside * Quat::from_rotation_x(thigh);
        self.turns[LEGS[n]] = faces * aside * Quat::from_rotation_x(shin);
        let foot = shin + (toes - shin).clamp(ANKLES[0], ANKLES[1]);
        self.turns[FEET[n]] = faces * aside * Quat::from_rotation_x(foot);
    }

    /// Where a limb meets the one that it hangs on.
    fn joint(&self, limb: usize) -> Vec3 {
        let places = self.places();
        let joint = JOINTS.iter().find(|joint| joint.limbs[1] == limb);
        let at = joint.map_or(LIMBS[limb].at, |joint| Vec3::from_array(joint.at));
        places[limb].0 + self.turns[limb] * (at - LIMBS[limb].at) * self.size
    }

    #[cfg(test)]
    pub fn wrist(&self, n: usize) -> Vec3 {
        let side = if n == 0 { -1.0 } else { 1.0 };
        self.joint(FORE_ARMS[n]) + self.turns[FORE_ARMS[n]] * Vec3::X * side * FORE_ARM * self.size
    }

    pub fn ankle(&self, n: usize) -> Vec3 {
        self.joint(FEET[n])
    }

    pub fn knee(&self, n: usize) -> Vec3 {
        self.joint(LEGS[n])
    }

    /// Bends an arm so that its wrist gets to this place, or as close as it can. `elbow` is where the elbow points.
    pub fn put_hand(&mut self, n: usize, wrist: Vec3, elbow: Vec3) {
        let shoulder = self.joint(ARMS[n]);
        let lengths = [UPPER_ARM * self.size, FORE_ARM * self.size];
        let (elbow, wrist) = bend_leg(shoulder, wrist, elbow, lengths);
        let upper = (elbow - shoulder).normalize_or(Vec3::NEG_Y);
        let fore = (wrist - elbow).normalize_or(upper);
        // The elbow is a hinge, and the front of the arm is where it bends to.
        let side = if n == 0 { -1.0 } else { 1.0 };
        let front = fore.reject_from_normalized(upper);
        let front = front.normalize_or(upper.any_orthonormal_vector());
        let along = upper * side;
        let turn = Mat3::from_cols(along, front.cross(along), front);
        self.turns[ARMS[n]] = Quat::from_mat3(&turn).normalize();
        let bends = upper.angle_between(fore).min(ELBOW);
        self.turns[FORE_ARMS[n]] = self.turns[ARMS[n]] * Quat::from_rotation_y(-side * bends);
        self.turns[HANDS[n]] = self.turns[FORE_ARMS[n]];
    }

    /// Turns a hand so that its palm is down and its fingers point to the front, as on the ground.
    pub fn lay_hand(&mut self, n: usize, facing: Quat) {
        let side = if n == 0 { -1.0 } else { 1.0 };
        self.turns[HANDS[n]] = facing * Quat::from_rotation_y(-side * TAU / 4.0);
    }

    /// Lets an arm hang down from the chest, bent this far, in radians.
    pub fn hang_arm(&mut self, n: usize, bent: f32) {
        let side = if n == 0 { -1.0 } else { 1.0 };
        self.turns[ARMS[n]] = self.turns[SPINE2] * Quat::from_rotation_z(-side * HANG);
        self.turns[FORE_ARMS[n]] = self.turns[ARMS[n]] * Quat::from_rotation_y(-side * bent);
        self.turns[HANDS[n]] = self.turns[FORE_ARMS[n]];
    }

    /// Somebody on their knees whose arms hang down. `sway` is how far they lean over to their left and forward,
    /// in radians. More than 0.25 is too much for the hips.
    pub fn kneeling(feet: Vec3, size: f32, yaw: f32, sway: [f32; 2]) -> Self {
        let faces = Quat::from_rotation_y(yaw);
        let tilt = Quat::from_rotation_x;
        let [aside, ahead] = sway;
        let over = |share: f32| {
            Quat::from_rotation_z(-aside * share) * Quat::from_rotation_x(ahead * share)
        };
        let mut turns = [faces; COUNT];
        turns[HIPS] = faces * over(0.7);
        turns[SPINE2] = turns[HIPS] * tilt(0.2) * over(0.75);
        // The head hangs, and lolls about more than the rest.
        turns[HEAD] = turns[SPINE2] * tilt(0.3) * over(1.1);
        for (n, side) in [-1.0, 1.0].into_iter().enumerate() {
            // They sit back a little.
            turns[UP_LEGS[n]] = faces * tilt(-0.3 + 0.5 * ahead);
            turns[LEGS[n]] = faces * tilt(1.5);
            // Their toes point back.
            turns[FEET[n]] = faces * tilt(2.7);
            turns[ARMS[n]] = turns[SPINE2] * Quat::from_rotation_z(-side * HANG);
            turns[FORE_ARMS[n]] = turns[ARMS[n]] * Quat::from_rotation_y(-side * 0.25);
        }
        Self::on_ground(feet, size, with_ends(turns))
    }

    /// Puts the lowest point of the legs on the ground.
    fn on_ground(feet: Vec3, size: f32, turns: [Quat; COUNT]) -> Self {
        let mut pose = Self {
            root: feet,
            size,
            turns,
        };
        let places = pose.places();
        let shins = LEGS.map(|shin| {
            let (at, turn) = places[shin];
            let half = (turn * Vec3::Y).y.abs() * LIMBS[shin].half;
            at.y - (half + LIMBS[shin].radius) * size
        });
        let boots = FEET.map(|foot| pose.boot(foot, places[foot]).lowest().y);
        let lowest = shins.into_iter().chain(boots).fold(f32::MAX, f32::min);
        // `feet` was taken for the height of the belly so far.
        pose.root.y += feet.y + SOLE - lowest;
        pose
    }

    /// Where the middle of each limb is, and how it is turned as a body.
    pub fn places(&self) -> [(Vec3, Quat); COUNT] {
        let mut middles = [self.root; COUNT];
        // From the inside out: each limb hangs on one that is placed already.
        for joint in &JOINTS {
            let [one, two] = joint.limbs;
            // The chest is the only one that comes first in its joint but hangs on the other.
            let (from, to) = if two == HIPS { (two, one) } else { (one, two) };
            let at = Vec3::from_array(joint.at);
            let meets = middles[from] + self.turns[from] * (at - LIMBS[from].at) * self.size;
            middles[to] = meets + self.turns[to] * (LIMBS[to].at - at) * self.size;
        }
        std::array::from_fn(|n| (middles[n], self.turns[n] * lies(n)))
    }

    fn boot(&self, foot: usize, (at, turn): (Vec3, Quat)) -> Boot {
        boot_of(foot, at, turn, self.size)
    }

    /// Between this pose and another one.
    pub fn towards(&self, to: &Self, share: f32) -> Self {
        Self {
            root: self.root.lerp(to.root, share),
            size: self.size,
            turns: std::array::from_fn(|n| self.turns[n].slerp(to.turns[n], share)),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_ragdoll_that_nobody_turned_is_in_its_own_pose() {
        let rotations = std::array::from_fn(lies);
        let places = Pose::of(LIMBS[HIPS].at, 1.0, rotations).places();
        for (limb, (at, turn)) in LIMBS.iter().zip(places) {
            assert!(at.distance(limb.at) < 1e-5, "{at} and not {}", limb.at);
            assert!(turn.angle_between(Quat::from_rotation_z(limb.lies)) < 1e-3);
        }
    }

    /// Or the joints would pull against what the muscles do.
    pub(crate) fn assert_joints_hold(pose: &Pose, what: &str) {
        for joint in &JOINTS {
            let [one, two] = joint.limbs.map(|n| pose.turns[n]);
            let bent = one.inverse() * two;
            for (axis, [least, most]) in joint.limits.into_iter().enumerate() {
                let angle = 2.0 * maths::atan2(bent.to_array()[axis], bent.w);
                let angle = (angle + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
                assert!(
                    angle > least - 0.02 && angle < most + 0.02,
                    "{what}: {:?} about {axis}: {angle}",
                    joint.limbs
                );
            }
        }
    }

    #[test]
    fn no_joint_is_bent_further_than_it_goes() {
        for step in 0..80 {
            let phase = step as f32 / 80.0;
            for (share, looks) in [
                (0.0, 0.0),
                (0.5, 0.0),
                (1.0, 0.0),
                (1.0, 0.5),
                (1.0, 1.0),
                (1.0, -1.0),
            ] {
                let gait = Gait {
                    phase,
                    share,
                    looks,
                };
                let pose = Pose::running(&Strides::new(Vec3::ZERO, 1.0, 2.0), 2.0, gait);
                assert_joints_hold(&pose, &format!("{gait:?}"));
            }
            let (sin, cos) = maths::sin_cos(phase * TAU);
            let pose = Pose::kneeling(Vec3::ZERO, 1.0, 2.0, [0.25 * sin, 0.25 * cos]);
            assert_joints_hold(&pose, "on their knees");
        }
    }

    #[test]
    fn they_look_back_over_their_shoulder_and_kneel_upright() {
        for looks in [-1.0, 1.0] {
            let gait = Gait {
                phase: 0.2,
                share: 1.0,
                looks,
            };
            let head = Pose::running(&Strides::new(Vec3::ZERO, 1.0, 0.0), 0.0, gait).turns[HEAD];
            let sees = head * Vec3::Z;
            assert!(sees.z < -0.9 && sees.x * looks > 0.0, "{sees}");
        }
        for size in [1.0, 2.5] {
            let places = Pose::kneeling(Vec3::Y, size, 0.0, [0.0; 2]).places();
            let belly = (places[HIPS].0.y - 1.0) / size;
            assert!((0.5..0.75).contains(&belly), "{belly}");
            assert!((places[HEAD].0.y - 1.0) / size > belly + 0.6);
        }
    }
}
