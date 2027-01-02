//! Measures a jelly man who walks, runs, jumps and turns: `cargo run --release -p sdfengine-characters --example
//! gingerbread`. Prints how long steps take, and how far his surface is from his bones.

use sdfengine_characters::{
    jelly_man::{JellyMan, Joints, facing},
    lab::Lab,
};
use sdfengine_core::{
    glam::{Quat, Vec2, Vec3},
    level::Level,
    physics::World,
};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;

fn main() {
    let file = include_bytes!("../../sdfengine-core/tests/data/gingerbread.glb");
    let mut world = World::from_level(&mut Level::from_glb(file).unwrap());
    let mut labs = Vec::new();
    for id in world.elastics.iter().map(|e| e.id).collect::<Vec<_>>() {
        let man = JellyMan::with_bones(&mut world, id, 0.03).unwrap();
        let feet = man.stood.at;
        let elastic = world.elastic(id).unwrap();
        println!(
            "{:?} points and cells, {:.0} kg, at {feet}",
            elastic.count(),
            elastic.mass() * 2400.0
        );
        let mut lab = Lab::default();
        lab.soft_body = Some(id);
        lab.add_walker(&mut world, feet);
        labs.push((man, lab));
    }
    for (what, speed, jumps) in [
        ("stands", 0.0, false),
        ("walks", 1.0, false),
        ("runs", 2.0, false),
        ("jumps", 1.0, true),
    ] {
        let mut times = Vec::new();
        for step in 0..180 {
            let angle = step as f32 * DT;
            let go = Vec2::new(angle.cos(), angle.sin()) * speed;
            let front = Vec3::new(angle.cos(), 0.0, angle.sin());
            for (man, lab) in &mut labs {
                lab.walk(&mut world, go, jumps && step == 30, DT);
                let stance = lab.stance().unwrap();
                let turn = Quat::from_rotation_y(facing(front) + std::f32::consts::PI);
                let feet = stance.at - Vec3::Y;
                let hands = [-1.0, 1.0].map(|s| feet + turn * Vec3::new(s * 0.3, 0.95, 0.0));
                let [left, right] = lab.hold(&mut world, turn, hands).unwrap();
                let arms = [right, left].map(|a| [a.shoulder, a.elbow, a.hand]);
                // He looks the other way from -z.
                let joints = Joints::of_walker(&man.build, &stance, facing(front), arms);
                man.follow(&mut world, &joints);
            }
            let start = Instant::now();
            world.step(DT);
            times.push(start.elapsed().as_secs_f32() * 1e3);
            if step % 45 == 44 {
                let (lo, hi) = world.elastic(labs[0].0.id).unwrap().skin_bounds();
                let at = labs[0].1.stance().unwrap().at - Vec3::Y;
                println!("   {} .. {} around {at}", lo - at, hi - at);
            }
        }
        let worst = times.iter().copied().fold(0.0, f32::max);
        println!(
            "{what}: {:.2} ms a step, at most {worst:.2}, {} things, {} can walk",
            times.iter().sum::<f32>() / times.len() as f32,
            world.elastics.len(),
            labs.iter().filter(|(m, _)| m.can_walk(&world)).count()
        );
    }
}
