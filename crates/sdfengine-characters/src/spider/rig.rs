//! How she is built: which parts move as one, how long her legs are, and how a leg bends to get its tip somewhere.
//! All of that is measured from the pose that she stands in when the level starts.

use super::Place;
use glam::{Mat3, Quat, Vec3};
use sdfengine_core::maths;
use sdfengine_core::rig::RigPart;

/// Which ones there are, in a ring around her body: along her left side from the front, and back along the right one.
pub(super) const LEGS: [&str; 8] = ["L1", "L2", "L3", "L4", "R4", "R3", "R2", "R1"];
const BONES: [&str; 4] = ["coxa", "femur", "tibia", "foot"];
/// Whatever is called this is on the head, however it is parented.
const FACE: [&str; 6] = ["eye", "lip", "mouth", "bite", "tongue", "tooth"];
/// This is part of the abdomen.
const TAIL: [&str; 2] = ["hourglass", "spinneret"];
/// What an unusually short leg can still be stretched to, as a share of its length.
const STRETCH: f32 = 0.995;
/// How far the foot joint curls in towards the body, in radians. Below zero it bends out a little.
const CURLS: [f32; 2] = [-0.25, 2.1];
/// How much it matters to a foot that it curls like when she stands, next to pointing the right way.
const EASE: f32 = 0.15;
/// The tip stays this much further from the second joint than where the knee would be folded all the way.
const FOLDED: f32 = 1.1;
/// The section above the knee always points outwards at least this much, as the cosine of an angle.
const KNEE_OUT: f32 = 0.0;
/// How much higher a leg is held up when it has nothing to stand on than when she stands, in radians. Its tip is about
/// as high as the hip then, like in the middle of a step.
const LIFTS: f32 = 0.45;
/// How far out a straight leg has its tip, as a share of where the knee would be right above the hip.
const OPEN: f32 = 1.05;
/// The hip swings by up to this much to either side, in radians.
const SWINGS: f32 = 0.6;
/// A leg turns to the side as if its foot was at least this far out from the hip, in metres.
const OUTWARD: f32 = 0.25;

/// A leg, as seen from her body, which faces +z with y up.
#[derive(Clone, Debug)]
pub(super) struct Leg {
    /// The segments of its four parts.
    pub segments: [usize; 4],
    /// Where the hip, the three joints after that, and the tip are when she stands.
    pub joints: [Vec3; 5],
    /// How the parts are turned then.
    turns: [Quat; 4],
    /// The level direction from the hip to the tip.
    pub out: Vec3,
    /// Which one of `LEGS` it is.
    pub which: usize,
    /// How far the foot joint curls in when she stands, and how far the foot leans in from straight down then, both in
    /// radians.
    pub curl: f32,
    pub leans: f32,
}

#[derive(Clone, Debug)]
pub(super) struct Rig {
    /// Where each segment is when she stands, as seen from her body. The first one is the body itself.
    pub rest: Vec<Place>,
    pub legs: Vec<Leg>,
    /// The segments of the neck from the body up, and that of the head.
    pub neck: Vec<usize>,
    pub head: Option<usize>,
    pub waist: Option<usize>,
    pub abdomen: Option<usize>,
    /// Which segment each hangs on.
    pub holders: Vec<Option<usize>>,
    /// How high her body is above her feet, in metres.
    pub height: f32,
}

/// A turn that puts the y axis along `along`, and the x axis as close to `side` as that allows.
fn basis(along: Vec3, side: Vec3) -> Quat {
    let y = along.normalize_or(Vec3::Y);
    let x = side
        .reject_from_normalized(y)
        .try_normalize()
        .unwrap_or_else(|| y.any_orthonormal_vector());
    Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y)))
}

/// The two directions that a leg bends in, for one that goes from its first joint to its tip like this: the axis that
/// its joints turn about, and where the knee is.
fn bends(way: Vec3, dir: Vec3) -> (Vec3, Vec3) {
    let along = way.normalize_or(dir);
    let axis = dir.cross(Vec3::Y);
    let axis = axis.reject_from_normalized(along).normalize_or(axis);
    (axis, axis.cross(along))
}

/// The angle from one direction to another around an axis, in radians.
fn angle(from: Vec3, to: Vec3, axis: Vec3) -> f32 {
    maths::atan2(from.cross(to).dot(axis), from.dot(to))
}

impl Rig {
    /// Sorts the parts of one creature. Returns the segment of each part as well, or nothing if she has no body or
    /// hardly any legs. `tip` gives the point of a part that is furthest from its joint.
    pub fn new(parts: &[RigPart], tip: impl Fn(usize) -> Vec3) -> Option<(Self, Vec<usize>)> {
        let find = |name: &str| parts.iter().position(|part| part.name == name);
        let body = find("body")?;
        let root = Place::from_parts(parts[body].at, parts[body].turn);
        let mut rig = Self {
            rest: Vec::new(),
            legs: Vec::new(),
            neck: Vec::new(),
            head: None,
            waist: None,
            abdomen: None,
            holders: Vec::new(),
            height: 0.0,
        };
        let mut segments = vec![0; parts.len()];
        let mut add = |rig: &mut Self, part: usize, holder: Option<usize>| {
            let place = Place::from_parts(parts[part].at, parts[part].turn);
            rig.rest.push(root.inv_mul(&place));
            rig.holders.push(holder);
            segments[part] = rig.rest.len() - 1;
            rig.rest.len() - 1
        };
        add(&mut rig, body, None);
        rig.waist = find("waist").map(|part| add(&mut rig, part, Some(0)));
        let holder = rig.waist.or(Some(0));
        rig.abdomen = find("abdomen").map(|part| add(&mut rig, part, holder));
        let mut above = 0;
        for n in 1.. {
            let Some(part) = find(&format!("neck-{n}")) else {
                break;
            };
            above = add(&mut rig, part, Some(above));
            rig.neck.push(above);
        }
        rig.head = find("head").map(|part| add(&mut rig, part, Some(above)));
        for (which, leg) in LEGS.iter().enumerate() {
            let Some(bones) = BONES
                .iter()
                .map(|bone| find(&format!("{bone}-{leg}")))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let mut ids = [0; 4];
            let mut holder = 0;
            for (id, &part) in ids.iter_mut().zip(&bones) {
                *id = add(&mut rig, part, Some(holder));
                holder = *id;
            }
            let end = root.inverse_transform_point(tip(bones[3]));
            let at = ids.map(|id| rig.rest[id].translation);
            let joints = [at[0], at[1], at[2], at[3], end];
            let turns = ids.map(|id| rig.rest[id].rotation);
            rig.legs.push(Leg::new(which, ids, joints, turns));
        }
        if rig.legs.len() < 4 {
            return None;
        }
        let feet: f32 = rig.legs.iter().map(|leg| leg.joints[4].y).sum();
        rig.height = -feet / rig.legs.len() as f32;
        for (part, segment) in parts.iter().zip(&mut segments) {
            if *segment == 0 {
                let is = |words: &[&str]| words.iter().any(|word| part.name.starts_with(word));
                *segment = match () {
                    () if is(&FACE) => rig.head.unwrap_or(0),
                    () if is(&TAIL) => rig.abdomen.unwrap_or(0),
                    () => 0,
                };
            }
        }
        Some((rig, segments))
    }
}

/// The name of the part that a part without a joint of its own hangs on, or none if that is whatever its segment is made
/// of. Her armature has the same order.
pub(super) fn hangs_on(name: &str) -> Option<String> {
    name.strip_prefix("fang").map(|rest| format!("jaw{rest}"))
}

impl Leg {
    fn new(which: usize, segments: [usize; 4], joints: [Vec3; 5], turns: [Quat; 4]) -> Self {
        let [hip, one, _, three, tip] = joints;
        let out = (tip - hip).with_y(0.0).normalize_or(Vec3::Z);
        let (axis, _) = bends(tip - one, out);
        let (shin, foot) = (three - joints[2], tip - three);
        Self {
            segments,
            joints,
            turns,
            out,
            which,
            // The axis is the one that turns a foot outwards.
            curl: -angle(shin, foot, axis),
            leans: -angle(Vec3::NEG_Y, foot, axis),
        }
    }

    /// Where the tip is if the last part of the leg is there.
    pub fn tip_of(&self, foot: Place) -> Vec3 {
        foot * (self.turns[3].inverse() * (self.joints[4] - self.joints[3]))
    }

    /// How far the tip can be from the hip at most, in metres.
    pub fn reach(&self) -> f32 {
        self.joints.windows(2).map(|j| j[0].distance(j[1])).sum()
    }

    /// How far the tip is from the knee if the foot joint curls this much, and the angle between the way there and the
    /// tibia. The two of them bend like a single part, once it is known how much that is.
    fn lower(&self, curl: f32) -> (f32, f32) {
        let [_, _, two, three, tip] = self.joints;
        let (shin, foot) = (two.distance(three), three.distance(tip));
        let (along, aside) = (shin + foot * maths::cos(curl), foot * maths::sin(curl));
        (maths::hypot(along, aside), maths::atan2(aside, along))
    }

    /// Moves the tip out to where the leg can bend that much, if it is too close to the hip. A foot goes around the hip
    /// like that, and never through it. The straighter its last joint is to be, from 0 to 1, the further out that is.
    pub fn around(&self, foot: Vec3, straight: f32) -> Vec3 {
        let [_, one, two, ..] = self.joints;
        let (upper, long) = (one.distance(two), self.lower(CURLS[1] * (1.0 - straight)).0);
        let least = FOLDED * 1.05 * (upper - long).abs();
        // Any closer, a straight leg would have its knee over the hip.
        let open = (long * long - upper * upper).max(0.0).sqrt();
        let least = least.max(OPEN * open * straight);
        let way = foot - one;
        let out = way.dot(self.out);
        let aside = way - self.out * out;
        let room = least * least - aside.length_squared();
        foot + self.out * (room.max(0.0).sqrt() - out).max(0.0) * f32::from(room > 0.0)
    }

    /// Where the second joint is if the tip is to get to `foot`, and the level direction that the leg points in.
    fn first(&self, foot: Vec3) -> (Vec3, Vec3) {
        let [hip, one, ..] = self.joints;
        // A foot that is on the other side of the hip, under an edge, doesn't turn the leg around.
        let level = (foot - hip).with_y(0.0);
        let inward = (OUTWARD - level.dot(self.out)).max(0.0);
        let dir = (level + self.out * inward).normalize_or(self.out);
        // It also swings less and less the further it has to, or it would run into the next one.
        let angle = angle(self.out, dir, Vec3::Y);
        let dir = Quat::from_rotation_y(SWINGS * maths::tanh(angle / SWINGS)) * self.out;
        // The hip swings from side to side, and the knee does the rest.
        let first = one - hip;
        let at = hip + dir * first.with_y(0.0).length() + Vec3::Y * first.y;
        (at, dir)
    }

    /// All joints and the tip if that is at `foot`, or as close to it as the leg gets, and the axis that they turn
    /// about.
    fn bend(&self, foot: Vec3, curl: f32) -> ([Vec3; 5], Vec3) {
        let [hip, one, two, three, _] = self.joints;
        let (new_one, dir) = self.first(foot);
        let (upper, (long, aside)) = (one.distance(two), self.lower(curl));
        let way = foot - new_one;
        let far = way
            .length()
            .clamp((upper - long).abs() * 1.02 + 1e-3, (upper + long) * STRETCH);
        let along = way.normalize_or(dir);
        let (axis, up) = bends(way, dir);
        let share = (upper * upper - long * long + far * far) / (2.0 * far);
        let high = (upper * upper - share * share).max(0.0).sqrt();
        let new_two = new_one + along * share + up * high;
        let new_tip = new_one + along * far;
        let lower = (new_tip - new_two).normalize_or(-up);
        let shin = lower * maths::cos(aside) + axis.cross(lower) * maths::sin(aside);
        let new_three = new_two + shin * two.distance(three);
        ([hip, new_one, new_two, new_three, new_tip], axis)
    }

    /// The tip and the curl of a leg that is on its way home from there, with each of its joints turned by this much at
    /// most, in radians. Home is how she stands, but held up, where no other leg gets.
    pub fn homeward(&self, foot: Vec3, curl: f32, most: f32) -> (Vec3, f32) {
        let (now, _) = self.bend(foot, curl);
        let lift = Quat::from_axis_angle(self.out.cross(Vec3::Y), LIFTS);
        let mut joints = now;
        let mut ways = [Vec3::ZERO; 4];
        for n in 0..4 {
            let home = self.joints[n + 1] - self.joints[n];
            let long = home.length();
            let home = if n == 0 { home } else { lift * home };
            let is = (now[n + 1] - now[n]).normalize_or(home);
            let to = Quat::from_rotation_arc(is, home.normalize_or(is));
            let angle = to.to_axis_angle().1;
            ways[n] = Quat::IDENTITY.slerp(to, (most / angle.max(1e-4)).min(1.0)) * is;
            joints[n + 1] = joints[n] + ways[n] * long;
        }
        let (axis, _) = bends(joints[4] - joints[1], self.out);
        (joints[4], -angle(ways[2], ways[3], axis))
    }

    /// How far the foot joint curls in best so that the foot points in this direction with its tip there, without
    /// bending much further than it is used to.
    pub fn curl_for(&self, foot: Vec3, points: Vec3) -> f32 {
        const TRIES: usize = 24;
        let cost = |curl: f32| {
            let (joints, _) = self.bend(foot, curl);
            let off = (joints[4] - joints[3]).angle_between(points);
            let misses = joints[4].distance(foot);
            off * off + EASE * maths::powi(curl - self.curl, 2) + 50.0 * misses
        };
        let [least, most] = CURLS;
        (0..=TRIES)
            .map(|n| least + (most - least) * n as f32 / TRIES as f32)
            .chain([self.curl])
            .min_by(|&a, &b| cost(a).total_cmp(&cost(b)))
            .unwrap_or(self.curl)
    }

    /// The same curl, or less of it if the leg has to be longer to get its tip there, or more if it has to be shorter.
    pub fn fitting(&self, foot: Vec3, curl: f32) -> f32 {
        let far = foot.distance(self.first(foot).0);
        let upper = self.joints[1].distance(self.joints[2]);
        let mut curl = curl;
        while curl > 0.0 && (upper + self.lower(curl).0) * STRETCH < far {
            curl -= 0.02;
        }
        while curl < CURLS[1] && (upper - self.lower(curl).0).abs() * FOLDED > far {
            curl += 0.02;
        }
        // Otherwise the knee would go over the hip and into her body.
        let leans_in = |curl: f32| {
            let ([_, one, two, ..], _) = self.bend(foot, curl);
            (two - one).normalize_or(self.out).dot(self.out) < KNEE_OUT
        };
        while curl < CURLS[1] && leans_in(curl) {
            curl += 0.04;
        }
        curl
    }

    /// Where the parts are if the tip is at `foot`, or as close to it as the leg gets, with the foot joint curled in
    /// this much.
    pub fn solve(&self, foot: Vec3, curl: f32) -> [Place; 4] {
        let old = self.joints;
        let (axis, _) = bends(old[4] - old[1], self.out);
        let (new, new_axis) = self.bend(foot, curl);
        std::array::from_fn(|n| {
            let was = basis(old[n + 1] - old[n], axis);
            let is = basis(new[n + 1] - new[n], new_axis);
            let turn = is * was.inverse() * self.turns[n];
            Place::from_parts(new[n], turn.normalize())
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A leg like hers, straight out along x.
    pub fn leg() -> Leg {
        let joints = [
            Vec3::new(0.5, 0.0, 0.0),
            Vec3::new(0.87, 0.16, 0.0),
            Vec3::new(1.5, 1.1, 0.0),
            Vec3::new(2.15, -0.72, 0.0),
            Vec3::new(2.42, -1.36, 0.0),
        ];
        let turns = std::array::from_fn(|n| basis(joints[n + 1] - joints[n], Vec3::Z));
        Leg::new(0, [1, 2, 3, 4], joints, turns)
    }

    #[test]
    fn a_leg_that_isnt_moved_stays_as_it_is() {
        let leg = leg();
        for (n, place) in leg.solve(leg.joints[4], leg.curl).iter().enumerate() {
            assert!(
                place.translation.distance(leg.joints[n]) < 1e-3,
                "{n}: {place:?}"
            );
            assert!(place.rotation.angle_between(leg.turns[n]) < 0.01, "{n}");
        }
    }

    #[test]
    fn its_tip_gets_to_wherever_it_can_and_nothing_comes_apart() {
        let leg = leg();
        let mut last: Option<[Place; 4]> = None;
        // Up in front of it, from below the body to far above.
        for step in 0..=100 {
            let angle = -1.4 + 2.8 * step as f32 / 100.0;
            let foot = leg.joints[1] + 2.0 * Vec3::new(maths::cos(angle), maths::sin(angle), 0.3);
            let places = leg.solve(foot, 0.3 + 1.5 * step as f32 / 100.0);
            for n in 0..4 {
                let long = leg.joints[n + 1] - leg.joints[n];
                let end = places[n] * (leg.turns[n].inverse() * long);
                let next = if n < 3 {
                    places[n + 1].translation
                } else {
                    foot
                };
                assert!(
                    end.distance(next) < 2e-3,
                    "{angle}, {n}: {end} and not {next}"
                );
            }
            if let Some(last) = last {
                for (was, is) in last.iter().zip(&places) {
                    assert!(was.rotation.angle_between(is.rotation) < 0.2, "at {angle}");
                }
            }
            last = Some(places);
        }
    }

    #[test]
    fn a_foot_points_outwards_when_she_stands_and_curls_in_to_grip_the_far_side_of_an_edge() {
        let leg = leg();
        assert!(leg.curl < 0.0 && leg.leans < -0.2, "{leg:?}");
        let tip = leg.joints[4];
        let points = |leans: f32| Vec3::new(-maths::sin(leans), -maths::cos(leans), 0.0);
        let stands = leg.curl_for(tip, points(leg.leans));
        assert!((stands - leg.curl).abs() < 0.05, "{stands}");
        let grips = leg.curl_for(tip, points(1.4));
        assert!(grips > leg.curl + 0.4, "{grips}");
        // Far out it has to be straight.
        let far = leg.joints[1] + Vec3::new(0.7, -0.7, 0.0).normalize() * (leg.reach() - 0.5);
        assert!(leg.fitting(far, 1.5) < 0.6);
    }
}
