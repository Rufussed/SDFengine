//! Plays levels with the same made-up input each time, and prints the state once a second. The output should be the same on
//! every computer and in WebAssembly, and if it isn't, the first line that differs tells when and where they part.
//!
//! `cargo run --release -p sdfengine-characters --example same_everywhere -- <seconds> <level.glb>...`
//! With `<seconds>:<step>` for the seconds, it also prints every body before and after that step.
//!
//! In WebAssembly: `rustup target add wasm32-wasip1`, build the same with `--target wasm32-wasip1`, and run that with
//! `node tools/run_wasi.mjs <the .wasm file> <seconds> <level.glb>...`

use glam::{Quat, Vec2, Vec3};
use sdfengine_characters::{
    CREATURES,
    blood::Blood,
    enemies::EnemyRules,
    lab::Lab,
    ragdoll::{DOLL, Ragdolls},
    spider::{SpiderRules, Spiders},
};
use sdfengine_core::{
    bullets::{Bullet, Hole},
    fire::Fireball,
    flip::Flip,
    level::Level,
    maths,
    physics::{Shot, World},
    saber::{Blade, Slash},
    scoops::{self, Scoop},
    trebuchet::{self, Stone},
    water_simple::Water,
};

const DT: f32 = 1.0 / 60.0;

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

const SPIDER: SpiderRules = SpiderRules {
    speed: 1.0,
    turn: 0.35,
    strays: 11.0,
    walks_for: 14.0,
    rests_for: 3.0,
    grip: 0.7,
    trips_at: 5.0,
    overlaps: 0.3,
    gets_up: 3.0,
};

/// Everything in the air.
#[derive(Default)]
struct Flying {
    shots: Vec<Shot>,
    bullets: Vec<Bullet>,
    scoops: Vec<Scoop>,
    stones: Vec<Stone>,
    fireballs: Vec<Fireball>,
}

impl Flying {
    /// Fires one thing after the other towards the middle of the level.
    fn fire(&mut self, n: u32, world: &mut World, from: Vec3, dir: Vec3) {
        match n % 7 {
            0 => self.shots.push(world.launch(from, dir, 1.5, 400.0)),
            1 | 4 => {
                let bullet = world.launch_bullet(from, dir, 400.0, Hole::default());
                self.bullets.push(bullet);
            }
            2 => self.scoops.push(Scoop::launch(scoops::usual(), from, dir)),
            3 => (self.stones).push(Stone::launch(trebuchet::usual(), from, dir)),
            5 => self.fireballs.push(Fireball {
                position: from,
                dir,
                radius: 0.4,
                speed: 35.0,
                range: 400.0,
            }),
            _ => {
                let turn = Quat::from_rotation_y(maths::atan2(-dir.x, -dir.z));
                world.add_doll(from, turn, DOLL, dir * 30.0);
                let aside = from + Vec3::Y * 2.5;
                world.add_crate(aside, turn, Vec3::splat(0.8), dir * 30.0);
            }
        }
    }

    fn step(&mut self, world: &mut World) {
        self.shots.retain_mut(|shot| {
            world.advance_shot(shot, 250.0 * DT);
            !shot.finished()
        });
        self.bullets.retain_mut(|bullet| {
            world.advance_bullet(bullet, 150.0 * DT);
            !bullet.finished()
        });
        self.scoops.retain_mut(|scoop| {
            world.advance_scoop(scoop, DT);
            !scoop.finished()
        });
        self.stones.retain_mut(|stone| {
            world.advance_stone(stone, DT);
            !stone.finished()
        });
        (self.fireballs).retain_mut(|ball| world.advance_fireball(ball, DT));
    }
}

/// How the player is turned in this step: they keep turning about, and look up and down.
fn facing(step: u32) -> Quat {
    let time = step as f32 * DT;
    Quat::from_rotation_y(time * 0.4) * Quat::from_rotation_x(0.15 * (step / 90 % 3) as f32)
}

/// Everything about the bodies that could differ, one line for each.
fn print_bodies(world: &World) {
    for (n, body) in world.bodies.iter().enumerate() {
        let (at, turn) = (body.position, body.rotation);
        println!(
            "    {n} id {} part {:?} prop {} {:?} {:?} {:?} {:?} {}",
            body.id,
            body.part.is_some(),
            body.prop.is_some(),
            at.to_array(),
            turn.to_array(),
            body.velocity.to_array(),
            body.spin.to_array(),
            body.piece.mass,
        );
    }
}

fn play(path: &str, seconds: u32, looks_at: Option<u32>) {
    let bytes = std::fs::read(path).expect("the level can be read");
    let mut level = Level::from_glb_with(&bytes, 1.0, CREATURES).expect("a level");
    let start = level.start;
    let (spaces, sources, removers) = (
        std::mem::take(&mut level.water),
        std::mem::take(&mut level.sources),
        std::mem::take(&mut level.removers),
    );
    let (is_simple, water_cell) = (level.simple_water, level.water_cell);
    let parts = std::mem::take(&mut level.rig_parts);
    let mut world = World::from_level(&mut level);
    let mut lab = Lab {
        spiders: Spiders::awaken(&mut world, &parts),
        ..Default::default()
    };
    let (mut simple, mut complex) = (None, None);
    if !spaces.is_empty() || !sources.is_empty() {
        if is_simple {
            simple = Water::new(&spaces, &world).ok();
        } else {
            complex = Flip::with_sources(&spaces, &sources, &removers, &world, water_cell).ok();
        }
    }
    let start = start.map_or(Vec3::new(0.0, 1.0, 20.0), |(at, _)| at);
    let feet = Lab::above_floor(&world, start);
    lab.add_walker(&mut world, feet);
    for n in 0..4 {
        let at = feet + Vec3::new(1.5 * n as f32 - 2.0, 0.3, -3.0);
        world.add_doll(at, Quat::from_rotation_y(n as f32), DOLL, Vec3::Y);
    }
    let mut blood = Blood::default();
    let mut flying = Flying::default();
    let mut last_blade = None;
    let mut changed = Vec::new();
    println!("{path}\n  start {}", world.fingerprint());
    for step in 0..seconds * 60 {
        let turn = facing(step);
        let ahead = turn * Vec3::NEG_Z;
        let level_ahead = Vec2::new(ahead.x, ahead.z).normalize_or_zero();
        let go = level_ahead * [1.0, 2.0, 0.0][(step / 150 % 3) as usize];
        lab.hide_wounds(&mut world);
        lab.grasp([step % 300 > 150; 2]);
        lab.walk(&mut world, go, step % 130 == 100, DT);
        let at = lab.stance().expect("somebody").at;
        let flat = Quat::from_rotation_y(maths::atan2(-ahead.x, -ahead.z));
        let hand = at + flat * Vec3::new(0.3, 0.4, -0.5);
        lab.hold(&mut world, flat, [hand - flat * Vec3::X * 0.6, hand]);
        if let Some(dying) = lab.take_dying() {
            lab.enemies.take_in(&world, dying);
        }
        if lab.is_dead(&lab.enemies) {
            lab.respawn(&mut world);
        }
        lab.enemies.step(&mut world, &[at], &RULES, DT);
        lab.spiders.step(&mut world, &[at], &SPIDER, DT);
        // Their own blade and shots cut them too.
        lab.expose(&mut world);
        if step % 40 == 20 {
            let chest = at + Vec3::Y * 0.4;
            // Half of them go where the player looks, and half to the middle.
            let dir = if step % 80 == 20 {
                (Vec3::Y * 4.0 - chest).normalize_or(ahead)
            } else {
                ahead
            };
            flying.fire(step / 40, &mut world, chest + dir * 2.0, dir);
        }
        flying.step(&mut world);
        // Waves a blade about for some of the time.
        let blade = Blade {
            hilt: hand,
            dir: turn * Vec3::new(maths::sin(step as f32 * 0.1), 0.2, -1.0).normalize(),
            length: 2.0,
            thickness: 0.1,
            in_limbs: 0.05,
        };
        if step % 240 < 120 && step % 4 == 0 {
            let from = last_blade.unwrap_or(blade);
            world.slash(&Slash { from, to: blade });
            last_blade = Some(blade);
        } else if step % 240 >= 120 {
            last_blade = None;
        }
        lab.conceal(&mut world, DT);
        let looks = looks_at == Some(step + 1);
        if looks {
            print_bodies(&world);
        }
        world.step(DT);
        if looks {
            println!("   after");
            print_bodies(&world);
        }
        world.effects.clear();
        changed.append(&mut world.changed);
        if step % 2 == 1 {
            let changed = std::mem::take(&mut changed);
            if let Some(water) = &mut simple {
                water.step(&world, &changed);
            }
            if let Some(water) = &mut complex {
                water.step(&mut world, &changed);
            }
        }
        lab.show_wounds(&mut world);
        blood.step(&mut world, DT);
        // The first steps show the best what the cause is.
        if step < 3 || step % 60 == 59 {
            let (simple, complex) = (
                simple.as_ref().map_or(0, |water| water.print().short()),
                complex.as_ref().map_or(0, |water| water.print().short()),
            );
            println!(
                "{:6} {} water {simple:08x} {complex:08x} blood {:08x} count {} health {:?} {at}",
                step + 1,
                world.fingerprint(),
                blood.litres().to_bits(),
                world.bodies.len(),
                lab.health(),
            );
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let seconds = args.next().expect("the number of seconds");
    let (seconds, looks_at) = match seconds.split_once(':') {
        Some((seconds, step)) => (seconds, step.parse().ok()),
        None => (seconds.as_str(), None),
    };
    let seconds = seconds.parse().expect("a number of seconds");
    args.for_each(|path| play(&path, seconds, looks_at));
}
