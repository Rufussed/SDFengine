//! Plays the collapse of the skyscraper in the third scene without drawing it, and tells how long the
//! physics takes. Run it before and after a change:
//!
//! `cargo run --release -p sdfengine-core --example collapse [-- <seconds>]`

use glam::Vec3;
use sdfengine_core::{level::Level, physics::World};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;
const BALL_RADIUS: f32 = 3.0;
const BALL_SPEED: f32 = 250.0;

/// When each ball is fired, and at what.
fn plan(right: Vec3) -> Vec<(f32, Vec3)> {
    let at = |across: f32, height: f32| right * across + Vec3::Y * height;
    let core = (0..5).map(|i| (0.2 * i as f32, at(-9.0 + 4.5 * i as f32, 60.0)));
    let base = (0..19).map(|i| (1.0 + 0.2 * i as f32, at(-40.5 + 4.5 * i as f32, 8.0)));
    let wreck = (0..25).map(|i| {
        let target = at(-32.0 + 16.0 * (i % 5) as f32, 8.0 + 11.0 * (i % 4) as f32);
        (5.0 + 0.4 * i as f32, target)
    });
    core.chain(base).chain(wreck).collect()
}

fn main() {
    let seconds = std::env::args().nth(1).map_or(45.0, |arg| {
        arg.parse().expect("the number of seconds to simulate")
    });
    let bytes = include_bytes!("../../../assets/scenes/scene3.glb");
    let mut level = Level::from_glb(bytes).expect("the scene can be read");
    let (eye, ahead) = level.start.expect("the scene has a start");
    let mut world = World::from_level(&mut level);
    let plan = plan(ahead.cross(Vec3::Y).normalize());

    let (mut fired, mut shots, mut times) = (0, Vec::new(), Vec::new());
    for step in 0..(seconds / DT) as usize {
        let time = step as f32 * DT;
        while plan.get(fired).is_some_and(|(when, _)| *when <= time) {
            let dir = (plan[fired].1 - eye).normalize();
            shots.push(world.launch(eye, dir, BALL_RADIUS, 1000.0));
            fired += 1;
        }
        let start = Instant::now();
        for shot in &mut shots {
            world.advance_shot(shot, BALL_SPEED * DT);
        }
        shots.retain(|shot| !shot.finished());
        let carved = start.elapsed();
        world.step(DT);
        let total = start.elapsed();
        world.effects.clear();
        world.changed.clear();
        times.push((total.as_secs_f32() * 1e3, carved.as_secs_f32() * 1e3, time));
        if step % 300 == 299 {
            let awake = world.bodies.iter().filter(|body| !body.asleep);
            let fastest = awake
                .clone()
                .map(|b| b.velocity.length())
                .fold(0.0, f32::max);
            println!(
                "{:4.0} s: {:3} pieces, {:3} awake, fastest {fastest:5.2} m/s, {:5.2} ms a step",
                time + DT,
                world.bodies.len(),
                awake.count(),
                times[step - 299..].iter().map(|time| time.0).sum::<f32>() / 300.0,
            );
        }
    }

    times.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("Slowest steps:");
    for (total, carved, time) in times.iter().take(12) {
        println!("  {total:5.1} ms at {time:5.2} s, {carved:4.1} ms of it to carve");
    }
    println!(
        "{} steps took over 8 ms",
        times.iter().filter(|time| time.0 > 8.0).count()
    );
}
