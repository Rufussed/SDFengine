//! The one who walks has weight: what they stand on takes them along, hits shove them or knock them over, and they
//! get up again.

use crate::{
    enemies::ease,
    lab::{Abilities, Lab},
    ragdoll::{FORE_ARMS, HIPS, LIMBS, SPINE2},
    spider::{SpiderRules, Spiders, Stance},
};
use glam::{Quat, Vec2, Vec3};
use sdfengine_core::{level::Level, physics::World, piece::Piece};

const DT: f32 = 1.0 / 60.0;

fn step(world: &mut World, lab: &mut Lab, go: Vec2) {
    lab.walk(world, go, false, DT);
    world.step(DT);
}

fn run(world: &mut World, lab: &mut Lab, go: Vec2, seconds: f32) {
    for _ in 0..(seconds / DT) as usize {
        step(world, lab, go);
    }
}

/// Somebody on a raft in the air, 6 m wide, with its top at 0.
fn raft() -> (World, Lab) {
    let mut world = World::default();
    world.ground = false;
    let raft = Piece::with_cell(Vec3::new(6.0, 1.0, 6.0), 0.25);
    world.place(raft, Vec3::NEG_Y * 0.5, Quat::IDENTITY, false);
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::new(1.5, 0.05, 0.0));
    (world, lab)
}

/// Has the raft move like this, whatever else happens to it.
fn steer(world: &mut World, velocity: Vec3, spin: Vec3) {
    let raft = &mut world.bodies[0];
    raft.wake();
    (raft.velocity, raft.spin) = (velocity + Vec3::Y * 9.81 * DT, spin);
}

#[test]
fn what_they_stand_on_takes_them_along() {
    for (way, spin) in [
        (Vec3::new(3.0, 0.0, 0.0), 0.0),
        (Vec3::new(0.0, 1.5, -2.0), 0.0),
        (Vec3::new(2.0, -1.5, 1.0), 0.0),
        (Vec3::ZERO, 1.0),
    ] {
        let (mut world, mut lab) = raft();
        let (mut first, mut worst) = (Vec3::ZERO, 0.0_f32);
        for n in 0..300 {
            lab.walk(&mut world, Vec2::ZERO, false, DT);
            let faster = ease(n as f32 / 60.0 - 0.5);
            steer(&mut world, way * faster, Vec3::Y * spin * faster);
            world.step(DT);
            let stance = lab.stance().unwrap();
            assert!(stance.upright && (n < 20 || stance.grounded), "{way} {n}");
            let on = world.bodies[0].to_local(stance.at);
            if n == 28 {
                first = on;
            }
            if n > 28 {
                worst = worst.max(on.distance(first));
            }
        }
        println!("{way} {spin}: off by {worst}");
        assert!(worst < 0.12, "{way} {spin}: off by {worst}");
    }
}

#[test]
fn a_jerk_of_the_ground_throws_them_off_and_a_jump_keeps_its_speed() {
    let (mut world, mut lab) = raft();
    for n in 0..60 {
        lab.walk(&mut world, Vec2::ZERO, false, DT);
        steer(
            &mut world,
            Vec3::X * if n < 30 { 0.0 } else { 9.0 },
            Vec3::ZERO,
        );
        world.step(DT);
    }
    assert!(!lab.stance().unwrap().upright);

    let (mut world, mut lab) = raft();
    for n in 0..120 {
        lab.walk(&mut world, Vec2::ZERO, n == 90, DT);
        steer(
            &mut world,
            Vec3::X * 3.0 * ease(n as f32 / 60.0),
            Vec3::ZERO,
        );
        world.step(DT);
    }
    // Up there for half a second, and still above the same place.
    let stance = lab.stance().unwrap();
    let on = world.bodies[0].to_local(stance.at);
    assert!(!stance.grounded && (on.x - 1.5).abs() < 0.2, "{on}");
}

const RULES: SpiderRules = SpiderRules {
    speed: 1.0,
    turn: 0.4,
    strays: 100.0,
    walks_for: 1000.0,
    rests_for: 0.1,
    grip: 0.7,
    trips_at: 5.0,
    overlaps: 0.3,
    gets_up: 3.0,
};

fn her(lab: &Lab) -> Stance {
    lab.spiders.stances()[0]
}

/// The spiderCreature on level ground, after she found her feet.
fn spider() -> (World, Lab) {
    let file = include_bytes!("../../sdfengine-core/tests/data/spider-room.glb");
    let mut level = Level::from_glb_with(file, 1.0, crate::CREATURES).unwrap();
    let mut world = World::from_level(&mut level);
    let spiders = Spiders::awaken(&mut world, &level.rig_parts);
    let members = &world.members;
    world.bodies.retain(|b| members.contains_key(&b.id));
    world.solids.clear();
    world.ground = true;
    let mut lab = Lab {
        spiders,
        ..Lab::default()
    };
    for _ in 0..60 {
        lab.spiders.step(&mut world, &[], &RULES, DT);
        world.step(DT);
    }
    (world, lab)
}

#[test]
fn they_ride_on_the_back_of_the_spider() {
    let (mut world, mut lab) = spider();
    let start = her(&lab).at;
    lab.add_walker(&mut world, start + Vec3::Y * 1.5);
    let mut rode = 0;
    for n in 0..480 {
        lab.walk(&mut world, Vec2::ZERO, false, DT);
        lab.spiders.step(&mut world, &[], &RULES, DT);
        world.step(DT);
        let (stance, at) = (lab.stance().unwrap(), her(&lab).at);
        if n % 60 == 0 {
            println!("{n}: {} on {at}, {}", stance.at, stance.upright);
        }
        let above = (stance.at - at).with_y(0.0).length() < 1.5;
        rode += usize::from(stance.upright && above && stance.at.y > at.y + 1.0);
    }
    let went = her(&lab).at.distance(start);
    println!("rode for {rode} steps, she went {went} m");
    assert!(went > 3.0 && rode > 420, "{rode} steps, {went} m");
}

/// Throws something at somebody: a crate of half a metre, which weighs 60 kg, or a block of concrete of 300 kg. Returns how far
/// that moves them, and whether they fall.
fn thrown(is_crate: bool, speed: f32) -> (f32, bool, World, Lab) {
    let mut world = World::default();
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::ZERO);
    run(&mut world, &mut lab, Vec2::ZERO, 0.5);
    let (at, size) = (Vec3::new(0.0, 1.4, -2.0), Vec3::splat(0.5));
    if is_crate {
        world.add_crate(at, Quat::IDENTITY, size, Vec3::Z * speed);
    } else {
        let n = world.place(Piece::with_cell(size, 0.1), at, Quat::IDENTITY, false);
        world.bodies[n].velocity = Vec3::Z * speed;
    }
    let mut falls = false;
    for _ in 0..90 {
        step(&mut world, &mut lab, Vec2::ZERO);
        falls |= !lab.stance().unwrap().upright;
    }
    (lab.stance().unwrap().at.z, falls, world, lab)
}

#[test]
fn a_push_makes_them_slide_and_a_hard_one_fall() {
    let moved = [4.0, 6.0, 9.0].map(|speed| {
        let (moved, falls, ..) = thrown(true, speed);
        println!("{speed} m/s: moved by {moved}");
        assert!(!falls, "{speed} m/s");
        moved
    });
    assert!(moved[0] > 0.02 && moved[1] > moved[0] && moved[2] > moved[1]);
    assert!(moved[2] < 1.5, "{}", moved[2]);
    assert!(thrown(true, 25.0).1, "that is too fast to stay upright");
    let (.., falls, mut world, mut lab) = thrown(false, 10.0);
    assert!(falls);
    // They get up again by themselves, and get to their knees before that.
    let mut heights = Vec::new();
    for _ in 0..480 {
        let hips = world.bodies.iter().filter(|b| b.is_limb()).nth(HIPS);
        heights.extend(hips.map(|b| b.position.y));
        step(&mut world, &mut lab, Vec2::ZERO);
        if lab.stance().unwrap().upright {
            break;
        }
    }
    println!("{heights:.2?}");
    assert!(lab.stance().unwrap().upright);
    assert!(heights.last().unwrap() > &0.95);
    let kneels = heights.iter().filter(|h| (0.5..0.75).contains(*h)).count();
    assert!(kneels > 8, "{kneels}");
    assert_eq!(world.bodies.len(), 1);
}

#[test]
fn somebody_who_runs_keeps_going_for_a_moment_also_in_the_air() {
    let mut world = World::default();
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::ZERO);
    run(&mut world, &mut lab, Vec2::X * 2.0, 2.0);
    let x = |lab: &Lab| lab.stance().unwrap().at.x;
    let from = x(&lab);
    run(&mut world, &mut lab, Vec2::ZERO, 1.0);
    let slid = x(&lab) - from;
    assert!((0.5..3.5).contains(&slid), "stops after {slid}");
    run(&mut world, &mut lab, Vec2::X * 2.0, 2.0);
    let from = x(&lab);
    lab.walk(&mut world, Vec2::ZERO, true, DT);
    run(&mut world, &mut lab, Vec2::ZERO, 0.6);
    let flew = x(&lab) - from;
    assert!(flew > 2.5, "flies on for {flew}");
}

#[test]
fn who_runs_into_something_hits_it_with_all_their_weight() {
    let moved = |go: f32, weight: f32| {
        let mut world = World::default();
        let at = Vec3::new(0.0, 0.5, -6.0);
        world.add_crate(at, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
        let mut lab = Lab {
            abilities: Abilities {
                weight,
                push: 0.0,
                ..Abilities::default()
            },
            ..Lab::default()
        };
        lab.add_walker(&mut world, Vec3::ZERO);
        let mut falls = false;
        for _ in 0..180 {
            step(&mut world, &mut lab, Vec2::NEG_Y * go);
            falls |= !lab.stance().unwrap().upright;
        }
        assert!(!falls);
        -6.0 - world.bodies[0].position.z
    };
    let (walks, runs, heavy) = (moved(0.2, 80.0), moved(2.0, 80.0), moved(2.0, 400.0));
    println!("{walks} {runs} {heavy}");
    assert!(walks < 0.02 && runs > walks + 0.03 && heavy > 2.0 * runs);
}

#[test]
fn what_lies_still_stays_so_with_somebody_on_it() {
    let mut world = World::default();
    let size = Vec3::new(1.5, 0.5, 1.5);
    world.add_crate(Vec3::Y * 0.25, Quat::IDENTITY, size, Vec3::ZERO);
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::new(0.3, 0.55, 0.2));
    run(&mut world, &mut lab, Vec2::ZERO, 4.0);
    let (at, on) = (lab.stance().unwrap().at, world.bodies[0].position);
    assert!(at.distance(Vec3::new(0.3, 1.5, 0.2)) < 0.03, "{at}");
    assert!(on.distance(Vec3::Y * 0.25) < 0.02, "{on}");
}

#[test]
fn her_legs_shove_them_and_do_not_knock_them_over() {
    let (mut falls, mut furthest) = (Vec::new(), 0.0_f32);
    // In her way, beside her, among her legs, and on her back near the edge.
    for (x, y, z) in [
        (0.0, 0.0, 3.5),
        (0.8, 0.0, 3.0),
        (-1.2, 0.0, 2.0),
        (1.5, 0.0, 1.0),
        (-1.5, 0.0, 0.0),
        (1.2, 0.0, -1.0),
        (0.5, 1.5, 0.3),
        (-0.5, 1.5, -0.4),
    ] {
        for go in [Vec2::ZERO, Vec2::NEG_Y] {
            let (mut world, mut lab) = spider();
            let start = (her(&lab).at * Vec3::new(1.0, f32::min(y, 1.0), 1.0)) + Vec3::new(x, y, z);
            lab.add_walker(&mut world, start);
            for n in 0..480 {
                lab.walk(&mut world, go * 0.3, false, DT);
                lab.spiders.step(&mut world, &[], &RULES, DT);
                world.step(DT);
                let stance = lab.stance().unwrap();
                if her(&lab).is_falling {
                    // All of her on top of them is another matter.
                    break;
                }
                if !stance.upright {
                    falls.push((x, z, go.y, n));
                    break;
                }
                if go == Vec2::ZERO && y == 0.0 {
                    furthest = furthest.max((stance.at - start).with_y(0.0).length());
                }
            }
        }
    }
    println!("fell {falls:?}, shoved by {furthest} m");
    // She walks a little differently on each computer, and one of her legs may hit harder there.
    assert!(falls.len() <= 2, "{falls:?}");
    assert!((0.3..12.0).contains(&furthest), "{furthest}");
}

/// Somebody on a floor with this much friction, after they ran for a second and then stood for as long: how far they got,
/// and how far they glided after that.
fn on_floor(friction: Option<f32>) -> (f32, f32) {
    let mut world = World::default();
    let floor = Piece::with_cell(Vec3::new(60.0, 1.0, 6.0), 0.5);
    let n = world.place(floor, Vec3::Y * 0.5, Quat::IDENTITY, false);
    world.bodies[n].anchored = true;
    world.bodies[n].asleep = true;
    world.bodies[n].surface_friction = friction;
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::new(-20.0, 1.05, 0.0));
    run(&mut world, &mut lab, Vec2::ZERO, 0.5);
    let x = |lab: &Lab| {
        let stance = lab.stance().unwrap();
        assert!(stance.upright && stance.grounded);
        stance.at.x
    };
    let start = x(&lab);
    let mut way = [Vec2::X, Vec2::ZERO].map(|go| {
        for _ in 0..60 {
            step(&mut world, &mut lab, go);
            x(&lab);
        }
        x(&lab) - start
    });
    way[1] -= way[0];
    println!("{friction:?}: ran {} m, glided {} m", way[0], way[1]);
    way.into()
}

#[test]
fn on_ice_they_hardly_get_going_and_hardly_stop() {
    let usual = on_floor(None);
    assert_eq!(usual, on_floor(Some(0.6)));
    let ice = on_floor(Some(0.05));
    assert!(ice.0 < 0.5 * usual.0 && ice.0 > 0.2, "{ice:?} {usual:?}");
    // As slow as they are by then, they still get further than from full speed on the ground.
    assert!(ice.1 > usual.1, "{ice:?} {usual:?}");
    let smooth = on_floor(Some(0.0));
    assert!(smooth.0.abs() < 0.3, "{smooth:?}");
}

#[test]
fn a_floor_can_turn_to_ice_under_a_crate() {
    let slid = |is_ice: bool| {
        let mut world = World::default();
        let floor = Piece::with_cell(Vec3::new(40.0, 1.0, 6.0), 0.5);
        world.place(floor, Vec3::Y * 0.5, Quat::IDENTITY, false);
        (world.bodies[0].anchored, world.bodies[0].asleep) = (true, true);
        world.add_crate(
            Vec3::new(-15.0, 1.5, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
            Vec3::ZERO,
        );
        (0..10).for_each(|_| world.step(DT));
        if is_ice {
            world.bodies[0].surface_friction = Some(0.05);
        }
        world.bodies[1].wake();
        world.bodies[1].velocity = Vec3::X * 4.0;
        (0..120).for_each(|_| world.step(DT));
        world.bodies[1].position.x + 15.0
    };
    let (usual, ice) = (slid(false), slid(true));
    println!("{usual} {ice}");
    assert!(usual < 2.0 && ice > 5.0, "{usual} {ice}");
}

#[test]
fn they_push_themselves_up_with_their_hands() {
    // Run off their feet, to either side, backwards and ahead.
    for way in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
        let mut world = World::default();
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::ZERO);
        run(&mut world, &mut lab, Vec2::ZERO, 0.5);
        let at = lab.stance().unwrap().at;
        world.add_crate(at - way * 2.0, Quat::IDENTITY, Vec3::splat(0.8), way * 14.0);
        let (mut pushed, mut down, mut highest) = (0, 0, 0.0_f32);
        for n in 0..60 * 12 {
            step(&mut world, &mut lab, Vec2::ZERO);
            let Some(places) = lab.fallen_places(&world) else {
                if down > 0 {
                    break;
                }
                continue;
            };
            down += 1;
            let chest = places[SPINE2].0.y;
            // The lower end of each forearm, with the chest well off the ground and above it.
            let hands = FORE_ARMS.map(|arm| {
                let (at, turn) = places[arm];
                at.y - (turn * Vec3::Y).y.abs() * LIMBS[arm].half - LIMBS[arm].radius
            });
            let is_pushing = chest > 0.35 && hands.iter().all(|y| *y < 0.1);
            pushed += usize::from(is_pushing);
            highest = highest.max(if is_pushing { chest } else { 0.0 });
            assert!(n < 60 * 11, "still down");
        }
        println!("{way}: down for {down} steps, pushed for {pushed}, up to {highest}");
        assert!(
            down > 0 && pushed > 20 && highest > 0.5,
            "{way}: {pushed} {highest}"
        );
        assert!(lab.stance().unwrap().upright);
    }
}

/// Somebody who comes down from so far above a slab that floats in the air. Returns how fast the slab goes down half a
/// second after that, besides what their weight does, in metres a second.
fn kicks_down(above: f32) -> f32 {
    let mut world = World::default();
    world.ground = false;
    let slab = Piece::with_cell(Vec3::new(2.0, 0.25, 2.0), 0.05);
    world.place(slab, Vec3::NEG_Y * 0.125, Quat::IDENTITY, false);
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::Y * (above + 0.05));
    let mut stood = 0;
    for _ in 0..240 {
        lab.walk(&mut world, Vec2::ZERO, false, DT);
        stood += usize::from(lab.stance().unwrap().grounded);
        // Nothing pulls it down, and it doesn't tip over.
        let slab = &mut world.bodies[0];
        slab.wake();
        slab.velocity += Vec3::Y * 9.81 * DT;
        slab.spin = Vec3::ZERO;
        world.step(DT);
        if stood == 30 {
            break;
        }
    }
    let mass = world.bodies[0].piece.mass;
    let weight = 80.0 / 2400.0 * 9.81 * 0.5 / mass;
    -world.bodies[0].velocity.y - weight
}

#[test]
fn a_landing_passes_on_the_momentum_of_the_fall() {
    assert!(kicks_down(0.0).abs() < 0.01);
    for above in [1.0, 2.0, 4.0] {
        // The slab weighs as much as a cubic metre of concrete, and both go on together.
        let mass = 80.0 / 2400.0;
        let should = (2.0 * 9.81_f32 * above).sqrt() * mass / (1.0 + mass);
        let kick = kicks_down(above);
        println!("from {above} m: {kick} m/s, and {should} by the book");
        assert!((kick / should - 1.0).abs() < 0.1, "{kick} {should}");
    }
}
