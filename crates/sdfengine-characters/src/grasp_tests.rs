//! Tests of holding on to things, and of pushing and pulling them.

use crate::{
    arms::{Arm, SHOULDER},
    lab::{Lab, Stance},
    ragdoll::HAND_HALF,
};
use glam::{Quat, Vec2, Vec3};
use sdfengine_core::{physics::World, piece::Piece};

const DT: f32 = 1.0 / 60.0;
/// The walker looks along -z.
const AHEAD: Vec2 = Vec2::NEG_Y;
const BACK: Vec2 = Vec2::Y;

/// Somebody who stands `away` from the front of something at z = 0.
fn in_front(mut world: World, away: f32) -> (World, Lab) {
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::Z * away);
    run(&mut world, &mut lab, Vec2::ZERO, 0.5, |_, _| {});
    (world, lab)
}

fn a_crate() -> World {
    let mut world = World::default();
    world.add_crate(
        Vec3::new(0.0, 0.5, -0.5),
        Quat::IDENTITY,
        Vec3::ONE,
        Vec3::ZERO,
    );
    world
}

fn a_wall() -> World {
    let mut world = World::default();
    let wall = Piece::cuboid(Vec3::new(8.0, 4.0, 2.0));
    world.place(wall, Vec3::new(0.0, 2.0, -1.0), Quat::IDENTITY, true);
    world.bodies[0].anchored = true;
    world
}

fn run(
    world: &mut World,
    lab: &mut Lab,
    go: Vec2,
    seconds: f32,
    mut look: impl FnMut(Stance, [Arm; 2]),
) {
    for _ in 0..(seconds / DT) as usize {
        lab.walk(world, go, false, DT);
        let feet = lab.stance().unwrap().at - Vec3::Y;
        let hangs = [-1.0, 1.0].map(|side| feet + SHOULDER * Vec3::new(side, 0.5, 1.0));
        let arms = lab.hold(world, Quat::IDENTITY, hangs);
        world.step(DT);
        look(lab.stance().unwrap(), arms.unwrap());
    }
}

/// How far the chest leans forward, in radians.
fn leans(stance: &Stance) -> f32 {
    let up = stance.lean * Vec3::Y;
    sdfengine_core::maths::atan2(-up.z, up.y)
}

#[test]
fn a_crate_that_is_too_heavy_to_walk_into_can_be_pushed_and_pulled() {
    for (go, way) in [(AHEAD, -1.0), (BACK, 1.0)] {
        for grasps in [false, true] {
            let (mut world, mut lab) = in_front(a_crate(), 0.5);
            lab.grasp([grasps; 2]);
            run(&mut world, &mut lab, Vec2::ZERO, 0.3, |_, _| {});
            let before = world.bodies[0].position;
            // How far into it their legs get.
            let mut deep = 0.0_f32;
            for _ in 0..120 {
                let mut legs = Vec::new();
                run(&mut world, &mut lab, go, 1.01 * DT, |stance, _| {
                    for leg in stance.legs {
                        let toes = leg.ankle + leg.turn * Vec3::new(0.0, -0.05, 0.18);
                        legs.extend([leg.knee, leg.ankle, toes]);
                    }
                });
                let front = world.bodies[0].position.z + 0.5;
                let depths = legs.iter().map(|p| front - p.z);
                deep = depths.fold(deep, f32::max);
            }
            println!("legs {deep} m deep");
            assert!(deep < 0.03, "{deep}");
            let (body, stance) = (&world.bodies[0], lab.stance().unwrap());
            let moved = (body.position.z - before.z) * way;
            println!(
                "{go} {grasps}: lowered {}, crate {moved} m, at {}, walker {}, leans {}",
                stance.legs[0].hip.y,
                body.position,
                stance.at,
                leans(&stance)
            );
            assert!((body.rotation * Vec3::Y).y > 0.99, "it stays upright");
            assert!(stance.upright);
            if grasps {
                assert!(moved > 2.0, "{moved}");
                assert!(-leans(&stance) * way > 0.3);
                // They stay together.
                assert!((0.35..1.0).contains(&(stance.at.z - body.position.z - 0.5)));
            } else {
                assert!(moved.abs() < 0.05, "{moved}");
            }
        }
    }
}

#[test]
fn a_wall_stays_and_their_legs_go_on() {
    for (go, sign) in [(AHEAD, 1.0), (BACK, -1.0)] {
        let (mut world, mut lab) = in_front(a_wall(), 0.5);
        lab.grasp([true; 2]);
        run(&mut world, &mut lab, go, 1.0, |_, _| {});
        let at = lab.stance().unwrap().at;
        let (mut far, mut lifts) = (0.0_f32, [0; 2]);
        run(&mut world, &mut lab, go, 2.0, |stance, arms| {
            far = far.max(stance.at.distance(at));
            for (n, leg) in stance.legs.iter().enumerate() {
                lifts[n] += usize::from(leg.landed);
            }
            assert!(leans(&stance) * sign > 0.3, "{}", leans(&stance));
            for arm in arms {
                // Palms flat, fingers up, backs to the player.
                assert!((0.02..0.05).contains(&arm.palm.z), "{arm:?}");
                assert!(arm.palm.y > arm.hand.y + 0.03 && arm.back.z > 0.8);
            }
        });
        println!("{go}: at {at}, moves {far}, steps {lifts:?}");
        assert!(far < 0.1 && lifts.iter().all(|n| *n >= 2), "{lifts:?}");
    }
}

#[test]
fn hands_take_what_is_closest_and_only_finger_tips_reach_further() {
    for (away, touches) in [(0.45, true), (0.7, true), (0.9, false)] {
        let (mut world, mut lab) = in_front(a_wall(), away);
        lab.grasp([true; 2]);
        let mut last = [Arm::default(); 2];
        run(&mut world, &mut lab, Vec2::ZERO, 0.5, |_, arms| last = arms);
        for arm in last {
            let way = (arm.palm - arm.hand).normalize();
            let tips = arm.palm + way * HAND_HALF;
            println!("{away}: {arm:?}, tips {tips}");
            assert_eq!(tips.z < 0.06, touches);
            if touches {
                // Straight ahead of the shoulder.
                assert!((tips - arm.shoulder).with_z(0.0).length() < 0.15);
            }
            assert_eq!(way.z < -0.8, away == 0.7);
        }
        // They let go as soon as the button is released.
        lab.grasp([false; 2]);
        run(&mut world, &mut lab, Vec2::ZERO, 0.5, |_, arms| last = arms);
        assert!(last.iter().all(|arm| arm.hand.y < 1.1), "{last:?}");
    }
}

#[test]
fn nobody_pushes_what_they_stand_on() {
    // A slab with a post on it, all one.
    let mut world = World::default();
    let mut slab = Piece::with_cell(Vec3::new(3.0, 2.0, 3.0), 0.1);
    assert!(slab.carve_box(
        Vec3::new(0.0, 0.3, 0.5),
        Quat::IDENTITY,
        Vec3::new(2.0, 1.0, 1.5)
    ));
    slab.recentre();
    let low = slab.min.y;
    world.place(slab, Vec3::new(0.0, -low, 0.0), Quat::IDENTITY, false);
    let before = world.bodies[0].position;
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::new(0.0, 0.35, -0.4));
    run(&mut world, &mut lab, Vec2::ZERO, 0.5, |_, _| {});
    lab.grasp([true; 2]);
    run(&mut world, &mut lab, AHEAD, 2.0, |_, _| {});
    let moved = world.bodies[0].position.distance(before);
    assert!(moved < 0.05, "{moved}");
}

#[test]
fn crates_that_sleep_in_a_stack_are_pushed_and_pulled_too() {
    for (go, way) in [(AHEAD, -1.0), (BACK, 1.0)] {
        let mut world = World::default();
        crate::lab::stack_crates(&mut world, Vec3::new(0.5, 0.0, -0.5), 2);
        for _ in 0..600 {
            world.step(DT);
        }
        assert!(world.bodies.iter().all(|body| body.asleep));
        let before: Vec<Vec3> = world.bodies.iter().map(|body| body.position).collect();
        let (mut world, mut lab) = in_front(world, 0.5);
        lab.grasp([true; 2]);
        run(&mut world, &mut lab, Vec2::ZERO, 0.5, |_, _| {});
        run(&mut world, &mut lab, go, 2.0, |_, _| {});
        let moved = (world.bodies.iter().zip(before)).map(|(b, was)| (b.position.z - was.z) * way);
        let moved: Vec<f32> = moved.collect();
        println!("{go}: {moved:?}, {}", lab.stance().unwrap().at);
        // To push, they take the others along. To pull, at least the one on top comes, as that is at the height of their hands.
        let count = moved.iter().filter(|moved| **moved > 0.9).count();
        assert!(count >= if way < 0.0 { 3 } else { 1 }, "{moved:?}");
    }
}
