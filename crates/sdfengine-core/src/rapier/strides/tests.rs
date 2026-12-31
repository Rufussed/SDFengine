use super::*;
use crate::{
    level::BoxShape,
    physics::World,
    piece::Piece,
    rapier::pose::{Gait, Pose as Figure, tests::assert_joints_hold},
    snow::{Foot, Snow},
    solid::{Solid, tests::box_triangles},
};

const DT: f32 = 1.0 / 60.0;

/// Stairs that go up towards +z from 3 m away, in the middle of nowhere.
struct Stairs {
    rise: f32,
    depth: f32,
    count: usize,
}

impl Stairs {
    fn world(&self) -> World {
        let mut world = World::default();
        for n in 0..self.count {
            let from = 3.0 + n as f32 * self.depth;
            // The last one is a landing.
            let to = if n + 1 == self.count {
                40.0
            } else {
                from + self.depth
            };
            let min = Vec3::new(-3.0, -1.0, from);
            let max = Vec3::new(3.0, (n + 1) as f32 * self.rise, to);
            world
                .solids
                .push(Solid::from_triangles(&box_triangles(min, max)).unwrap());
        }
        world.use_rapier();
        world.step(DT);
        world
    }

    fn top(&self) -> f32 {
        self.count as f32 * self.rise
    }

    /// The height of the stairs at some place.
    fn height(&self, z: f32) -> f32 {
        let n = ((z - 3.0) / self.depth).floor() + 1.0;
        n.clamp(0.0, self.count as f32) * self.rise
    }
}

/// Somebody who stands there already.
fn stand(world: &World, size: f32) -> Strides {
    let mut strides = Strides::new(Vec3::Y * 0.02, size, 0.0);
    stop(world, &mut strides);
    strides
}

/// Waits until they stand.
fn stop(world: &World, strides: &mut Strides) {
    let engine = world.engine.as_ref().unwrap();
    for _ in 0..60 {
        let queries = engine.rapier.query_pipeline();
        strides.go(&queries, Vec3::ZERO, Vec3::ZERO, 0.0, DT, &mut Vec::new());
    }
    assert!(strides.stands(), "{}", strides.at);
}

/// What came of a walk.
#[derive(Default, Debug)]
struct Walk {
    seconds: f32,
    /// The heights at which the feet came down, and how high they were lifted above where they came from.
    landings: Vec<f32>,
    lifts: Vec<f32>,
    /// The fastest that the body went up or down.
    steepest: f32,
}

/// Somebody walks until `arrives`, and all that is always true is checked on the way.
fn walk(
    world: &World,
    strides: &mut Strides,
    wish: Vec3,
    ground: impl Fn(Vec3) -> f32,
    arrives: impl Fn(&Strides) -> bool,
) -> Walk {
    let engine = world.engine.as_ref().unwrap();
    let mut walk = Walk::default();
    let mut lifted = [0.0_f32; 2];
    let yaw = wish.x.atan2(wish.z);
    for step in 0.. {
        assert!(step < 900, "never gets there: {}, {walk:?}", strides.at);
        let before = strides.footing();
        let from = strides.at;
        let queries = engine.rapier.query_pipeline();
        strides.go(&queries, wish, Vec3::ZERO, yaw, DT, &mut Vec::new());
        walk.seconds += DT;
        walk.steepest = walk.steepest.max((strides.at.y - from.y).abs() / DT);
        assert!(strides.in_air < 0.05, "in the air at {}", strides.at);
        let now = strides.footing();
        for n in 0..2 {
            let sole = strides.feet[n].at;
            assert!(
                sole.y > ground(sole) - 0.03,
                "foot at {sole} in ground at {}, {:?}",
                ground(sole),
                strides.feet[n].swing.map(|s| s.share)
            );
            lifted[n] = lifted[n].max(sole.y - ground(sole));
            if now[n].landed {
                walk.landings.push(sole.y);
                walk.lifts.push(std::mem::take(&mut lifted[n]));
            }
            if before[n].stands && now[n].stands {
                let bones = now[n].knee.distance(now[n].hip) - THIGH * strides.size;
                assert!(bones.abs() < 1e-3);
            }
        }
        let gait = Gait {
            phase: strides.turns()[0],
            share: 1.0,
            looks: 0.0,
        };
        assert_joints_hold(&Figure::running(strides, yaw, gait), "walking");
        if arrives(strides) {
            break;
        }
    }
    walk
}

#[test]
fn stairs_of_all_kinds_are_walked_up_and_down_step_by_step() {
    for (rise, depth) in [(0.2, 0.3), (0.26, 0.3), (0.15, 0.4), (0.4, 0.5), (0.5, 1.0)] {
        for speed in [1.5, 7.0, 14.0] {
            let stairs = Stairs {
                rise,
                depth,
                count: 12,
            };
            let clock = std::time::Instant::now();
            let world = stairs.world();
            let mut strides = stand(&world, 1.0);
            let end = 3.0 + 12.0 * depth;
            let ground = |p: Vec3| stairs.height(p.z);
            let up = walk(&world, &mut strides, Vec3::Z * speed, ground, |s| {
                s.at.z > end + 1.0
            });
            stop(&world, &mut strides);
            assert!((strides.at.y - stairs.top()).abs() < 0.01, "{}", strides.at);
            let down = walk(&world, &mut strides, Vec3::NEG_Z * speed, ground, |s| {
                s.at.z < 2.0
            });
            stop(&world, &mut strides);
            assert!(strides.at.y.abs() < 0.01, "{}", strides.at);
            // Treads that are not as deep as a step are taken one at a time, or two by somebody who runs.
            if rise < 0.25 && depth < 0.35 && speed > 5.0 {
                let stairs = if speed > RUNS { 2.0 } else { 1.0 };
                for walk in [&up, &down] {
                    let rises: Vec<f32> = (walk.landings.windows(2))
                        .map(|two| ((two[1] - two[0]) / rise).abs().round())
                        .filter(|rise| *rise > 0.0)
                        .collect();
                    let right = rises.iter().filter(|n| **n == stairs).count();
                    println!("{rises:?}");
                    assert!(
                        right * 10 >= rises.len() * 8,
                        "{rise} {depth} {speed} {rises:?}"
                    );
                }
            }
            for walk in [&up, &down] {
                let highest = (walk.landings.windows(2))
                    .map(|two| (two[1] - two[0]).abs())
                    .fold(0.0, f32::max);
                assert!(
                    highest <= HIGHEST_STEP,
                    "{rise} {depth} {speed} {highest} {walk:?}"
                );
            }
            println!(
                "{:?} {rise} x {depth} at {speed}: up {:.2} s, down {:.2} s, {} and {} steps, {:.1} and {:.1} m/s up/down",
                clock.elapsed(),
                up.seconds,
                down.seconds,
                up.landings.len(),
                down.landings.len(),
                up.steepest,
                down.steepest
            );
        }
    }
}

#[test]
fn feet_are_lifted_high_and_stay_where_they_came_down() {
    let mut world = World::default();
    world.use_rapier();
    world.step(DT);
    for size in [1.0, 2.5] {
        for speed in [2.0, 7.0, 14.0] {
            let speed = speed * size;
            let mut strides = stand(&world, size);
            let walk = walk(
                &world,
                &mut strides,
                Vec3::Z * speed,
                |_| 0.0,
                |s| s.at.z > 20.0 * size,
            );
            let length = 20.0 / walk.landings.len() as f32;
            assert!(
                (walk.seconds * Style::default().pace(speed / size) / 20.0 - 1.0).abs() < 0.12,
                "{} s at {speed}",
                walk.seconds
            );
            assert!(
                (length / Style::default().step(speed / size) - 1.0).abs() < 0.25,
                "{length}"
            );
            // Higher than half a shin.
            assert!(
                walk.lifts[2..].iter().all(|lift| *lift > 0.26 * size),
                "{walk:?}"
            );
            // And then they stand still, side by side.
            stop(&world, &mut strides);
            let [right, left] = strides.soles();
            assert!((left.x - right.x - 2.0 * TRACK * size).abs() < 0.13 * size);
            assert!((left.z - right.z).abs() < 0.25 * size, "{left} {right}");
        }
    }
}

#[test]
fn walls_stop_the_body_and_the_ground_can_end() {
    let mut world = World::default();
    world.ground = false;
    let floor = Vec3::new(8.0, 2.0, 8.0);
    world.place(Piece::cuboid(floor), Vec3::NEG_Y, Quat::IDENTITY, true);
    // 0.8 m high.
    let wall = Piece::with_cell(Vec3::new(8.0, 0.8, 1.0), 0.1);
    world.place(wall, Vec3::new(0.0, 0.4, 3.0), Quat::IDENTITY, true);
    world.use_rapier();
    world.step(DT);
    let engine = world.engine.as_ref().unwrap();
    let mut strides = Strides::new(Vec3::ZERO, 1.0, 0.0);
    let go = |strides: &mut Strides, wish: Vec3, steps: usize| {
        for _ in 0..steps {
            let queries = engine.rapier.query_pipeline();
            strides.go(&queries, wish, Vec3::ZERO, 0.0, DT, &mut Vec::new());
        }
    };
    go(&mut strides, Vec3::Z * 7.0, 90);
    assert!(
        strides.is_held() && strides.at.y.abs() < 0.04 && strides.at.z < 2.4,
        "{}",
        strides.at
    );
    for sole in strides.soles() {
        assert!(sole.z < 2.55, "in the wall at {sole}");
    }
    // Off the edge at -4, backwards.
    go(&mut strides, Vec3::NEG_Z * 7.0, 120);
    assert!(!strides.is_held() && strides.at.y < -0.5, "{}", strides.at);
}

#[test]
fn walking_and_running_leave_a_print_in_snow_for_each_step() {
    for speed in [1.5, 7.0, 14.0] {
        let mut world = World::default();
        world.use_rapier();
        world.step(DT);
        let mut snow = Snow::default();
        let shape = BoxShape {
            centre: Vec3::Y * 0.1,
            size: Vec3::new(4.0, 0.2, 48.0),
            rotation: Quat::IDENTITY,
            round: false,
        };
        snow.add_layer(&shape, 0.05, Vec3::ONE);
        let mut strides = stand(&world, 1.0);
        let engine = world.engine.as_ref().unwrap();
        let (mut steps, mut prints) = (0, 0);
        for _ in 0..(20.0 / speed / DT) as usize {
            let queries = engine.rapier.query_pipeline();
            let wish = Vec3::Z * speed;
            strides.go(&queries, wish, Vec3::ZERO, 0.0, DT, &mut Vec::new());
            for (n, leg) in strides.footing().iter().enumerate() {
                steps += usize::from(leg.landed);
                prints += usize::from(snow.tread(Foot::Player(n), leg.boot()));
            }
        }
        // The two that they start with come on top.
        assert!(steps >= 7, "{steps} steps at {speed} m/s");
        assert!(
            prints.abs_diff(steps + 2) <= 1,
            "{prints} prints of {steps} steps at {speed} m/s"
        );
    }
}

#[test]
fn the_body_stays_between_the_feet_and_the_hips_turn_to_the_side() {
    let mut world = World::default();
    world.use_rapier();
    world.step(DT);
    let engine = world.engine.as_ref().unwrap();
    for speed in [1.5, 7.0, 10.5, 14.0] {
        for angle in [0.0_f32, 0.8, 1.57, -1.57, 2.4, 3.14] {
            let mut strides = stand(&world, 1.0);
            let wish = Vec3::new(angle.sin(), 0.0, angle.cos()) * speed;
            let (mut furthest, mut slowest, mut fastest) = (0.0_f32, f32::MAX, 0.0_f32);
            let mut closest = f32::MAX;
            let (mut lowest, mut low, mut high) = (0.0_f32, 0.0_f32, 1.0_f32);
            for n in 0..240 {
                let queries = engine.rapier.query_pipeline();
                let from = strides.at;
                strides.go(&queries, wish, Vec3::ZERO, 0.0, DT, &mut Vec::new());
                let [right, left] = strides.soles();
                let gap = ((right + left) * 0.5 - strides.at).with_y(0.0).length();
                // The first step may take the body a little by surprise.
                assert!(gap < 0.35, "{gap} at {speed} m/s to {angle}");
                lowest = lowest.max(strides.crouch());
                if n > 60 {
                    (low, high) = (low.max(strides.crouch()), high.min(strides.crouch()));
                    furthest = furthest.max(gap);
                    let now = strides.at.distance(from) / DT;
                    (slowest, fastest) = (slowest.min(now), fastest.max(now));
                    // How far apart the feet pass each other.
                    let across = wish.normalize().cross(Vec3::Y);
                    closest = closest.min((left - right).dot(across).abs());
                }
            }
            println!(
                "{speed} m/s at {angle}: {furthest:.3} off, {slowest:.1} to {fastest:.1} m/s, {closest:.2} apart, hips {:.2}, lean {:.2}, crouch {lowest:.2} at first, {high:.2} to {low:.2}",
                strides.hips(),
                strides.lean().to_axis_angle().1,
            );
            assert!(furthest < 0.25, "{furthest} at {speed} m/s to {angle}");
            let twist = if angle.abs() == 1.57 {
                FRAC_PI_4 * angle.signum()
            } else {
                strides.hips()
            };
            assert!((strides.hips() - twist).abs() < 0.02);
            // It leans to where it goes.
            let top = strides.lean() * Vec3::Y;
            assert!(top.dot(wish) > 0.0 && top.y > 0.9, "{top}");
        }
    }
}
