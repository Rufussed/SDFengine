//! What walking costs: somebody walks and runs about in a level, turning now and then, while 20 ragdolls
//! run away from them. Also tells how rough the way was.
//!
//! `cargo run --release -p sdfengine-core --features rapier --example stroll -- <level.glb> [x y z]`

use glam::{Quat, Vec2, Vec3};
use sdfengine_core::{
    level::Level,
    physics::World,
    props::DOLL,
    rapier::{enemies::EnemyRules, lab::Lab},
};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;
const STEPS: usize = 2400;

const RULES: EnemyRules = EnemyRules {
    flee_distance: 30.0,
    run_factor: 1.5,
    walk_speed: 7.0,
    lie_for: 1.0,
    look_every: 3.0,
    look_for: 1.0,
    cornered_for: 4.0,
    jump_chance: 0.5,
    jump: 2.0,
    dash_for: 2.0,
    kneel_for: 5.0,
    sway: 0.2,
    lame_for: 10.0,
    dead_for: 30.0,
};

/// The mean and the slowest, in milliseconds.
fn summary(times: &[f32]) -> String {
    let mean = times.iter().sum::<f32>() / times.len() as f32;
    let worst = times.iter().copied().fold(0.0, f32::max);
    format!("{mean:.3} ms, worst {worst:.2}")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("the path of a level");
    let from: Vec<f32> = args.map(|n| n.parse().expect("a number")).collect();
    let bytes = std::fs::read(path).expect("the level can be read");
    let mut world = World::from_level(&mut Level::from_glb(&bytes).expect("a level"));
    world.use_rapier();
    world.step(DT);
    let mut lab = Lab::default();
    let from = match from[..] {
        [x, y, z] => Vec3::new(x, y, z),
        _ => Vec3::new(0.0, 0.1, 48.0),
    };
    lab.add_walker(&mut world, from);
    for n in 0..20 {
        let at = from + Vec3::new(2.0 * (n % 5) as f32 - 4.0, 0.2, -4.0 - 2.0 * (n / 5) as f32);
        world.add_doll(at, Quat::from_rotation_y(n as f32), DOLL, Vec3::Y);
    }
    let (mut walks, mut flights, mut steps) = (Vec::new(), Vec::new(), Vec::new());
    let (mut up, mut in_air, mut went, mut fastest) = (0, 0, 0.0, 0.0_f32);
    let mut last = lab.stance().unwrap().at;
    for step in 0..STEPS {
        // Turns a little more than a quarter every 3 seconds, and runs half of the time.
        let angle = (step / 180) as f32 * 1.9;
        let go = Vec2::from_angle(angle) * if step / 180 % 2 == 0 { 1.0 } else { 2.0 };
        let clock = Instant::now();
        lab.walk(&mut world, go, false, DT);
        walks.push(clock.elapsed().as_secs_f32() * 1e3);
        let stance = lab.stance().unwrap();
        lab.hold(&mut world, Quat::IDENTITY, [stance.at; 2]);
        let clock = Instant::now();
        (lab.enemies).step(&mut world, Some(stance.at), &RULES, DT);
        flights.push(clock.elapsed().as_secs_f32() * 1e3);
        let clock = Instant::now();
        world.step(DT);
        steps.push(clock.elapsed().as_secs_f32() * 1e3);
        up += lab.enemies.count().up;
        in_air += usize::from(!stance.grounded);
        went += stance.at.distance(last);
        if stance.grounded {
            fastest = fastest.max((stance.at.y - last.y).abs() / DT);
        }
        last = stance.at;
    }
    println!("walker {}", summary(&walks));
    println!(
        "enemies {}, {} up on average",
        summary(&flights),
        up / STEPS
    );
    println!("physics {}", summary(&steps));
    println!(
        "went {went:.0} m to {last}, {in_air} of {STEPS} steps in the air, up or down by at most {fastest:.1} m/s"
    );
}
