//! How long the processor takes for each part of drawing the water of a scene:
//! cargo run --release -p sdfengine-core --example water_cost -- assets/scenes/scene07-water-island.glb
use glam::{UVec3, Vec3};
use sdfengine_core::{
    flip::{Flip, PER_CELL},
    level::Level,
    physics::World,
    water_jets::{self, Drop},
    water_surface::{self, CHUNK, RIM},
};
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("name a GLB file");
    let mut level = Level::from_glb(&std::fs::read(path).unwrap()).unwrap();
    let (spaces, sources, removers) = (
        std::mem::take(&mut level.water),
        std::mem::take(&mut level.sources),
        std::mem::take(&mut level.removers),
    );
    let cell = level.water_cell;
    let mut world = World::from_level(&mut level);
    let mut flip = Flip::with_sources(&spaces, &sources, &removers, &world, cell).unwrap();
    let start = Instant::now();
    for _ in 0..240 {
        flip.step(&mut world, &[]);
    }
    println!(
        "{} cells, {} particles, {:.1} ms per whole step on the processor",
        flip.dims.element_product(),
        flip.count(),
        start.elapsed().as_secs_f32() / 0.24
    );
    let start = Instant::now();
    let (mut drawn, mut corners) = (0, 0);
    let mut sum = 0u64;
    for turn in 0..20 {
        (drawn, corners) = (0, 0);
        let chunks = flip.dims.map(|d| d.div_ceil(CHUNK));
        for n in 0..chunks.element_product() {
            let chunk = UVec3::new(
                n % chunks.x,
                n / (chunks.x * chunks.z),
                n / chunks.x % chunks.z,
            );
            let start = (chunk * CHUNK).as_ivec3() - RIM;
            let first: Vec3 = flip.origin + (start.as_vec3() + 0.5) * flip.cell;
            if let Some(samples) = flip.samples(start) {
                drawn += 1;
                let surface = water_surface::build(samples, first, flip.cell);
                corners += surface.positions.len();
                if turn == 0 {
                    for (p, (n, uv)) in surface
                        .positions
                        .iter()
                        .zip(surface.normals.iter().zip(&surface.uvs))
                    {
                        for v in p.iter().chain(n).chain(&uv[..1]) {
                            sum = sum.wrapping_mul(31).wrapping_add(u64::from(v.to_bits()));
                        }
                    }
                }
            }
        }
    }
    println!(
        "surface: {drawn} chunks, {corners} corners, {:.2} ms per step, sum {sum:x}",
        start.elapsed().as_secs_f32() / 0.02
    );
    let start = Instant::now();
    let mut found = water_surface::Surface::default();
    for _ in 0..20 {
        let count = flip.loose().count();
        let every = count.div_ceil(1500).max(1);
        let drops: Vec<Drop> = flip
            .loose()
            .step_by(every)
            .map(|(position, velocity)| Drop {
                position,
                velocity,
                volume: every as f32 / PER_CELL * cell.powi(3),
                age: 0.3,
            })
            .collect();
        found = water_jets::build(&drops, 0.01);
    }
    let sum = found
        .positions
        .iter()
        .chain(&found.normals)
        .flatten()
        .map(|v: &f32| f64::from(*v))
        .sum::<f64>();
    println!(
        "drops: sum {sum:.4}, {} loose, {:.2} ms per frame",
        flip.loose().count(),
        start.elapsed().as_secs_f32() / 0.02
    );
}
