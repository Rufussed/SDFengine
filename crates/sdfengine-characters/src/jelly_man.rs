//! A character that is all soft, such as a gingerbread man of jelly: one elastic thing with the bones of a human in
//! it. The bones go wherever those of a walker go, see `lab.rs`, and the rest hangs on them and wobbles.
//!
//! The model is 2 m tall, stands on both feet with its front towards +z, and holds its arms out to the sides, a little
//! down. Its joints have to be about where [`Joints::of_model`] has them. All places here are in metres.
//!
//! As with the ragdolls in `props.rs`, the right arm and leg come first. Somebody who faces +z has them at lower x.

use crate::{arms::BONE, boot, lab::Stance, strides::Strides};
use glam::{Quat, Vec3};
use sdfengine_core::{
    elastic::{Bone, Shift},
    physics::World,
};
use std::{array, f32::consts::PI};

/// From between the feet, for somebody who stands: the middle of the hips, the chest, and where the head turns.
const HIPS: Vec3 = Vec3::new(0.0, 1.05, 0.0);
const CHEST: Vec3 = Vec3::new(0.0, 1.35, 0.0);
const NECK: Vec3 = Vec3::new(0.0, 1.6, 0.0);
/// The left shoulder, and how far the arms of the model point down, in radians.
const SHOULDER: Vec3 = Vec3::new(0.24, 1.55, 0.0);
const ARMS_DROP: f32 = 0.3;
/// The left hip joint of the model, the lengths of a thigh and a shin, and how far its legs are spread, in radians.
const HIP: Vec3 = Vec3::new(0.18, 1.02, 0.0);
const THIGH: f32 = 0.5;
const SHIN: f32 = 0.42;
const LEGS_SPREAD: f32 = 0.13;
/// The legs are so thick that they need this much more room on either side than those of a ragdoll.
const WIDER: f32 = 0.06;
/// Arms that hang down stay this far away from the thick body, at the elbow and the hand.
const ASIDE: [f32; 2] = [0.06, 0.16];
/// Bones end this far from a joint, so that the soft part between them can bend.
const FROM_JOINT: f32 = 0.07;
/// How much of the lean of the chest the head has.
const HEAD_LEANS: f32 = 0.4;

/// How far somebody without bones can bend, as the `flex` of what is elastic.
const LIMP: f32 = 0.6;

/// Which bone is which, in the order in which they are added. Without the chest, all of it goes limp.
const TORSO: usize = 0;
const BELLY: usize = 1;
const HEAD: usize = 2;
const UPPER_ARMS: [usize; 2] = [3, 4];
const FORE_ARMS: [usize; 2] = [5, 6];
const THIGHS: [usize; 2] = [7, 8];
const SHINS: [usize; 2] = [9, 10];
const FEET: [usize; 2] = [11, 12];
const COUNT: usize = 13;

/// How thick each bone is, as a share of what was asked for. A big head on a thin one would flop about.
const fn thickness(bone: usize) -> f32 {
    match bone {
        HEAD => 3.0,
        _ => 1.0,
    }
}

/// Where everything is that the bones hang on.
pub struct Joints {
    hips: (Vec3, Quat),
    chest: (Vec3, Quat),
    head: (Vec3, Quat),
    /// The shoulder, elbow and hand on each side.
    arms: [[Vec3; 3]; 2],
    /// The hip, knee and ankle, and how the foot is turned.
    legs: [[Vec3; 3]; 2],
    feet: [Quat; 2],
}

/// The side that an arm or leg is on, as the sign of x.
fn side(n: usize) -> f32 {
    if n == 0 { -1.0 } else { 1.0 }
}

/// Turns something that points down until it points from one place to another, without rolling it.
fn along(from: Vec3, to: Vec3, base: Quat) -> Quat {
    let way = (to - from).normalize_or(Vec3::NEG_Y);
    Quat::from_rotation_arc(base * Vec3::NEG_Y, way) * base
}

impl Joints {
    /// Those of the model, from between its feet.
    pub fn of_model() -> Self {
        let turned = Quat::IDENTITY;
        Self {
            hips: (HIPS, turned),
            chest: (CHEST, turned),
            head: (NECK, turned),
            arms: array::from_fn(|n| {
                let out = Vec3::new(side(n), 1.0, 1.0);
                let way = Vec3::new(ARMS_DROP.cos(), -ARMS_DROP.sin(), 0.0);
                [0.0, 1.0, 2.0].map(|bones| (SHOULDER + way * (bones * BONE)) * out)
            }),
            legs: array::from_fn(|n| {
                let out = Vec3::new(side(n), 1.0, 1.0);
                let way = Vec3::new(LEGS_SPREAD.sin(), -LEGS_SPREAD.cos(), 0.0);
                [0.0, THIGH, THIGH + SHIN].map(|far| (HIP + way * far) * out)
            }),
            feet: [turned; 2],
        }
    }

    /// Those of a walker who stands like this, and whose chest faces `facing`, as an angle about y from +z. `arms` are the
    /// shoulder, elbow and hand on the right and the left.
    pub fn of_walker(stance: &Stance, facing: f32, arms: [[Vec3; 3]; 2]) -> Self {
        let feet = stance.at - Vec3::Y;
        let front = Quat::from_rotation_y(facing);
        let chest = stance.lean * front;
        let hips = Quat::from_rotation_y(stance.hips);
        let on_torso = |part: Vec3| feet + Strides::leaned(stance.lean, front * part);
        Self {
            hips: (feet + hips * HIPS, hips),
            chest: (on_torso(CHEST), chest),
            head: (on_torso(NECK), front.slerp(chest, HEAD_LEANS)),
            arms: array::from_fn(|n| {
                let [shoulder, elbow, hand] = arms[n];
                let down = chest * Vec3::NEG_Y;
                let out = chest * Vec3::X * side(n);
                // Only as far as it hangs, so that a hand that holds something stays where it is.
                let hangs = (hand - shoulder).normalize_or_zero().dot(down).max(0.0);
                let hangs = hangs * hangs;
                let [by_elbow, by_hand] = ASIDE.map(|aside| out * (aside * hangs));
                [shoulder, elbow + by_elbow, hand + by_hand]
            }),
            legs: array::from_fn(|n| {
                let leg = &stance.legs[n];
                let aside = hips * Vec3::X * (side(n) * WIDER);
                [leg.hip, leg.knee, leg.ankle].map(|p| p + aside)
            }),
            feet: [0, 1].map(|n| stance.legs[n].turn),
        }
    }

    /// Where each bone hangs, and how it is turned.
    fn frames(&self) -> [(Vec3, Quat); COUNT] {
        let mut frames = [self.chest; COUNT];
        frames[BELLY] = self.hips;
        frames[HEAD] = self.head;
        for n in 0..2 {
            let [shoulder, elbow, hand] = self.arms[n];
            let upper = along(shoulder, elbow, self.chest.1);
            frames[UPPER_ARMS[n]] = (shoulder, upper);
            frames[FORE_ARMS[n]] = (elbow, along(elbow, hand, upper));
            let [hip, knee, ankle] = self.legs[n];
            let thigh = along(hip, knee, self.hips.1);
            frames[THIGHS[n]] = (hip, thigh);
            frames[SHINS[n]] = (knee, along(knee, ankle, thigh));
            frames[FEET[n]] = (ankle, self.feet[n]);
        }
        frames
    }

    /// The bones themselves, this thick.
    fn bones(&self, radius: f32) -> [Bone; COUNT] {
        let between = |a: Vec3, b: Vec3, from: f32, to: f32| {
            let way = (b - a).normalize_or_zero();
            [a + way * from, b - way * to]
        };
        let (hips, chest, head) = (self.hips.0, self.chest.0, self.head.0);
        let mut ends = [[Vec3::ZERO; 2]; COUNT];
        ends[TORSO] = [chest - Vec3::Y * 0.1, chest + Vec3::Y * 0.12];
        ends[BELLY] = [hips - Vec3::X * 0.09, hips + Vec3::X * 0.09];
        ends[HEAD] = [head + Vec3::Y * 0.1, head + Vec3::Y * 0.3];
        for n in 0..2 {
            let [shoulder, elbow, hand] = self.arms[n];
            ends[UPPER_ARMS[n]] = between(shoulder, elbow, FROM_JOINT, FROM_JOINT);
            ends[FORE_ARMS[n]] = between(elbow, hand, FROM_JOINT, 0.0);
            let [hip, knee, ankle] = self.legs[n];
            ends[THIGHS[n]] = between(hip, knee, FROM_JOINT, FROM_JOINT);
            ends[SHINS[n]] = between(knee, ankle, FROM_JOINT, FROM_JOINT);
            // Along the sole, from below the ankle to the toes.
            let low = ankle - Vec3::Y * (boot::ANKLE.y * 0.3);
            ends[FEET[n]] = [low - Vec3::Z * 0.04, low + Vec3::Z * 0.06];
        }
        array::from_fn(|n| Bone {
            ends: ends[n],
            radius: radius * thickness(n),
        })
    }
}

/// Somebody soft.
pub struct JellyMan {
    /// The id of the elastic thing.
    pub id: u32,
    /// Where its bones were when they were added.
    model: [(Vec3, Quat); COUNT],
}

impl JellyMan {
    /// Puts bones of this radius into an elastic model that stands in the world as it was made, see above. Returns
    /// that and the place between its feet.
    pub fn with_bones(world: &mut World, id: u32, radius: f32) -> Option<(Self, Vec3)> {
        let elastic = world.elastic_mut(id)?;
        let (lo, hi) = elastic.skin_bounds();
        let feet = ((lo + hi) * 0.5).with_y(lo.y);
        let joints = Joints::of_model();
        let bones = joints.bones(radius).map(|bone| Bone {
            ends: bone.ends.map(|p| p + feet),
            ..bone
        });
        elastic.add_bones(&bones);
        let model = joints.frames().map(|(at, turn)| (at + feet, turn));
        Some((Self { id, model }, feet))
    }

    /// Moves the bones to where they should be at the end of the next step.
    pub fn follow(&self, world: &mut World, joints: &Joints) {
        let Some(elastic) = world.elastic_mut(self.id) else {
            return;
        };
        let now = joints.frames();
        let shifts: [Shift; COUNT] = array::from_fn(|n| Shift::between(self.model[n], now[n]));
        elastic.move_bones(&shifts);
    }

    /// Whether there is enough left of them to walk: the chest, the belly, the head and both legs.
    pub fn can_walk(&self, world: &World) -> bool {
        const ENOUGH: f32 = 0.5;
        let Some(elastic) = world.elastic(self.id).filter(|e| e.has_bones()) else {
            return false;
        };
        let needed = [TORSO, BELLY, HEAD].into_iter().chain(THIGHS).chain(SHINS);
        needed
            .into_iter()
            .all(|bone| elastic.bone_left(bone) > ENOUGH)
    }

    /// Takes the bones out, so that they collapse.
    pub fn go_limp(&self, world: &mut World) {
        if let Some(elastic) = world.elastic_mut(self.id) {
            elastic.drop_bones();
            // Or his own shape would hold him up like a statue.
            elastic.elasticity.flex = elastic.elasticity.flex.max(LIMP);
        }
    }
}

/// Where the front is of somebody who looks along this, as an angle about y from +z.
pub fn facing(front: Vec3) -> f32 {
    if front.with_y(0.0).length_squared() < 1e-9 {
        return PI;
    }
    front.x.atan2(front.z)
}

#[cfg(test)]
mod tests;
