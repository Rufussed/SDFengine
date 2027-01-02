//! The arms of the one who walks. The game says where the hands want to be, and this says how far they get: a
//! hand slides along whatever is in its way, and the elbow bends to where there is room. That way an arm never
//! gets into a wall, however it is animated.
//!
//! The hand itself goes on from the forearm, and bends at the wrist where there is no room for that: a palm is laid
//! flat on a wall.
//!
//! Nor does it get into the rest of the player, or into the other arm.
//!
//! Each arm has colliders too, which push light things about, such as ragdolls: see `parts.rs`. Heavier ones hold the
//! arm back, and so does somebody who is on their feet. Those are pushed with the strength of the player: see `push.rs`.

use crate::{
    figure::Place,
    grasp::Laid,
    ragdoll::{self, HAND_HALF, LIMBS, PALM, SHOULDERS},
};
use glam::{Quat, Vec3};
use sdfengine_core::rapier::rapier3d::prelude::*;
use sdfengine_core::{
    maths,
    physics::{Body, World},
    piece::{Bounds, Piece},
    rapier::{
        Engine,
        push::{self, Strength},
    },
};

/// From the shoulder to the elbow, and from there to the wrist, in metres.
pub const BONE: f32 = 0.32;
/// The arms are this thick for whatever is in their way.
const RADIUS: f32 = 0.06;
/// The right shoulder, as seen from between the feet.
pub const SHOULDER: Vec3 = Vec3::new(0.24, 1.55, 0.0);
/// A hand is moved in steps of this length, so that it can't get to the other side of anything.
const STEP: f32 = 0.05;
const MOST_STEPS: usize = 40;
/// Ways for an elbow to point, for the right arm: the first one that has room is taken. Down and outwards looks
/// best, and in front of a wall it has to go backwards.
const ELBOWS: [Vec3; 5] = [
    Vec3::new(0.5, -1.0, 0.0),
    Vec3::new(0.5, -1.0, 0.7),
    Vec3::new(0.7, -0.4, 1.0),
    Vec3::new(1.0, 0.0, 0.5),
    Vec3::new(-0.3, -1.0, 0.5),
];
/// A wrist that gets no further than this from its own shoulder, in metres, tries to go around the chest by way of these
/// places: in front of the right shoulder, and then beside it.
const FOLDED: f32 = 0.15;
const AROUND: [Vec3; 2] = [Vec3::new(0.0, -0.1, -0.3), Vec3::new(0.3, -0.1, 0.0)];
/// The places where an arm is checked while its elbow looks for room, as shares of its two halves.
const UPPER: [f32; 2] = [0.5, 0.8];
const FORE: [f32; 4] = [0.0, 0.3, 0.6, 0.85];
/// It has enough room with this share of its thickness, and its hand is pushed around at most so many times for that.
const ENOUGH: f32 = 0.85;
const MOST_PUSHES: usize = 8;
/// The middle of a hand and its finger tips stay this far away from things, in metres. They are checked so many times,
/// as it may bend from one thing into another.
const HAND_ROOM: f32 = 0.05;
const HAND_BENDS: usize = 4;
/// It looks for another way if it lacks more room than this, as a share of its length.
const HAND_LACKS: f32 = 0.15;
/// How much a hand that points straight at something bends towards its back, rather than any other way.
const BACKWARDS: f32 = 0.3;
/// A hand touches what is this much further away than an arm is thick, in metres.
const TOUCHES: f32 = 0.03;
/// The places along a forearm where it is checked against things, from the elbow to the hand.
const ALONG: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
/// How fast a hand moves on that is held back, for each metre that is left, but at most this fast, in metres a second.
const EAGER: f32 = 10.0;
const HASTE: f32 = 3.0;
/// The colliders of the arms are in this group, so that the walker isn't stopped by them.
pub(crate) const ARMS: Group = Group::GROUP_2;

/// Where the joints of an arm are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Arm {
    pub shoulder: Vec3,
    pub elbow: Vec3,
    /// The wrist. That is what gets to where a hand wants to be.
    pub hand: Vec3,
    /// The middle of the hand, which holds things.
    pub palm: Vec3,
    /// Where the back of the hand faces while it lies on something. Zero if that goes by the forearm.
    pub back: Vec3,
}

impl Arm {
    /// The same arm seen from elsewhere.
    pub fn map(self, to: impl Fn(Vec3) -> Vec3) -> Self {
        Self {
            shoulder: to(self.shoulder),
            elbow: to(self.elbow),
            hand: to(self.hand),
            palm: to(self.palm),
            back: to(self.palm + self.back) - to(self.palm),
        }
    }

    /// Places all along the forearm and the hand.
    fn along(&self) -> impl Iterator<Item = Vec3> {
        let forearm = ALONG.map(|share| self.elbow.lerp(self.hand, share));
        let fingers = (self.palm - self.hand).normalize_or_zero();
        forearm
            .into_iter()
            .chain([self.palm, self.palm + fingers * HAND_HALF])
    }
}

/// Where the back of a hand faces whose forearm points along this: outwards if it hangs down, up if it is stretched out,
/// and towards the player if it is held up.
pub(crate) fn back_of_hand(along: Vec3, facing: Quat, side: f32) -> Vec3 {
    // As the player sees it, with -z ahead. The bit of that keeps it from flipping over in front of the body.
    let way = facing.inverse() * along;
    let back = Vec3::new(
        side * (-way.y).max(0.0),
        1.0 - way.y.abs(),
        way.y.max(0.0) - 0.3,
    );
    let back = facing * back.reject_from(way);
    back.try_normalize()
        .unwrap_or_else(|| along.any_orthonormal_vector())
}

/// Whether an arm just pushes it aside, and isn't held back.
fn gives_way(world: &World, body: &Body) -> bool {
    let limb = world.members.get(&body.id);
    let stands = limb.is_some_and(|part| world.treading.contains(&part.whole));
    !stands && !body.anchored && !body.unbreakable && body.piece.mass < push::LIGHT
}

fn overlap((lo, hi): Bounds, (other_lo, other_hi): Bounds) -> bool {
    lo.cmple(other_hi).all() && other_lo.cmple(hi).all()
}

/// What can hold an arm back.
struct Obstacles<'a> {
    world: &'a World,
    bodies: Vec<&'a Body>,
    /// The rest of the one whose arm it is.
    own: Vec<(Piece, Place)>,
}

impl<'a> Obstacles<'a> {
    fn near(world: &'a World, shoulder: Vec3, own: &[(usize, Place)]) -> Self {
        let reach = 2.0 * BONE + 2.0 * RADIUS;
        let area = (shoulder - reach, shoulder + reach);
        let holds = |b: &&Body| !gives_way(world, b) && overlap(area, b.bounds());
        let bodies = world.bodies.iter().filter(holds).collect();
        let pieces = ragdoll::limb_pieces(1.0);
        let own = own
            .iter()
            .map(|&(limb, place)| (pieces[limb].clone(), place));
        Self {
            world,
            bodies,
            own: own.collect(),
        }
    }

    /// The nearest thing within `reach` of a point: how far off, and the way out.
    fn nearest(&self, p: Vec3, reach: f32) -> Option<(f32, Vec3)> {
        let bodies = self.bodies.iter().filter_map(|body| {
            if body.is_limb() {
                // Round, with a fine grid, so this is enough and much faster.
                let (distance, out) = body.piece.near_surface(body.to_local(p), reach)?;
                return Some((distance, body.rotation * out));
            }
            let touches = body.piece.touches_ball(body.to_local(p), reach);
            let touch = touches.first()?;
            Some((touch.distance, body.rotation * touch.normal))
        });
        let own = self.own.iter().filter_map(|(piece, (at, turn))| {
            let (distance, out) = piece.near_surface(turn.inverse() * (p - at), reach)?;
            Some((distance, turn * out))
        });
        let bodies = bodies.chain(own);
        let solids = self.world.solids.iter().map(|solid| solid.surface(p));
        let ground = self.world.ground.then_some((p.y, Vec3::Y));
        let all = bodies.chain(solids).chain(ground);
        let near = all.filter(|(distance, _)| *distance < reach);
        near.min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Moves a point out of whatever is closer than an arm is thick.
    fn clear(&self, mut p: Vec3) -> Vec3 {
        // Twice for a corner, and once more for what is behind that.
        for _ in 0..3 {
            let Some((distance, out)) = self.nearest(p, RADIUS) else {
                break;
            };
            p += out * (RADIUS - distance);
        }
        p
    }

    /// How far something gets from one point to another, sliding along what is in the way.
    fn slide(&self, from: Vec3, to: Vec3) -> Vec3 {
        let mut at = from;
        for _ in 0..MOST_STEPS {
            let left = to - at;
            if left.length() < 1e-3 {
                break;
            }
            let next = self.clear(at + left.clamp_length_max(STEP));
            let gained = left.length() - next.distance(to);
            if gained < 1e-3 {
                break;
            }
            at = next;
        }
        at
    }
}

/// The elbow of an arm of the usual length, on this side of the line from the shoulder to the hand.
fn elbow(shoulder: Vec3, hand: Vec3, side: Vec3) -> Vec3 {
    let way = hand - shoulder;
    let half = way.length() * 0.5;
    let out = (BONE * BONE - half * half).max(0.0).sqrt();
    let aside = side.reject_from(way.normalize_or(Vec3::NEG_Z));
    shoulder + way * 0.5 + aside.normalize_or(Vec3::NEG_Y) * out
}

/// A way to hold an arm.
struct Bent {
    arm: Arm,
    /// How much room there is around it, up to its thickness.
    room: f32,
    /// How to move the hand for more of that.
    push: Option<Vec3>,
}

impl Obstacles<'_> {
    /// Finds a place for the elbow of an arm whose hand is here.
    fn bend(&self, shoulder: Vec3, hand: Vec3, facing: Quat, side: f32) -> Bent {
        let mut best: Option<Bent> = None;
        for way in ELBOWS {
            let elbow = elbow(shoulder, hand, facing * (way * Vec3::new(side, 1.0, 1.0)));
            // Each with how much of the way of the hand it goes along with.
            let upper = UPPER.map(|share| (shoulder.lerp(elbow, share), 0.5 * share));
            let fore = FORE.map(|share| (elbow.lerp(hand, share), 0.5 + 0.5 * share));
            let (mut room, mut push) = (RADIUS, None);
            for (p, share) in upper.into_iter().chain(fore) {
                if let Some((distance, out)) = self.nearest(p, room) {
                    room = distance;
                    push = Some(out * ((RADIUS - distance) / share.max(0.4)));
                }
            }
            let is_enough = room > ENOUGH * RADIUS;
            if best.as_ref().is_none_or(|best| room > best.room + 0.005) {
                let arm = Arm {
                    shoulder,
                    elbow,
                    hand,
                    palm: hand,
                    back: Vec3::ZERO,
                };
                let push = push.filter(|_| !is_enough);
                best = Some(Bent { arm, room, push });
            }
            if is_enough {
                break;
            }
        }
        // There is always a first one.
        best.unwrap_or(Bent {
            arm: Arm {
                shoulder,
                elbow: shoulder,
                hand,
                palm: hand,
                back: Vec3::ZERO,
            },
            room: 0.0,
            push: None,
        })
    }

    /// Where the middle of the hand of an arm gets to.
    fn lay_hand(&self, arm: &Arm, facing: Quat, side: f32) -> Vec3 {
        let along = (arm.hand - arm.elbow).normalize_or(Vec3::NEG_Y);
        let back = back_of_hand(along, facing, side);
        let across = back.cross(along);
        let mut best = (f32::INFINITY, along);
        // Straight on if it can. In a tight spot, such as between a knee and a wall, some other way has more room.
        for start in [along, back, -back, across, -across] {
            let mut way = start;
            for _ in 0..HAND_BENDS {
                let lacks = self.lacks_room(arm, way);
                let missing = lacks.map_or(0.0, |(missing, _)| missing);
                if missing < best.0 {
                    best = (missing, way);
                }
                let Some((missing, out)) = lacks else { break };
                // It turns away just as far as it takes.
                let leaves = way.dot(out);
                let bias = back * BACKWARDS * maths::powi((-leaves).max(0.0), 2);
                let aside = (way + bias).reject_from(out).normalize_or(back);
                let leaves = (leaves + missing).clamp(-1.0, 1.0);
                let bent = out * leaves + aside * (1.0 - leaves * leaves).sqrt();
                way = bent.normalize_or(way);
            }
            if best.0 < HAND_LACKS {
                break;
            }
        }
        arm.hand + best.1 * PALM
    }

    /// How much room a hand lacks that points this way, as a share of how far that place is from the wrist, and which way
    /// is out.
    fn lacks_room(&self, arm: &Arm, way: Vec3) -> Option<(f32, Vec3)> {
        let missing = [PALM, PALM + HAND_HALF].into_iter().filter_map(|far| {
            let p = arm.hand + way * far;
            // Its own shoulder is in the way of the hand of an arm that is folded up.
            let from = p - arm.shoulder;
            let shoulder = from.length() - LIMBS[SHOULDERS[0]].radius;
            let shoulder =
                (shoulder < HAND_ROOM).then(|| (shoulder, from.normalize_or(Vec3::NEG_Y)));
            let near = self.nearest(p, HAND_ROOM).into_iter().chain(shoulder);
            let (distance, out) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
            Some(((HAND_ROOM - distance) / far, out))
        });
        missing.max_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// How far an arm gets that reaches for something. `facing` turns from the player to the world, and `side`
/// is -1 for the left arm. `own` are the limbs of the player that are in the way, see `figure.rs`.
pub fn reach(
    world: &World,
    shoulder: Vec3,
    wanted: Vec3,
    facing: Quat,
    side: f32,
    own: &[(usize, Place)],
) -> Arm {
    let obstacles = Obstacles::near(world, shoulder, own);
    let wanted = shoulder + longest(wanted - shoulder);
    let mut hand = obstacles.slide(shoulder, wanted);
    for way in AROUND {
        if hand.distance(shoulder) > FOLDED {
            break;
        }
        // The chest is in the way.
        let from = shoulder + facing * (way * Vec3::new(side, 1.0, 1.0));
        let other = obstacles.slide(obstacles.slide(shoulder, from), wanted);
        if other.distance(shoulder) > hand.distance(shoulder) {
            hand = other;
        }
    }
    let mut best = obstacles.bend(shoulder, hand, facing, side);
    // The hand has room, but the rest of the arm may not, if it reaches around something. Then that pushes the
    // hand along.
    for _ in 0..MOST_PUSHES {
        let Some(push) = best.push else { break };
        hand = shoulder + longest(hand + push - shoulder);
        let next = obstacles.bend(shoulder, hand, facing, side);
        if next.room > best.room {
            best = next;
        } else {
            best.push = next.push;
        }
    }
    let palm = obstacles.lay_hand(&best.arm, facing, side);
    Arm { palm, ..best.arm }
}

/// Lays the hand of an arm on what it holds.
pub(crate) fn lay_on(arm: Arm, laid: &Laid, facing: Quat, side: f32) -> Arm {
    let along = (arm.hand - arm.elbow).normalize_or(Vec3::NEG_Y);
    let was = (arm.palm - arm.hand).normalize_or(along);
    let fingers = was.lerp(laid.fingers, laid.share).normalize_or(was);
    let usual = Quat::from_rotation_arc(along, was) * back_of_hand(along, facing, side);
    Arm {
        palm: arm.hand + fingers * PALM,
        back: usual.lerp(laid.back, laid.share),
        ..arm
    }
}

/// Wakes things that an arm is about to push.
pub(crate) fn wake_touched(world: &mut World, arm: &Arm) {
    let (from, to) = arm.along().fold((arm.hand, arm.hand), |(from, to), p| {
        (from.min(p), to.max(p))
    });
    let area = (from - RADIUS - TOUCHES, to + RADIUS + TOUCHES);
    let stirs = |b: &Body| !b.anchored && !b.unbreakable && b.piece.mass < push::STIRS;
    let sleeps = |b: &&Body| b.asleep && stirs(b) && overlap(area, b.bounds());
    let touched: Vec<u32> = (world.bodies.iter().filter(sleeps))
        .filter(|b| {
            arm.along()
                .any(|p| b.piece.distance(b.to_local(p)) < RADIUS + TOUCHES)
        })
        .map(|b| b.cluster)
        .collect();
    for cluster in touched {
        world.wake_cluster(cluster);
    }
}

/// Pushes whatever heavy thing keeps a hand from where it wants to be, or lies against the forearm.
pub(crate) fn press(
    engine: &mut Engine,
    bodies: &[Body],
    arm: &Arm,
    wanted: Vec3,
    strength: &mut Strength,
) {
    let wanted = arm.shoulder + longest(wanted - arm.shoulder);
    let left = wanted - arm.hand;
    let held_back = left.try_normalize().filter(|_| left.length() > TOUCHES);
    let reach = RADIUS + TOUCHES;
    let area = (
        arm.elbow.min(arm.hand) - reach,
        arm.elbow.max(arm.hand) + reach,
    );
    for body in bodies
        .iter()
        .filter(|b| !b.asleep && !b.anchored && overlap(area, b.bounds()))
    {
        let by_hand = held_back
            .filter(|_| body.piece.distance(body.to_local(arm.hand)) <= reach)
            .map(|dir| (arm.hand, dir, left.length()));
        let Some((at, dir, far)) = by_hand.or_else(|| leans(body, arm)) else {
            continue;
        };
        let rigid = engine.rigid_of(body);
        if let Some(body) = rigid.and_then(|handle| engine.rapier.bodies.get_mut(handle)) {
            strength.push(body, at, dir, (far * EAGER).min(HASTE));
        }
    }
}

/// Where a forearm is deepest in something, the way to push that out, and how far.
fn leans(body: &Body, arm: &Arm) -> Option<(Vec3, Vec3, f32)> {
    let depths = ALONG.into_iter().filter_map(|share| {
        let p = arm.elbow.lerp(arm.hand, share);
        let touches = body.piece.touches_ball(body.to_local(p), RADIUS);
        let touch = touches.first()?;
        Some((p, body.rotation * -touch.normal, RADIUS - touch.distance))
    });
    depths
        .filter(|(.., depth)| *depth > 0.0)
        .max_by(|a, b| a.2.total_cmp(&b.2))
}

/// As far as an arm gets.
fn longest(reach: Vec3) -> Vec3 {
    reach.clamp_length_max(2.0 * BONE - 0.01)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::piece::Piece;

    /// Somebody stands so close in front of a wall that it touches them, and swings an arm all around.
    #[test]
    fn an_arm_never_gets_into_a_wall_and_reaches_as_far_as_it_can() {
        let mut world = World::default();
        let wall = Piece::cuboid(Vec3::new(8.0, 4.0, 2.0));
        world.place(wall, Vec3::new(0.0, 2.0, -1.0), Quat::IDENTITY, true);
        // The front of the wall is at 0, and the walker is 0.35 m thick.
        let shoulder = SHOULDER + Vec3::Z * 0.36;
        for n in 0..200 {
            let angle = n as f32 * 0.1;
            let dir = Quat::from_rotation_y(angle * 0.37) * Quat::from_rotation_x(angle) * Vec3::Z;
            let wanted = shoulder + dir * 0.6;
            let arm = reach(&world, shoulder, wanted, Quat::IDENTITY, 1.0, &[]);
            for share in 0..=10 {
                let share = share as f32 * 0.1;
                let forearm = arm.elbow.lerp(arm.hand, share).z;
                let upper = arm.shoulder.lerp(arm.elbow, share).z;
                assert!(forearm.min(upper) > 0.03, "{dir}: {arm:?}");
            }
            // The palm lies flat on it.
            let fingers = arm.palm + (arm.palm - arm.hand).normalize() * HAND_HALF;
            assert!(arm.palm.z.min(fingers.z) > 0.03, "{dir}: {arm:?}");
            assert!((arm.palm.distance(arm.hand) - PALM).abs() < 1e-3);
            // It slides along the wall, and otherwise gets where it wants to be.
            let expected = wanted.with_z(wanted.z.max(RADIUS));
            assert!(arm.hand.distance(expected) < 0.05, "{dir}: {arm:?}");
            let bones = [
                arm.shoulder.distance(arm.elbow),
                arm.elbow.distance(arm.hand),
            ];
            assert!(bones.iter().all(|b| (b - BONE).abs() < 0.01), "{bones:?}");
        }
    }
}
