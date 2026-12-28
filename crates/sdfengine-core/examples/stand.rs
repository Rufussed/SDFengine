//! Loads a scene and tells whether it stands: what is still laid after a few seconds, what fell, how
//! many grids it takes, and how long that and each step take.
//!
//! `cargo run --release -p sdfengine-core --example stand -- <file.glb> [seconds]`

use sdfengine_core::{level::Level, physics::World};
use std::{collections::HashSet, sync::Arc, time::Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("the path of a GLB file");
    let seconds: usize = args.next().map_or(5, |arg| arg.parse().expect("a number"));
    let bytes = std::fs::read(path).expect("the file can be read");

    let start = Instant::now();
    let mut level = Level::from_glb(&bytes).expect("the scene can be read");
    let read = start.elapsed();
    for problem in &level.problems {
        println!("{problem}");
    }
    let start = Instant::now();
    let mut world = World::from_level(&mut level);
    let built = start.elapsed();

    let mut grids = HashSet::new();
    let mut nodes = 0;
    for body in &world.bodies {
        if grids.insert(Arc::as_ptr(&body.piece.grid)) {
            nodes += body.piece.grid.len();
        }
    }
    println!(
        "{} bodies with {} different grids of {nodes} nodes, read in {read:.1?}, built in {built:.1?}",
        world.bodies.len(),
        grids.len(),
    );
    for second in 0..=seconds {
        let start = Instant::now();
        if second > 0 {
            for _ in 0..60 {
                world.step(1.0 / 60.0);
            }
        }
        let laid = world.bodies.iter().filter(|b| b.is_laid()).count();
        let awake = world.bodies.iter().filter(|b| !b.asleep).count();
        println!(
            "{second:3} s: {laid} laid, {awake} awake, {:.2?} a step",
            start.elapsed() / 60
        );
    }
    for body in world.bodies.iter().filter(|b| !b.anchored) {
        println!(
            "loose: number {} at {:.1}, {:.2} m3",
            body.tower, body.position, body.piece.mass
        );
    }
}
