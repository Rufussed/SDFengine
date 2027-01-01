use super::{motion::stretch, *};
use crate::{
    saber::{Blade, Slash},
    solid::tests::box_triangles,
};

const DT: f32 = 1.0 / 60.0;

/// A cube of jelly on the ground, 2 m wide, with grid cells of 5 cm.
fn cube(world: &mut World, middle: Vec3) -> u32 {
    let piece = Piece::with_cell(Vec3::splat(2.0), 0.05);
    let elastic = Elastic::new(&piece, middle, Quat::IDENTITY, Elasticity::default(), None);
    world.add_elastic(elastic, 0)
}

fn run(world: &mut World, seconds: f32) {
    for _ in 0..(seconds / DT).round() as usize {
        world.step(DT);
    }
}

/// The volume that the mesh encloses, as it is now.
fn mesh_volume(mesh: &ElasticMesh) -> f32 {
    let corner = |n: u32| Vec3::from(mesh.positions[n as usize]);
    let triangles = mesh.indices.chunks_exact(3);
    triangles
        .map(|t| corner(t[0]).dot(corner(t[1]).cross(corner(t[2]))) / 6.0)
        .sum()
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

/// Cuts everything below the height of the blade off from what is above.
fn slice(world: &mut World, height: f32) {
    let from = blade(Vec3::new(-2.0, height, 3.0), Vec3::NEG_Z);
    let to = blade(Vec3::new(2.0, height, 3.0), Vec3::NEG_Z);
    assert!(world.slash(&Slash { from, to }));
}

#[test]
fn a_cube_sags_a_little_keeps_its_volume_and_falls_asleep() {
    let mut world = World::default();
    cube(&mut world, Vec3::Y * 1.0);
    let before = mesh_volume(&world.elastics[0].mesh());
    // Its edges are blunt by half a cell.
    assert!((before / 8.0 - 1.0).abs() < 0.02, "{before}");
    run(&mut world, 12.0);
    let elastic = &world.elastics[0];
    let (lo, hi) = elastic.bounds();
    assert!(lo.y > -0.03 && (1.6..1.97).contains(&hi.y), "{lo} {hi}");
    assert!(hi.x > 1.01, "it bulges: {hi}");
    let after = mesh_volume(&elastic.mesh());
    assert!((after / before - 1.0).abs() < 0.05, "{before} {after}");
    assert!(elastic.asleep, "{}", elastic.top_speed());
}

#[test]
fn a_cube_that_is_thrown_neither_speeds_up_nor_turns_by_itself() {
    let mut world = World::default();
    cube(&mut world, Vec3::Y * 200.0);
    let elastic = &mut world.elastics[0];
    let middle = elastic.centre();
    for node in &mut elastic.nodes {
        node.velocity =
            Vec3::X * 3.0 + Vec3::new(0.3, 2.0, 0.5).cross(elastic.origin + node.at - middle);
    }
    let spin = |e: &Elastic| {
        let middle = e.centre();
        let parts = e
            .nodes
            .iter()
            .map(|n| (e.origin + n.at - middle).cross(n.velocity) * n.mass);
        parts.sum::<Vec3>()
    };
    let before = spin(elastic);
    run(&mut world, 1.0);
    let elastic = &world.elastics[0];
    let drift = elastic.centre() - middle;
    assert!(
        (drift.x - 3.0).abs() < 0.03 && drift.z.abs() < 0.01,
        "{drift}"
    );
    assert!((drift.y + 4.9).abs() < 0.15, "{drift}");
    let after = spin(elastic);
    assert!(
        before.distance(after) < 0.1 * before.length(),
        "{before} {after}"
    );
}

#[test]
fn a_crate_comes_to_rest_on_it_and_presses_it_down() {
    for rapier in [true, false] {
        let mut world = World::default();
        #[cfg(feature = "rapier")]
        if rapier {
            world.use_rapier();
        }
        if rapier && !cfg!(feature = "rapier") {
            continue;
        }
        cube(&mut world, Vec3::Y * 1.0);
        run(&mut world, 3.0);
        let bare = world.elastics[0].bounds().1.y;
        world.add_crate(
            Vec3::new(0.1, 3.5, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
            Vec3::ZERO,
        );
        run(&mut world, 12.0);
        let bottom = world.bodies[0].bounds().0.y;
        assert!(
            bottom < bare - 0.05 && bottom > 0.8,
            "{bare} {bottom} {rapier}"
        );
        assert!(world.bodies[0].velocity.length() < 0.1);
        assert!(
            world.elastics[0].asleep && world.bodies[0].asleep,
            "{rapier}"
        );
        // It has to go on lying there.
        run(&mut world, 3.0);
        assert!(
            world.elastics[0].asleep && world.bodies[0].asleep,
            "{rapier}"
        );
    }
}

#[test]
fn a_slice_goes_right_through_and_the_top_slides_off_or_stays() {
    let mut world = World::default();
    cube(&mut world, Vec3::Y * 1.0);
    slice(&mut world, 1.21);
    world.step(DT);
    assert_eq!(world.elastics.len(), 2);
    let whole: f32 = world.elastics.iter().map(Elastic::volume).sum();
    assert!((7.6..7.9).contains(&whole), "{whole}");
    run(&mut world, 8.0);
    let (bottom, top) = (&world.elastics[0], &world.elastics[1]);
    // The two don't sink into each other.
    let (floor, ceiling) = (top.bounds().0.y, bottom.bounds().1.y);
    assert!(floor > 0.8 && floor > ceiling - 0.2, "{floor} {ceiling}");
}

#[test]
fn a_cut_that_goes_half_way_leaves_it_in_one_piece_that_opens() {
    let mut world = World::default();
    let id = cube(&mut world, Vec3::Y * 1.0);
    let from = blade(Vec3::new(0.02, 4.0, 3.0), Vec3::NEG_Z);
    let to = blade(Vec3::new(0.02, 1.0, 3.0), Vec3::NEG_Z);
    assert!(world.slash(&Slash { from, to }));
    let points = world.elastics[0].count().0;
    run(&mut world, 3.0);
    let elastic = &world.elastics[0];
    assert_eq!((world.elastics.len(), elastic.id), (1, id));
    assert!(
        elastic.count().0 > points,
        "both sides of the cut have corners"
    );
    let (lo, hi) = elastic.bounds();
    assert!(hi.x - lo.x > 2.05, "{lo} {hi}");
}

#[test]
fn shots_and_rounds_leave_holes_where_it_is_bent() {
    let mut world = World::default();
    cube(&mut world, Vec3::Y * 1.0);
    run(&mut world, 3.0);
    let (origin, dir) = (Vec3::new(0.0, 0.8, 10.0), Vec3::NEG_Z);
    let far = world.first_hit(origin, dir, 50.0).unwrap();
    assert!((far - 9.0).abs() < 0.2, "{far}");
    let before = world.elastics[0].volume();
    let mut bullet = world.launch_bullet(origin, dir, 100.0, Default::default());
    while !bullet.finished() {
        world.advance_bullet(&mut bullet, 2.0);
    }
    world.step(DT);
    let after = world.elastics[0].volume();
    assert!((0.02..0.2).contains(&(before - after)), "{before} {after}");
    let mut shot = world.launch(origin, dir, 0.4, 100.0);
    while !shot.finished() {
        world.advance_shot(&mut shot, 4.0);
    }
    world.step(DT);
    let left = world.elastics[0].volume();
    assert!((0.7..1.1).contains(&(after - left)), "{after} {left}");
    // The hole goes right through.
    assert!(world.first_hit(origin, dir, 50.0).is_none());
}

/// A strip that hangs from a beam, 3 m long.
fn strip(tears_at: f32) -> World {
    let mut world = World::default();
    let beam = box_triangles(Vec3::new(-1.0, 6.0, -1.0), Vec3::new(1.0, 7.0, 1.0));
    world.solids.push(Solid::from_triangles(&beam).unwrap());
    let piece = Piece::with_cell(Vec3::new(1.0, 3.0, 0.4), 0.05);
    let elasticity = Elasticity {
        stiffness: 100.0,
        tears_at,
        ..Default::default()
    };
    let at = Vec3::Y * 4.8;
    world.add_elastic(
        Elastic::new(&piece, at, Quat::IDENTITY, elasticity, None),
        0,
    );
    world
}

#[test]
fn a_strip_hangs_and_stretches_and_tears_if_it_is_weak() {
    let mut world = strip(2.2);
    run(&mut world, 6.0);
    assert_eq!(world.elastics.len(), 1);
    let (lo, hi) = world.elastics[0].bounds();
    assert!(hi.y > 6.0 && (2.4..3.25).contains(&lo.y), "{lo} {hi}");
    let mut world = strip(1.1);
    run(&mut world, 6.0);
    assert!(world.elastics.len() > 1);
    assert!(world.elastics.iter().any(|e| e.bounds().1.y < 2.0));
}

#[test]
fn a_stone_knocks_it_away() {
    let mut world = World::default();
    cube(&mut world, Vec3::Y * 1.0);
    let mut stone = crate::trebuchet::Stone::lob(Vec3::new(0.0, 1.2, 12.0), Vec3::NEG_Z);
    while !stone.finished() {
        world.advance_stone(&mut stone, DT);
        world.step(DT);
    }
    run(&mut world, 0.5);
    let middle = world
        .elastics
        .iter()
        .map(|e| e.centre().z)
        .fold(0.0, f32::min);
    // It weighs more than twice as much, so it isn't stopped, but slowed down.
    let speed = world.bodies[0].velocity.z;
    assert!((-33.0..-5.0).contains(&speed), "{speed}");
    assert!(middle < -1.0, "it was knocked away: {middle}");
}

/// Beams that sweep through it at any slant, one after the other. What is cut off may slide and fall, but nothing jumps.
#[test]
fn nothing_jumps_however_it_is_sliced() {
    for (n, (low, tilt)) in [
        (-0.4, 0.0),
        (-0.25, 0.1),
        (-0.12, -0.1),
        (0.05, 0.05),
        (-0.3, -0.3),
    ]
    .into_iter()
    .enumerate()
    {
        let mut world = World::default();
        cube(&mut world, Vec3::Y * 1.0);
        world.use_rapier();
        world.add_crate(
            Vec3::new(-0.3, 2.4, 0.1),
            Quat::IDENTITY,
            Vec3::splat(0.8),
            Vec3::ZERO,
        );
        run(&mut world, 1.5);
        let hand = Vec3::new(1.2, 1.4, 2.2);
        let aim = |t: f32| {
            let dir = Vec3::new(-2.4 + 2.6 * t, low + tilt * t, -1.0);
            Blade {
                hilt: hand,
                dir: dir.normalize(),
                length: 100.0,
                thickness: 0.05,
                in_limbs: 0.05,
            }
        };
        let (mut fastest, mut highest) = (0.0_f32, 0.0_f32);
        for step in 0..200 {
            if step < 40 {
                let t = step as f32 / 40.0;
                world.slash(&Slash {
                    from: aim(t),
                    to: aim(t + 0.025),
                });
            }
            world.step(DT);
            for e in &world.elastics {
                if e.volume() > 0.05 {
                    fastest = fastest.max(e.top_speed());
                    highest = highest.max(e.bounds().1.y);
                }
            }
        }
        let volumes: Vec<f32> = world.elastics.iter().map(Elastic::volume).collect();
        let story = format!("{n}: {volumes:?}, up to {fastest} m/s and {highest} m");
        assert!(
            volumes.len() == 2 && fastest < 4.0 && highest < 1.9,
            "{story}"
        );
    }
}

/// How many cells are squeezed nearly flat or inside out.
fn flat(elastic: &Elastic) -> usize {
    let shape = |e: &lattice::Element| e.corners.map(|n| elastic.nodes[n as usize].at);
    let volume = |e: &&lattice::Element| stretch(&shape(e), elastic.length()).determinant();
    elastic.elements.iter().filter(|e| volume(e) < 0.05).count()
}

#[test]
fn a_heavy_stone_does_not_crumple_it_whatever_its_softness() {
    for softness in [0.0, 0.1, 0.3, 1.0] {
        let mut world = World::default();
        world.use_rapier();
        cube(&mut world, Vec3::Y * 1.0);
        world.elastics[0].elasticity.softness = softness;
        run(&mut world, 1.0);
        let mut stone = crate::trebuchet::Stone::lob(Vec3::new(0.2, 1.0, 8.0), Vec3::NEG_Z);
        let (mut longest, mut most) = (0.0_f32, 0);
        for step in 0..240 {
            if !stone.finished() {
                world.advance_stone(&mut stone, DT);
            }
            world.step(DT);
            let (lo, hi) = world.elastics[0].bounds();
            longest = longest.max((hi - lo).max_element());
            // In the moment of the blow some are, but no longer.
            if step > 20 {
                most = most.max(world.elastics.iter().map(flat).sum());
            }
        }
        let pieces = world.elastics.len();
        let moved = world.elastics[0].centre().z;
        assert!(
            longest < 3.5 + 2.5 * softness && most < 20,
            "{softness}: {longest} m, {most} flat"
        );
        assert!(pieces < 6 && moved < -5.0, "{pieces} pieces, at {moved}");
    }
}

#[test]
fn stones_from_both_sides_again_and_again_do_not_crumple_it_either() {
    let mut world = World::default();
    world.use_rapier();
    cube(&mut world, Vec3::Y * 1.0);
    for blow in 0..4 {
        let middle = world.elastics[0].centre();
        let mut stones = [-1.0, 1.0].map(|side| {
            let from = Vec3::new(middle.x + 0.2 * side, 1.2, middle.z + 6.0 * side);
            crate::trebuchet::Stone::lob(from, Vec3::NEG_Z * side)
        });
        for _ in 0..60 {
            for stone in stones.iter_mut().filter(|s| !s.finished()) {
                world.advance_stone(stone, DT);
            }
            world.step(DT);
        }
        let flat: usize = world.elastics.iter().map(flat).sum();
        let (pieces, points) = (world.elastics.len(), world.elastics[0].skin.at_cuts.len());
        println!("{blow}: {flat} flat, {pieces} pieces, {points} points at cuts");
        assert!(flat < 20, "{blow}: {flat} flat, {pieces} pieces");
        world.bodies.clear();
    }
}
