//! Nothing gets through anything else: not the limbs of ragdolls and enemies, nor those of the player, nor what flies
//! fast.

use crate::{
    arms::Arm,
    enemies::*,
    figure::{self, Place},
    lab::{self, Lab},
    ragdoll::{self, *},
};
use glam::{Quat, Vec2, Vec3};
use sdfengine_core::{
    maths,
    physics::{Body, World},
    piece::Piece,
};

const DT: f32 = 1.0 / 60.0;

const RULES: EnemyRules = EnemyRules {
    flee_distance: 30.0,
    run_factor: 1.5,
    walk_speed: lab::WALK_SPEED,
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

/// How deep the points on the surface of one piece are in another.
fn depth_in(a: &Piece, at: Place, b: &Piece, other: Place) -> f32 {
    let back = other.1.inverse();
    let depths = (a.shell.iter()).map(|&p| -b.distance(back * (at.0 + at.1 * p - other.0)));
    depths.fold(0.0, f32::max)
}

fn depth(a: &Piece, at: Place, b: &Piece, other: Place) -> f32 {
    let reach = (a.size().length() + b.size().length()) * 0.5 + 0.1;
    if at.0.distance(other.0) > reach {
        return 0.0;
    }
    depth_in(a, at, b, other).max(depth_in(b, other, a, at))
}

fn place(body: &Body) -> Place {
    (body.position, body.rotation)
}

/// How deep things were in each other, each time that somebody looked.
#[derive(Default)]
struct Depths {
    deepest: (f32, String),
    /// How often two of them were deeper than 4 cm.
    deep: usize,
}

impl Depths {
    fn add(&mut self, depth: f32, what: impl Fn() -> String) {
        self.deep += usize::from(depth > 0.04);
        if depth > self.deepest.0 {
            self.deepest = (depth, what());
        }
    }

    /// Of all bodies that aren't joined. Both sides of a joint are in each other when it bends.
    fn look_at(&mut self, world: &World) {
        for (i, a) in world.bodies.iter().enumerate() {
            for b in &world.bodies[i + 1..] {
                let joined = a.anchored && b.anchored || world.linked_to(a.id).any(|id| id == b.id);
                if !joined {
                    let depth = depth(&a.piece, place(a), &b.piece, place(b));
                    self.add(depth, || name(world, a) + " in " + &name(world, b));
                }
            }
        }
    }

    #[track_caller]
    fn assert(&self, most: f32, deep: usize, what: &str) {
        let (deepest, which) = &self.deepest;
        assert!(
            *deepest < most && self.deep <= deep,
            "{what}: {which} by {deepest} m, {} times deeper than 4 cm",
            self.deep
        );
    }
}

fn name(world: &World, body: &Body) -> String {
    match world.members.get(&body.id) {
        Some(part) => format!("{} of {}", LIMBS[part.part].name, part.whole),
        None => format!("body {}", body.id),
    }
}

fn wall(world: &mut World, at: Vec3, size: Vec3, cell: f32) {
    world.place(Piece::with_cell(size, cell), at, Quat::IDENTITY, true);
    if let Some(wall) = world.bodies.last_mut() {
        wall.anchored = true;
    }
}

fn world() -> World {
    let world = World::default();
    world
}

#[test]
fn what_flies_fast_stops_at_a_thin_wall() {
    for speed in [10.0, 30.0, 45.0, 60.0] {
        for is_doll in [false, true] {
            let mut world = world();
            wall(
                &mut world,
                Vec3::new(0.0, 2.0, -3.0),
                Vec3::new(6.0, 4.0, 0.3),
                0.1,
            );
            let velocity = Vec3::NEG_Z * speed;
            if is_doll {
                world.add_doll(Vec3::Y, Quat::IDENTITY, DOLL, velocity);
            } else {
                let size = Vec3::splat(0.5);
                world.add_crate(Vec3::Y * 2.0, Quat::IDENTITY, size, velocity);
            }
            let mut depths = Depths::default();
            for _ in 0..90 {
                world.step(DT);
                depths.look_at(&world);
            }
            // Flat things are squeezed a little for a moment, as the rest of somebody pushes from behind.
            depths.assert(0.1, 15, &format!("{speed} m/s, ragdoll: {is_doll}"));
            for body in &world.bodies[1..] {
                assert!(body.position.z > -2.9, "{speed} m/s: {}", body.position);
            }
        }
    }
}

/// Blocks of concrete are heavy enough to break things, so they hit the wall with all of their speed.
#[test]
fn thrown_blocks_stay_on_their_side_of_a_wall() {
    for speed in [15.0, 30.0, 60.0] {
        for thick in [0.3, 1.0] {
            for size in [0.5, 1.0, 3.0] {
                let mut world = world();
                let (at, wide) = (Vec3::new(0.0, 3.0, -5.0), Vec3::new(8.0, 6.0, thick));
                wall(&mut world, at, wide, 0.1);
                let block = Piece::with_cell(Vec3::splat(size), size / 8.0);
                let turn = Quat::from_rotation_y(0.3);
                let index = world.place(block, Vec3::new(0.3, 3.0, 0.0), turn, false);
                world.bodies[index].velocity = Vec3::NEG_Z * speed;
                for _ in 0..60 {
                    world.step(DT);
                }
                let what = format!("{size} m at {speed} m/s, {thick} m thick");
                for body in &world.bodies[1..] {
                    assert!(body.position.z > -5.0, "{what}: {}", body.position);
                }
            }
        }
    }
}

#[test]
fn ragdolls_lie_on_each_other() {
    let mut world = world();
    for n in 0..5 {
        let a = n as f32;
        let at = Vec3::new(
            maths::sin(a * 2.0) * 0.3,
            1.2 + a * 2.2,
            maths::cos(a * 3.0) * 0.3,
        );
        let turn = Quat::from_rotation_x(a) * Quat::from_rotation_y(a * 2.0);
        world.add_doll(at, turn, DOLL, Vec3::ZERO);
    }
    let mut landing = Depths::default();
    for step in 0..360 {
        world.step(DT);
        if step % 5 == 0 {
            landing.look_at(&world);
        }
    }
    // They fall on each other with up to 14 m/s.
    landing.assert(0.15, 40, "while they fall");
    let mut lying = Depths::default();
    lying.look_at(&world);
    lying.assert(0.06, 1, "in the end");
}

#[test]
fn enemies_in_a_corner_stay_out_of_each_other_and_of_themselves() {
    let mut world = world();
    for (x, z, size) in [
        (0.0, -8.0, Vec3::new(24.0, 8.0, 2.0)),
        (-6.0, 0.0, Vec3::new(2.0, 8.0, 16.0)),
        (6.0, 0.0, Vec3::new(2.0, 8.0, 16.0)),
    ] {
        wall(&mut world, Vec3::new(x, 4.0, z), size, 0.5);
    }
    for n in 0..6 {
        let at = Vec3::new((n % 3) as f32 * 2.0 - 2.0, 0.5, (n / 3) as f32 * 3.0);
        world.add_doll(at, Quat::from_rotation_x(1.2), DOLL, Vec3::ZERO);
    }
    let mut enemies = Enemies::default();
    let mut depths = Depths::default();
    for step in 0..600 {
        enemies.step(&mut world, Some(Vec3::new(0.0, 1.0, 8.0)), &RULES, DT);
        world.step(DT);
        if step % 5 == 0 {
            depths.look_at(&world);
        }
    }
    depths.assert(0.12, 25, "in a corner");
}

/// Where the hands want to be: they swing beside the body, reach ahead, or go all around it, also where the body is.
fn hands(way: usize, time: f32) -> [Vec3; 2] {
    [-1.0, 1.0].map(|side: f32| {
        let angle = time * 3.0;
        match way {
            0 => {
                let swing = maths::sin(angle * 2.0 + side) * 0.6;
                let down = Vec3::new(0.0, -maths::cos(swing), -maths::sin(swing));
                Vec3::new(side * 0.28, 1.55, 0.0) + down * 0.62
            }
            1 => Vec3::new(side * 0.12, 1.45, -1.2),
            _ => {
                let up = maths::sin(angle * 0.37) * 0.7;
                let way = Vec3::new(maths::sin(angle), up, -maths::cos(angle).abs());
                Vec3::new(0.12, 1.3, -0.05) + way.normalize() * 0.55
            }
        }
    })
}

/// All limbs of the player.
fn limbs(lab: &Lab, facing: Quat, arms: Option<[Arm; 2]>) -> Vec<(usize, Place)> {
    let Some(stance) = lab.stance().filter(|stance| stance.upright) else {
        return Vec::new();
    };
    let mut limbs = figure::legs(&stance).to_vec();
    limbs.extend(figure::torso(&stance, facing));
    for (n, arm) in arms.iter().flatten().enumerate() {
        limbs.extend(figure::arm(n, arm, facing));
    }
    limbs
}

/// Has the player walk about for some seconds. Returns how deep their limbs were in each other, and in other things.
fn walk(
    world: &mut World,
    wait: usize,
    way: usize,
    crouches: bool,
    go: impl Fn(f32) -> (Vec2, f32),
) -> [Depths; 2] {
    let pieces = ragdoll::limb_pieces(1.0);
    let (mut lab, mut enemies) = (Lab::default(), Enemies::default());
    // They stand there and are only in the way.
    let rules = EnemyRules {
        flee_distance: 0.0,
        ..RULES
    };
    lab.add_walker(world, Vec3::ZERO);
    lab.crouch(crouches);
    let (mut own, mut others) = (Depths::default(), Depths::default());
    for step in 0..wait + 360 {
        let time = step as f32 * DT;
        let (go, yaw) = go(time);
        let facing = Quat::from_rotation_y(yaw);
        lab.walk(world, if step < wait { Vec2::ZERO } else { go }, false, DT);
        let middle = lab.stance().unwrap().at;
        let hands = hands(way, time).map(|hand| middle - Vec3::Y + facing * hand);
        let arms = lab.hold(world, facing, hands);
        enemies.step(world, Some(middle), &rules, DT);
        let limbs = limbs(&lab, facing, arms);
        world.step(DT);
        if step % 3 > 0 {
            continue;
        }
        for (i, &(n, at)) in limbs.iter().enumerate() {
            for &(m, other) in &limbs[i + 1..] {
                let is_joint = |j: &Joint| j.limbs == [n, m] || j.limbs == [m, n];
                if !JOINTS.iter().any(is_joint) {
                    let depth = depth(&pieces[n], at, &pieces[m], other);
                    own.add(depth, || format!("{} in {}", LIMBS[n].name, LIMBS[m].name));
                }
            }
            for body in &world.bodies {
                let depth = depth(&pieces[n], at, &body.piece, place(body));
                others.add(depth, || {
                    format!("{} in {}", LIMBS[n].name, name(world, body))
                });
            }
        }
    }
    [own, others]
}

/// Mostly straight ahead, sometimes slowly.
fn ahead(time: f32) -> (Vec2, f32) {
    let speed = if time % 4.0 < 2.0 { 1.0 } else { 0.4 };
    let way = Vec2::new(0.2 * maths::sin(time), -1.0).normalize();
    (way * speed, 0.3 * maths::sin(time * 1.3))
}

#[test]
fn the_player_stays_out_of_ragdolls_and_enemies() {
    for (height, wait) in [(2.0, 0), (2.0, 270), (4.0, 270)] {
        for way in 0..3 {
            let mut world = world();
            let build = Build {
                height,
                ..Build::default()
            };
            for n in 0..3 {
                let at = Vec3::new(
                    0.3 * maths::sin(n as f32),
                    0.3,
                    -2.5 - (n as f32 + 1.0) * height,
                );
                let turn = Quat::from_rotation_x(1.4);
                world.add_doll_of(build, at, turn, DOLL, Vec3::ZERO);
            }
            let [own, others] = walk(&mut world, wait, way, false, ahead);
            let what = format!("{height} m, after {wait} steps, hands {way}");
            own.assert(0.06, 3, &what);
            others.assert(0.1, 5, &what);
        }
    }
}

#[test]
fn the_player_stays_out_of_crates_and_walls() {
    for way in 0..3 {
        let mut crates = world();
        lab::stack_crates(&mut crates, Vec3::NEG_Z * 3.0, 3);
        let [own, others] = walk(&mut crates, 30, way, false, ahead);
        own.assert(0.06, 3, "crates");
        others.assert(0.06, 3, "crates");

        // They walk along it in both directions, and turn around while they do.
        let mut walled = world();
        let (at, size) = (Vec3::new(0.0, 2.0, -3.0), Vec3::new(40.0, 4.0, 2.0));
        wall(&mut walled, at, size, 0.5);
        let [own, others] = walk(&mut walled, 30, way, false, |time| {
            (Vec2::new(maths::sin(time * 0.9), -0.6), time * 0.7)
        });
        // Where there isn't enough room for both legs, it is the wall that counts.
        own.assert(0.07, 8, "a wall");
        others.assert(0.05, 1, "a wall");
    }
}

#[test]
fn the_player_stays_out_of_everything_while_they_crouch() {
    for way in 0..3 {
        // One walk proves nothing, as a little further off everything happens differently.
        for off in [0.0, 0.003, 0.009, 0.012] {
            let mut crates = world();
            lab::stack_crates(&mut crates, Vec3::NEG_Z * (2.0 + off), 3);
            let [own, others] = walk(&mut crates, 30, way, true, ahead);
            own.assert(0.06, 3, "crouched, crates");
            others.assert(0.06, 3, "crouched, crates");
        }

        let mut walled = world();
        let (at, size) = (Vec3::new(0.0, 2.0, -2.0), Vec3::new(40.0, 4.0, 2.0));
        wall(&mut walled, at, size, 0.5);
        let [own, others] = walk(&mut walled, 30, way, true, |time| {
            (Vec2::new(maths::sin(time * 0.9), -0.6), time * 0.7)
        });
        own.assert(0.07, 8, "crouched, a wall");
        others.assert(0.05, 1, "crouched, a wall");
    }
}
