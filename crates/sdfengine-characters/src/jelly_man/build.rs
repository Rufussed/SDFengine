//! How a soft character is built: where its joints are while it stands like its model, and which way it faces then.
//! DungeonBuilder saves an armature with them, whose bones have the names that Mixamo uses, and [`Build::read`] finds
//! them in a level. What matters of a bone is where it starts.

use super::side;
use crate::{
    arms::{BONE, SHOULDER},
    strides::{HIP, SHIN, THIGH},
};
use glam::{Quat, Vec3};
use sdfengine_core::maths;
use std::array;

/// From between the feet of the usual model, which is 2 m tall, in metres: the middle of the hips, the chest, and
/// where the head turns.
pub(super) const HIPS: Vec3 = Vec3::new(0.0, 1.05, 0.0);
pub(super) const CHEST: Vec3 = Vec3::new(0.0, 1.35, 0.0);
pub(super) const NECK: Vec3 = Vec3::new(0.0, 1.6, 0.0);
/// How far the arms of that model point down, and how far its legs are spread, in radians.
const ARMS_DROP: f32 = 0.3;
const LEGS_SPREAD: f32 = 0.13;
/// How far to the side its hip joints are. The legs are so thick that this is more than those of a ragdoll need.
const HIP_ASIDE: f32 = 0.18;

/// The joints of somebody, as seen from between their feet. They face +z, and those on the right come first.
#[derive(Clone, Debug)]
pub struct Build {
    pub hips: Vec3,
    pub chest: Vec3,
    pub neck: Vec3,
    /// The shoulder, elbow and hand on each side.
    pub arms: [[Vec3; 3]; 2],
    /// The hip, knee and ankle.
    pub legs: [[Vec3; 3]; 2],
}

impl Default for Build {
    /// Somebody like the gingerbread men.
    fn default() -> Self {
        let [_, high] = HIP;
        Self {
            hips: HIPS,
            chest: CHEST,
            neck: NECK,
            arms: array::from_fn(|n| {
                let out = Vec3::new(side(n), 1.0, 1.0);
                let way = Vec3::new(maths::cos(ARMS_DROP), -maths::sin(ARMS_DROP), 0.0);
                [0.0, 1.0, 2.0].map(|bones| (SHOULDER + way * (bones * BONE)) * out)
            }),
            legs: array::from_fn(|n| {
                let out = Vec3::new(side(n), 1.0, 1.0);
                let way = Vec3::new(maths::sin(LEGS_SPREAD), -maths::cos(LEGS_SPREAD), 0.0);
                let hip = Vec3::new(HIP_ASIDE, high, 0.0);
                [0.0, THIGH, THIGH + SHIN].map(|far| (hip + way * far) * out)
            }),
        }
    }
}

/// Where somebody stands in a level: the place between their ankles, at any height, and which way they face, as an
/// angle about y from +z.
#[derive(Clone, Copy, Debug)]
pub struct Standing {
    pub at: Vec3,
    pub faces: f32,
}

impl Build {
    /// Reads the joints of an armature, given as the names and places of its bones. Returns them as they are in the
    /// level, and says what is missing if it can't.
    pub fn read(bones: &[(String, Vec3)]) -> Result<(Self, Standing), String> {
        let mut missing = Vec::new();
        let mut find = |name: &str| {
            // Those of Mixamo are called `mixamorig:Hips`.
            let is_it = |bone: &str| bone.rsplit(':').next() == Some(name);
            let found = bones.iter().find(|(bone, _)| is_it(bone));
            found.map_or_else(
                || {
                    missing.push(name.to_owned());
                    Vec3::ZERO
                },
                |(_, at)| *at,
            )
        };
        let (hips, chest, neck) = (find("Hips"), find("Spine2"), find("Head"));
        let mut limb = |names: [&str; 3]| {
            ["Right", "Left"].map(|side| names.map(|name| find(&format!("{side}{name}"))))
        };
        let arms = limb(["Arm", "ForeArm", "Hand"]);
        let legs = limb(["UpLeg", "Leg", "Foot"]);
        if !missing.is_empty() {
            return Err(format!("has no bones called {}", missing.join(", ")));
        }
        let across = (legs[1][0] - legs[0][0]).with_y(0.0);
        if across.length() < 1e-3 {
            return Err("has both legs in the same place".into());
        }
        let front = across.cross(Vec3::Y);
        let standing = Standing {
            at: (legs[0][2] + legs[1][2]) * 0.5,
            faces: maths::atan2(front.x, front.z),
        };
        let raw = Self {
            hips,
            chest,
            neck,
            arms,
            legs,
        };
        Ok((raw, standing))
    }

    /// Joints of a level as seen from `feet`.
    pub(super) fn seen_from(&self, feet: Vec3, turn: Quat) -> Self {
        let back = |p: Vec3| turn.inverse() * (p - feet);
        Self {
            hips: back(self.hips),
            chest: back(self.chest),
            neck: back(self.neck),
            arms: self.arms.map(|arm| arm.map(back)),
            legs: self.legs.map(|leg| leg.map(back)),
        }
    }

    /// The lengths of the two bones of an arm or a leg, in metres.
    pub(super) fn lengths([a, b, c]: [Vec3; 3]) -> [f32; 2] {
        [a.distance(b), b.distance(c)]
    }

    /// How much higher their hip joints are than those of somebody usual when they stand with straight legs, and how
    /// much higher than in the model, in metres.
    pub(super) fn rises(&self) -> [f32; 2] {
        let high = |[hip, knee, ankle]: [Vec3; 3]| {
            let straight = hip.distance(knee) + knee.distance(ankle) + ankle.y;
            [straight - HIP[1], straight - hip.y]
        };
        let [right, left] = self.legs.map(high);
        // The longer leg bends.
        if right[0] < left[0] { right } else { left }
    }

    /// How big they are, where 1 is as tall as usual.
    pub fn size(&self) -> f32 {
        self.neck.y / NECK.y
    }
}
