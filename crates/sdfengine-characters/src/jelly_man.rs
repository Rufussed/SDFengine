//! A character that is all soft, such as a gingerbread man of jelly: one elastic thing with the bones of a human in
//! it. The bones go wherever those of a walker go, see `lab.rs`, and the rest hangs on them and wobbles.
//!
//! The joints of the model come from an armature in the level, see `build.rs`, or are about where [`Build::default`]
//! has them. It stands on both feet. The walker always is 2 m tall, and somebody with other proportions does the same with
//! bones of their own length. All places here are in metres.
//!
//! As with the ragdolls in `props.rs`, the right arm and leg come first. Somebody who faces +z has them at lower x.

use crate::{
    arms::{BONE, SHOULDER},
    boot,
    lab::Stance,
    strides::{self, Strides},
};
use build::{Build, Standing};
use glam::{Quat, Vec3};
use sdfengine_core::{
    elastic::{Bone, Shift},
    maths,
    physics::World,
};
use std::{array, f32::consts::PI};

pub mod build;
mod figure;

/// What the names of such a character and its parts start with in a level: all of it hangs on `humanoidCreature`.
pub const KIND: &str = "humanoid";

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

/// What they are called in an armature, for whoever made one.
const NAMES: [&str; COUNT] = [
    "Spine2",
    "Hips",
    "Head",
    "RightArm",
    "LeftArm",
    "RightForeArm",
    "LeftForeArm",
    "RightUpLeg",
    "LeftUpLeg",
    "RightLeg",
    "LeftLeg",
    "RightFoot",
    "LeftFoot",
];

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
    pub fn of_model(build: &Build) -> Self {
        let turned = Quat::IDENTITY;
        Self {
            hips: (build.hips, turned),
            chest: (build.chest, turned),
            head: (build.neck, turned),
            arms: build.arms,
            legs: build.legs,
            feet: [turned; 2],
        }
    }

    /// Those of a walker with this build who stands like this, and whose chest faces `facing`, as an angle about y from
    /// +z. `arms` are the shoulder, elbow and hand on the right and the left of somebody with the usual build.
    pub fn of_walker(build: &Build, stance: &Stance, facing: f32, arms: [[Vec3; 3]; 2]) -> Self {
        let feet = stance.at - Vec3::Y;
        let front = Quat::from_rotation_y(facing);
        let chest = stance.lean * front;
        let hips = Quat::from_rotation_y(stance.hips);
        // They stand on the same ground, so longer legs put all of the rest higher up.
        let [taller, straighter] = build.rises().map(|rise| Vec3::Y * rise);
        let on_torso = |part: Vec3| {
            let part = part + straighter - taller;
            feet + taller + Strides::leaned(stance.lean, front * part)
        };
        Self {
            hips: (feet + hips * (build.hips + straighter), hips),
            chest: (on_torso(build.chest), chest),
            head: (on_torso(build.neck), front.slerp(chest, HEAD_LEANS)),
            arms: array::from_fn(|n| {
                let [shoulder, elbow, hand] = arms[n];
                let down = chest * Vec3::NEG_Y;
                let out = chest * Vec3::X * side(n);
                // Only as far as it hangs, so that a hand that holds something stays where it is.
                let hangs = (hand - shoulder).normalize_or_zero().dot(down).max(0.0);
                let hangs = hangs * hangs;
                let [by_elbow, by_hand] = ASIDE.map(|aside| out * (aside * hangs));
                let (elbow, hand) = (elbow + by_elbow, hand + by_hand);
                // Their own arm points the same way, from their own shoulder.
                let usual = SHOULDER * Vec3::new(side(n), 1.0, 1.0);
                let own = shoulder + chest * (build.arms[n][0] + straighter - usual);
                let [upper, fore] = Build::lengths(build.arms[n]).map(|length| length / BONE);
                let own_elbow = own + (elbow - shoulder) * upper;
                [own, own_elbow, own_elbow + (hand - elbow) * fore]
            }),
            legs: array::from_fn(|n| {
                let leg = &stance.legs[n];
                let model = build.legs[n];
                let aside = hips * Vec3::X * (model[0].x - side(n) * strides::HIP[0]);
                let hip = leg.hip + aside + taller;
                let ankle = leg.ankle + aside + Vec3::Y * (model[2].y - boot::ANKLE.y);
                let front = leg.knee - (leg.hip + leg.ankle) * 0.5;
                let (knee, ankle) = strides::bend_leg(hip, ankle, front, Build::lengths(model));
                [hip, knee, ankle]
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

    /// The bones of the model itself, this thick, for somebody of this size.
    fn bones(&self, radius: f32, size: f32) -> [Bone; COUNT] {
        let between = |a: Vec3, b: Vec3, from: f32, to: f32| {
            let way = (b - a).normalize_or_zero();
            [a + way * (from * size), b - way * (to * size)]
        };
        let (hips, chest, head) = (self.hips.0, self.chest.0, self.head.0);
        let mut ends = [[Vec3::ZERO; 2]; COUNT];
        ends[TORSO] = [
            chest - Vec3::Y * (0.1 * size),
            chest + Vec3::Y * (0.12 * size),
        ];
        // Half of the way to the hip joints.
        ends[BELLY] = [0, 1].map(|n| hips + Vec3::X * (self.legs[n][0].x * 0.5));
        ends[HEAD] = [head + Vec3::Y * (0.1 * size), head + Vec3::Y * (0.3 * size)];
        for n in 0..2 {
            let [shoulder, elbow, hand] = self.arms[n];
            ends[UPPER_ARMS[n]] = between(shoulder, elbow, FROM_JOINT, FROM_JOINT);
            ends[FORE_ARMS[n]] = between(elbow, hand, FROM_JOINT, 0.0);
            let [hip, knee, ankle] = self.legs[n];
            ends[THIGHS[n]] = between(hip, knee, FROM_JOINT, FROM_JOINT);
            ends[SHINS[n]] = between(knee, ankle, FROM_JOINT, FROM_JOINT);
            // Along the sole, from below the ankle to the toes.
            let low = ankle - Vec3::Y * (boot::ANKLE.y * 0.3 * size);
            ends[FEET[n]] = [low - Vec3::Z * (0.04 * size), low + Vec3::Z * (0.06 * size)];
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
    /// How they are built, and how they stood when they got their bones: the place between their feet on the ground.
    pub build: Build,
    pub stood: Standing,
    /// Where the bones were then.
    model: [(Vec3, Quat); COUNT],
}

impl JellyMan {
    /// Puts bones of this radius into an elastic model with the usual build that stands in the world as it was made, with
    /// its front towards +z.
    pub fn with_bones(world: &mut World, id: u32, radius: f32) -> Option<Self> {
        let (lo, hi) = world.elastic(id)?.skin_bounds();
        let stood = Standing {
            at: ((lo + hi) * 0.5).with_y(lo.y),
            faces: 0.0,
        };
        Self::put_in(world, id, radius, Build::default(), stood).ok()
    }

    /// The same for one with an armature, given as the names and places of its bones. Says what is wrong if they don't
    /// fit.
    pub fn with_armature(
        world: &mut World,
        id: u32,
        radius: f32,
        bones: &[(String, Vec3)],
    ) -> Result<Self, String> {
        let (build, mut stood) = Build::read(bones)?;
        let elastic = world.elastic(id).ok_or("isn't there")?;
        // On the ground that the soles are on, and not at the ankles.
        stood.at.y = elastic.skin_bounds().0.y;
        let build = build.seen_from(stood.at, Quat::from_rotation_y(stood.faces));
        Self::put_in(world, id, radius, build, stood)
    }

    fn put_in(
        world: &mut World,
        id: u32,
        radius: f32,
        build: Build,
        stood: Standing,
    ) -> Result<Self, String> {
        let elastic = world.elastic_mut(id).ok_or("isn't there")?;
        let turn = Quat::from_rotation_y(stood.faces);
        let joints = Joints::of_model(&build);
        let size = build.size();
        let bones = joints.bones(radius * size, size).map(|bone| Bone {
            ends: bone.ends.map(|p| stood.at + turn * p),
            ..bone
        });
        elastic.add_bones(&bones);
        let outside = (0..COUNT).filter(|bone| elastic.bone_left(*bone) == 0.0);
        let outside: Vec<&str> = outside.map(|bone| NAMES[bone]).collect();
        if !outside.is_empty() {
            elastic.drop_bones();
            return Err(format!("has bones outside of it: {}", outside.join(", ")));
        }
        let model = joints
            .frames()
            .map(|(at, by)| (stood.at + turn * at, turn * by));
        Ok(Self {
            id,
            build,
            stood,
            model,
        })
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
    maths::atan2(front.x, front.z)
}

#[cfg(test)]
mod tests;
