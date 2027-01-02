use super::*;
use crate::{
    saber::{Blade, Slash},
    solid::{Solid, tests::box_triangles},
};
use glam::Quat;

const DT: f32 = 1.0 / 60.0;

fn run(world: &mut World, seconds: f32) {
    for _ in 0..(seconds / DT).round() as usize {
        world.step(DT);
    }
}

fn solid(middle: Vec3, size: Vec3) -> Solid {
    Solid::from_triangles(&box_triangles(middle - size * 0.5, middle + size * 0.5)).unwrap()
}

/// A level net of 3 x 3 m at this height, with threads every half metre, that is held by a frame all around.
fn framed(height: f32, silk: Silk) -> World {
    let mut world = World::default();
    for side in [-1.0, 1.0] {
        let along = Vec3::new(3.6, 0.3, 0.3);
        let middle = Vec3::new(0.0, height, side * 1.65);
        world.solids.push(solid(middle, along));
        let across = Vec3::new(0.3, 0.3, 3.0);
        let middle = Vec3::new(side * 1.65, height, 0.0);
        world.solids.push(solid(middle, across));
    }
    let mut ends = Vec::new();
    for n in 1..6 {
        let row = n as f32 * 0.5 - 1.5;
        for m in 0..6 {
            let (a, b) = (m as f32 * 0.5 - 1.5, m as f32 * 0.5 - 1.0);
            ends.push([Vec3::new(a, height, row), Vec3::new(b, height, row)]);
            ends.push([Vec3::new(row, height, a), Vec3::new(row, height, b)]);
        }
    }
    world.add_strings(&Plan::new(&ends, silk), 0);
    world
}

fn loose(net: &Strings) -> Strings {
    Strings {
        silks: net.silks.clone(),
        nodes: net.nodes.clone(),
        sections: net.sections.clone(),
        reached: Vec::new(),
        loads: Vec::new(),
        climbers: Vec::new(),
        pulls: Vec::new(),
        ..*net
    }
}

fn blade(hilt: Vec3, dir: Vec3) -> Blade {
    Blade {
        hilt,
        dir,
        length: 6.0,
        thickness: 0.06,
        in_limbs: 0.05,
    }
}

/// A single string between two blocks, 4 m apart and 3 m up.
fn line() -> World {
    let mut world = World::default();
    for x in [-2.15, 2.15] {
        let size = Vec3::new(0.3, 3.3, 0.3);
        world.solids.push(solid(Vec3::new(x, 1.65, 0.0), size));
    }
    let ends = [Vec3::new(-2.0, 3.0, 0.0), Vec3::new(2.0, 3.0, 0.0)];
    world.add_strings(&Plan::new(&[ends], Silk::default()), 0);
    world
}

#[test]
fn threads_that_meet_share_a_point() {
    let world = framed(2.0, Silk::default());
    let net = &world.strings[0];
    // 25 crossings, 20 ends, and one more in the middle of each half metre.
    assert_eq!(net.count(), (25 + 20 + 60, 120));
    assert_eq!(net.count_held(), 20);
}

#[test]
fn nets_that_meet_are_bound_together_and_keep_their_own_silk() {
    let thin = Silk::default();
    let thick = Silk {
        thickness: 0.1,
        ..thin
    };
    let mut one = Plan::new(&[[Vec3::ZERO, Vec3::X]], thick);
    let other = Plan::new(&[[Vec3::X, Vec3::Y], [Vec3::Y, Vec3::ZERO]], thin);
    let apart = Plan::new(&[[Vec3::Z, Vec3::Z * 2.0]], thin);
    assert!(one.meets(&other) && !one.meets(&apart));
    one.bind(&other);
    let net = Strings::new(&one);
    let thick = net.sections.iter().filter(|s| s.radius == 0.05);
    assert_eq!((thick.count(), one.points.len()), (4, 3));
}

#[test]
fn a_string_sags_a_little_and_falls_asleep() {
    let mut world = line();
    run(&mut world, 15.0);
    let net = &world.strings[0];
    let (lo, hi) = net.bounds();
    assert!((2.7..2.995).contains(&lo.y) && hi.y < 3.01, "{lo} {hi}");
    assert!(net.asleep, "{:?}", net.nodes[5]);
}

#[test]
fn a_slack_string_hangs_in_an_arc() {
    let silk = Silk {
        slack: 0.2,
        ..Silk::default()
    };
    let mut world = World::default();
    for x in [-2.15, 2.15] {
        let size = Vec3::new(0.3, 3.3, 0.3);
        world.solids.push(solid(Vec3::new(x, 1.65, 0.0), size));
    }
    let ends = [Vec3::new(-2.0, 3.0, 0.0), Vec3::new(2.0, 3.0, 0.0)];
    world.add_strings(&Plan::new(&[ends], silk), 0);
    run(&mut world, 15.0);
    let net = &world.strings[0];
    // A chain of 4.8 m between points that are 4 m apart hangs 1.16 m deep.
    let lowest = net.bounds().0.y;
    assert!((1.75..1.9).contains(&lowest) && net.asleep, "{lowest}");
}

#[test]
fn what_is_loose_falls_as_fast_as_anything_else() {
    let mut world = World::default();
    let ends = [Vec3::new(0.0, 200.0, 0.0), Vec3::new(2.0, 200.0, 1.0)];
    let silk = Silk {
        slack: 0.0,
        ..Silk::default()
    };
    world.add_strings(&Plan::new(&[ends], silk), 0);
    run(&mut world, 1.0);
    let (lo, hi) = world.strings[0].bounds();
    // A little less than 4.9 m, because of the air.
    assert!((194.9..197.0).contains(&lo.y), "{lo}");
    assert!(hi.y - lo.y < 0.01 && (0.5 * (lo.x + hi.x) - 1.0).abs() < 1e-3);
}

#[test]
fn a_net_catches_a_crate_and_both_come_to_rest() {
    let mut world = framed(3.0, Silk::default());
    world.add_crate(Vec3::Y * 5.0, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
    run(&mut world, 14.0);
    let crate_at = world.bodies[0].position;
    let speed = world.bodies[0].velocity.length();
    assert!((1.2..3.2).contains(&crate_at.y), "{crate_at} {speed}");
    assert_eq!(world.strings[0].version, 0, "nothing snapped");
    assert!(speed < 0.05, "{speed}");
    // Nothing of the net is inside of it.
    let (lo, _) = world.bodies[0].bounds();
    let under = world.strings[0].nodes.iter().filter(|n| {
        let local = world.bodies[0].to_local(n.at);
        world.bodies[0].piece.distance(local) < -0.03
    });
    assert_eq!(under.count(), 0);
    assert!(world.strings[0].bounds().0.y < lo.y + 0.05);
}

#[test]
fn too_heavy_a_load_snaps_it_thread_by_thread() {
    let weak = Silk {
        tears_at: 1.3,
        stiffness: 1000.0,
        ..Silk::default()
    };
    let mut world = framed(3.0, weak);
    world.add_crate(Vec3::Y * 4.0, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
    let mut versions = Vec::new();
    for _ in 0..180 {
        world.step(DT);
        versions.push(world.strings[0].version);
    }
    assert!(world.bodies[0].position.y < 1.0, "it fell through");
    versions.dedup();
    assert!(versions.len() > 3, "{versions:?}");
}

#[test]
fn a_blade_makes_two_loose_ends() {
    let mut world = line();
    let (points, sections) = world.strings[0].count();
    let from = blade(Vec3::new(0.1, 4.0, 3.0), Vec3::NEG_Z);
    let to = blade(Vec3::new(0.1, 2.0, 3.0), Vec3::NEG_Z);
    assert!(world.slash(&Slash { from, to }));
    assert_eq!(world.strings[0].count(), (points + 2, sections + 1));
    run(&mut world, 10.0);
    let net = &world.strings[0];
    assert_eq!(net.count_held(), 2);
    // Both hang down from their blocks.
    let ends = net.nodes.iter().filter(|n| n.at.y < 1.4);
    let sides: Vec<bool> = ends.map(|n| n.at.x > 0.0).collect();
    assert!(sides.contains(&true) && sides.contains(&false));
}

#[test]
fn something_wide_takes_a_whole_stretch_away() {
    let mut net = loose(&line().strings[0]);
    let before: f32 = net.sections.iter().map(|s| s.rest).sum();
    let ball = |p: Vec3, _| p.distance(Vec3::Y * 3.0) - 0.7;
    assert!(net.cut((Vec3::splat(-9.0), Vec3::splat(9.0)), ball));
    let after: f32 = net.sections.iter().map(|s| s.rest).sum();
    assert!(
        (before - after - 1.4 * 0.94).abs() < 0.03,
        "{before} {after}"
    );
    assert!(!net.cut((Vec3::splat(-9.0), Vec3::splat(9.0)), ball));
}

#[test]
fn a_bullet_cuts_a_thread_and_flies_on() {
    let mut world = line();
    let hole = crate::bullets::Hole::default();
    let from = Vec3::new(0.3, 3.0 - 0.02, 5.0);
    let mut bullet = world.launch_bullet(from, Vec3::NEG_Z, 50.0, hole);
    while !bullet.finished() {
        world.advance_bullet(&mut bullet, 5.0);
    }
    assert_eq!(world.strings[0].version, 1);
    assert!(bullet.nose().z < -40.0);
}

#[test]
fn a_crate_hangs_from_a_string_and_falls_when_that_is_cut() {
    let mut world = World::default();
    world.solids.push(solid(Vec3::Y * 8.0, Vec3::splat(1.0)));
    world.add_crate(Vec3::Y * 4.0, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
    let ends = [Vec3::Y * 7.5, Vec3::Y * 4.5];
    let thick = Silk {
        thickness: 0.06,
        ..Silk::default()
    };
    world.add_strings(&Plan::new(&[ends], thick), 0);
    assert_eq!(world.strings[0].count_held(), 2);
    run(&mut world, 10.0);
    let hangs = world.bodies[0].position.y;
    // It weighs 4700 N, which this stretches by: 4700 / (4e6 * 0.0028) = 0.42.
    let stretched = (7.5 - 0.5 - hangs) / (3.0 * 0.94) - 1.0;
    // The small steps make it a little softer than that.
    assert!((0.42..0.56).contains(&stretched), "{stretched}");
    let from = blade(Vec3::new(-2.0, 6.5, 3.0), Vec3::NEG_Z);
    let to = blade(Vec3::new(2.0, 6.5, 3.0), Vec3::NEG_Z);
    assert!(world.slash(&Slash { from, to }));
    run(&mut world, 2.0);
    assert!(world.bodies[0].position.y < 0.6);
}

#[test]
fn threads_stay_on_the_part_that_holds_them() {
    let mut world = World::default();
    world
        .solids
        .push(solid(Vec3::new(5.0, 3.0, 0.0), Vec3::new(1.0, 6.0, 1.0)));
    world.add_tower(0.0, 0.0, Vec3::new(1.0, 6.0, 1.0), 0.0);
    let ends = [Vec3::new(0.5, 5.0, 0.0), Vec3::new(4.5, 5.0, 0.0)];
    world.add_strings(&Plan::new(&[ends], Silk::default()), 0);
    assert_eq!(world.strings[0].count_held(), 2);
    // The tower is cut in two below, and the string goes with the upper half.
    let from = blade(Vec3::new(-2.0, 3.0, 3.0), Vec3::NEG_Z);
    let to = blade(Vec3::new(2.0, 3.3, 3.0), Vec3::NEG_Z);
    world.slash(&Slash { from, to });
    world.step(DT);
    assert!(world.bodies.len() > 1);
    let holders = world.strings[0].nodes.iter().filter_map(|n| n.held);
    let on_body = holders.filter_map(|hold| match hold.by {
        Holder::Body(id) => Some(id),
        _ => None,
    });
    let ids: Vec<u32> = on_body.collect();
    let holder = world.bodies.iter().find(|b| b.id == ids[0]).unwrap();
    assert!(holder.position.y > 3.0);
    // Shooting away what it is stuck to lets it go.
    let mut shot = world.launch(Vec3::new(0.0, 5.0, 9.0), Vec3::NEG_Z, 1.0, 20.0);
    while !shot.finished() {
        world.advance_shot(&mut shot, 5.0);
    }
    world.step(DT);
    assert_eq!(world.strings[0].count_held(), 1);
}

#[test]
fn a_scene_hangs_its_webs_up_by_itself() {
    let (mut world, _) =
        crate::structure::tests::from_glb(include_bytes!("../../tests/data/web.glb"));
    // Each is made of two objects, for the spokes and the rings, which are bound together where they meet.
    assert_eq!(world.strings.len(), 2);
    let threads: Vec<_> = world.strings.iter().map(Strings::count).collect();
    for net in &world.strings {
        assert!(net.count_held() >= 12, "{}", net.count_held());
    }
    run(&mut world, 3.0);
    let after: Vec<_> = world.strings.iter().map(Strings::count).collect();
    assert_eq!(threads, after);
}

#[test]
fn a_net_sags_under_who_climbs_on_it_and_springs_back() {
    let mut world = framed(2.0, Silk::default());
    let way = [Vec3::new(0.1, 2.4, 0.55), Vec3::new(0.1, 1.6, 0.55)];
    let find = |world: &World| {
        let near = Threads::near(world, Vec3::new(0.0, 2.0, 0.0), 2.0);
        near.along(way, 0.3).first().map(|(_, grasp)| *grasp)
    };
    // The thread at z = 0.5 is closer than the one at x = 0.
    let mut grasp = find(&world).unwrap();
    assert!(
        (grasp.at - Vec3::new(0.1, 2.0, 0.5)).length() < 0.02,
        "{}",
        grasp.at
    );
    let mut hang = |world: &mut World, mass: f32, seconds: f32| {
        for _ in 0..(seconds / DT) as usize {
            grasp = world.strings[0].follow(&grasp).unwrap();
            let load = Load {
                grasp,
                mass,
                force: Vec3::ZERO,
            };
            let loads = if mass > 0.0 { vec![load] } else { vec![] };
            world.hang_on_strings(&loads, &[]);
            world.step(DT);
        }
        grasp.at.y
    };
    let empty = hang(&mut world, 0.0, 6.0);
    // 50 and 200 kg.
    let light = hang(&mut world, 50.0 / 2400.0, 4.0);
    let heavy = hang(&mut world, 200.0 / 2400.0, 6.0);
    assert!(
        light < empty - 0.05 && heavy < light - 0.05 && heavy > 0.9,
        "{light} {heavy}"
    );
    assert!(
        world.strings[0].asleep,
        "it comes to rest with somebody on it"
    );
    let after = hang(&mut world, 0.0, 6.0);
    assert!((after - empty).abs() < 0.01, "{after} {empty}");
}

#[test]
fn a_grip_stays_where_it_is_when_the_net_is_cut_elsewhere() {
    let mut world = framed(2.0, Silk::default());
    let near = Threads::near(&world, Vec3::new(0.0, 2.0, 0.0), 2.0);
    let way = [Vec3::new(0.6, 2.4, 0.5), Vec3::new(0.6, 1.6, 0.5)];
    let grasp = near.along(way, 0.3)[0].1;
    let cut = |world: &mut World, x: f32| {
        let at = Vec3::new(x, 2.0, 0.5);
        world.strings[0].cut((at - 0.2, at + 0.2), |p, _| p.distance(at) - 0.1)
    };
    assert!(cut(&mut world, -0.7));
    let now = world.strings[0].follow(&grasp).unwrap();
    assert!(now.at.distance(grasp.at) < 0.01);
    // And it is gone with the thread.
    let at = grasp.at;
    assert!(world.strings[0].cut((at - 1.0, at + 1.0), |p, _| p.distance(at) - 0.6));
    assert!(world.strings[0].follow(&grasp).is_none());
}

fn sticky(stickiness: f32) -> Silk {
    Silk {
        stickiness,
        ..Silk::default()
    }
}

/// An upright net of 3 x 3 m with its middle 3 m up, and a crate of 0.8 m that is thrown into that.
fn thrown(stickiness: f32) -> World {
    let mut world = World::default();
    for side in [-1.0, 1.0] {
        let post = Vec3::new(side * 1.65, 2.4, 0.0);
        world.solids.push(solid(post, Vec3::new(0.3, 4.8, 0.3)));
    }
    let mut ends = Vec::new();
    for n in 0..8 {
        let row = n as f32 * 0.4 - 1.4;
        for m in 0..8 {
            let (a, b) = (m as f32 * 0.4 - 1.4, m as f32 * 0.4 - 1.0);
            if m < 7 {
                ends.push([Vec3::new(a, 3.0 + row, 0.0), Vec3::new(b, 3.0 + row, 0.0)]);
                ends.push([Vec3::new(row, 3.0 + a, 0.0), Vec3::new(row, 3.0 + b, 0.0)]);
            }
        }
        for side in [-1.0, 1.0] {
            let y = 3.0 + row;
            ends.push([Vec3::new(side * 1.4, y, 0.0), Vec3::new(side * 1.5, y, 0.0)]);
        }
    }
    world.add_strings(&Plan::new(&ends, sticky(stickiness)), 0);
    let size = Vec3::splat(0.8);
    world.add_crate(
        Vec3::new(0.0, 3.0, 1.5),
        Quat::IDENTITY,
        size,
        Vec3::NEG_Z * 6.0,
    );
    world
}

#[test]
fn a_crate_hangs_in_a_sticky_net_and_falls_off_another() {
    for (stickiness, hangs) in [(0.0, false), (1000.0, false), (10_000.0, true)] {
        let mut world = thrown(stickiness);
        run(&mut world, 20.0);
        let body = &world.bodies[0];
        let (at, speed) = (body.position, body.velocity.length());
        let bonds = world.strings[0].bonds().count();
        println!(
            "{stickiness}: {at} at {speed}, {bonds} bonds, asleep {}",
            body.asleep
        );
        assert_eq!(at.y > 1.5, hangs, "{stickiness}: {at}");
        assert!(body.asleep, "{stickiness}: {speed}");
        // Cut off, it falls.
        if hangs {
            let from = blade(Vec3::new(-1.45, 5.0, 2.0), Vec3::NEG_Z);
            let to = blade(Vec3::new(-1.45, 0.0, 2.0), Vec3::NEG_Z);
            world.slash(&Slash { from, to });
            let turn = |b: Blade| blade(b.hilt.with_x(1.45), b.dir);
            world.slash(&Slash {
                from: turn(from),
                to: turn(to),
            });
            run(&mut world, 3.0);
            assert!(world.bodies[0].position.y < 1.0);
        }
    }
}

#[test]
fn what_sticks_to_a_string_from_below_hangs_if_that_is_sticky_enough() {
    // A crate of 2400 N, and 0.8 m of string across its top.
    for (stickiness, hangs) in [(0.0, false), (4000.0, false), (30_000.0, true)] {
        let mut world = line();
        world.strings.clear();
        let silk = Silk {
            thickness: 0.05,
            slack: 0.0,
            tears_at: 6.0,
            ..sticky(stickiness)
        };
        let ends = [Vec3::new(-2.0, 3.0, 0.0), Vec3::new(2.0, 3.0, 0.0)];
        world.add_strings(&Plan::new(&[ends], silk), 0);
        let at = Vec3::Y * (3.0 - 0.024 - 0.4);
        world.add_crate(at, Quat::IDENTITY, Vec3::splat(0.8), Vec3::ZERO);
        run(&mut world, 5.0);
        let high = world.bodies[0].position.y;
        println!("{stickiness}: {high}");
        assert_eq!(high > 0.8, hangs, "{stickiness}: {high}");
    }
}
