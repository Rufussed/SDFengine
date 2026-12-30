//! How a ragdoll that is on its feet holds its limbs. A pose says how each limb is turned, and the joints say
//! where that puts them, so nothing ever comes apart, not even halfway between two poses.

use crate::props::{
    BELLY, CHEST, HEAD, JOINTS, LIMBS, LOWER_ARMS, SHINS, THIGHS, UPPER_ARMS,
};
use glam::{Quat, Vec3};
use std::f32::consts::TAU;

const COUNT: usize = LIMBS.len();
/// The space between the lower foot and the ground, in metres.
const SOLE: f32 = 0.02;
/// The middle of the belly never gets lower than this while running, in metres.
const CROUCH: f32 = 0.98;
/// How far the arms hang down from being stretched out, in radians. Close to what the shoulders allow.
const HANG: f32 = 1.3;

/// The limbs of somebody who faces +z when nothing is turned, which is where the knees and elbows of a ragdoll
/// let it go.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pose {
    /// The middle of the belly, in the world.
    pub root: Vec3,
    /// How each of [`LIMBS`] is turned from how it is in a ragdoll that stands with its arms stretched out.
    pub turns: [Quat; COUNT],
}

/// How a limb lies in a ragdoll that isn't turned.
fn lies(limb: usize) -> Quat {
    Quat::from_rotation_z(LIMBS[limb].lies)
}

impl Pose {
    /// The pose that somebody is in whose limbs are turned like this in the world.
    pub fn of(root: Vec3, rotations: [Quat; COUNT]) -> Self {
        let turns = std::array::from_fn(|n| rotations[n] * lies(n).inverse());
        Self { root, turns }
    }

    /// Somebody who runs, or stands if `share` is 0. `feet` is the point on the ground between their feet, `yaw`
    /// the way they face, `phase` how far they are through their two steps, in turns, and `share` how much their
    /// limbs swing, up to 1.
    pub fn running(feet: Vec3, yaw: f32, phase: f32, share: f32) -> Self {
        let faces = Quat::from_rotation_y(yaw);
        let tilt = Quat::from_rotation_x;
        let mut turns = [faces; COUNT];
        turns[BELLY] = faces * tilt(0.1 * share);
        turns[CHEST] = faces * tilt(0.28 * share);
        turns[HEAD] = faces * tilt(0.1 * share);
        for (n, side) in [-1.0, 1.0].into_iter().enumerate() {
            let angle = (phase + 0.5 * n as f32) * TAU;
            let forward = share * (0.4 + 0.7 * angle.sin());
            // The knee bends most while the leg comes forward.
            let bend = 0.05 + share * (0.3 + 1.2 * angle.cos().max(0.0));
            turns[THIGHS[n]] = faces * tilt(-forward);
            turns[SHINS[n]] = faces * tilt(bend - forward);
            // The arms go the other way.
            let arm = turns[CHEST] * tilt(share * 0.9 * angle.sin());
            turns[UPPER_ARMS[n]] = arm * Quat::from_rotation_z(-side * HANG);
            let elbow = Quat::from_rotation_y(-side * (0.15 + 1.3 * share));
            turns[LOWER_ARMS[n]] = turns[UPPER_ARMS[n]] * elbow;
        }
        let mut pose = Self { root: feet, turns };
        let places = pose.places();
        let lowest = SHINS.map(|shin| {
            let (at, turn) = places[shin];
            (at - turn * Vec3::Y * LIMBS[shin].half).y - LIMBS[shin].radius
        });
        // `feet` was taken for the height of the belly so far. In the middle of a step both feet are in the air.
        let height = feet.y + SOLE - lowest[0].min(lowest[1]);
        pose.root.y += height.max(CROUCH);
        pose
    }

    /// Where the middle of each limb is, and how it is turned as a body.
    pub fn places(&self) -> [(Vec3, Quat); COUNT] {
        let mut middles = [self.root; COUNT];
        // From the inside out: each limb hangs on one that is placed already.
        for joint in &JOINTS {
            let [one, two] = joint.limbs;
            // The chest is the only one that comes first in its joint but hangs on the other.
            let (from, to) = if two == BELLY { (two, one) } else { (one, two) };
            let at = Vec3::from_array(joint.at);
            let meets = middles[from] + self.turns[from] * (at - LIMBS[from].at);
            middles[to] = meets + self.turns[to] * (LIMBS[to].at - at);
        }
        std::array::from_fn(|n| (middles[n], self.turns[n] * lies(n)))
    }

    /// Between this pose and another one.
    pub fn towards(&self, to: &Self, share: f32) -> Self {
        Self {
            root: self.root.lerp(to.root, share),
            turns: std::array::from_fn(|n| self.turns[n].slerp(to.turns[n], share)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ragdoll_that_nobody_turned_is_in_its_own_pose() {
        let rotations = std::array::from_fn(lies);
        let places = Pose::of(LIMBS[BELLY].at, rotations).places();
        for (limb, (at, turn)) in LIMBS.iter().zip(places) {
            assert!(at.distance(limb.at) < 1e-5, "{at} and not {}", limb.at);
            assert!(turn.angle_between(Quat::from_rotation_z(limb.lies)) < 1e-3);
        }
    }

    /// Or the joints would pull against what the muscles do.
    #[test]
    fn no_joint_is_bent_further_than_it_goes() {
        for step in 0..80 {
            let phase = step as f32 / 80.0;
            for share in [0.0, 0.5, 1.0] {
                let pose = Pose::running(Vec3::ZERO, 2.0, phase, share);
                for joint in &JOINTS {
                    let [one, two] = joint.limbs.map(|n| pose.turns[n]);
                    let bent = one.inverse() * two;
                    for (axis, [least, most]) in joint.limits.into_iter().enumerate() {
                        let angle = 2.0 * bent.to_array()[axis].atan2(bent.w);
                        let angle = (angle + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
                        assert!(
                            angle > least - 0.02 && angle < most + 0.02,
                            "{:?} about {axis}: {angle}",
                            joint.limbs
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_feet_run_on_the_ground() {
        let mut steps = 0;
        for step in 0..20 {
            let pose = Pose::running(Vec3::Y * 3.0, 1.0, step as f32 / 20.0, 1.0);
            let height = |shin: usize| {
                let (at, turn) = pose.places()[shin];
                at.y - (turn * Vec3::Y).y * LIMBS[shin].half - LIMBS[shin].radius
            };
            let lowest = height(SHINS[0]).min(height(SHINS[1]));
            assert!((SOLE - 1e-4..0.2).contains(&(lowest - 3.0)), "{lowest}");
            assert!((CROUCH..1.2).contains(&(pose.root.y - 3.0 + 1e-4)));
            steps += u32::from(lowest < 3.0 + SOLE + 1e-3);
        }
        assert!(steps > 8, "{steps}");
    }
}
