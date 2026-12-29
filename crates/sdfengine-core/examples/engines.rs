//! Plays the same collapses in our own physics and in Rapier, without drawing them, and tells how they
//! compare:
//!
//! `cargo run --release -p sdfengine-core --features rapier --example engines -- <what> <own|rapier> [<seconds> [<aside>]]`

use glam::{Quat, Vec3};
use sdfengine_core::{
    level::Level,
    physics::{Shot, World},
    rapier::afloat::{self, Afloat},
};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;

/// Fires a row of balls at once, which cuts a slot through everything.
fn cut(world: &mut World, from: Vec3, to: Vec3, dir: Vec3, count: usize) {
    for i in 0..count {
        let at = from.lerp(to, i as f32 / (count - 1) as f32);
        let mut shot = world.launch(at, dir, 3.0, 400.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 4.0);
        }
    }
}

struct Scene {
    world: World,
    shots: Vec<(f32, Vec3, Vec3)>,
}

fn level(bytes: &[u8]) -> World {
    World::from_level(&mut Level::from_glb(bytes).expect("the scene can be read"))
}

/// `aside` shifts the shots a little, because no two collapses are the same after that.
fn scene(what: &str, aside: f32) -> Scene {
    let mut shots = Vec::new();
    let world = match what {
        // One tower, cut through at an angle.
        "tower" => {
            let mut world = World::default();
            world.add_tower(0.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.3);
            for i in 0..4 {
                let x = -6.5 + aside + 2.6 * i as f32;
                shots.push((0.1, Vec3::new(x, 10.0, 60.0), Vec3::NEG_Z));
            }
            world
        }
        // The skyscraper of scene 3, with one side of its foot cut away and then shot at.
        "skyscraper" | "furnished" => {
            for i in 0..19 {
                let at = Vec3::new(-40.5 + aside + 4.5 * i as f32, 8.0 + aside * 3.0, 150.0);
                shots.push((0.5 + 0.2 * i as f32, at, Vec3::NEG_Z));
            }
            level(include_bytes!("../tests/data/scene3.glb"))
        }
        // An older, taller skyscraper, cut through at a height of `aside`. Does its top topple?
        "sever" => {
            let mut world = level(include_bytes!("../tests/data/tower.glb"));
            let (from, to) = (
                Vec3::new(-15.0, aside, 200.0),
                Vec3::new(15.0, aside, 200.0),
            );
            cut(&mut world, from, to, Vec3::NEG_Z, 7);
            world
        }
        // What the example `collapse` does: core, then foot, then on into the wreck.
        "demolition" => {
            for i in 0..5 {
                let at = Vec3::new(-9.0 + 4.5 * i as f32 + aside, 60.0, 150.0);
                shots.push((0.2 * i as f32, at, Vec3::NEG_Z));
            }
            for i in 0..19 {
                let at = Vec3::new(-40.5 + 4.5 * i as f32 + aside, 8.0, 150.0);
                shots.push((1.0 + 0.2 * i as f32, at, Vec3::NEG_Z));
            }
            for i in 0..25 {
                let (across, up) = (16.0 * (i % 5) as f32 - 32.0, 8.0 + 11.0 * (i % 4) as f32);
                let at = Vec3::new(across + aside, up, 150.0);
                shots.push((5.0 + 0.4 * i as f32, at, Vec3::NEG_Z));
            }
            level(include_bytes!("../tests/data/scene3.glb"))
        }
        // The castle, with its foot cut off on two sides.
        "castle" => {
            let mut world = level(include_bytes!("../tests/data/scene7.glb"));
            let (from, to) = (
                Vec3::new(-20.0 + aside, 1.5, 50.0),
                Vec3::new(20.5, 1.5, 50.0),
            );
            cut(&mut world, from, to, Vec3::NEG_Z, 10);
            let (from, to) = (Vec3::new(50.0, 1.5, -20.0), Vec3::new(50.0, 1.5, 20.5));
            cut(&mut world, from, to, Vec3::NEG_X, 10);
            world
        }
        // Either castle under fire from all sides, `aside` being the seed.
        "siege" | "siege9" => {
            let random = |n: usize| {
                ((n as f32 * 12.9898 + aside * 78.233).sin() * 43758.547)
                    .fract()
                    .abs()
            };
            for i in 0..40 {
                let turn = random(i * 4) * std::f32::consts::TAU;
                let dir = -Vec3::new(turn.cos(), 0.0, turn.sin());
                let at = Vec3::new(random(i * 4 + 1) - 0.5, 0.0, random(i * 4 + 2) - 0.5) * 36.0;
                let up = Vec3::Y * (1.0 + 14.0 * random(i * 4 + 3));
                shots.push((0.4 * i as f32, at + up - dir * 80.0, dir));
            }
            level(match what {
                "siege" => include_bytes!("../tests/data/scene7.glb").as_slice(),
                _ => include_bytes!("../../../assets/scenes/scene9.glb").as_slice(),
            })
        }
        // Blocks that fall in a heap, with holes in some of them.
        "heap" => {
            let mut world = World::default();
            for i in 0..80 {
                let (layer, n) = (i / 8, i % 8);
                let across = Vec3::new((n % 4) as f32 * 5.0 - 7.5, 0.0, (n / 4) as f32 * 5.0 - 2.5);
                let size = Vec3::new(4.0, 2.0 + (i % 3) as f32, 3.0);
                let at = across + Vec3::Y * (4.0 + 5.0 * layer as f32);
                let mut piece = sdfengine_core::piece::Piece::cuboid(size);
                if i % 2 == 0 {
                    piece.carve_cylinder(Vec3::new(1.5, 1.0, -4.0), Vec3::new(1.5, 1.0, 4.0), 1.2);
                    piece.recentre();
                }
                world.place(piece, at, Quat::from_rotation_y(i as f32 + aside), false);
            }
            world
        }
        _ => panic!("no such scene"),
    };
    Scene { world, shots }
}

/// How deep things are inside each other: the worst, and how many pairs by more than 10 cm.
fn overlaps(world: &World) -> (f32, usize) {
    let contacts = world.find_contacts();
    let mut worst: std::collections::HashMap<_, f32> = Default::default();
    for c in &contacts {
        let depth = worst.entry((c.a, c.b)).or_default();
        *depth = depth.max(c.depth);
    }
    let deepest = worst.values().copied().fold(0.0, f32::max);
    (deepest, worst.values().filter(|d| **d > 0.1).count())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Scene { mut world, shots } =
        scene(&args[0], args.get(3).map_or(0.0, |s| s.parse().unwrap()));
    let rapier = args[1] == "rapier";
    let mut lab = sdfengine_core::rapier::lab::Lab::default();
    if rapier {
        world.use_rapier();
        // The crates, ragdolls and walker of the game, which only Rapier can have.
        if args[0] == "furnished" {
            lab.furnish_skyscraper(world.engine.as_mut().unwrap());
        }
        let params = &mut world.engine.as_mut().unwrap().rapier.integration_parameters;
        // For trying out settings.
        let set = |name: &str, to: &mut f32| {
            if let Ok(value) = std::env::var(name) {
                *to = value.parse().unwrap();
            }
        };
        set("UNIT", &mut params.length_unit);
        set("RECYCLE", &mut params.normalized_contact_recycle_distance);
        set("SOFT", &mut params.contact_softness.natural_frequency);
        set("PUSH_OUT", &mut params.normalized_max_corrective_velocity);
        set("WARM", &mut params.warmstart_coefficient);
        set(
            "STATIC",
            &mut params.static_contact_softness.natural_frequency,
        );
        let mut iterations = params.num_solver_iterations as f32;
        set("ITERATIONS", &mut iterations);
        params.num_solver_iterations = iterations as usize;
        if std::env::var("COULOMB").is_ok() {
            params.friction_model =
                sdfengine_core::rapier::rapier3d::prelude::FrictionModel::Coulomb;
        }
    }
    let seconds: usize = args.get(2).map_or(20, |s| s.parse().unwrap());
    let mass = |w: &World| w.bodies.iter().map(|b| b.piece.mass).sum::<f32>();
    let full = mass(&world);
    let (mut times, mut flying): (Vec<f32>, Vec<Shot>) = (Vec::new(), Vec::new());
    let mut kicked: Vec<u32> = Vec::new();
    // With AFLOAT set, what hangs in the air, to tell that from what falls.
    let mut hung: Vec<Afloat> = Vec::new();
    let (mut split, mut fired) = ([0.0f32; 3], 0);
    println!(
        "    s bodies awake  top  fastest  energy  worst overlap  pairs>10cm  mean ms  max ms"
    );
    for second in 1..=seconds {
        for step in 0..60 {
            let time = (second - 1) as f32 + step as f32 * DT;
            while let Some((_, from, dir)) = shots.get(fired).filter(|(at, ..)| *at <= time) {
                flying.push(world.launch(*from, *dir, 3.0, 1000.0));
                fired += 1;
            }
            for shot in &mut flying {
                world.advance_shot(shot, 250.0 * DT);
            }
            flying.retain(|s| !s.finished());
            let start = Instant::now();
            if let Some(engine) = &mut world.engine {
                lab.walk(engine, glam::Vec2::ZERO, false, DT);
            }
            world.step(DT);
            times.push(start.elapsed().as_secs_f32() * 1e3);
            // Nothing here falls far enough to get this fast by itself.
            for body in world.bodies.iter().filter(|b| b.velocity.length() > 45.0) {
                if !kicked.contains(&body.id) {
                    kicked.push(body.id);
                    if std::env::var("KICKS").is_ok() {
                        let (mass, size, v) = (body.piece.mass, body.piece.size(), body.velocity);
                        println!(
                            "kicked at {time:.2}: {mass:.2} m3, {size:.1}, {v:.0} spin {:.0}, version {}, scale {:.2}",
                            body.spin, body.version, body.scale
                        );
                    }
                }
            }
            if std::env::var("TRACE").is_ok()
                && let Some(engine) = &world.engine
            {
                let pairs = engine.rapier.narrow_phase.contact_pairs();
                let (mut patches, mut points) = (0, 0);
                for m in pairs.flat_map(|p| p.solver_manifolds()) {
                    (patches, points) = (patches + 1, points + m.data.solver_contacts.len());
                }
                let last = times[times.len() - 1];
                eprintln!(
                    "{time:.2} bodies {} patches {patches} points {points} {last:.1} ms",
                    engine.rapier.bodies.len()
                );
            }
            world.effects.clear();
            world.changed.clear();
            if let Some(engine) = &mut world.engine {
                let times = std::mem::take(&mut engine.times);
                (0..3).for_each(|i| split[i] += times[i]);
            }
        }
        if std::env::var("AFLOAT").is_ok() {
            let now = afloat::floating(&world, world.engine.as_deref(), &lab);
            let hangs = |a: &&Afloat| hung.iter().any(|b| b.at.distance(a.at) < 0.02);
            for a in now.iter().filter(hangs) {
                println!("afloat at {second} s: {a:.2?}");
            }
            hung = now;
        }
        let last = &times[times.len() - 60..];
        let loose = || world.bodies.iter().filter(|b| !b.asleep);
        let fastest = loose().map(|b| b.velocity.length()).fold(0.0, f32::max);
        let energy: f32 = loose()
            .map(|b| 0.5 * b.piece.mass * b.velocity.length_squared())
            .sum();
        let top = world
            .bodies
            .iter()
            .map(|b| b.bounds().1.y)
            .fold(0.0, f32::max);
        let (deepest, deep) = overlaps(&world);
        println!(
            "  {second:3} {:6} {:5} {top:5.1} {fastest:7.2} {energy:9.0} {deepest:10.2} {deep:10} {:10.2} {:7.1}",
            world.bodies.len(),
            loose().count(),
            last.iter().sum::<f32>() / 60.0,
            last.iter().copied().fold(0.0, f32::max),
        );
    }
    let count = times.len() as f32;
    let (deepest, deep) = overlaps(&world);
    let awake = world.bodies.iter().filter(|b| !b.asleep).count();
    let top = world
        .bodies
        .iter()
        .map(|b| b.bounds().1.y)
        .fold(0.0, f32::max);
    let mean = times.iter().sum::<f32>() / count;
    times.sort_by(f32::total_cmp);
    println!(
        "{} {}: mean {mean:.2} ms, 99% under {:.1}, worst {:.1}, mass kept {:.3}, awake {awake}, top {top:.0}, kicked {}, deepest {deepest:.2}, deep pairs {deep}",
        args[0],
        args[1],
        times[(times.len() as f32 * 0.99) as usize],
        times[times.len() - 1],
        mass(&world) / full,
        kicked.len(),
    );
    if rapier {
        println!(
            "of which copying {:.2}, contacts {:.2}, solving {:.2}",
            split[0] / count,
            split[1] / count,
            split[2] / count
        );
    }
}
