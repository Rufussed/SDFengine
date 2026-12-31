use super::*;
use crate::{
    piece::Piece,
    props::DOLL,
    saber::{Blade, Slash},
    water_surface::Surface,
};

const DT: f32 = 1.0 / 60.0;

/// Somebody who stands still, as nothing moves the bodies here.
fn doll(world: &mut World) -> Vec<u32> {
    world.add_doll(Vec3::new(0.0, 0.02, 0.0), Quat::IDENTITY, DOLL, Vec3::ZERO)
}

/// Moves the blade from left to right at this height, ahead of `z`, as far as `to`.
fn cut(world: &mut World, blood: &mut Blood, height: f32, from: f32, to: f32) {
    let blade = |x: f32| Blade {
        hilt: Vec3::new(x, height, 1.0),
        dir: Vec3::NEG_Z,
        length: 2.0,
        thickness: 0.1,
        in_limbs: 0.05,
    };
    let steps = ((to - from) / 0.1).ceil() as usize;
    let at = |n: usize| blade(from + (to - from) * n as f32 / steps as f32);
    for n in 0..steps {
        world.slash(&Slash {
            from: at(n),
            to: at(n + 1),
        });
        blood.step(world, DT);
    }
}

fn wait(world: &mut World, blood: &mut Blood, seconds: f32) {
    for _ in 0..(seconds / DT) as usize {
        blood.step(world, DT);
    }
}

fn all_surfaces(blood: &mut Blood) -> Vec<Surface> {
    let mut known = HashMap::default();
    while !blood.film.is_done() {
        blood.film.rebuild(&blood.drops);
    }
    known.extend(blood.take_changes());
    known.into_values().collect()
}

#[test]
fn each_side_of_a_cut_gives_off_a_litre_and_a_half_in_15_seconds() {
    let mut world = World::default();
    doll(&mut world);
    let mut blood = Blood::default();
    // Through the left shin only, whose sides are at -0.19 and -0.05.
    cut(&mut world, &mut blood, 0.3, -0.5, 0.0);
    assert_eq!(world.bodies.len(), 14);
    assert_eq!(blood.wounds.all.len(), 2);
    wait(&mut world, &mut blood, 7.0);
    assert!((1.2..1.8).contains(&blood.litres()), "{}", blood.litres());
    wait(&mut world, &mut blood, 9.0);
    assert!((blood.litres() - 3.0).abs() < 0.02, "{}", blood.litres());
    wait(&mut world, &mut blood, 20.0);
    assert!((blood.litres() - 3.0).abs() < 0.02, "{}", blood.litres());
    let (count, awake) = blood.count();
    assert!(awake * 20 < count, "{awake} of {count} still move");
}

#[test]
fn nothing_bleeds_that_is_whole_or_no_ragdoll() {
    let mut world = World::default();
    doll(&mut world);
    world.add_crate(
        Vec3::new(2.0, 0.5, 0.0),
        Quat::IDENTITY,
        Vec3::ONE,
        Vec3::ZERO,
    );
    let mut blood = Blood::default();
    cut(&mut world, &mut blood, 0.5, 1.2, 3.0);
    wait(&mut world, &mut blood, 1.0);
    assert!(world.bodies.len() > 12);
    assert_eq!(blood.count().0, 0);
}

#[test]
fn a_litre_makes_a_flat_puddle_on_whatever_is_below() {
    let mut world = World::default();
    let table = Piece::cuboid(Vec3::new(4.0, 1.0, 4.0));
    world.place(table, Vec3::new(0.0, 0.5, 0.0), Quat::IDENTITY, true);
    let mut blood = Blood::default();
    for n in 0..500 {
        let at = Vec3::new(0.0, 1.3, 0.0) + blood.random.in_box() * 0.05;
        blood.drops.push(Drop {
            at,
            velocity: Vec3::ZERO,
            doll: None,
            volume: DROP,
            footing: None,
            depth: 0.0,
            waited: 0.0,
            asleep: false,
        });
        if n % 4 == 0 {
            blood.step(&mut world, DT);
        }
    }
    wait(&mut world, &mut blood, 10.0);
    assert_eq!(blood.count(), (500, 0));
    let heights = blood.drops.iter().map(|drop| drop.at.y);
    assert!(heights.clone().all(|y| (y - 1.0 - HOVER).abs() < 1e-3));

    // What is drawn holds about as much, and is a few millimetres deep.
    let surfaces = all_surfaces(&mut blood);
    water_surface_check(&surfaces);
    let (mut volume, mut area, mut highest) = (0.0, 0.0, 0.0f32);
    for corners in surfaces.iter().flat_map(|s| s.positions.chunks_exact(3)) {
        let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(corners[k]) - Vec3::Y);
        let flat = (b - a).cross(c - a).y * 0.5;
        let height = (a.y + b.y + c.y) / 3.0;
        highest = highest.max(a.y);
        if height > 0.0 {
            (volume, area) = (volume + flat * height, area + flat);
        }
    }
    let deepest = blood.drops.iter().map(|drop| drop.depth);
    println!("deepest {}", deepest.fold(0.0, f32::max));
    println!("{} litres on {area} m2, up to {highest} m", volume * 1e3);
    assert!((0.7..1.15).contains(&(volume * 1e3)));
    assert!((0.15..0.45).contains(&area) && highest < 0.012);
}

fn water_surface_check(surfaces: &[Surface]) {
    crate::water_surface::tests::check(surfaces);
}

#[test]
fn it_runs_down_walls_and_follows_what_moves_away() {
    let mut world = World::default();
    let wall = Piece::cuboid(Vec3::new(2.0, 3.0, 1.0));
    let index = world.place(wall, Vec3::new(0.0, 1.5, 0.0), Quat::IDENTITY, true);
    let mut blood = Blood::default();
    blood.drops.push(Drop {
        at: Vec3::new(0.0, 2.0, 0.503),
        velocity: Vec3::NEG_Z,
        doll: None,
        volume: DROP,
        footing: None,
        depth: 0.0,
        waited: 0.0,
        asleep: false,
    });
    wait(&mut world, &mut blood, 1.0);
    let at = blood.drops[0].at;
    assert!(
        (at.z - 0.5).abs() < 0.01 && (0.5..1.9).contains(&at.y),
        "{at}"
    );
    world.bodies[index].position.x += 1.0;
    blood.step(&mut world, DT);
    assert!((blood.drops[0].at.x - at.x - 1.0).abs() < 0.02);
    // Without the wall it falls.
    world.bodies.clear();
    wait(&mut world, &mut blood, 2.0);
    assert!(blood.drops[0].at.y < 0.01);
}

#[test]
fn there_is_never_too_much_of_it() {
    let mut world = World::default();
    let mut blood = Blood::default();
    for n in 0..MAX_DROPS + 1500 {
        let at = Vec3::new((n % 100) as f32 * 0.03, 0.05, (n / 100) as f32 * 0.03);
        blood.drops.push(Drop {
            at,
            velocity: Vec3::ZERO,
            doll: None,
            volume: DROP,
            footing: None,
            depth: 0.0,
            waited: 0.0,
            asleep: false,
        });
    }
    wait(&mut world, &mut blood, 3.0);
    assert!(blood.count().0 <= MAX_DROPS);
}

#[test]
fn the_blood_of_a_buried_ragdoll_dries_up() {
    let mut world = World::default();
    let limbs = doll(&mut world);
    let mut blood = Blood::default();
    cut(&mut world, &mut blood, 0.3, -0.5, 0.0);
    wait(&mut world, &mut blood, 2.0);
    // Somebody else's stays.
    let mut other = blood.drops[0].clone();
    other.doll = Some(limbs[0] + 1000);
    blood.drops.push(other);
    let before = blood.litres();
    world.bury(limbs[0]);
    let mut fade = |blood: &mut Blood| {
        for _ in 0..(world.fade_rule.seconds * 0.55 / DT) as usize {
            world.step(DT);
            blood.step(&mut world, DT);
        }
    };
    fade(&mut blood);
    let share = blood.litres() / before;
    assert!((0.3..0.7).contains(&share), "{share}");
    fade(&mut blood);
    assert_eq!(blood.drops.len(), 1);
    assert!(world.bodies.iter().all(|b| !b.is_limb()), "it is gone too");
}

#[test]
fn it_stays_on_a_body_that_creeps_away() {
    let mut world = World::default();
    let table = Piece::cuboid(Vec3::ONE);
    let index = world.place(table, Vec3::new(0.0, 0.5, 0.0), Quat::IDENTITY, true);
    let mut blood = Blood::default();
    blood.drops.push(Drop {
        at: Vec3::new(0.0, 1.01, 0.0),
        velocity: Vec3::ZERO,
        doll: None,
        volume: DROP,
        footing: None,
        depth: 0.0,
        waited: 0.0,
        asleep: false,
    });
    wait(&mut world, &mut blood, 2.0);
    assert!(blood.drops[0].asleep);
    // So slowly that it hardly shows from one step to the next.
    for _ in 0..600 {
        world.bodies[index].position.y -= 1e-4;
        blood.step(&mut world, DT);
    }
    let above = blood.drops[0].at.y - (world.bodies[index].position.y + 0.5);
    assert!((above - HOVER).abs() < 1e-3, "{above}");
}

/// An enemy runs away with a bleeding stump. What is drawn must keep up with that.
#[cfg(feature = "rapier")]
#[test]
fn none_of_it_is_left_hanging_in_the_air() {
    use crate::{
        props::FORE_ARMS,
        rapier::enemies::{Enemies, EnemyRules},
    };
    // The drops are looked up in boxes of this size, in metres.
    const NEAR: f32 = 0.08;
    let rules = EnemyRules {
        flee_distance: 30.0,
        run_factor: 1.5,
        walk_speed: 7.0,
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
    let mut world = World::default();
    world.use_rapier();
    world.add_doll(Vec3::Y, Quat::IDENTITY, DOLL, Vec3::ZERO);
    let mut enemies = Enemies::default();
    for _ in 0..330 {
        enemies.step(&mut world, None, &rules, DT);
        world.step(DT);
    }
    let is_arm = |b: &&crate::physics::Body| {
        (world.limbs.get(&b.id)).is_some_and(|part| part.limb == FORE_ARMS[0])
    };
    let at = world.bodies.iter().find(is_arm).unwrap().position;
    let blade = |n: i32| Blade {
        hilt: at + Vec3::new(n as f32 * 0.02, 0.0, -1.0),
        dir: Vec3::Z,
        length: 2.0,
        thickness: 0.1,
        in_limbs: 0.05,
    };
    for n in -8..8 {
        world.slash(&Slash {
            from: blade(n),
            to: blade(n + 1),
        });
    }

    let mut blood = Blood::default();
    let mut shown: HashMap<BlockId, Surface> = HashMap::default();
    // Since which step a block shows blood where there is none.
    let mut hangs: HashMap<BlockId, usize> = HashMap::default();
    let threat = Some(Vec3::new(0.0, 1.0, 10.0));
    let key = |p: Vec3| (p / NEAR).floor().as_ivec3();
    let mut highest = 0.0f32;
    for step in 0..300 {
        enemies.step(&mut world, threat, &rules, DT);
        world.step(DT);
        blood.step(&mut world, DT);
        shown.extend(blood.take_changes());
        let near: HashSet<IVec3> = (blood.drops.iter())
            .flat_map(|drop| around(key(drop.at)))
            .collect();
        for (block, surface) in &shown {
            let mut corners = surface.positions.iter().map(|p| Vec3::from(*p));
            highest = corners.clone().map(|p| p.y).fold(highest, f32::max);
            if corners.all(|p| near.contains(&key(p))) {
                hangs.remove(block);
                continue;
            }
            let since = *hangs.entry(*block).or_insert(step);
            assert!(step - since < 12, "{block} hangs since step {since}");
        }
    }
    assert!(highest > 0.7 && blood.count().0 > 500);
}
