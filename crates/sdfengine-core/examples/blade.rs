//! What it costs to have the lightsaber cut in every step: somebody runs along the front of a building with the
//! blade in it, and swings it all the time. Then the same for the beam: it sweeps over the building from 30 m away,
//! as fast as somebody looks around.
//!
//! `cargo run --release -p sdfengine-core --features rapier --example blade -- <level.glb>`

use glam::{Quat, Vec3};
use sdfengine_core::{
    level::Level,
    physics::World,
    saber::{Blade, Slash},
};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;
const STEPS: usize = 600;

/// The mean, the slowest hundredth and the slowest, in milliseconds.
fn summary(mut times: Vec<f32>) -> String {
    times.sort_by(f32::total_cmp);
    let mean = times.iter().sum::<f32>() / times.len() as f32;
    let slow = times[times.len() * 99 / 100];
    format!(
        "{mean:.2} ms, 1% over {slow:.1}, worst {:.1}",
        times[times.len() - 1]
    )
}

fn main() {
    let path = std::env::args().nth(1).expect("the path of a level");
    let bytes = std::fs::read(path).expect("the level can be read");
    for (name, cuts, swings, is_beam) in [
        ("nothing", false, false, false),
        ("held", true, false, false),
        ("swung", true, true, false),
        ("beam", true, true, true),
    ] {
        let mut world = World::from_level(&mut Level::from_glb(&bytes).expect("a level"));
        world.use_rapier();
        // The front of whatever is ahead of the player at the height of their hand.
        let height = 1.5;
        let ahead = (world.bodies.iter())
            .filter_map(|b| b.first_material(Vec3::new(3.0, height, 100.0), Vec3::NEG_Z, 200.0));
        let front = 100.0 - ahead.fold(f32::INFINITY, f32::min);
        let blade = |step: usize| {
            let time = step as f32 * DT;
            if is_beam {
                let (yaw, pitch) = ((time * 1.5).sin() * 0.7, (time * 0.4).sin() * 0.25);
                return Blade {
                    hilt: Vec3::new(0.0, height, front + 30.0),
                    dir: Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Vec3::NEG_Z,
                    length: 100.0,
                    thickness: 0.1,
                    in_limbs: 0.05,
                };
            }
            // There and back again, 10 m to either side.
            let along = ((time * 7.0 + 10.0) % 40.0 - 20.0).abs() - 10.0;
            let angle = if swings {
                (time * 10.0).sin() * 1.5
            } else {
                0.0
            };
            let dir = Quat::from_rotation_z(time) * Vec3::new(angle.sin(), 0.0, -angle.cos());
            Blade {
                hilt: Vec3::new(along, height, front + 0.7),
                dir,
                length: 2.0,
                thickness: 0.1,
                in_limbs: 0.05,
            }
        };
        let (mut cut_times, mut step_times, mut cut) = (Vec::new(), Vec::new(), 0);
        for step in 0..STEPS {
            let (from, to) = (blade(step), blade(step + 1));
            let start = Instant::now();
            if cuts {
                world.spark(&to);
                cut += usize::from(world.slash(&Slash { from, to }));
            }
            cut_times.push(start.elapsed().as_secs_f32() * 1e3);
            world.effects.clear();
            let start = Instant::now();
            world.step(DT);
            step_times.push(start.elapsed().as_secs_f32() * 1e3);
        }
        println!(
            "{name}: front at {front:.1}, {cut} of {STEPS} steps cut, {} pieces",
            world.bodies.len()
        );
        println!(
            "  cutting {}\n  physics {}",
            summary(cut_times),
            summary(step_times)
        );
    }
}
