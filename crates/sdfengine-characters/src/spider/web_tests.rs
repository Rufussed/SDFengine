//! Her on webs: whether she finds her way, and what that does to the web.

use super::{tests::*, *};
use sdfengine_core::strings::{Plan, Silk};

/// How many of her feet are on threads, how many on anything, and how far those threads are from a plane with this normal
/// through a place at most.
fn feet(scene: &Scene, at: Vec3, normal: Vec3) -> (usize, usize, f32) {
    let held = scene.spiders.all[0].gait.stands_on();
    let threads = held.iter().filter(|(_, foot)| foot.thread().is_some());
    let off = threads
        .clone()
        .map(|(_, foot)| (foot.at - at).dot(normal).abs());
    (threads.count(), held.len(), off.fold(0.0, f32::max))
}

#[test]
fn she_walks_about_on_the_web_in_the_hoop() {
    // Scene 19 as it was made.
    let mut scene = Scene::load(include_bytes!(
        "../../../sdfengine-core/tests/data/hoop-web.glb"
    ));
    let rules = SpiderRules {
        strays: 11.0,
        walks_for: 14.0,
        rests_for: 3.0,
        ..RULES
    };
    let was = scene.world.strings[0].count();
    let (mut falls, mut walked, mut on_web, mut held, mut sags) = (0, 0.0, 0, 0, 0.0f32);
    let steps = 60 * 60;
    for step in 0..steps {
        scene.spiders.step(&mut scene.world, None, &rules, DT);
        scene.world.step(DT);
        let stance = scene.at();
        let (threads, all, off) = feet(&scene, Vec3::ZERO, Vec3::Z);
        if step % 120 == 0 {
            println!(
                "{:3} {stance:.2?} {threads} of {all} on threads, {off:.2}",
                step / 60
            );
        }
        falls += i32::from(stance.is_falling);
        walked += scene.spiders.all[0].gait.pace() * DT;
        on_web += usize::from(threads > 2);
        held += all;
        sags = sags.max(off);
        assert!(!stance.is_limp && scene.off() < 0.5, "{stance:?}");
    }
    let held = held as f32 / steps as f32;
    println!("falls {falls} walked {walked} on the web {on_web} feet {held} sags {sags}");
    assert!(falls < 60 && walked > 30.0, "{falls} {walked}");
    assert!(on_web * 2 > steps && held > 4.0, "{on_web} {held}");
    assert!((0.2..4.0).contains(&sags), "{sags}");
    // It bears her.
    assert_eq!(scene.world.strings[0].count(), was);
}

/// A web like a net of 1 m, upright in front of her and 12 m wide and high, between two pillars.
fn net() -> Scene {
    let pillar = Vec3::new(1.0, 14.0, 1.0);
    let at = |x: f32| (Vec3::new(x, 7.0, 7.0), pillar);
    let mut scene = Scene::new(&[at(-6.5), at(6.5)]);
    let mut ends = Vec::new();
    let place = |x: i32, y: i32| STARTS + Vec3::new(x as f32, y as f32 + 0.5, 7.0);
    for y in 0..=12 {
        ends.extend((-6..6).map(|x| [place(x, y), place(x + 1, y)]));
        if y < 12 {
            ends.extend((-5..=5).map(|x| [place(x, y), place(x, y + 1)]));
        }
    }
    let silk = Silk {
        stiffness: 5000.0,
        thickness: 0.09,
        slack: -0.3,
        ..Silk::default()
    };
    scene.world.add_strings(&Plan::new(&ends, silk), 0);
    scene
}

#[test]
fn she_climbs_from_the_ground_onto_a_web_and_falls_when_it_is_cut() {
    let mut scene = net();
    let mut highest = 0.0f32;
    for step in 0..60 * 12 {
        scene.step();
        let stance = scene.at();
        if step % 60 == 0 {
            let (threads, all, off) = feet(&scene, STARTS + Vec3::Z * 7.0, Vec3::Z);
            println!("{:3} {stance:.2?} {threads} of {all}, {off:.2}", step / 60);
        }
        highest = highest.max(stance.at.y);
        // She doesn't get through to the other side of it.
        assert!(stance.at.z < STARTS.z + 7.5, "{stance:?}");
    }
    assert!(highest > 4.0 && scene.at().up.z < -0.7, "{highest}");
    // All of it is gone at once.
    let all = (Vec3::splat(-50.0), Vec3::splat(50.0));
    assert!(scene.world.strings[0].cut(all, |_, _| -1.0));
    let mut fell = 0;
    // She may land on her back, and then it takes a while.
    for _ in 0..60 * 14 {
        scene.step();
        fell += i32::from(scene.at().is_falling);
    }
    let stance = scene.at();
    println!("fell for {fell}, {stance:?}");
    assert!(
        fell > 20 && !stance.is_falling && stance.at.y < 3.0,
        "{stance:?}"
    );
}
