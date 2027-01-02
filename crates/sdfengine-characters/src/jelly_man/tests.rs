use super::*;
use crate::lab::Lab;
use glam::Vec2;
use sdfengine_core::{
    elastic::Elasticity,
    level::Level,
    saber::{Blade, Slash},
    solid::Solid,
};

const DT: f32 = 1.0 / 60.0;

/// The player of the gingerbread scene, 2.5 m in front of its middle.
fn gingerbread() -> (World, JellyMan, Lab) {
    let level = include_bytes!("../../../sdfengine-core/tests/data/gingerbread.glb");
    let mut world = World::from_level(&mut Level::from_glb(level).unwrap());
    let id = world.elastics[0].id;
    let man = JellyMan::with_bones(&mut world, id, 0.03).unwrap();
    let feet = man.stood.at;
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
    let joints = Joints::of_walker(&man.build, &stance, 0.0, arms);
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

/// The level with two humanoids from DungeonBuilder that its test writes. The second one is turned to the left, by a quarter,
/// and 1.2 times as big.
fn from_blender() -> (World, Vec<sdfengine_core::rig::Creature>) {
    let file = include_bytes!("../../../sdfengine-core/tests/data/humanoids.glb");
    let mut level = Level::from_glb_with(file, 1.0, crate::CREATURES).unwrap();
    let creatures = std::mem::take(&mut level.creatures);
    (World::from_level(&mut level), creatures)
}

/// Puts the bones of an armature into its body.
fn wake(world: &mut World, one: &sdfengine_core::rig::Creature) -> Result<JellyMan, String> {
    let tower = one.carvables[0] as u32;
    let id = world.elastics.iter().find(|e| e.tower == tower).unwrap().id;
    JellyMan::with_armature(world, id, 0.03, &one.joints)
}

#[test]
fn the_armature_from_blender_is_the_usual_build() {
    let (mut world, creatures) = from_blender();
    assert_eq!(creatures.len(), 2);
    for (one, at, faces, size) in [
        (&creatures[0], Vec3::new(0.0, 0.0, 2.0), 0.0, 1.0),
        (&creatures[1], Vec3::new(3.0, 0.0, -1.0), PI / 2.0, 1.2),
    ] {
        assert_eq!((one.kind, one.joints.len()), (KIND, 16));
        let man = wake(&mut world, one).unwrap();
        assert!(man.stood.at.distance(at) < 0.01, "{:?}", man.stood);
        assert!((man.stood.faces - faces).abs() < 1e-3, "{:?}", man.stood);
        let joints = |build: &Build| {
            let limbs = build.arms.iter().chain(&build.legs).flatten().copied();
            let torso = [build.hips, build.chest, build.neck];
            torso.into_iter().chain(limbs).collect::<Vec<_>>()
        };
        for (p, usual) in joints(&man.build).iter().zip(joints(&Build::default())) {
            assert!(p.distance(usual * size) < 0.01, "{p} {usual}");
        }
        assert!(man.can_walk(&world));
    }
}

#[test]
fn a_bigger_one_who_faced_elsewhere_walks_on_soles_that_touch_the_ground() {
    let (mut world, creatures) = from_blender();
    let man = wake(&mut world, &creatures[1]).unwrap();
    let mut lab = Lab {
        soft_body: Some(man.id),
        ..Lab::default()
    };
    lab.add_walker(&mut world, man.stood.at);
    for (speed, frames) in [(0.0, 90), (0.5, 180), (2.0, 120)] {
        let mut lowest = f32::INFINITY;
        for _ in 0..frames {
            let joints = step(&mut world, &man, &mut lab, Vec2::Y * speed, false);
            let feet = lab.stance().unwrap().at - Vec3::Y;
            for [hip, knee, ankle] in joints.legs {
                lowest = lowest.min(ankle.y - feet.y);
                let [thigh, shin] = Build::lengths([hip, knee, ankle]);
                assert!((thigh - 0.6).abs() < 1e-3 && (shin - 0.504).abs() < 1e-3);
            }
        }
        // His ankles are 1.2 times as high as usual above his soles.
        assert!((0.09..0.18).contains(&lowest), "{speed}: {lowest}");
        let (lo, hi) = world.elastic(man.id).unwrap().skin_bounds();
        let floor = lab.stance().unwrap().at.y - 1.0;
        println!("{speed}: {lo} {hi} {floor}");
        assert!(hi.y - floor > 2.2, "{hi}");
    }
    assert!(man.can_walk(&world) && world.elastics.len() == 2);
}

#[test]
fn an_armature_that_does_not_fit_says_why() {
    let (mut world, mut creatures) = from_blender();
    let one = &mut creatures[0];
    one.joints.retain(|(name, _)| name != "LeftLeg");
    let problem = wake(&mut world, one).err().unwrap();
    assert_eq!(problem, "has no bones called LeftLeg");
    let (mut world, mut creatures) = from_blender();
    let one = &mut creatures[0];
    for (name, at) in &mut one.joints {
        // As in Mixamo, and far out.
        name.insert_str(0, "mixamorig:");
        if name.ends_with("Head") {
            at.y += 2.0;
        }
    }
    let problem = wake(&mut world, one).err().unwrap();
    assert_eq!(problem, "has bones outside of it: Head");
}

#[test]
fn a_body_that_is_bound_to_the_bones_is_where_they_are() {
    // Bound with Armature Deform, turned and moved: the file then has the corners of the mesh somewhere else.
    let file = include_bytes!("../../../sdfengine-core/tests/data/humanoid-bound.glb");
    let mut level = Level::from_glb_with(file, 1.0, crate::CREATURES).unwrap();
    let creatures = std::mem::take(&mut level.creatures);
    let mut world = World::from_level(&mut level);
    let man = wake(&mut world, &creatures[0]).unwrap();
    assert!(man.stood.at.distance(Vec3::X * 5.0) < 0.01);
    assert!((man.stood.faces - 1.0).abs() < 1e-3 && man.can_walk(&world));
}

#[test]
fn the_usual_figure_can_be_of_jelly_wherever_it_stands() {
    let mut world = World::default();
    let (feet, faces) = (Vec3::new(3.0, 0.0, -2.0), 0.7);
    let jelly = Elasticity {
        stiffness: 30.0,
        // Of less, their toes and fingers come off when they run.
        tears_at: 4.4,
        ..Elasticity::default()
    };
    let man = JellyMan::of_figure(&mut world, feet, faces, jelly, 0.4, 7).unwrap();
    for bone in 0..COUNT {
        let left = world.elastic(man.id).unwrap().bone_left(bone);
        assert!(left > 0.95, "{}: {left}", NAMES[bone]);
    }
    let mut lab = Lab {
        soft_body: Some(man.id),
        ..Lab::default()
    };
    lab.add_walker(&mut world, feet);
    for n in 0..480 {
        let go = Vec2::Y * (n / 120) as f32 * 0.7;
        step(&mut world, &man, &mut lab, go, n % 100 == 99);
    }
    assert!(man.can_walk(&world));
    assert_eq!(world.elastics.len(), 1, "nothing tore off");
    let (lo, hi) = world.elastic(man.id).unwrap().skin_bounds();
    let stance = lab.stance().unwrap();
    let height = hi.y - lo.y;
    assert!((1.6..2.2).contains(&height), "{height}");
    let middle = (lo + hi) * 0.5;
    let off = (middle - stance.at).with_y(0.0).length();
    assert!(off < 0.35, "{off}");
    assert!(stance.at.distance(feet) > 5.0);
}

#[test]
fn somebody_who_turns_to_jelly_with_their_soles_in_the_floor_can_walk_off() {
    let mut world = World::default();
    // A floor whose top is 4 cm up, as a pyramid that hangs from it.
    let [a, b, c] =
        [(-30.0, -30.0), (0.0, 30.0), (30.0, -30.0)].map(|(x, z)| Vec3::new(x, 0.04, z));
    let low = Vec3::new(0.0, -20.0, -10.0);
    let floor = [[a, b, c], [b, a, low], [c, b, low], [a, c, low]];
    world.solids = vec![Solid::from_triangles(&floor).unwrap()];
    let jelly = Elasticity {
        tears_at: 4.4,
        ..Elasticity::default()
    };
    let man = JellyMan::of_figure(&mut world, Vec3::ZERO, 0.0, jelly, 1.0, 7).unwrap();
    let mut lab = Lab {
        soft_body: Some(man.id),
        ..Lab::default()
    };
    lab.add_walker(&mut world, Vec3::Y * 0.04);
    for _ in 0..120 {
        step(&mut world, &man, &mut lab, Vec2::Y, false);
    }
    for bone in FEET {
        assert_eq!(world.elastic(man.id).unwrap().bone_left(bone), 1.0);
    }
    assert!(world.effects.is_empty(), "nothing tore off");
}
