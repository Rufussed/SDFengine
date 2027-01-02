//! How the player crouches: how low, how they shuffle about, and where they fit through.

use crate::{
    lab::{Lab, WALK_SPEED},
    strides::{self, Style},
    testing::box_triangles,
};
use glam::{Vec2, Vec3};
use sdfengine_core::{physics::World, solid::Solid};

const DT: f32 = 1.0 / 60.0;

fn run(world: &mut World, lab: &mut Lab, go: Vec2, seconds: f32) {
    for _ in 0..(seconds / DT) as usize {
        lab.walk(world, go, false, DT);
        world.step(DT);
    }
}

/// A block that stays where it is.
fn block(at: Vec3, size: Vec3) -> Solid {
    Solid::from_triangles(&box_triangles(at - size * 0.5, at + size * 0.5)).unwrap()
}

/// Somebody who faces -z, and such a block.
fn with_block(at: Vec3, size: Vec3) -> (World, Lab) {
    let mut world = World::default();
    world.solids.push(block(at, size));
    world.step(DT);
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::ZERO);
    run(&mut world, &mut lab, Vec2::ZERO, 0.5);
    (world, lab)
}

#[test]
fn whoever_crouches_shuffles_at_a_third_of_the_speed_and_no_foot_passes_the_other() {
    let third = Style::default().pace(WALK_SPEED) / 3.0;
    for go in [
        Vec2::NEG_Y,
        Vec2::Y,
        Vec2::X,
        Vec2::NEG_X,
        Vec2::ONE.normalize(),
        // Shift changes nothing.
        Vec2::NEG_Y * 2.0,
    ] {
        let (mut world, mut lab) = with_block(Vec3::new(0.0, 1.0, 50.0), Vec3::ONE);
        let upright = lab.stance().unwrap().at.y;
        lab.crouch(true);
        run(&mut world, &mut lab, Vec2::ZERO, 1.0);
        let low = lab.stance().unwrap();
        assert!((upright - low.at.y - 0.42).abs() < 0.03, "{}", low.at);
        assert!(low.ducked == 1.0 && low.legs.iter().all(|leg| leg.stands));

        run(&mut world, &mut lab, go, 1.0);
        let from = lab.stance().unwrap();
        let (mut landed, mut lifted) = (0, 0.0_f32);
        for _ in 0..180 {
            run(&mut world, &mut lab, go, 1.01 * DT);
            let now = lab.stance().unwrap();
            assert!(
                now.grounded && (now.at.y - low.at.y).abs() < 0.06,
                "{}",
                now.at
            );
            assert!((now.hips - from.hips).abs() < 0.01, "the hips turn");
            let [right, left] = now.legs.map(|leg| leg.ankle);
            let gap = left - right;
            // They face -z, so their left is at -x, and that foot is ahead.
            assert!(gap.x < -0.1 && gap.z < 0.03, "{go}: {gap}");
            landed += now.legs.iter().filter(|leg| leg.landed).count();
            lifted = lifted.max(left.y.max(right.y) - strides::ANKLE);
        }
        let way = lab.stance().unwrap().at - from.at;
        let speed = way.length() / 3.0;
        println!("{go}: {speed:.2} m/s, {landed} steps, lifted {lifted:.2} m");
        assert!(
            (speed / third - 1.0).abs() < 0.1,
            "{go}: {speed} and not {third}"
        );
        assert!(Vec2::new(way.x, way.z).normalize().dot(go.normalize()) > 0.99);
        // Small ones.
        assert!(way.length() / (landed as f32) < 0.4 && lifted < 0.2);

        lab.crouch(false);
        run(&mut world, &mut lab, Vec2::ZERO, 1.5);
        assert!((lab.stance().unwrap().at.y - upright).abs() < 0.03);
    }
}

#[test]
fn crouching_gets_them_under_a_low_ceiling_where_they_stay_down() {
    // Its lower side is at 1.7 m.
    let ceiling = || with_block(Vec3::new(0.0, 2.2, -4.0), Vec3::new(8.0, 1.0, 4.0));
    let (mut world, mut lab) = ceiling();
    run(&mut world, &mut lab, Vec2::NEG_Y, 3.0);
    let at = lab.stance().unwrap().at;
    assert!(at.z > -2.0, "upright, they don't fit: {at}");

    let (mut world, mut lab) = ceiling();
    lab.crouch(true);
    run(&mut world, &mut lab, Vec2::NEG_Y, 2.2);
    let at = lab.stance().unwrap().at;
    assert!((-5.0..-3.0).contains(&at.z), "{at}");
    lab.crouch(false);
    run(&mut world, &mut lab, Vec2::ZERO, 1.0);
    let stance = lab.stance().unwrap();
    assert!(stance.ducked == 1.0 && stance.at.y < 0.65, "{}", stance.at);
    // Up again on the far side.
    run(&mut world, &mut lab, Vec2::NEG_Y, 4.0);
    let stance = lab.stance().unwrap();
    assert!(stance.at.z < -7.0 && stance.ducked == 0.0, "{}", stance.at);
}

#[test]
fn they_climb_stairs_and_jump_while_they_crouch() {
    let mut world = World::default();
    for n in 1..=8 {
        let size = Vec3::new(4.0, 0.2 * n as f32, 0.3 + if n == 8 { 4.0 } else { 0.0 });
        let at = Vec3::new(
            0.0,
            0.5 * size.y,
            -1.0 - 0.3 * n as f32 - 0.5 * (size.z - 0.3),
        );
        world.solids.push(block(at, size));
    }
    world.step(DT);
    let mut lab = Lab::default();
    lab.add_walker(&mut world, Vec3::ZERO);
    lab.crouch(true);
    run(&mut world, &mut lab, Vec2::NEG_Y, 4.5);
    run(&mut world, &mut lab, Vec2::ZERO, 0.7);
    let at = lab.stance().unwrap().at;
    assert!((at.y - 1.6 - 0.58).abs() < 0.05, "{at}");

    lab.walk(&mut world, Vec2::ZERO, true, DT);
    run(&mut world, &mut lab, Vec2::ZERO, 0.5);
    assert!(lab.stance().unwrap().at.y > at.y + 1.5);
    run(&mut world, &mut lab, Vec2::ZERO, 2.0);
    let stance = lab.stance().unwrap();
    assert!(
        stance.upright && stance.at.distance(at) < 0.15,
        "{}",
        stance.at
    );
}

#[test]
fn a_jump_dips_first_for_as_long_as_the_setting_says_and_then_goes_as_high_as_ever() {
    for dips_for in [0.0, 0.12, 0.4] {
        let (mut world, mut lab) = with_block(Vec3::new(0.0, 1.0, 50.0), Vec3::ONE);
        lab.abilities.dips_for = dips_for;
        let upright = lab.stance().unwrap().at.y;
        let (mut lowest, mut highest, mut left, mut stretched) = (upright, upright, None, 0.0_f32);
        for step in 0..150 {
            lab.walk(&mut world, Vec2::ZERO, step == 0, DT);
            world.step(DT);
            let now = lab.stance().unwrap();
            (lowest, highest) = (lowest.min(now.at.y), highest.max(now.at.y));
            if left.is_none() && now.released > 0.0 {
                left = Some(step as f32 * DT);
            }
            if now.released > 0.0 {
                let leg = now.legs[0];
                stretched = stretched.max(leg.hip.distance(leg.ankle));
            }
        }
        let left = left.unwrap();
        println!("{dips_for}: left after {left:.2} s, {lowest:.2} to {highest:.2}");
        assert!((left - dips_for).abs() < 1.5 * DT, "{left}");
        let dip = upright - lowest;
        assert!(dips_for == 0.0 || (0.2..0.35).contains(&dip), "{dip}");
        assert!((highest - upright - lab.abilities.jump).abs() < 0.1);
        assert!(stretched > 0.88, "{stretched}");
        let now = lab.stance().unwrap();
        assert!(now.grounded && now.coiled == 0.0 && (now.at.y - upright).abs() < 0.03);
    }
}
