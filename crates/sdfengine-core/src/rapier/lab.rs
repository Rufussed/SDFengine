//! What our own physics can't do and Rapier can: crates, ragdolls, and somebody who walks about among the
//! pieces and gets knocked over by them. Everything here is ordinary Rapier. Masses are as elsewhere: 1 is a
//! cubic metre of concrete.

use super::{Engine, Pose};
use glam::{Quat, Vec2, Vec3};
use rapier3d::{control::*, prelude::*};
use std::f32::consts::PI;

/// Somewhat lighter than pine, and somewhat heavier than people are.
const CRATE_DENSITY: f32 = 0.2;
const DOLL_DENSITY: f32 = 0.45;
/// The walker, in metres and metres a second.
const RADIUS: f32 = 0.35;
const HALF_HEIGHT: f32 = 0.55;
const WALK_SPEED: f32 = 7.0;
/// How high a jump from the ground goes, and how much further each one in the air, in metres. There can be
/// any number of those.
const JUMP: f32 = 2.0;
const AIR_JUMP: f32 = 3.0;
const FALLS: f32 = 9.81;
/// As heavy as this when pushing crates.
const WALKER_MASS: f32 = 0.05;
/// Something this fast and heavy knocks the walker over, for this many seconds.
const KNOCK_SPEED: f32 = 4.0;
const KNOCK_MASS: f32 = 0.05;
const DOWN_FOR: f32 = 4.0;

/// Something to draw, besides the pieces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// By its half size.
    Crate(Vec3),
    /// A capsule along the y axis: its radius, and half the length of its straight part.
    Limb(f32, f32),
}

pub struct Thing {
    pub collider: ColliderHandle,
    pub look: Look,
}

/// Bones that hang together.
pub struct Doll {
    chest: RigidBodyHandle,
    bones: Vec<RigidBodyHandle>,
}

pub struct Walker {
    body: RigidBodyHandle,
    collider: ColliderHandle,
    fall: f32,
    grounded: bool,
    /// While it lies on the ground, the doll in its place and the seconds left.
    down: Option<(Doll, f32)>,
}

#[derive(Default)]
pub struct Lab {
    pub things: Vec<Thing>,
    pub walker: Option<Walker>,
}

impl Lab {
    pub fn add_crate(&mut self, engine: &mut Engine, pose: Pose, half: Vec3, velocity: Vec3) {
        let body = RigidBodyBuilder::dynamic().pose(pose).linvel(velocity);
        let body = engine.rapier.insert_body(body);
        let shape = ColliderBuilder::cuboid(half.x, half.y, half.z).density(CRATE_DENSITY);
        let collider = engine.rapier.insert_collider(shape, Some(body));
        let look = Look::Crate(half);
        self.things.push(Thing { collider, look });
    }

    /// Puts a walker and a pyramid of crates in front of the skyscraper of scene 3, which is 50 m wide,
    /// and dolls and more crates on its roof, above them.
    pub fn furnish_skyscraper(&mut self, engine: &mut Engine) {
        self.add_walker(engine, Vec3::new(-10.0, 0.0, 48.0));
        self.stack_crates(engine, Vec3::new(0.0, 0.0, 36.0), 6);
        for i in 0..5 {
            let at = Vec3::new(-16.0 + 8.0 * i as f32, 81.0, 22.0);
            self.add_doll(engine, at, Quat::from_rotation_y(i as f32), Vec3::ZERO);
            self.stack_crates(engine, at + Vec3::new(4.0, 0.0, 0.0), 2);
        }
    }

    /// A pyramid of crates, with the middle of its lowest row at `foot`.
    pub fn stack_crates(&mut self, engine: &mut Engine, foot: Vec3, rows: usize) {
        for row in 0..rows {
            let count = rows - row;
            for n in 0..count {
                let across = (n as f32 - (count - 1) as f32 * 0.5) * 1.05;
                let at = foot + Vec3::new(across, 0.5 + row as f32, 0.0);
                let pose = Pose::from_parts(at, Quat::IDENTITY);
                self.add_crate(engine, pose, Vec3::splat(0.5), Vec3::ZERO);
            }
        }
    }

    /// Somebody without any strength, 1.8 m tall, standing at `feet`.
    pub fn add_doll(
        &mut self,
        engine: &mut Engine,
        feet: Vec3,
        turn: Quat,
        velocity: Vec3,
    ) -> Doll {
        // Each bone: where its middle is above the feet, its radius, half its straight part, and how far
        // it is turned from upright about the z axis.
        let bones: [(Vec3, f32, f32, f32); 11] = [
            (Vec3::new(0.0, 1.28, 0.0), 0.15, 0.10, 0.0),
            (Vec3::new(0.0, 1.00, 0.0), 0.14, 0.05, 0.5),
            (Vec3::new(0.0, 1.66, 0.0), 0.12, 0.03, 0.0),
            (Vec3::new(-0.33, 1.42, 0.0), 0.05, 0.12, 0.5),
            (Vec3::new(0.33, 1.42, 0.0), 0.05, 0.12, 0.5),
            (Vec3::new(-0.62, 1.42, 0.0), 0.045, 0.12, 0.5),
            (Vec3::new(0.62, 1.42, 0.0), 0.045, 0.12, 0.5),
            (Vec3::new(-0.11, 0.69, 0.0), 0.075, 0.16, 0.0),
            (Vec3::new(0.11, 0.69, 0.0), 0.075, 0.16, 0.0),
            (Vec3::new(-0.11, 0.25, 0.0), 0.06, 0.18, 0.0),
            (Vec3::new(0.11, 0.25, 0.0), 0.06, 0.18, 0.0),
        ];
        let stands = Pose::from_parts(feet, turn);
        let place = |n: usize| {
            let (at, _, _, lies) = bones[n];
            Pose::from_parts(at, Quat::from_rotation_z(lies * PI))
        };
        // Neighbouring bones overlap at the joints, so those don't push each other apart. The groups keep
        // the others of one doll out of each other, but not out of everything else.
        let mut handles = Vec::new();
        for (n, &(_, radius, half, _)) in bones.iter().enumerate() {
            let body = RigidBodyBuilder::dynamic()
                .pose(stands * place(n))
                .linvel(velocity)
                .angular_damping(0.5);
            let body = engine.rapier.insert_body(body);
            let shape = ColliderBuilder::capsule_y(half, radius)
                .density(DOLL_DENSITY)
                .friction(0.8);
            let collider = engine.rapier.insert_collider(shape, Some(body));
            let look = Look::Limb(radius, half);
            self.things.push(Thing { collider, look });
            handles.push(body);
        }
        // Which bones meet where, and how far they bend, in radians: about x, y and z.
        let joints: [(usize, usize, Vec3, [[f32; 2]; 3]); 10] = [
            (
                0,
                1,
                Vec3::new(0.0, 1.12, 0.0),
                [[-0.4, 0.8], [-0.4, 0.4], [-0.3, 0.3]],
            ),
            (
                0,
                2,
                Vec3::new(0.0, 1.52, 0.0),
                [[-0.6, 0.6], [-0.9, 0.9], [-0.4, 0.4]],
            ),
            (
                0,
                3,
                Vec3::new(-0.18, 1.42, 0.0),
                [[-1.4, 1.4], [-1.2, 1.2], [-1.4, 1.4]],
            ),
            (
                0,
                4,
                Vec3::new(0.18, 1.42, 0.0),
                [[-1.4, 1.4], [-1.2, 1.2], [-1.4, 1.4]],
            ),
            (
                3,
                5,
                Vec3::new(-0.48, 1.42, 0.0),
                [[-0.1, 0.1], [0.0, 2.3], [-0.1, 0.1]],
            ),
            (
                4,
                6,
                Vec3::new(0.48, 1.42, 0.0),
                [[-0.1, 0.1], [-2.3, 0.0], [-0.1, 0.1]],
            ),
            (
                1,
                7,
                Vec3::new(-0.11, 0.92, 0.0),
                [[-1.8, 0.4], [-0.4, 0.4], [-0.5, 0.2]],
            ),
            (
                1,
                8,
                Vec3::new(0.11, 0.92, 0.0),
                [[-1.8, 0.4], [-0.4, 0.4], [-0.2, 0.5]],
            ),
            (
                7,
                9,
                Vec3::new(-0.11, 0.47, 0.0),
                [[0.0, 2.2], [-0.05, 0.05], [-0.05, 0.05]],
            ),
            (
                8,
                10,
                Vec3::new(0.11, 0.47, 0.0),
                [[0.0, 2.2], [-0.05, 0.05], [-0.05, 0.05]],
            ),
        ];
        for (a, b, at, limits) in joints {
            // Both ends of a joint are upright where the doll stands, whichever way the bones lie.
            let frame = |n: usize| place(n).inv_mul(&Pose::from_parts(at, Quat::IDENTITY));
            let mut joint = SphericalJointBuilder::new()
                .local_frame1(frame(a))
                .local_frame2(frame(b))
                .contacts_enabled(false);
            let axes = [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ];
            for (axis, limit) in axes.into_iter().zip(limits) {
                joint = joint.limits(axis, limit);
            }
            let joint = joint.build();
            engine
                .rapier
                .insert_impulse_joint(handles[a], handles[b], joint);
        }
        Doll {
            chest: handles[0],
            bones: handles,
        }
    }

    /// Puts somebody at `feet` who can be told where to go.
    pub fn add_walker(&mut self, engine: &mut Engine, feet: Vec3) {
        let at = feet + Vec3::Y * (RADIUS + HALF_HEIGHT + 0.05);
        let body = RigidBodyBuilder::kinematic_position_based().translation(at);
        let body = engine.rapier.insert_body(body);
        let shape = ColliderBuilder::capsule_y(HALF_HEIGHT, RADIUS);
        let collider = engine.rapier.insert_collider(shape, Some(body));
        self.walker = Some(Walker {
            body,
            collider,
            fall: 0.0,
            grounded: false,
            down: None,
        });
    }

    /// Where the walker is, and whether they are on their feet.
    pub fn walker_at(&self, engine: &Engine) -> Option<(Vec3, bool)> {
        let walker = self.walker.as_ref()?;
        let (body, upright) = match &walker.down {
            Some((doll, _)) => (doll.chest, false),
            None => (walker.body, true),
        };
        Some((engine.rapier.bodies.get(body)?.translation(), upright))
    }

    /// Moves the walker by one step, before the physics. `go` is the way on the ground, at most 1 long.
    pub fn walk(&mut self, engine: &mut Engine, go: Vec2, jump: bool, dt: f32) {
        let Some(mut walker) = self.walker.take() else {
            return;
        };
        if let Some((doll, left)) = walker.down.take() {
            if left > 0.0 {
                walker.down = Some((doll, left - dt));
            } else {
                self.get_up(engine, &mut walker, doll);
            }
        } else if let Some(blow) = blow(engine, &walker) {
            let rapier = &mut engine.rapier;
            let feet = rapier.bodies[walker.body].translation() - Vec3::Y * (HALF_HEIGHT + RADIUS);
            rapier.bodies[walker.body].set_enabled(false);
            let doll = self.add_doll(engine, feet, Quat::IDENTITY, blow * 0.5);
            walker.down = Some((doll, DOWN_FOR));
        } else {
            step_walker(engine, &mut walker, go, jump, dt);
        }
        self.walker = Some(walker);
    }

    /// Takes the doll away, and lets the walker stand where it was.
    fn get_up(&mut self, engine: &mut Engine, walker: &mut Walker, doll: Doll) {
        let rapier = &mut engine.rapier;
        let at = rapier.bodies[doll.chest].translation();
        for bone in doll.bones {
            let colliders = rapier.bodies[bone].colliders().to_vec();
            self.things.retain(|t| !colliders.contains(&t.collider));
            rapier.remove_body_with_colliders(bone, true);
        }
        let body = &mut rapier.bodies[walker.body];
        body.set_enabled(true);
        body.set_position(Pose::from_translation(at + Vec3::Y * HALF_HEIGHT), true);
        walker.fall = 0.0;
    }
}

/// How fast something goes that hits the walker hard enough to knock them over.
fn blow(engine: &Engine, walker: &Walker) -> Option<Vec3> {
    let rapier = &engine.rapier;
    let pairs = rapier.narrow_phase.contact_pairs_with(walker.collider);
    let blows = pairs.filter_map(|pair| {
        let is_first = pair.collider1 == walker.collider;
        let other = if is_first {
            pair.collider2
        } else {
            pair.collider1
        };
        let other = rapier.colliders.get(other)?.parent()?;
        let other = &rapier.bodies[other];
        let (manifold, contact) = pair.find_deepest_contact()?;
        let towards = manifold.data.normal * if is_first { -1.0 } else { 1.0 };
        let speed = other.linvel().dot(towards);
        let hits = contact.dist < 0.05 && other.is_dynamic();
        (hits && other.mass() > KNOCK_MASS && speed > KNOCK_SPEED).then(|| other.linvel())
    });
    blows.max_by(|a, b| a.length().total_cmp(&b.length()))
}

fn step_walker(engine: &mut Engine, walker: &mut Walker, go: Vec2, jump: bool, dt: f32) {
    let rapier = &mut engine.rapier;
    if jump {
        let height = if walker.grounded { JUMP } else { AIR_JUMP };
        // The second part makes up for the length of the steps.
        walker.fall = (2.0 * FALLS * height).sqrt() - 0.5 * FALLS * dt;
    } else if walker.grounded {
        walker.fall = -0.5;
    } else {
        walker.fall = (walker.fall - FALLS * dt).max(-50.0);
    }
    let controller = KinematicCharacterController {
        offset: CharacterLength::Absolute(0.03),
        autostep: Some(CharacterAutostep {
            max_height: CharacterLength::Absolute(0.6),
            min_width: CharacterLength::Absolute(0.25),
            include_dynamic_bodies: false,
        }),
        max_slope_climb_angle: 0.9,
        min_slope_slide_angle: 1.0,
        snap_to_ground: (!jump && walker.fall <= 0.0).then_some(CharacterLength::Absolute(0.4)),
        ..Default::default()
    };
    let shape = rapier.colliders[walker.collider].shared_shape().clone();
    let pose = *rapier.bodies[walker.body].position();
    let wish = Vec3::new(go.x, 0.0, go.y).clamp_length_max(1.0) * WALK_SPEED;
    let wish = (wish + Vec3::Y * walker.fall) * dt;
    let filter = QueryFilter::new().exclude_rigid_body(walker.body);
    let mut hits = Vec::new();
    let queries = rapier.query_pipeline_with_filter(filter);
    let moved = controller.move_shape(dt, &queries, &*shape, &pose, wish, |hit| hits.push(hit));
    walker.grounded = moved.grounded;
    if moved.translation.y < 0.5 * wish.y && wish.y > 0.0 {
        // Bumped their head.
        walker.fall = 0.0;
    }
    let mut queries = rapier.broad_phase.as_query_pipeline_mut(
        rapier.narrow_phase.query_dispatcher(),
        &mut rapier.bodies,
        &mut rapier.colliders,
        filter,
    );
    controller.solve_character_collision_impulses(dt, &mut queries, &*shape, WALKER_MASS, &hits);
    let to = pose.translation + moved.translation;
    rapier.bodies[walker.body].set_next_kinematic_translation(to);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{level::Level, physics::World};

    const DT: f32 = 1.0 / 60.0;

    /// One of our blocks, 6 x 4 x 6 m, with a slot 4 m wide cut out of its top, on solid ground.
    fn world() -> (World, Lab) {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(6.0, 4.0, 6.0), 0.0);
        assert!(world.bodies[0].piece.carve_box(
            Vec3::Y * 2.0,
            Quat::IDENTITY,
            Vec3::new(2.0, 2.0, 4.0)
        ));
        world.bodies[0].piece.recentre();
        world.bodies[0].position.y = -world.bodies[0].piece.min.y;
        world.use_rapier();
        (world, Lab::default())
    }

    fn run(world: &mut World, lab: &mut Lab, go: Vec2, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            lab.walk(world.engine.as_mut().unwrap(), go, false, DT);
            world.step(DT);
        }
    }

    fn place(world: &World, thing: &Thing) -> Vec3 {
        let colliders = &world.engine.as_ref().unwrap().rapier.colliders;
        colliders[thing.collider].translation()
    }

    #[test]
    fn the_walker_jumps_from_the_ground_and_again_and_again_in_the_air() {
        let (mut world, mut lab) = world();
        lab.add_walker(world.engine.as_mut().unwrap(), Vec3::new(8.0, 0.0, 0.0));
        run(&mut world, &mut lab, Vec2::ZERO, 0.5);
        let height =
            |world: &World, lab: &Lab| lab.walker_at(world.engine.as_ref().unwrap()).unwrap().0.y;
        let ground = height(&world, &lab);
        let mut from = ground;
        for rise in [JUMP, AIR_JUMP, AIR_JUMP, AIR_JUMP] {
            let mut top = from;
            // Up to the highest point, where the next one starts.
            for step in 0..200 {
                lab.walk(world.engine.as_mut().unwrap(), Vec2::ZERO, step == 0, DT);
                world.step(DT);
                let now = height(&world, &lab);
                if now < top {
                    break;
                }
                top = now;
            }
            assert!((top - from - rise).abs() < 0.1, "{from} to {top}");
            from = top;
        }
        run(&mut world, &mut lab, Vec2::ZERO, 4.0);
        assert!((height(&world, &lab) - ground).abs() < 0.05);
    }

    #[test]
    fn a_crate_and_a_doll_lie_in_a_slot() {
        let (mut world, mut lab) = world();
        let engine = world.engine.as_mut().unwrap();
        let pose = Pose::from_parts(Vec3::new(-1.0, 5.0, 0.0), Quat::from_rotation_x(0.5));
        lab.add_crate(engine, pose, Vec3::splat(0.5), Vec3::ZERO);
        lab.add_doll(engine, Vec3::new(1.0, 4.0, 0.0), Quat::IDENTITY, Vec3::ZERO);
        run(&mut world, &mut lab, Vec2::ZERO, 8.0);
        // The bottom of the slot is at 2 m, and a crate reaches 0.5 m below its middle.
        let height = place(&world, &lab.things[0]).y;
        assert!((height - 2.5).abs() < 0.02, "crate at {height}");
        for thing in &lab.things[1..] {
            let at = place(&world, thing);
            assert!(at.y > 2.0 && at.y < 3.0, "bone at {at}");
        }
    }

    #[test]
    fn a_walker_is_stopped_by_walls_and_walks_through_holes() {
        for (x, stops) in [(-2.6, true), (0.0, false)] {
            let (mut world, mut lab) = world();
            let engine = world.engine.as_mut().unwrap();
            // At the height of the bottom of the slot, on a crate.
            let pose = Pose::from_parts(Vec3::new(x, 0.95, 5.0), Quat::IDENTITY);
            lab.add_crate(engine, pose, Vec3::new(1.0, 0.95, 1.9), Vec3::ZERO);
            lab.add_walker(engine, Vec3::new(x, 2.0, 5.5));
            run(&mut world, &mut lab, Vec2::NEG_Y, 1.2);
            let (at, upright) = lab.walker_at(world.engine.as_ref().unwrap()).unwrap();
            assert!(upright);
            assert_eq!(at.z > 3.0, stops, "at {at}");
        }
    }

    #[test]
    fn a_falling_piece_knocks_the_walker_over() {
        let mut world = World::default();
        world.use_rapier();
        let mut lab = Lab::default();
        lab.add_walker(world.engine.as_mut().unwrap(), Vec3::ZERO);
        let piece = crate::piece::Piece::cuboid(Vec3::new(3.0, 1.0, 3.0));
        world.place(piece, Vec3::new(1.0, 9.0, 0.0), Quat::IDENTITY, false);
        run(&mut world, &mut lab, Vec2::ZERO, 2.5);
        let (_, upright) = lab.walker_at(world.engine.as_ref().unwrap()).unwrap();
        assert!(!upright);
        run(&mut world, &mut lab, Vec2::X, 5.0);
        let (_, upright) = lab.walker_at(world.engine.as_ref().unwrap()).unwrap();
        assert!(upright);
    }

    #[test]
    fn crates_stay_stacked_on_a_floor_from_a_level() {
        let level = include_bytes!("../../tests/data/scene3.glb");
        let mut world = World::from_level(&mut Level::from_glb(level).unwrap());
        world.use_rapier();
        let mut lab = Lab::default();
        lab.stack_crates(world.engine.as_mut().unwrap(), Vec3::new(0.0, 0.0, 40.0), 5);
        run(&mut world, &mut lab, Vec2::ZERO, 5.0);
        let top = lab.things.iter().map(|t| place(&world, t).y);
        let top = top.fold(0.0, f32::max);
        assert!((top - 4.5).abs() < 0.05, "top crate at {top}");
    }
}
