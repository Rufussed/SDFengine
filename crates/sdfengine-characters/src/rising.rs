//! How somebody gets up with the help of their arms, as poses and nothing else. They roll onto their belly and fold their
//! arms in, with the hands on the ground beside their ribs. The arms push up the chest, the knees come in under the
//! hips, one foot is put down in front, and from that they stand up. The hands stay where they are while they push.
//!
//! `fallen.rs` has the limbs of the player follow this, but anybody could.

use crate::{
    boot,
    enemies::ease,
    pose::{Gait, Pose},
    ragdoll::{ARMS, FEET, FORE_ARMS, HANDS, HEAD, HIPS, LEGS, LIMBS, SHOULDERS, SPINE2, UP_LEGS},
    strides::Strides,
};
use glam::{Quat, Vec3};
use sdfengine_core::maths;

/// How long each part of it takes, compared to the others: folding the arms in, pushing up the chest, getting on all
/// fours, putting a foot in front, and standing up. Rolling over from the back takes this much on top.
const TAKES: [f32; 5] = [0.5, 0.45, 0.5, 0.65, 0.6];
const ROLLS: f32 = 0.5;
/// The leg that comes forward: 0 is the right one.
const LEADS: usize = 0;

/// All places are as seen from where they will stand, with z to the front, in metres for the usual size. So they start
/// behind that, as the foot that comes forward is put down there.
///
/// Where the belly is when they lie.
pub(crate) const BELLY: f32 = -0.47;
/// The wrist of the left hand while it is on the ground.
const HAND: Vec3 = Vec3::new(0.36, 0.08, -0.17);
/// Where the hand on the side of the foot in front pushes down on its knee, from that knee.
const ON_KNEE: Vec3 = Vec3::new(0.03, 0.12, -0.03);

/// How far the foot is lifted on its way to the front.
const LIFTS: f32 = 0.1;

/// How they hold themselves, without the arms: where the belly is, and how far everything leans forward from upright, in
/// radians. Of the legs, the one that comes forward is first.
struct Key {
    belly: [f32; 2],
    chest: f32,
    hips: f32,
    head: f32,
    thighs: [f32; 2],
    shins: [f32; 2],
    feet: [f32; 2],
}

const PRONE: Key = Key {
    belly: [0.17, BELLY],
    chest: 1.5,
    hips: 1.55,
    head: 1.15,
    thighs: [1.5, 1.5],
    shins: [1.55, 1.55],
    feet: [2.7, 2.7],
};
/// The arms have pushed up the chest, and the legs still lie there.
const CHEST_UP: Key = Key {
    belly: [0.25, BELLY - 0.03],
    chest: 1.0,
    hips: 1.3,
    head: 0.6,
    thighs: [1.35, 1.35],
    shins: [1.6, 1.6],
    feet: [2.7, 2.7],
};
const ON_ALL_FOURS: Key = Key {
    belly: [0.55, -0.56],
    chest: 1.4,
    hips: 1.25,
    head: 0.85,
    thighs: [-0.4, -0.4],
    shins: [1.5, 1.5],
    feet: [2.7, 2.7],
};
/// One foot in front, and the other knee on the ground.
const ON_ONE_KNEE: Key = Key {
    belly: [0.66, -0.4],
    chest: 0.4,
    hips: 0.2,
    head: 0.3,
    thighs: [-1.5, 0.1],
    shins: [0.1, 1.5],
    feet: [0.0, 2.3],
};

/// When each limb starts to move and when it gets there, as shares of the part. Before they roll over, they draw in
/// their arms and legs.
fn folds(limb: usize) -> [f32; 2] {
    match limb {
        SPINE2 | HIPS | HEAD => [0.3, 1.0],
        _ => [0.0, 0.55],
    }
}

/// The hips are highest while the thighs go past upright. The chest is level by then, or the arms would be too short.
fn crawls(limb: usize) -> [f32; 2] {
    if limb == SPINE2 {
        [0.0, 0.5]
    } else {
        [0.0, 1.0]
    }
}

/// The hand on the side of the foot in front comes off the ground with that, and the other one pushes a little longer.
fn steps(limb: usize) -> [f32; 2] {
    match limb {
        _ if [ARMS, FORE_ARMS, HANDS]
            .iter()
            .any(|arms| arms[LEADS] == limb) =>
        {
            [0.0, 0.8]
        }
        _ if [ARMS, FORE_ARMS, HANDS]
            .iter()
            .any(|arms| arms[1 - LEADS] == limb) =>
        {
            [0.3, 1.0]
        }
        _ => [0.0, 1.0],
    }
}

fn together(_: usize) -> [f32; 2] {
    [0.0, 1.0]
}

/// How somebody lies who is about to get up, and what becomes of that.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rising {
    /// How they lie.
    pub lay: Pose,
    /// Where they will stand, and which way they face by now, as an angle about y from +z.
    pub feet: Vec3,
    pub yaw: f32,
    /// When each part is over, as shares of all of it.
    ends: [f32; 5],
}

/// Where somebody faces who gets up like this, as an angle about y from +z: where their head is. Whoever lies on
/// their back rolls over first.
pub(crate) fn faces(chest: Quat) -> f32 {
    let (front, up) = (chest * Vec3::Z, chest * Vec3::Y);
    let faces = if front.y > 0.5 { up } else { front + up };
    maths::atan2(faces.x, faces.z)
}

impl Rising {
    pub fn new(lay: Pose, feet: Vec3, yaw: f32) -> Self {
        let on_back = (lay.turns[SPINE2] * Vec3::Z).y.max(0.0);
        let mut takes = TAKES;
        takes[0] += ROLLS * on_back;
        let all: f32 = takes.iter().sum();
        let mut until = 0.0;
        let ends = takes.map(|time| {
            until += time / all;
            until
        });
        Self {
            lay,
            feet,
            yaw,
            ends,
        }
    }

    /// From when on they can turn around, as a share of all of it. Before that their hands are on the ground.
    pub fn turns_from(&self) -> f32 {
        self.ends[2]
    }

    /// How they hold themselves this far through it, from 0 to 1.
    pub fn pose(&self, share: f32) -> Pose {
        let part = (self.ends.iter()).position(|end| share < *end).unwrap_or(4);
        let from = if part == 0 { 0.0 } else { self.ends[part - 1] };
        let share = ((share - from) / (self.ends[part] - from)).clamp(0.0, 1.0);
        let ground = self.feet.y;
        match part {
            0 => {
                let prone = self.pushing(&PRONE, &PRONE, 0.0, together);
                // They may lie in a hollow, so not all at once.
                let pose = self.lay.limbs_towards(&prone, share, folds);
                // Arms and legs that they roll over give, instead of lifting them. In the end they do lie on them.
                let limbs: Vec<usize> = (0..LIMBS.len())
                    .filter(|limb| ![SPINE2, HIPS, HEAD].contains(limb))
                    .collect();
                let trunk = pose.above_without(&limbs, ground, ease(4.0 * share));
                trunk.towards(&pose.above(ground, 1.0), ease(2.0 * share - 1.0))
            }
            1 => self.pushing(&PRONE, &CHEST_UP, share, together),
            2 => self.pushing(&CHEST_UP, &ON_ALL_FOURS, share, crawls),
            3 => {
                let from = self.pushing(&ON_ALL_FOURS, &ON_ALL_FOURS, 0.0, together);
                let to = self.on_one_knee();
                let leg = [UP_LEGS[LEADS], LEGS[LEADS], FEET[LEADS]];
                let pose = from.limbs_towards(&to, share, steps);
                let mut pose = pose.above_without(&leg, ground, 1.0);
                // The foot goes through below the hips in a low arc.
                let share = ease(share);
                let arc = Vec3::Y * LIFTS * pose.size * 4.0 * share * (1.0 - share);
                let ankle = from.ankle(LEADS).lerp(to.ankle(LEADS), share) + arc;
                let mix = |from: f32, to: f32| from + (to - from) * share;
                let toes = mix(ON_ALL_FOURS.feet[0], ON_ONE_KNEE.feet[0]);
                let leans = mix(ON_ALL_FOURS.hips, ON_ONE_KNEE.hips);
                pose.put_foot(LEADS, ankle, toes, self.facing(), leans);
                pose
            }
            _ => {
                let stands = Pose::running(&self.strides(), self.yaw, Gait::default());
                let pose = self.on_one_knee().limbs_towards(&stands, share, together);
                self.with_foot_down(pose.above(ground, 1.0))
            }
        }
    }

    fn facing(&self) -> Quat {
        Quat::from_rotation_y(self.yaw)
    }

    /// Their legs once they stand.
    fn strides(&self) -> Strides {
        let mut strides = Strides::new(self.feet, self.lay.size, self.yaw);
        strides.in_air = 0.0;
        strides
    }

    /// Puts the foot in front where it will be when they stand.
    fn with_foot_down(&self, mut pose: Pose) -> Pose {
        let ankle = self.strides().soles()[LEADS] + Vec3::Y * (boot::ANKLE.y * pose.size);
        pose.put_foot(LEADS, ankle, 0.0, self.facing(), 0.0);
        pose
    }

    /// A place that is given as seen from where they will stand.
    fn place(&self, at: Vec3) -> Vec3 {
        self.feet + self.facing() * at * self.lay.size
    }

    fn key(&self, key: &Key) -> Pose {
        let tilt = |angle: f32| self.facing() * Quat::from_rotation_x(angle);
        let mut pose = self.lay;
        let [high, ahead] = key.belly;
        pose.root = self.place(Vec3::new(0.0, high, ahead));
        pose.turns[HIPS] = tilt(key.hips);
        pose.turns[SPINE2] = tilt(key.chest);
        pose.turns[HEAD] = tilt(key.head);
        for n in 0..2 {
            pose.turns[SHOULDERS[n]] = pose.turns[SPINE2];
            let leg = usize::from(n != LEADS);
            pose.turns[UP_LEGS[n]] = tilt(key.thighs[leg]);
            pose.turns[LEGS[n]] = tilt(key.shins[leg]);
            pose.turns[FEET[n]] = tilt(key.feet[leg]);
            // Whoever needs them elsewhere moves them from there.
            pose.hang_arm(n, 0.35);
        }
        pose
    }

    /// Between two of those with both hands on the ground.
    fn pushing(&self, from: &Key, to: &Key, share: f32, order: fn(usize) -> [f32; 2]) -> Pose {
        let pose = self.key(from).limbs_towards(&self.key(to), share, order);
        // The hands are put down after that.
        self.with_hands_down(pose.above_without(&HANDS, self.feet.y, 1.0))
    }

    fn with_hands_down(&self, mut pose: Pose) -> Pose {
        let back = self.facing() * Vec3::new(0.0, 0.5, -1.0);
        for (n, side) in [-1.0, 1.0].into_iter().enumerate() {
            let hand = self.place(HAND * Vec3::new(side, 1.0, 1.0));
            // The elbows stay close to the body.
            let out = self.facing() * Vec3::X * side * 0.35;
            pose.put_hand(n, hand, back + out);
            pose.lay_hand(n, self.facing());
        }
        pose
    }

    /// With a hand on the knee in front, and the other one hanging down.
    fn on_one_knee(&self) -> Pose {
        let pose = self.key(&ON_ONE_KNEE).above(self.feet.y, 1.0);
        let mut pose = self.with_foot_down(pose);
        let facing = self.facing();
        let knee = pose.knee(LEADS);
        let side = if LEADS == 0 { -1.0 } else { 1.0 };
        let hand = knee + facing * (ON_KNEE * Vec3::new(side, 1.0, 1.0)) * pose.size;
        pose.put_hand(LEADS, hand, facing * Vec3::new(side, 0.0, -0.6));
        pose.hang_arm(1 - LEADS, 0.35);
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pose::tests::assert_joints_hold;

    /// Somebody who lies on their belly or on their back, with their arms and legs anyhow.
    fn lies(on_back: bool) -> Rising {
        let mut lay = Pose::crouching();
        let over = Quat::from_rotation_x(if on_back { -1.5 } else { 1.5 });
        lay.turns = lay.turns.map(|turn| over * turn);
        lay.root = Vec3::new(0.0, 0.2, if on_back { 0.47 } else { -0.47 });
        let yaw = faces(lay.turns[SPINE2]);
        Rising::new(lay.above(0.0, 1.0), Vec3::ZERO, yaw)
    }

    #[test]
    fn they_get_up_over_their_hands_and_one_knee() {
        for on_back in [false, true] {
            let rising = lies(on_back);
            let mut was = rising.lay.places();
            for step in 0..=200 {
                let share = step as f32 / 200.0;
                let pose = rising.pose(share);
                assert_joints_hold(&pose, &format!("{share} on_back {on_back}"));
                // Nothing jumps, and nothing gets into the ground.
                let places = pose.places();
                for (limb, (a, b)) in was.iter().zip(places).enumerate() {
                    let far = a.0.distance(b.0);
                    assert!(far < 0.06, "limb {limb} by {far} at {share}");
                    // Except for a limb that they roll over. The ground itself holds that back.
                    let may_sink = ![SPINE2, HIPS, HEAD].contains(&limb) && share < rising.ends[0];
                    assert!(
                        b.0.y > 0.03 || may_sink,
                        "limb {limb} at {} at {share}",
                        b.0
                    );
                }
                was = places;
                // While they push, their hands stay where they are.
                if share > rising.ends[0] && share < rising.ends[2] {
                    for n in 0..2 {
                        let hand = rising.place(HAND * Vec3::new([-1.0, 1.0][n], 1.0, 1.0));
                        let off = pose.wrist(n).distance(hand);
                        assert!(off < 0.06, "hand {n} is off by {off} at {share}");
                    }
                }
            }
            let chest = |share| rising.pose(share).places()[SPINE2].0.y;
            let heights = rising.ends.map(chest);
            println!(
                "on their back {on_back}: {heights:.2?} at {:.2?}",
                rising.ends
            );
            assert!(heights.is_sorted() && heights[0] < 0.25 && heights[4] > 1.3);
        }
    }
}
