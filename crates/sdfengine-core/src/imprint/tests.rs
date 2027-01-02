use super::*;
use crate::{
    piece::Piece,
    props::{Cube, Prop},
    snow::Sole,
    substance::Substance,
};
use glam::Quat;

const DT: f32 = 1.0 / 60.0;
const TOP: f32 = 1.0;

static SHOE: Sole = Sole {
    distance: |p| {
        let half = Vec3::new(0.056, 0.08, 0.15);
        let out = (p - Vec3::new(0.0, 0.08, 0.052)).abs() - half + 0.01;
        out.max(Vec3::ZERO).length() + out.max_element().min(0.0) - 0.01
    },
    ankle: Vec3::new(0.0, 0.1, 0.0),
    low: Vec3::new(-0.056, 0.0, -0.098),
    high: Vec3::new(0.056, 0.16, 0.202),
    ends: [(-0.055, 0.043), (0.147, 0.055)],
};

fn standing(at: Vec3) -> Boot {
    Boot {
        sole: &SHOE,
        ankle: at + SHOE.ankle,
        turn: Quat::IDENTITY,
        size: 1.0,
    }
}

/// A block on the ground that is 1.2 m wide and 1 m high.
fn block(substance: Substance) -> World {
    let mut world = World::default();
    let size = Vec3::new(1.2, TOP, 1.2);
    let mut piece = Piece::with_cell(size, finer_cell(0.1, size.element_product()));
    piece.substance = substance;
    piece.set_density(substance.density());
    world.place(piece, Vec3::Y * TOP * 0.5, Quat::IDENTITY, false);
    (0..30).for_each(|_| world.step(DT));
    world
}

/// How deep the surface lies here below the top of the block.
fn depth(world: &World, x: f32, z: f32) -> f32 {
    let body = &world.bodies[0];
    let mut depths = (0..1000).map(|n| n as f32 * 0.001);
    let is_solid = |deep: &f32| {
        let p = Vec3::new(x, TOP - deep, z);
        body.piece.distance(body.to_local(p)) < 0.0
    };
    depths.find(is_solid).unwrap()
}

#[test]
fn feet_leave_prints_in_solid_snow_and_sand() {
    for (substance, least) in [
        (Substance::Snow, 0.035),
        (Substance::Sand, 0.02),
        (Substance::Concrete, 0.0),
    ] {
        let mut world = block(substance);
        let prints = (0..3)
            .filter(|_| world.tread(Foot::Walker(0), standing(Vec3::Y * TOP)))
            .count();
        let deep = depth(&world, 0.0, 0.05);
        println!("{substance:?}: {deep}");
        assert_eq!(prints, usize::from(least > 0.0));
        assert!(deep >= least - 0.005 && deep < least + 0.04, "{deep}");
        assert!(depth(&world, 0.4, 0.05) < 0.005, "only under the foot");
        assert_eq!(world.bodies.len(), 1, "it is still in one piece");
    }
}

#[test]
fn stamping_on_the_same_spot_digs_no_hole() {
    let mut world = block(Substance::Snow);
    for n in 0..20 {
        let down = depth(&world, 0.0, 0.05);
        let up = Vec3::Y * if n % 2 == 0 { 0.3 } else { 0.0 };
        for _ in 0..3 {
            world.tread(Foot::Walker(0), standing(Vec3::Y * (TOP - down) + up));
        }
    }
    let deep = depth(&world, 0.0, 0.05);
    assert!((0.03..0.1).contains(&deep), "{deep}");
}

#[test]
fn a_crate_leaves_a_dent_in_snow_and_none_in_stone() {
    for (substance, dents) in [(Substance::Snow, true), (Substance::Concrete, false)] {
        let mut world = block(substance);
        let cube = Cube {
            side: 0.4,
            ..Cube::default()
        };
        let down = Vec3::NEG_Y * 5.0;
        let id = world.add_cube(Vec3::Y * 1.5, Quat::IDENTITY, cube, down);
        (0..60).for_each(|_| world.step(DT));
        world.bodies.retain(|b| b.id != id);
        let deep = depth(&world, 0.05, 0.05);
        println!("{substance:?}: {deep}");
        assert_eq!(deep > 0.015, dents, "{deep}");
        assert!(deep < 0.15);
    }
}

/// A block of snow is a prop if the player throws it. It has to take prints all the same.
#[test]
fn props_take_prints_too() {
    let mut world = World::default();
    let mut piece = Piece::with_cell(Vec3::ONE, 0.04);
    piece.substance = Substance::Snow;
    let prop = Prop {
        hole: 0.15,
        scrap: 0.2,
        is_limb: false,
    };
    let at = Vec3::Y * 0.5;
    world.add_prop(piece, at, Quat::IDENTITY, 3, prop, Vec3::ZERO);
    world.step(DT);
    world.tread(Foot::Walker(0), standing(Vec3::Y));
    assert!(world.tread(Foot::Walker(0), standing(Vec3::Y)) || depth(&world, 0.0, 0.05) > 0.02);
    let start = std::time::Instant::now();
    for n in 1..20 {
        let side = 0.3 * maths::sin(n as f32 * 2.1);
        world.print_into_body(&standing(Vec3::new(side, 1.0, side)));
    }
    println!("{:?} for each print", start.elapsed() / 19);
}
