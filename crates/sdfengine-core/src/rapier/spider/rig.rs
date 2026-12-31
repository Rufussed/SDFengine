//! How she is built: which parts move as one, how long her legs are, and how a leg bends to get its tip somewhere.
//! All of that is measured from the pose that she stands in when the level starts.

use super::Place;
use crate::rig::RigPart;
use glam::{Mat3, Quat, Vec3};

/// Which ones there are, in a ring around her body: along her left side from the front, and back along the right one.
pub(super) const LEGS: [&str; 8] = ["L1", "L2", "L3", "L4", "R4", "R3", "R2", "R1"];
const BONES: [&str; 4] = ["coxa", "femur", "tibia", "foot"];
/// Whatever is called this is on the head, however it is parented.
const FACE: [&str; 6] = ["eye", "lip", "mouth", "bite", "tongue", "tooth"];
/// This is part of the abdomen.
const TAIL: [&str; 2] = ["hourglass", "spinneret"];
/// What an unusually short leg can still be stretched to, as a share of its length.
const STRETCH: f32 = 0.995;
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
        for leg in LEGS {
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
            let out = (end - at[0]).with_y(0.0).normalize_or(Vec3::Z);
            rig.legs.push(Leg {
                segments: ids,
                turns: ids.map(|id| rig.rest[id].rotation),
                joints,
                out,
            });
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

impl Leg {
    /// How far the tip can be from the hip at most, in metres.
    pub fn reach(&self) -> f32 {
        let [hip, one, two, _, tip] = self.joints;
        hip.distance(one) + one.distance(two) + two.distance(tip)
    }

    /// Moves the tip out to where the leg can bend that much, if it is too close to the hip. A foot goes around the hip
    /// like that, and never through it.
    pub fn around(&self, foot: Vec3) -> Vec3 {
        let [_, one, two, _, tip] = self.joints;
        let least = 1.15 * (one.distance(two) - two.distance(tip)).abs();
        let way = foot - one;
        let out = way.dot(self.out);
        let aside = way - self.out * out;
        let room = least * least - aside.length_squared();
        foot + self.out * (room.max(0.0).sqrt() - out).max(0.0) * f32::from(room > 0.0)
    }

    /// Where the parts are if the tip is at `foot`, or as close to it as the leg gets.
    pub fn solve(&self, foot: Vec3) -> [Place; 4] {
        let [hip, one, two, three, tip] = self.joints;
        // How the leg is built, in the plane that it bends in.
        let (axis, up) = bends(tip - one, self.out);
        let lower = (tip - two).normalize_or(Vec3::NEG_Y);
        let shin = three - two;
        let shin = (shin.dot(lower), shin.dot(axis.cross(lower)));

        // A foot that is on the other side of the hip, under an edge, doesn't turn the leg around.
        let level = (foot - hip).with_y(0.0);
        let inward = (OUTWARD - level.dot(self.out)).max(0.0);
        let dir = (level + self.out * inward).normalize_or(self.out);
        // The hip swings from side to side, and the knee does the rest.
        let first = one - hip;
        let new_one = hip + dir * first.with_y(0.0).length() + Vec3::Y * first.y;
        let (upper, long) = (one.distance(two), two.distance(tip));
        let way = foot - new_one;
        let far = way
            .length()
            .clamp((upper - long).abs() * 1.02 + 1e-3, (upper + long) * STRETCH);
        let along = way.normalize_or(dir);
        let (new_axis, new_up) = bends(way, dir);
        let share = (upper * upper - long * long + far * far) / (2.0 * far);
        let high = (upper * upper - share * share).max(0.0).sqrt();
        let new_two = new_one + along * share + new_up * high;
        let new_tip = new_one + along * far;
        let new_lower = (new_tip - new_two).normalize_or(lower);
        let new_three = new_two + new_lower * shin.0 + new_axis.cross(new_lower) * shin.1;

        debug_assert!(up.is_finite());
        let old = [hip, one, two, three, tip];
        let new = [hip, new_one, new_two, new_three, new_tip];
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
            Vec3::new(2.6, -0.75, 0.0),
            Vec3::new(3.0, -1.36, 0.0),
        ];
        let turns = std::array::from_fn(|n| basis(joints[n + 1] - joints[n], Vec3::Z));
        Leg {
            segments: [1, 2, 3, 4],
            joints,
            turns,
            out: Vec3::X,
        }
    }

    #[test]
    fn a_leg_that_isnt_moved_stays_as_it_is() {
        let leg = leg();
        for (n, place) in leg.solve(leg.joints[4]).iter().enumerate() {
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
            let foot = leg.joints[1] + 2.0 * Vec3::new(angle.cos(), angle.sin(), 0.3);
            let places = leg.solve(foot);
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
}
