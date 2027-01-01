//! The arms of the one who walks. The game says where the hands want to be, and this says how far they get: a
//! hand slides along whatever is in its way, and the elbow bends to where there is room. That way an arm never
//! gets into a wall, however it is animated.
//!
//! Each forearm has a collider too, which pushes light things about, such as ragdolls. Heavier ones hold the arm
//! back, and are pushed with the strength of the player: see `push.rs`.

use super::{
    Engine, Pose,
    push::{self, Strength},
};
use crate::{
    physics::{Body, World},
    piece::Bounds,
};
use glam::{Quat, Vec3};
use rapier3d::prelude::*;

/// From the shoulder to the elbow, and from there to the hand, in metres.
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
/// A hand touches what is this much further away than an arm is thick, in metres.
const TOUCHES: f32 = 0.03;
/// The places along a forearm where it is checked against things, from the elbow to the hand.
const ALONG: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
/// How fast a hand moves on that is held back, for each metre that is left, but at most this fast, in metres a second.
const EAGER: f32 = 10.0;
const HASTE: f32 = 3.0;
/// The colliders of the arms are in this group, so that the walker isn't stopped by them.
pub(super) const ARMS: Group = Group::GROUP_2;

/// Where the joints of an arm are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Arm {
    pub shoulder: Vec3,
    pub elbow: Vec3,
    pub hand: Vec3,
}

impl Arm {
    /// The same arm seen from elsewhere.
    pub fn map(self, to: impl Fn(Vec3) -> Vec3) -> Self {
        Self {
            shoulder: to(self.shoulder),
            elbow: to(self.elbow),
            hand: to(self.hand),
        }
    }
}

/// Whether an arm just pushes it aside, and isn't held back.
fn gives_way(body: &Body) -> bool {
    !body.anchored && !body.unbreakable && body.piece.mass < push::LIGHT
}

fn overlap((lo, hi): Bounds, (other_lo, other_hi): Bounds) -> bool {
    lo.cmple(other_hi).all() && other_lo.cmple(hi).all()
}

/// What can hold an arm back.
struct Obstacles<'a> {
    world: &'a World,
    bodies: Vec<&'a Body>,
}

impl<'a> Obstacles<'a> {
    fn near(world: &'a World, shoulder: Vec3) -> Self {
        let reach = 2.0 * BONE + 2.0 * RADIUS;
        let area = (shoulder - reach, shoulder + reach);
        let holds = |b: &&Body| !gives_way(b) && overlap(area, b.bounds());
        let bodies = world.bodies.iter().filter(holds).collect();
        Self { world, bodies }
    }

    /// The nearest thing within `reach` of a point: how far off, and the way out.
    fn nearest(&self, p: Vec3, reach: f32) -> Option<(f32, Vec3)> {
        let bodies = self.bodies.iter().filter_map(|body| {
            let touches = body.piece.touches_ball(body.to_local(p), reach);
            let touch = touches.first()?;
            Some((touch.distance, body.rotation * touch.normal))
        });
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

    /// How much room there is around a point, up to the thickness of an arm.
    fn room(&self, p: Vec3) -> f32 {
        self.nearest(p, RADIUS).map_or(RADIUS, |(room, _)| room)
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

impl World {
    /// How far an arm gets that reaches for something. `facing` turns from the player to the world, and `side`
    /// is -1 for the left arm.
    pub fn reach(&self, shoulder: Vec3, wanted: Vec3, facing: Quat, side: f32) -> Arm {
        let obstacles = Obstacles::near(self, shoulder);
        let hand = obstacles.slide(shoulder, shoulder + longest(wanted - shoulder));
        let mut best = (f32::NEG_INFINITY, shoulder);
        for way in ELBOWS {
            let elbow = elbow(shoulder, hand, facing * (way * Vec3::new(side, 1.0, 1.0)));
            let parts = [elbow, (elbow + hand) * 0.5, (elbow + shoulder) * 0.5];
            let room = parts.map(|p| obstacles.room(p));
            let room = room.into_iter().fold(RADIUS, f32::min);
            if room > best.0 + 0.005 {
                best = (room, elbow);
            }
            if room > 0.8 * RADIUS {
                break;
            }
        }
        let elbow = best.1;
        Arm {
            shoulder,
            elbow,
            hand,
        }
    }

    /// Wakes things that an arm is about to push.
    pub(super) fn wake_touched(&mut self, arm: &Arm) {
        let (from, to) = (arm.elbow.min(arm.hand), arm.elbow.max(arm.hand));
        let area = (from - RADIUS - TOUCHES, to + RADIUS + TOUCHES);
        let stirs = |b: &Body| !b.anchored && !b.unbreakable && b.piece.mass < push::STIRS;
        let sleeps = |b: &&Body| b.asleep && stirs(b) && overlap(area, b.bounds());
        let touched: Vec<u32> = (self.bodies.iter().filter(sleeps))
            .filter(|b| {
                ALONG.into_iter().any(|share| {
                    let p = arm.elbow.lerp(arm.hand, share);
                    b.piece.distance(b.to_local(p)) < RADIUS + TOUCHES
                })
            })
            .map(|b| b.cluster)
            .collect();
        for cluster in touched {
            self.wake_cluster(cluster);
        }
    }
}

/// Pushes whatever heavy thing keeps a hand from where it wants to be, or lies against the forearm.
pub(super) fn press(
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
        let group = engine.groups.get(&body.cluster).map(|group| group.handle);
        if let Some(body) = group.and_then(|handle| engine.rapier.bodies.get_mut(handle)) {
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

/// The colliders of the forearms.
pub(super) struct Forearms([RigidBodyHandle; 2]);

impl Forearms {
    pub fn new(engine: &mut Engine) -> Self {
        Self([(); 2].map(|()| {
            let body = RigidBodyBuilder::kinematic_position_based().enabled(false);
            let body = engine.rapier.insert_body(body);
            let shape = ColliderBuilder::capsule_y(BONE * 0.5 - RADIUS, RADIUS);
            let groups = InteractionGroups::new(ARMS, Group::ALL, InteractionTestMode::And);
            engine.rapier.insert_collider(
                shape.collision_groups(groups).solver_groups(push::gentle()),
                Some(body),
            );
            body
        }))
    }

    pub fn handles(&self) -> [RigidBodyHandle; 2] {
        self.0
    }

    /// Moves them along with the arms, or takes them away while there are none.
    pub fn follow(&self, engine: &mut Engine, arms: Option<&[Arm; 2]>) {
        for (n, handle) in self.0.iter().enumerate() {
            let body = &mut engine.rapier.bodies[*handle];
            let Some(arm) = arms.map(|arms| arms[n]) else {
                body.set_enabled(false);
                continue;
            };
            let way = (arm.hand - arm.elbow).normalize_or(Vec3::Y);
            let turn = Quat::from_rotation_arc(Vec3::Y, way);
            let pose = Pose::from_parts((arm.elbow + arm.hand) * 0.5, turn);
            if body.is_enabled() {
                body.set_next_kinematic_position(pose);
            } else {
                body.set_enabled(true);
                body.set_position(pose, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::Piece;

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
            let arm = world.reach(shoulder, wanted, Quat::IDENTITY, 1.0);
            for share in 0..=10 {
                let share = share as f32 * 0.1;
                let forearm = arm.elbow.lerp(arm.hand, share).z;
                let upper = arm.shoulder.lerp(arm.elbow, share).z;
                assert!(forearm.min(upper) > 0.03, "{dir}: {arm:?}");
            }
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
