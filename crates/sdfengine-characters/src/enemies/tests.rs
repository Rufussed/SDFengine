use super::*;
use crate::{
    ragdoll::{Build, DOLL, FORE_ARMS},
    strides::Style,
};
use sdfengine_core::{
    bullets::Hole,
    piece::Piece,
    saber::{Blade, Slash},
};

const DT: f32 = 1.0 / 60.0;
const PLAYER: Option<Vec3> = Some(Vec3::new(0.0, 1.0, 10.0));

const RULES: EnemyRules = EnemyRules {
    flee_distance: 30.0,
    run_factor: 1.5,
    walk_speed: lab::WALK_SPEED,
    lie_for: 3.0,
    look_every: 6.0,
    look_for: 1.2,
    cornered_for: 4.0,
    jump_chance: 0.0,
    jump: 2.0,
    dash_for: 2.0,
    kneel_for: 5.0,
    sway: 0.2,
    lame_for: 10.0,
    dead_for: 30.0,
};

struct Scene {
    world: World,
    enemies: Enemies,
    rules: EnemyRules,
}

impl Scene {
    /// A ragdoll that is thrown into the middle, 10 m in front of the player.
    fn new(turn: Quat) -> Self {
        Self::with_height(turn, 2.0)
    }

    fn with_height(turn: Quat, height: f32) -> Self {
        let mut world = World::default();
        let build = Build {
            height,
            ..Build::default()
        };
        let velocity = Vec3::new(1.0, 0.0, -2.0);
        world.add_doll_of(build, Vec3::Y * 1.5, turn, DOLL, velocity);
        let (enemies, rules) = (Enemies::default(), RULES);
        Self {
            world,
            enemies,
            rules,
        }
    }

    fn wall(&mut self, at: Vec3, size: Vec3) {
        (self.world).place(Piece::cuboid(size), at, Quat::IDENTITY, true);
    }

    fn run(&mut self, threat: Option<Vec3>, seconds: f32) {
        for _ in 0..(seconds / DT).round() as usize {
            (self.enemies).step(&mut self.world, threat.as_slice(), &self.rules, DT);
            self.world.step(DT);
        }
    }

    fn up(&self) -> usize {
        self.enemies.count().up
    }

    fn limb(&self, limb: usize) -> &Body {
        let is_it = |b: &&Body| {
            self.world
                .members
                .get(&b.id)
                .is_some_and(|p| p.part == limb)
        };
        self.world.bodies.iter().find(is_it).unwrap()
    }

    /// Whether the head is above the belly and that above the ground, as in somebody who stands.
    fn stands(&self) -> bool {
        let (head, belly) = (self.limb(HEAD).position, self.limb(HIPS).position);
        head.y - belly.y > 0.6 && (0.8..1.3).contains(&belly.y)
    }
}

#[test]
fn it_gets_up_and_runs_until_it_is_far_enough_away() {
    for turn in [
        Quat::IDENTITY,
        Quat::from_rotation_x(1.4),
        Quat::from_rotation_x(-1.4),
        Quat::from_rotation_z(1.5),
    ] {
        let mut scene = Scene::new(turn);
        // It needs about half a second to fall.
        scene.run(PLAYER, 3.0);
        assert_eq!(scene.up(), 0);
        scene.run(PLAYER, 1.8);
        assert_eq!(scene.up(), 1, "gets up");
        assert!(scene.stands(), "{:?}", scene.limb(HEAD).position);
        let from = scene.limb(SPINE2).position;
        let mut speed = 0.0;
        for n in 0..180 {
            scene.run(PLAYER, DT);
            assert_eq!(scene.up(), 1, "stays up");
            let (head, belly) = (scene.limb(HEAD).position, scene.limb(HIPS).position);
            assert!(scene.stands(), "{head} {belly}");
            // Once it is under way, and before it is far enough.
            if (30..130).contains(&n) {
                speed += scene.limb(HIPS).velocity.with_y(0.0).length() / 100.0;
            }
        }
        // Its feet are not fast enough for more.
        let wanted = Style::default().pace(1.5 * lab::WALK_SPEED);
        assert!((speed - wanted).abs() < 1.0, "{speed} and not {wanted} m/s");
        scene.run(PLAYER, 2.0);
        let at = scene.limb(SPINE2).position;
        let distance = at.distance(PLAYER.unwrap());
        assert!((29.0..31.0).contains(&distance), "{distance} m away");
        // Straight away from the player.
        let way = (from - PLAYER.unwrap()).with_y(0.0).normalize();
        assert!(way.dot((at - from).with_y(0.0).normalize()) > 0.99);
        assert!(scene.stands());
        assert!(scene.world.bodies.iter().all(|b| b.asleep), "stands still");
        // Until the player follows.
        scene.run(Some(at + Vec3::Z * 15.0), 3.0);
        assert!(scene.limb(SPINE2).position.distance(at) > 10.0);
    }
}

#[test]
fn it_can_be_cornered() {
    let mut scene = Scene::new(Quat::IDENTITY);
    // A room that is open towards the player.
    scene.wall(Vec3::new(0.0, 2.0, -8.0), Vec3::new(16.0, 4.0, 2.0));
    scene.wall(Vec3::new(-7.0, 2.0, 0.0), Vec3::new(2.0, 4.0, 14.0));
    scene.wall(Vec3::new(7.0, 2.0, 0.0), Vec3::new(2.0, 4.0, 14.0));
    for _ in 0..600 {
        scene.run(PLAYER, DT);
        for body in scene.world.bodies.iter().filter(|b| b.is_limb()) {
            let at = body.position;
            assert!(at.x.abs() < 6.0 && at.z > -7.0, "in a wall at {at}");
        }
    }
    assert_eq!(scene.up(), 1);
    assert!(scene.stands());
    assert!(scene.limb(HIPS).position.z < -6.0);
}

/// Cuts through the middle of a limb, at a right angle to it.
fn cut(scene: &mut Scene, limb: usize) {
    let body = scene.limb(limb);
    let (at, along) = (body.position, body.rotation * Vec3::Y);
    // Away from the middle, so that nothing else is cut with an arm.
    let out = at - scene.limb(SPINE2).position;
    let out = out.with_y(0.0).reject_from(along);
    let (side, from) = if limb == FORE_ARMS[0] {
        (out.normalize(), 0.1)
    } else {
        (along.any_orthonormal_vector(), 1.0)
    };
    let way = along.cross(side);
    let blade = |n: f32| Blade {
        hilt: at + way * n * 0.02 - side * from,
        dir: side,
        length: 2.0,
        thickness: 0.1,
        in_limbs: 0.05,
    };
    for n in -20..20 {
        let (from, to) = (blade(n as f32), blade(n as f32 + 1.0));
        scene.world.slash(&Slash { from, to });
    }
}

#[test]
fn a_cut_through_a_joint_takes_the_limb_off() {
    for joint in &crate::ragdoll::JOINTS {
        let mut world = World::default();
        world.add_doll(Vec3::ZERO, Quat::IDENTITY, DOLL, Vec3::ZERO);
        let at = Vec3::from_array(joint.at);
        // Along the limbs that meet there, which is across the blade.
        let [one, two] = joint.limbs.map(|n| LIMBS[n].at);
        let is_level = (one - two).x.abs() > (one - two).y.abs();
        let side = if is_level { Vec3::Y } else { Vec3::X };
        let blade = |n: f32| Blade {
            hilt: at + side * n * 0.02 + Vec3::Z,
            dir: Vec3::NEG_Z,
            length: 2.0,
            thickness: 0.05,
            in_limbs: 0.05,
        };
        let before = world.links.len();
        for n in -12..12 {
            let (from, to) = (blade(n as f32), blade(n as f32 + 1.0));
            world.slash(&Slash { from, to });
        }
        assert!(world.links.len() < before, "{:?}", joint.limbs);
    }
}

/// Fires the autoRifle at this point.
fn shoot(scene: &mut Scene, at: Vec3) {
    let from = at + Vec3::Z * 3.0;
    let mut bullet = (scene.world).launch_bullet(from, Vec3::NEG_Z, 6.0, Hole::default());
    while !bullet.finished() {
        scene.world.advance_bullet(&mut bullet, 1.0);
    }
}

#[test]
fn a_hole_in_the_chest_takes_nothing_off() {
    let mut scene = standing();
    let before = scene.world.links.len();
    let at = scene.limb(SPINE2).position;
    shoot(&mut scene, at);
    assert!(scene.limb(SPINE2).version > 0);
    assert_eq!(scene.world.links.len(), before);
}

/// One that stands and waits.
fn standing() -> Scene {
    let mut scene = Scene::new(Quat::IDENTITY);
    scene.run(None, 5.5);
    assert!(scene.up() == 1 && scene.stands());
    scene
}

#[test]
fn it_runs_without_an_arm() {
    let mut scene = standing();
    cut(&mut scene, FORE_ARMS[0]);
    scene.run(PLAYER, 6.0);
    assert!(scene.up() == 1 && scene.stands());
    assert!(scene.limb(SPINE2).position.distance(PLAYER.unwrap()) > 25.0);
}

#[test]
fn it_dies_ten_seconds_after_it_lost_a_leg() {
    for limb in [LEGS[0], UP_LEGS[1]] {
        let mut scene = standing();
        cut(&mut scene, limb);
        scene.run(PLAYER, 9.8);
        assert_eq!(scene.enemies.count().lame, 1);
        assert!(scene.limb(SPINE2).position.y < 0.5, "it fell over");
        scene.run(PLAYER, 0.4);
        assert_eq!(scene.enemies.count().dead, 1);
    }
}

#[test]
fn a_cut_in_the_head_or_chest_brings_it_to_its_knees_and_then_it_dies() {
    // A small hole is enough, and so is no head at all.
    for (limb, all) in [(HEAD, true), (HEAD, false), (SPINE2, false)] {
        let mut scene = standing();
        if all {
            cut(&mut scene, limb);
        } else {
            let at = scene.limb(limb).position;
            shoot(&mut scene, at);
        }
        scene.run(PLAYER, 1.0);
        let at = scene.limb(SPINE2).position;
        let (mut least, mut most) = (at, at);
        for _ in 0..210 {
            scene.run(PLAYER, DT);
            assert_eq!(scene.enemies.count().kneeling, 1);
            let (chest, belly) = (scene.limb(SPINE2).position, scene.limb(HIPS).position);
            assert!((0.45..0.8).contains(&belly.y), "on its knees: {belly}");
            assert!(chest.y > belly.y + 0.2, "upright");
            (least, most) = (least.min(chest), most.max(chest));
        }
        assert!((most - least).with_y(0.0).length() > 0.05, "it sways");
        scene.run(PLAYER, 0.7);
        assert_eq!(scene.enemies.count().dead, 1);
        scene.run(PLAYER, 3.0);
        assert!(scene.limb(SPINE2).position.y < 0.5, "it drops");
    }
}

#[test]
fn the_dead_fade_with_all_that_was_cut_off_them() {
    let mut scene = standing();
    scene.rules.dead_for = 4.0;
    (scene.world).add_doll(Vec3::new(20.0, 0.1, 0.0), Quat::IDENTITY, DOLL, Vec3::ZERO);
    cut(&mut scene, FORE_ARMS[0]);
    cut(&mut scene, HEAD);
    scene.run(None, 5.1 + 3.8);
    assert!(scene.world.bodies.iter().all(|b| !b.is_fading()));
    scene.run(None, 0.4 + scene.world.fade_rule.seconds);
    let left = scene.world.bodies.iter().filter(|b| b.is_limb()).count();
    assert_eq!(left, LIMBS.len(), "only the other one is left");
    assert_eq!(scene.enemies.count().dead, 0);
}

#[test]
fn giants_run_faster_and_jump_higher() {
    for height in [3.0, 5.0] {
        let size = height / 2.0;
        let mut scene = Scene::with_height(Quat::IDENTITY, height);
        scene.rules.flee_distance = 100.0;
        scene.run(PLAYER, 5.5);
        let mut speed = 0.0;
        for _ in 0..120 {
            scene.run(PLAYER, DT);
            assert_eq!(scene.up(), 1);
            let (head, belly) = (scene.limb(HEAD).position, scene.limb(HIPS).position);
            assert!(
                head.y > 0.8 * height && belly.y > 0.4 * height,
                "{head} {belly}"
            );
            speed += scene.limb(HIPS).velocity.with_y(0.0).length() / 120.0;
        }
        let wanted = Style::default().pace(1.5 * lab::WALK_SPEED) * size;
        assert!(
            (speed - wanted).abs() < size,
            "{speed} and not {wanted} m/s"
        );
    }

    // It tries to jump out of a dead end whose walls are too high.
    let mut scene = Scene::with_height(Quat::IDENTITY, 5.0);
    scene.wall(Vec3::new(0.0, 5.0, -8.0), Vec3::new(40.0, 10.0, 2.0));
    scene.wall(Vec3::new(-7.0, 5.0, 0.0), Vec3::new(2.0, 10.0, 14.0));
    scene.wall(Vec3::new(7.0, 5.0, 0.0), Vec3::new(2.0, 10.0, 14.0));
    scene.rules.jump_chance = 1.0;
    let mut highest = 0.0_f32;
    for _ in 0..720 {
        scene.run(PLAYER, DT);
        highest = highest.max(scene.limb(HIPS).position.y);
    }
    // Its belly is at 2.8 m, and it jumps 5 m.
    assert!((7.0..8.2).contains(&highest), "{highest}");
    assert_eq!(scene.up(), 1, "it lands on its feet");
}

/// A dead end that is 16 m wide, whose walls are this high.
fn dead_end(height: f32) -> Scene {
    let mut scene = Scene::new(Quat::IDENTITY);
    let middle = height / 2.0;
    scene.wall(Vec3::new(0.0, middle, -8.0), Vec3::new(16.0, height, 2.0));
    scene.wall(Vec3::new(-7.0, middle, 0.0), Vec3::new(2.0, height, 14.0));
    scene.wall(Vec3::new(7.0, middle, 0.0), Vec3::new(2.0, height, 14.0));
    scene
}

#[test]
fn a_cornered_one_dashes_off_and_comes_back() {
    let mut scene = dead_end(4.0);
    scene.run(PLAYER, 9.0);
    let corner = scene.limb(HIPS).position;
    let (mut furthest, mut runs) = (0.0_f32, 0.0);
    for _ in 0..360 {
        scene.run(PLAYER, DT);
        let speed = scene.limb(HIPS).velocity.with_y(0.0).length();
        runs += if speed > 3.0 { DT } else { 0.0 };
        furthest = furthest.max(scene.limb(HIPS).position.distance(corner));
    }
    assert!(furthest > 2.0 && runs > 0.3, "{furthest} m, {runs} s");
    assert!(scene.up() == 1 && scene.stands());
}

#[test]
fn a_cornered_one_jumps_over_a_wall_that_is_low_enough() {
    for (height, gets_away) in [(1.6, true), (4.0, false)] {
        let mut scene = dead_end(height);
        scene.rules.jump_chance = 1.0;
        scene.run(PLAYER, 8.0);
        assert!(scene.limb(HIPS).position.z > -7.0);
        let mut highest = 0.0_f32;
        // It is over the wall after 11.5 to 12 s, depending on how it lay at first.
        for _ in 0..300 {
            scene.run(PLAYER, DT);
            highest = highest.max(scene.limb(HIPS).position.y);
        }
        assert!(highest > 2.6, "{highest}");
        assert_eq!(scene.limb(HIPS).position.z < -9.0, gets_away);
        assert_eq!(scene.up(), 1, "it lands on its feet");
    }
}

#[test]
fn it_looks_back_every_six_seconds() {
    let mut scene = Scene::new(Quat::IDENTITY);
    scene.rules.flee_distance = 500.0;
    scene.run(PLAYER, 5.0);
    let (mut looks, mut looked) = (0, false);
    for _ in 0..(18.5 / DT) as usize {
        scene.run(PLAYER, DT);
        let sees = scene.limb(HEAD).rotation * Vec3::Z;
        let ahead = scene.limb(HIPS).velocity.normalize();
        let back = sees.dot(ahead) < 0.0;
        looks += usize::from(back && !looked);
        looked = back;
        assert!(scene.up() == 1 && scene.stands());
    }
    assert_eq!(looks, 3);
}

#[test]
fn a_heavy_blow_knocks_it_over_and_it_gets_up_again() {
    let mut scene = Scene::new(Quat::IDENTITY);
    scene.run(None, 5.5);
    assert!(scene.up() == 1 && scene.stands());
    let at = scene.limb(SPINE2).position;
    let from = at + Vec3::new(0.0, 0.3, 4.0);
    (scene.world).add_crate(from, Quat::IDENTITY, Vec3::ONE, Vec3::NEG_Z * 30.0);
    scene.run(None, 1.0);
    assert_eq!(scene.up(), 0);
    scene.run(None, 9.0);
    assert!(scene.up() == 1 && scene.stands());
}

#[test]
fn it_stays_down_under_something_heavy_and_falls_off_an_edge() {
    let mut scene = Scene::new(Quat::IDENTITY);
    scene.run(None, 2.0);
    let at = scene.limb(HIPS).position.with_y(0.0);
    // A low roof on two walls.
    scene.wall(at + Vec3::new(-3.0, 0.5, 0.0), Vec3::new(1.0, 1.0, 8.0));
    scene.wall(at + Vec3::new(3.0, 0.5, 0.0), Vec3::new(1.0, 1.0, 8.0));
    scene.wall(at + Vec3::new(0.0, 1.5, 0.0), Vec3::new(8.0, 1.0, 8.0));
    scene.run(PLAYER, 5.0);
    assert_eq!(scene.up(), 0);

    let mut scene = Scene::new(Quat::IDENTITY);
    scene.wall(Vec3::new(0.0, 5.0, 0.0), Vec3::new(8.0, 10.0, 8.0));
    for body in scene.world.bodies.iter_mut().filter(|b| b.is_limb()) {
        body.position.y += 10.0;
    }
    scene.run(PLAYER.map(|at| at + Vec3::Y * 10.0), 5.5);
    let fell = |scene: &Scene| scene.limb(HIPS).position.y < 9.0 && scene.up() == 0;
    let mut waited = 0;
    while !fell(&scene) {
        scene.run(PLAYER.map(|at| at + Vec3::Y * 10.0), DT);
        waited += 1;
        assert!(waited < 180, "falls off and tumbles");
    }
    scene.run(PLAYER, 7.0);
    assert!(scene.up() == 1 && scene.stands());
}

#[test]
fn a_crowd_in_a_corner_stays_on_its_feet() {
    let mut scene = Scene::new(Quat::IDENTITY);
    for n in 1..6 {
        let at = Vec3::new(n as f32 * 1.8 - 5.0, 0.5, 0.5 * n as f32);
        (scene.world).add_doll(at, Quat::from_rotation_y(n as f32), DOLL, Vec3::ZERO);
    }
    scene.wall(Vec3::new(0.0, 2.0, -8.0), Vec3::new(16.0, 4.0, 2.0));
    scene.wall(Vec3::new(-7.0, 2.0, 0.0), Vec3::new(2.0, 4.0, 14.0));
    let player = Some(Vec3::new(8.0, 1.0, 8.0));
    scene.run(player, 9.0);
    let mut fallen = 0;
    for _ in 0..300 {
        scene.run(player, DT);
        fallen += 6 - scene.up();
    }
    assert!(fallen < 300, "{fallen} of 1800");
}

#[test]
fn it_runs_up_stairs_on_its_feet() {
    let mut scene = Scene::new(Quat::IDENTITY);
    // Twenty stairs of 20 x 30 cm, away from the player.
    let ends = |n: usize| -5.0 - 0.3 * n as f32;
    for n in 0..20 {
        let back = if n == 19 { -60.0 } else { ends(n + 1) };
        let min = Vec3::new(-8.0, -1.0, back);
        let max = Vec3::new(8.0, 0.2 * (n + 1) as f32, ends(n));
        let triangles = crate::testing::box_triangles(min, max);
        let solid = sdfengine_core::solid::Solid::from_triangles(&triangles).unwrap();
        scene.world.solids.push(solid);
    }
    scene.run(PLAYER, 5.0);
    for _ in 0..240 {
        scene.run(PLAYER, DT);
        assert_eq!(scene.up(), 1, "stays up");
        let (head, belly) = (scene.limb(HEAD).position, scene.limb(HIPS).position);
        assert!(head.y - belly.y > 0.55, "{head} {belly}");
    }
    let belly = scene.limb(HIPS).position;
    assert!((4.8..5.3).contains(&belly.y) && belly.z < -12.0, "{belly}");
}
