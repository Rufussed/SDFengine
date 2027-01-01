use super::*;
use crate::{
    level::Level,
    rapier::lab::Lab,
    saber::{Blade, Slash},
};
use glam::Vec2;

const DT: f32 = 1.0 / 60.0;

/// The player of the gingerbread scene, 2.5 m in front of its middle.
fn gingerbread() -> (World, JellyMan, Lab) {
    let level = include_bytes!("../../../tests/data/gingerbread.glb");
    let mut world = World::from_level(&mut Level::from_glb(level).unwrap());
    world.use_rapier();
    let id = world.elastics[0].id;
    let (man, feet) = JellyMan::with_bones(&mut world, id, 0.03).unwrap();
    assert!(feet.distance(Vec3::Z * 2.5) < 0.01, "{feet}");
    let mut lab = Lab {
        soft_body: Some(id),
        ..Lab::default()
    };
    lab.add_walker(&mut world, feet);
    (world, man, lab)
}

/// One step of somebody who faces +z, with their arms down.
fn step(world: &mut World, man: &JellyMan, lab: &mut Lab, go: Vec2, jumps: bool) -> Joints {
    lab.walk(world, go, jumps, DT);
    let stance = lab.stance().unwrap();
    let feet = stance.at - Vec3::Y;
    let arms = [-0.3, 0.3].map(|x| [1.55, 1.25, 0.95].map(|y| feet + Vec3::new(x, y, 0.0)));
    let joints = Joints::of_walker(&stance, 0.0, arms);
    man.follow(world, &joints);
    world.step(DT);
    joints
}

#[test]
fn the_bones_fit_the_model() {
    let (world, man, _) = gingerbread();
    let elastic = world.elastic(man.id).unwrap();
    for bone in 0..COUNT {
        assert!(elastic.bone_left(bone) > 0.99, "bone {bone}");
    }
    assert!(man.can_walk(&world));
}

#[test]
fn he_goes_where_his_bones_go_and_wobbles_around_them() {
    let (mut world, man, mut lab) = gingerbread();
    let feet = Vec3::Z * 2.5;
    // The middle of a bone, and the skin far from it, both in the head.
    let spots = [Vec3::new(0.0, 1.78, 0.0), Vec3::new(0.22, 1.8, 0.0)];
    let spots = spots.map(|p| world.elastic(man.id).unwrap().at_rest(feet + p));
    for (speed, jumps) in [
        (0.0, false),
        (0.0, false),
        (1.0, false),
        (2.0, false),
        (0.0, true),
    ] {
        let mut boxes = [(Vec3::INFINITY, Vec3::NEG_INFINITY); 2];
        let mut joints = None;
        for frame in 0..120 {
            let go = Vec2::Y * speed;
            let now = step(&mut world, &man, &mut lab, go, jumps && frame == 10);
            let (at, turn) = now.head;
            let elastic = world.elastic(man.id).unwrap();
            for (spot, (lo, hi)) in spots.iter().zip(&mut boxes) {
                let p = turn.inverse() * (elastic.carried(*spot, 1.0).unwrap().0 - at);
                (*lo, *hi) = (lo.min(p), hi.max(p));
            }
            joints = Some(now);
        }
        let [skull, cheek] = boxes.map(|(lo, hi)| lo.distance(hi));
        println!("{speed} {jumps}: the skull moves by {skull}, a cheek by {cheek}");
        assert!(skull < 0.02, "{skull}");
        if speed > 0.0 || jumps {
            assert!((0.05..0.4).contains(&cheek), "{cheek}");
        }
        let chest = joints.unwrap().chest.0;
        let middle = world.elastic(man.id).unwrap().centre();
        assert!(chest.distance(middle) < 0.6, "{chest} {middle}");
    }
    assert!(lab.stance().unwrap().at.z > 12.0);
    assert_eq!(world.elastics.len(), 2, "nothing tore off");
}

/// Cuts from the right to the left, at this height.
fn slice(world: &mut World, from: Vec3, to: Vec3) {
    let blade = |hilt: Vec3| Blade {
        hilt,
        dir: Vec3::NEG_Z,
        length: 2.0,
        thickness: 0.05,
        in_limbs: 0.05,
    };
    let feet = Vec3::new(0.0, 0.0, 3.5);
    assert!(world.slash(&Slash {
        from: blade(feet + from),
        to: blade(feet + to),
    }));
}

#[test]
fn a_hand_that_is_cut_off_goes_limp_and_he_walks_on() {
    let (mut world, man, mut lab) = gingerbread();
    for _ in 0..30 {
        step(&mut world, &man, &mut lab, Vec2::ZERO, false);
    }
    slice(
        &mut world,
        Vec3::new(-0.8, 1.15, 0.0),
        Vec3::new(-0.27, 1.15, 0.0),
    );
    for _ in 0..120 {
        step(&mut world, &man, &mut lab, Vec2::ZERO, false);
    }
    let loose: Vec<_> = (world.elastics.iter())
        .filter(|e| !e.has_bones() && e.centre().z > 1.0)
        .collect();
    assert_eq!(loose.len(), 1);
    assert!(loose[0].bounds().1.y < 0.5, "it lies on the ground");
    assert!(man.can_walk(&world));
}

#[test]
fn without_a_leg_he_falls_and_lies_there() {
    let (mut world, man, mut lab) = gingerbread();
    for _ in 0..30 {
        step(&mut world, &man, &mut lab, Vec2::ZERO, false);
    }
    slice(
        &mut world,
        Vec3::new(-0.6, 0.6, 0.0),
        Vec3::new(0.0, 0.6, 0.0),
    );
    world.step(DT);
    assert!(!man.can_walk(&world));
    man.go_limp(&mut world);
    lab.remove_walker(&mut world);
    for _ in 0..300 {
        world.step(DT);
    }
    let body = world.elastic(man.id).unwrap();
    assert!(body.bounds().1.y < 1.0, "{:?}", body.bounds());
}
