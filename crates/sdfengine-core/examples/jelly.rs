//! Measures how long steps take with elastic things: `cargo run --release -p sdfengine-core --example jelly`

use sdfengine_core::{
    elastic::{Elastic, Elasticity},
    glam::{Quat, Vec3},
    physics::World,
    piece::Piece,
    saber::{Blade, Slash},
};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;

/// Cubes of 2 m next to each other, dropped from a little above the ground.
fn cubes(count: usize) -> World {
    let mut world = World::default();
    for n in 0..count {
        let piece = Piece::with_cell(Vec3::splat(2.0), 0.05);
        let at = Vec3::new(3.0 * n as f32, 1.3, 0.0);
        let elasticity = Elasticity::default();
        let elastic = Elastic::new(&piece, at, Quat::IDENTITY, elasticity, None);
        world.add_elastic(elastic, 0);
        let above = at + Vec3::Y * 2.5;
        world.add_crate(above, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
    }
    world
}

/// The mean and the longest step within a second, in milliseconds.
fn time(world: &mut World) -> (f32, f32) {
    let times: Vec<f32> = (0..60)
        .map(|_| {
            let start = Instant::now();
            world.step(DT);
            start.elapsed().as_secs_f32() * 1e3
        })
        .collect();
    let longest = times.iter().copied().fold(0.0, f32::max);
    (times.iter().sum::<f32>() / 60.0, longest)
}

fn main() {
    for count in [1, 2, 4, 8] {
        let mut world = cubes(count);
        let (points, cells) = world.elastics[0].count();
        let (mean, longest) = time(&mut world);
        println!(
            "{count} cubes of {points} points and {cells} cells: {mean:.2} ms a step, at most {longest:.2}"
        );
    }
    let mut world = cubes(1);
    time(&mut world);
    let start = Instant::now();
    let mesh = world.elastics[0].mesh();
    let made = start.elapsed().as_secs_f32() * 1e3;
    println!("mesh of {} corners: {made:.2} ms", mesh.positions.len());
    let blade = |x: f32| Blade {
        hilt: Vec3::new(x, 1.0, 3.0),
        dir: Vec3::NEG_Z,
        length: 6.0,
        thickness: 0.06,
        in_limbs: 0.05,
    };
    let start = Instant::now();
    world.slash(&Slash {
        from: blade(-2.0),
        to: blade(2.0),
    });
    let cut = start.elapsed().as_secs_f32() * 1e3;
    let (mean, longest) = time(&mut world);
    println!("a slice: {cut:.2} ms to cut, then {mean:.2} ms a step, at most {longest:.2}");
}
