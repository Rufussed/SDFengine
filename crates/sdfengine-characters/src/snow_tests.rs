//! What those who walk leave in the snow, and those who lie in it.

use crate::{
    enemies::{Enemies, EnemyRules},
    lab,
    ragdoll::{DOLL, HIPS, Ragdolls},
};
use glam::{Quat, Vec3};
use sdfengine_core::{
    level::BoxShape,
    physics::World,
    snow::{Plan, USUAL_CELL},
    substance::Substance,
};

const DEPTH: f32 = 0.2;
const DT: f32 = 1.0 / 60.0;

/// A square of snow on the ground, this many metres wide, around the middle.
fn snowy(width: f32) -> World {
    let mut world = World::default();
    let shape = BoxShape {
        centre: Vec3::Y * DEPTH * 0.5,
        size: Vec3::new(width, DEPTH, width),
        rotation: Quat::IDENTITY,
        round: false,
    };
    world
        .snow
        .add_layer(&Plan::new(shape, USUAL_CELL, Substance::Snow));
    world
}

/// How high the snow is here.
fn height(world: &World, x: f32, z: f32) -> f32 {
    let from_above = (0..80).map(|n| 0.4 - 0.005 * n as f32);
    let found = from_above.filter_map(|y| {
        let (gap, _) = world.snow.surface(Vec3::new(x, y, z), 0.012)?;
        Some(y - gap)
    });
    found.take(1).fold(0.0, f32::max)
}

#[test]
fn a_ragdoll_sinks_in() {
    let mut world = snowy(8.0);
    world.add_doll(
        Vec3::new(1.5, 0.5, 0.0),
        Quat::from_rotation_x(1.0),
        DOLL,
        Vec3::ZERO,
    );
    for _ in 0..240 {
        world.step(DT);
    }
    let belly = world.bodies[HIPS].position;
    let under = height(&world, belly.x, belly.z);
    assert!(under < belly.y.max(0.03) + 0.01, "{under}");
    assert!((height(&world, 0.0, 3.0) - DEPTH).abs() < 1e-3);
}

#[test]
fn enemies_leave_prints_and_no_trench() {
    let rules = EnemyRules {
        flee_distance: 30.0,
        run_factor: 1.5,
        walk_speed: lab::RUNNING * 3.5,
        lie_for: 0.2,
        look_every: 6.0,
        look_for: 1.0,
        cornered_for: 4.0,
        jump_chance: 0.0,
        jump: 2.0,
        dash_for: 2.0,
        kneel_for: 5.0,
        sway: 0.2,
        lame_for: 10.0,
        dead_for: 30.0,
    };
    let mut world = snowy(24.0);
    world.add_doll(Vec3::new(0.0, 0.1, 9.0), Quat::IDENTITY, DOLL, Vec3::ZERO);
    let mut enemies = Enemies::default();
    let mut prints = 0;
    for _ in 0..200 {
        enemies.step(&mut world, &[Vec3::new(0.0, 1.0, 14.0)], &rules, DT);
        world.step(DT);
        let changed = std::mem::take(&mut world.snow.changed);
        prints += if world.treading.is_empty() {
            0
        } else {
            changed.len()
        };
    }
    let belly = world.bodies[HIPS].position;
    assert!(belly.z < 0.0, "{belly}");
    // One for each half of 4.4 m.
    assert!((3..20).contains(&prints), "{prints} prints");
    // Somewhere along the way there are prints, and snow between them.
    let along: Vec<f32> = (0..300)
        .map(|n| {
            let z = 5.0 - n as f32 * 0.02;
            let across = (-20..=20).map(|n| height(&world, n as f32 * 0.04, z));
            across.fold(1.0, f32::min)
        })
        .collect();
    let trodden = along.iter().filter(|h| **h < 0.12).count();
    assert!((10..150).contains(&trodden), "{trodden} of 300");
}
