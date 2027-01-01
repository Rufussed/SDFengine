//! Hinged doors and the links of ragdolls, as joints of Rapier. What hangs on what is up to `hinges.rs` and
//! `props.rs`. This only keeps Rapier's joints the same as that, and tears doors off.

use super::{Engine, Group};
use crate::{
    collections::{HashMap, HashSet},
    hinges::{HOLDS, Hinge, WIDEST},
    physics::{Body, GRAVITY},
    props::Link,
};
use glam::{Quat, Vec3};
use rapier3d::prelude::*;

/// How firmly the friction of a hinge slows down a door, up to the most that it can.
const RUBBING: f32 = 1_000.0;
/// An open door stays this far from what it hangs on, in metres, and how far it can open is looked up in steps of this
/// many radians.
const GAP: f32 = 0.01;
const LOOKS_EVERY: f32 = 0.06;

/// What a joint holds together: the two bodies, and what these are in Rapier at the moment. When one of them
/// is made anew, its joints go, and new ones are needed.
type Key = ([u32; 2], [RigidBodyHandle; 2]);

#[derive(Default)]
pub struct Joints {
    known: HashMap<Key, ImpulseJointHandle>,
    /// Something that never moves, for doors that hang on indestructible things.
    fixed: Option<RigidBodyHandle>,
}

/// Where one of our bodies is in Rapier: a rigid body, and the place in that.
fn find(groups: &HashMap<u32, Group>, body: &Body) -> Option<(RigidBodyHandle, Pose)> {
    let group = groups.get(&body.cluster)?;
    let member = group.members.iter().find(|m| m.id == body.id)?;
    Some((group.handle, member.place))
}

impl Engine {
    /// Makes Rapier's joints the same as our hinges and links. The bodies come first.
    pub(super) fn follow_joints(&mut self, bodies: &[Body], hinges: &[Hinge], links: &[Link]) {
        if hinges.is_empty() && links.is_empty() && self.joints.known.is_empty() {
            return;
        }
        let index: HashMap<u32, &Body> = bodies.iter().map(|b| (b.id, b)).collect();
        let mut wanted: HashSet<Key> = HashSet::default();
        let mut add = |engine: &mut Self, ids, one, two, make: &dyn Fn() -> GenericJoint| {
            let ((one, place_one), (two, place_two)): ((_, Pose), (_, Pose)) = (one, two);
            let key = (ids, [one, two]);
            if one == two || !wanted.insert(key) || engine.joints.known.contains_key(&key) {
                return;
            }
            let mut joint = make();
            joint.local_frame1 = place_one * joint.local_frame1;
            joint.local_frame2 = place_two * joint.local_frame2;
            let handle = engine.rapier.insert_impulse_joint(one, two, joint);
            engine.joints.known.insert(key, handle);
        };
        for hinge in hinges {
            let holder = match hinge.holder {
                None => Some((self.fixed_body(), Pose::IDENTITY)),
                Some(id) => index.get(&id).and_then(|b| find(&self.groups, b)),
            };
            let Some(body) = index.get(&hinge.door) else {
                continue;
            };
            let (Some(holder), Some(door)) = (holder, find(&self.groups, body)) else {
                continue;
            };
            let ids = [hinge.holder.unwrap_or(u32::MAX), hinge.door];
            let holds = hinge.holder.and_then(|id| index.get(&id));
            add(self, ids, holder, door, &|| {
                let widest = holds.map_or(WIDEST, |holder| opens_to(hinge, body, holder));
                hinge_joint(hinge, body, widest)
            });
        }
        for link in links {
            let ends = link.ids.map(|id| find(&self.groups, index.get(&id)?));
            if let [Some(one), Some(two)] = ends {
                add(self, link.ids, one, two, &|| link_joint(link));
            }
        }
        let rapier = &mut self.rapier;
        self.joints.known.retain(|key, handle| {
            let stays = wanted.contains(key);
            if !stays {
                rapier.remove_impulse_joint(*handle);
            }
            stays
        });
    }

    fn fixed_body(&mut self) -> RigidBodyHandle {
        *(self.joints.fixed)
            .get_or_insert_with(|| self.rapier.insert_body(RigidBodyBuilder::fixed()))
    }
}

/// The doors that had to hold more than their hinges can in the last step. `pushed` gives the impulse that a
/// body got from everything, and the one from what touched it.
///
/// Rapier only knows how hard a joint pulled at the end of a step, when a blow is long over. But whatever a
/// door got that didn't come from contacts came from its hinges.
pub(super) fn torn_doors(
    hinges: &[Hinge],
    pushed: impl Fn(u32) -> Option<(Vec3, Vec3)>,
    dt: f32,
) -> Vec<u32> {
    let is_torn = |hinge: &&Hinge| {
        let most = HOLDS * -GRAVITY.y * dt * hinge.pins.len() as f32;
        pushed(hinge.door).is_some_and(|(all, contacts)| (all - contacts).length() > most)
    };
    hinges.iter().filter(is_torn).map(|h| h.door).collect()
}

/// The middle between the pins, as the door and the holder see it.
fn middle_of(hinge: &Hinge) -> (Vec3, Vec3) {
    let share = 1.0 / hinge.pins.len() as f32;
    let on_door = hinge.pins.iter().map(|p| p.on_door * share).sum();
    let on_holder = hinge.pins.iter().map(|p| p.on_holder * share).sum();
    (on_door, on_holder)
}

/// How far a door opens before it would get into what it hangs on, in radians. One that was made to touch or overlap
/// that while it is closed goes all the way.
fn opens_to(hinge: &Hinge, door: &Body, holder: &Body) -> f32 {
    let (on_door, on_holder) = middle_of(hinge);
    let near = |body: &Body, pin: Vec3, reach: f32| -> Vec<Vec3> {
        let points = body.piece.shell.iter().copied();
        points.filter(|p| p.distance(pin) < reach).collect()
    };
    let furthest = |body: &Body, pin: Vec3| {
        let far = body.piece.shell.iter().map(|p| p.distance(pin));
        far.fold(0.0, f32::max) + GAP
    };
    // Only what the other one can get to.
    let of_door = near(door, on_door, furthest(holder, on_holder));
    let of_holder = near(holder, on_holder, furthest(door, on_door));
    let is_free = |angle: f32| {
        let turn = hinge.closed * Quat::from_axis_angle(hinge.axis, angle);
        let back = turn.inverse();
        let gap = |p: Vec3| holder.piece.distance(on_holder + turn * (p - on_door));
        let gap_back = |p: Vec3| door.piece.distance(on_door + back * (p - on_holder));
        of_door.iter().all(|&p| gap(p) > GAP) && of_holder.iter().all(|&p| gap_back(p) > GAP)
    };
    if !is_free(0.0) {
        return WIDEST;
    }
    let looks = (WIDEST / LOOKS_EVERY).ceil() as usize;
    let angles = (1..=looks).map(|n| WIDEST * n as f32 / looks as f32);
    let blocked = angles.into_iter().find(|&angle| !is_free(angle));
    blocked.map_or(WIDEST, |angle| angle - WIDEST / looks as f32)
}

/// From the holder to the door. Its x axis is the one that the door turns around, and `widest` is how far.
fn hinge_joint(hinge: &Hinge, door: &Body, widest: f32) -> GenericJoint {
    let (on_door, on_holder) = middle_of(hinge);
    let axis = Quat::from_rotation_arc(Vec3::X, hinge.axis);
    let turns = if hinge.pins.len() > 1 {
        JointAxesMask::LOCKED_REVOLUTE_AXES
    } else {
        // It dangles from what is left.
        JointAxesMask::LOCKED_SPHERICAL_AXES
    };
    let mut joint = GenericJointBuilder::new(turns)
        .local_frame1(Pose::from_parts(on_holder, hinge.closed * axis))
        .local_frame2(Pose::from_parts(on_door, axis))
        .contacts_enabled(false);
    if hinge.pins.len() > 1 {
        let rubs = door.piece.mass * -GRAVITY.y * hinge.friction;
        joint = joint
            .limits(JointAxis::AngX, [0.0, widest])
            .motor_velocity(JointAxis::AngX, 0.0, RUBBING)
            .motor_max_force(JointAxis::AngX, rubs);
    }
    joint.build()
}

fn link_joint(link: &Link) -> GenericJoint {
    let [one, two] = link.places.map(|(at, turn)| Pose::from_parts(at, turn));
    let mut joint = GenericJointBuilder::new(JointAxesMask::LOCKED_SPHERICAL_AXES)
        .local_frame1(one)
        .local_frame2(two)
        .contacts_enabled(false);
    let axes = [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ];
    for (axis, limits) in axes.into_iter().zip(link.limits) {
        joint = joint.limits(axis, limits);
    }
    joint.build()
}

#[cfg(test)]
mod tests {
    use crate::{
        bullets::Hole,
        hinges::{Hanging, Side},
        physics::World,
        piece::Piece,
        props::{self, DOLL},
    };
    use glam::{Quat, Vec3};

    const DT: f32 = 1.0 / 60.0;

    fn run(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            world.step(DT);
        }
    }

    /// A post, and a door 3 m wide, 4 m high and 0.5 m thick on its right, 0.5 m above the ground.
    fn door() -> (World, u32) {
        let mut world = World::default();
        let post = Piece::cuboid(Vec3::new(2.0, 6.0, 2.0));
        world.place(post, Vec3::new(-1.0, 3.0, 0.0), Quat::IDENTITY, true);
        world.bodies[0].anchored = true;
        let door = Piece::with_cell(Vec3::new(3.0, 4.0, 0.5), 0.25);
        world.place(door, Vec3::new(1.6, 2.5, 0.0), Quat::IDENTITY, false);
        let id = world.bodies[1].id;
        assert!(world.hang_door(id, Hanging::by(Side::Left)));
        world.use_rapier();
        (world, id)
    }

    fn body(world: &World, id: u32) -> &crate::physics::Body {
        world.bodies.iter().find(|b| b.id == id).unwrap()
    }

    #[test]
    fn a_door_hangs_and_swings_and_is_torn_off() {
        let (mut world, id) = door();
        run(&mut world, 3.0);
        let at = body(&world, id).position;
        assert!(
            at.distance(Vec3::new(1.6, 2.5, 0.0)) < 0.05,
            "hangs at {at}"
        );
        assert!(body(&world, id).asleep);
        // Doors open towards their back, and pushing its front does that.
        for _ in 0..20 {
            world.nudge(id, Vec3::new(3.0, 2.5, 0.0), Vec3::NEG_Z * 1.5, DT);
            world.step(DT);
        }
        run(&mut world, 3.0);
        let now = body(&world, id);
        let turned = now.rotation.to_axis_angle();
        assert!((0.5..2.0).contains(&turned.1), "turned by {turned:?}");
        assert!((now.position.y - 2.5).abs() < 0.05, "at {}", now.position);
        world.bodies[1].velocity = Vec3::new(60.0, 0.0, 0.0);
        world.bodies[1].wake();
        run(&mut world, 1.0);
        assert!(!world.is_door(id));
    }

    /// One that hangs beside the front of its post, and would open into that.
    #[test]
    fn a_door_does_not_swing_into_its_post() {
        let mut world = World::default();
        let post = Piece::cuboid(Vec3::new(2.0, 6.0, 2.0));
        world.place(post, Vec3::new(-1.0, 3.0, 0.0), Quat::IDENTITY, true);
        world.bodies[0].anchored = true;
        let door = Piece::with_cell(Vec3::new(3.0, 4.0, 0.5), 0.25);
        world.place(door, Vec3::new(1.6, 2.5, 0.75), Quat::IDENTITY, false);
        let id = world.bodies[1].id;
        assert!(world.hang_door(id, Hanging::by(Side::Left)));
        world.use_rapier();
        for _ in 0..400 {
            let door = body(&world, id);
            let (edge, back) = (door.to_world(Vec3::X * 1.4), door.rotation * Vec3::NEG_Z);
            world.nudge(id, edge, back * 0.1, DT);
            world.step(DT);
            let (door, post) = (body(&world, id), &world.bodies[0]);
            for &p in door.piece.shell.iter() {
                let gap = post.piece.distance(post.to_local(door.to_world(p)));
                assert!(gap > -0.03, "{gap}");
            }
        }
        assert!(world.is_door(id));
        let turned = body(&world, id).rotation.to_axis_angle().1;
        assert!((1.3..1.7).contains(&turned), "it opened by {turned}");
    }

    #[test]
    fn a_doll_loses_what_is_shot_off_and_comes_to_rest() {
        let mut world = World::default();
        world.use_rapier();
        let limbs = world.add_doll(Vec3::Y * 0.02, Quat::IDENTITY, DOLL, Vec3::ZERO);
        assert_eq!(world.links.len(), 12);
        // Three rounds next to each other through the middle of the right upper arm.
        let arm = props::LIMBS[props::ARMS[1]].at;
        for up in [-0.05, 0.0, 0.05] {
            let from = Vec3::new(arm.x, arm.y + up, 5.0);
            let mut bullet = world.launch_bullet(from, Vec3::NEG_Z, 50.0, Hole::default());
            while !bullet.finished() {
                world.advance_bullet(&mut bullet, 1.0);
            }
        }
        // Both halves of the arm are still there, and each holds on to its end.
        assert_eq!(world.bodies.len(), 14);
        assert_eq!(world.links.len(), 12);
        run(&mut world, 12.0);
        // Everything that the chest is still joined to.
        let mut seen = vec![limbs[props::SPINE2]];
        let mut next = 0;
        while let Some(&id) = seen.get(next) {
            let more: Vec<u32> = world.linked_to(id).filter(|n| !seen.contains(n)).collect();
            seen.extend(more);
            next += 1;
        }
        assert!(seen.contains(&limbs[props::HEAD]));
        assert!(!seen.contains(&limbs[props::FORE_ARMS[1]]));
        for body in &world.bodies {
            let at = body.position;
            assert!(at.y > 0.0 && at.y < 0.6, "at {at}");
            // The part that was shot off slides for a few metres after it lands.
            assert!(at.with_y(0.0).length() < 4.5, "at {at}");
            assert!(body.asleep, "{} {}", body.velocity, body.spin);
        }
    }
}
