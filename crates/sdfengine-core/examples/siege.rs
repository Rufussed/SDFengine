//! Throws trebuchet stones at the castle of the seventh scene without drawing it. Tells how many hits on
//! one spot it takes to knock a hole, what falls after that, and how long the physics takes:
//!
//! `cargo run --release -p sdfengine-core --example siege [-- <friction>]`

use glam::Vec3;
use sdfengine_core::{
    level::Level,
    physics::World,
    trebuchet::{self, Stone},
};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;
const STONES: usize = 12;
/// Seconds between two stones.
const PAUSE: f32 = 3.0;

fn main() {
    let friction = std::env::args().nth(1);
    let friction: Option<f32> = friction.map(|arg| arg.parse().expect("a number"));
    // Layers from the ground up, and one spot in the middle of a block and one at its edge.
    for (layer, across) in [(0, 0.3), (2, 0.3), (5, 0.3), (5, 1.7), (8, 0.3), (9, 0.3)] {
        let target = Vec3::new(across, layer as f32 * 2.0 + 1.1, 20.0);
        siege(&[target; STONES], friction);
    }
    // All along the bottom of one side, four times.
    let along = |n: usize| {
        Vec3::new(
            (n % 12) as f32 * 3.0 - 16.5,
            3.1 + (n % 2) as f32 * 2.0,
            20.0,
        )
    };
    siege(&(0..48).map(along).collect::<Vec<_>>(), friction);
    undermine();
}

fn siege(targets: &[Vec3], friction: Option<f32>) {
    let bytes = include_bytes!("../../../assets/scenes/scene7.glb");
    let mut level = Level::from_glb(bytes).expect("the scene can be read");
    for block in &mut level.carvables {
        block.friction = friction.or(block.friction);
    }
    let start = Instant::now();
    let mut world = World::from_level(&mut level);
    let built = start.elapsed();
    let laid = |world: &World| world.bodies.iter().filter(|b| b.is_laid()).count();
    println!(
        "\nAt {}: {} blocks, {} laid, built in {built:.1?}",
        targets[0],
        world.bodies.len(),
        laid(&world)
    );
    let mut times = Vec::new();
    for (n, &target) in (1..).zip(targets) {
        let eye = target + Vec3::new(4.0, 6.0, 55.0);
        let mut stone = Stone::lob(eye, aim(eye, target));
        for _ in 0..(PAUSE / DT) as usize {
            let start = Instant::now();
            if !stone.finished() {
                world.advance_stone(&mut stone, DT);
            }
            world.step(DT);
            times.push(start.elapsed().as_secs_f32() * 1e3);
            world.effects.clear();
            world.changed.clear();
        }
        let mass = |wanted: fn(&&sdfengine_core::physics::Body) -> bool| -> f32 {
            let bodies = world.bodies.iter().filter(|b| b.tower != trebuchet::TOWER);
            bodies.filter(wanted).map(|b| b.piece.mass).sum()
        };
        println!(
            "  {n:2} stones: {:3} laid, {:6.1} m3 loose, {:3} awake, slowest step {:5.1} ms",
            laid(&world),
            mass(|b| !b.is_laid()),
            world.bodies.iter().filter(|b| !b.asleep).count(),
            times[times.len() - (PAUSE / DT) as usize..]
                .iter()
                .fold(0.0, |a: f32, b| a.max(*b)),
        );
    }
    println!(
        "  {:.2} ms a step on average",
        times.iter().sum::<f32>() / times.len() as f32
    );
}

/// Cuts the foot off all four sides at once, so that the whole castle comes down.
fn undermine() {
    let bytes = include_bytes!("../../../assets/scenes/scene7.glb");
    let mut world = World::from_level(&mut Level::from_glb(bytes).expect("the scene can be read"));
    for n in 0..10 {
        let along = n as f32 * 4.5 - 20.0;
        for (from, dir) in [
            (Vec3::new(along, 1.5, 50.0), Vec3::NEG_Z),
            (Vec3::new(50.0, 1.5, along), Vec3::NEG_X),
        ] {
            let mut shot = world.launch(from, dir, 3.0, 100.0);
            while !shot.finished() {
                world.advance_shot(&mut shot, 5.0);
            }
        }
    }
    println!("\nWithout its foot:");
    for second in 1..=20 {
        let start = Instant::now();
        let mut slowest = 0.0f32;
        for _ in 0..60 {
            let start = Instant::now();
            world.step(DT);
            slowest = slowest.max(start.elapsed().as_secs_f32() * 1e3);
            world.effects.clear();
            world.changed.clear();
        }
        println!(
            "  {second:2} s: {:3} laid, {:3} awake, {:5.1} ms a step, slowest {slowest:5.1}",
            world.bodies.iter().filter(|b| b.is_laid()).count(),
            world.bodies.iter().filter(|b| !b.asleep).count(),
            start.elapsed().as_secs_f32() * 1e3 / 60.0,
        );
    }
}

/// The direction that makes a stone come down on a target, by trying.
fn aim(eye: Vec3, target: Vec3) -> Vec3 {
    let mut above = target;
    for _ in 0..8 {
        let dir = (above - eye).normalize();
        let mut stone = Stone::lob(eye, dir);
        let mut empty = World::default();
        while !stone.finished()
            && (stone.position - eye).with_y(0.0).length() < (target - eye).with_y(0.0).length()
        {
            empty.advance_stone(&mut stone, 0.002);
        }
        above.y += target.y - stone.position.y;
    }
    (above - eye).normalize()
}
