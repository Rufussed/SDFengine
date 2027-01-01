//! What blood costs: somebody is cut into pieces, and all of it bleeds at once.
//!
//! `cargo run --release -p sdfengine-characters --example blood`

use glam::{Quat, Vec3};
use sdfengine_characters::{
    blood::Blood,
    ragdoll::{DOLL, Ragdolls},
};
use sdfengine_core::{
    physics::World,
    saber::{Blade, Slash},
};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;

fn main() {
    let mut world = World::default();
    let mut blood = Blood::default();
    // The more of them there are, the more bleeds.
    let dolls = std::env::args().nth(1).and_then(|n| n.parse().ok());
    for n in 0..dolls.unwrap_or(1) {
        let feet = Vec3::new(2.5 * n as f32, 0.02, 0.0);
        world.add_doll(feet, Quat::IDENTITY, DOLL, Vec3::ZERO);
        for height in [0.3, 0.75, 1.1, 1.45] {
            let blade = |step: usize| Blade {
                hilt: feet + Vec3::new(step as f32 * 0.1 - 0.5, height, 1.0),
                dir: Vec3::NEG_Z,
                length: 2.0,
                thickness: 0.1,
                in_limbs: 0.05,
            };
            for step in 0..10 {
                let (from, to) = (blade(step), blade(step + 1));
                world.slash(&Slash { from, to });
            }
        }
    }
    for second in 1..=std::env::args()
        .nth(2)
        .and_then(|n| n.parse().ok())
        .unwrap_or(30)
    {
        let (mut spent, mut worst, mut blocks) = (0.0, 0.0f32, 0);
        for _ in 0..60 {
            let start = Instant::now();
            blood.step(&mut world, DT);
            blocks += blood.take_changes().len();
            let time = start.elapsed().as_secs_f32() * 1e3;
            (spent, worst) = (spent + time, worst.max(time));
        }
        let (count, awake) = blood.count();
        println!(
            "{second:2} s: {:4.1} litres, {count} drops, {awake} moving, {:.2} ms a step, worst {worst:.2}, {} blocks drawn a step",
            blood.litres(),
            spent / 60.0,
            blocks / 60,
        );
    }
}
