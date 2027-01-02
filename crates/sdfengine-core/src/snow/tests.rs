use super::*;
use crate::maths;

const DEPTH: f32 = 0.2;
const DT: f32 = 1.0 / 60.0;

/// A square of snow on the ground, this many metres wide, around the middle.
fn snowy(width: f32) -> World {
    layer_of(Substance::Snow, width)
}

fn layer_of(substance: Substance, width: f32) -> World {
    let mut world = World::default();
    let shape = BoxShape {
        centre: Vec3::Y * DEPTH * 0.5,
        size: Vec3::new(width, DEPTH, width),
        rotation: Quat::IDENTITY,
        round: false,
    };
    world
        .snow
        .add_layer(&Plan::new(shape, USUAL_CELL, substance));
    world
}

/// How high the snow is here.
fn height(snow: &Snow, x: f32, z: f32) -> f32 {
    let layer = &snow.layers[0];
    let (mut low, mut high) = (-0.01, 0.4);
    // The surface is the only one in a column.
    for _ in 0..20 {
        let middle = 0.5 * (low + high);
        if layer.distance(layer.to_local(Vec3::new(x, middle, z))) < 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// A simple shoe: a box with rounded edges.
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

/// All meshes together have to be one surface without gaps, but for the lower edge.
fn check_closed(snow: &mut Snow) {
    let mut meshes: HashMap<PatchId, Net> = HashMap::default();
    while !(snow.layers.iter()).all(|layer| layer.waiting.is_empty() && !layer.flat_changed) {
        meshes.extend(snow.take_changes());
    }
    let mut sides: HashMap<[IVec3; 2], i32> = HashMap::default();
    for (_, net) in meshes.iter().filter(|((_, tile), _)| tile.is_some()) {
        let at = |i: u32| {
            (Vec3::from(net.positions[i as usize]) * 1e4)
                .round()
                .as_ivec3()
        };
        for t in net.indices.chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (a, b) = (at(a), at(b));
                *sides.entry([a, b]).or_default() += 1;
                *sides.entry([b, a]).or_default() -= 1;
            }
        }
    }
    let flat: Vec<[Vec3; 2]> = meshes
        .iter()
        .filter(|((_, tile), _)| tile.is_none())
        .flat_map(|(_, net)| net.positions.chunks_exact(4))
        .map(|c| [Vec3::from(c[0]), Vec3::from(c[2])])
        .collect();
    for ([a, b], count) in sides {
        if count <= 0 {
            continue;
        }
        let [a, b] = [a, b].map(|p| p.as_vec3() * 1e-4);
        let is_foot = a.y < 1e-3 && b.y < 1e-3;
        // Next to a flat one, everything has to be flat.
        let meets_flat = [a, b].iter().all(|p| {
            let is_near =
                |[lo, hi]: &[Vec3; 2]| p.x >= lo.x && p.z >= lo.z && p.x <= hi.x && p.z <= hi.z;
            (p.y - DEPTH).abs() < 2e-4 && flat.iter().any(is_near)
        });
        assert!(is_foot || meets_flat, "a gap from {a} to {b}");
    }
}

#[test]
fn a_print_goes_down_to_packed_snow_and_has_a_rim() {
    let mut world = snowy(6.0);
    let snow = &mut world.snow;
    assert!((height(snow, 0.3, 0.1) - DEPTH).abs() < 1e-3);
    // Across the corner of four tiles.
    snow.print(&standing(Vec3::ZERO));
    for z in [-0.05, 0.0, 0.1, 0.15] {
        let height = height(snow, 0.0, z);
        assert!((height - PACKED).abs() < 0.004, "{height} at {z}");
    }
    let rim = (0..10).map(|n| height(snow, 0.065 + 0.01 * n as f32, 0.12));
    let rim = rim.fold(0.0, f32::max);
    assert!(
        (DEPTH + 0.01..DEPTH + HIGHEST_RIM + 1e-3).contains(&rim),
        "{rim}"
    );
    assert!((height(snow, 0.3, 0.1) - DEPTH).abs() < 1e-3, "far off");
    check_closed(snow);
}

#[test]
fn each_step_leaves_one_print() {
    let mut world = snowy(6.0);
    let snow = &mut world.snow;
    let mut printed = Vec::new();
    // Two steps of 0.8 m, each with a rest on the ground and a swing.
    for step in 0..120 {
        let (nth, share) = (step / 60, (step % 60) as f32 / 60.0);
        let swing = ((share - 0.5) * 2.0).max(0.0);
        let along = 0.8 * (nth as f32 + swing);
        let up = 0.3 * maths::sin(swing * std::f32::consts::PI);
        let boot = standing(Vec3::new(0.0, 0.01 + up, along - 1.0));
        snow.tread(Foot::Walker(0), boot);
        if !std::mem::take(&mut snow.changed).is_empty() {
            printed.push(boot.ankle.z);
        }
    }
    assert_eq!(printed.len(), 2, "{printed:?}");
    // It swung through the snow in between without a trace.
    assert!((height(snow, 0.0, -0.55) - DEPTH).abs() < 0.01);
    assert!(height(snow, 0.0, -0.15) < 0.05);
}

#[test]
fn a_crate_sinks_in() {
    let mut world = snowy(8.0);
    world.add_crate(
        Vec3::new(-2.0, 1.0, 0.0),
        Quat::IDENTITY,
        Vec3::ONE,
        Vec3::ZERO,
    );
    for _ in 0..240 {
        world.step(DT);
    }
    let on_ground = world.bodies[0].position.y;
    assert!(
        (on_ground - 0.5).abs() < 0.03,
        "it lies on the ground: {on_ground}"
    );
    for (x, z) in [(-2.0, 0.0), (-1.6, 0.4)] {
        let height = height(&world.snow, x, z);
        assert!(height < PACKED + 0.01, "{height} at {x}, {z}");
    }
    assert!((height(&world.snow, 0.0, 3.0) - DEPTH).abs() < 1e-3);
    check_closed(&mut world.snow);
}

#[test]
fn blood_lies_on_the_snow() {
    let mut world = snowy(4.0);
    world.snow.print(&standing(Vec3::ZERO));
    let near = |x: f32, y: f32| world.snow.surface(Vec3::new(x, y, 0.1), 0.012);
    let (gap, out) = near(1.0, DEPTH + 0.005).unwrap();
    assert!((gap - 0.005).abs() < 1e-3 && out.y > 0.99, "{gap} {out}");
    assert!(near(0.0, DEPTH).is_none(), "there is a hole");
    assert!(near(0.0, PACKED + 0.002).is_some());
}

/// `cargo test --release -- --ignored --nocapture cost` tells how long a step takes.
#[test]
#[ignore]
fn cost_of_a_step() {
    let start = std::time::Instant::now();
    let mut world = snowy(20.0);
    let made = start.elapsed();
    let start = std::time::Instant::now();
    let first = world.snow.take_changes().len();
    println!(
        "20 x 20 m: made in {made:?}, {first} meshes in {:?}",
        start.elapsed()
    );
    for (name, shift) in [("untouched snow", 0.0), ("the same tiles again", 0.3)] {
        let (mut prints, mut meshes, mut count) = (0.0, 0.0, 0);
        for n in 0..100 {
            let at = Vec3::new(
                (n % 10) as f32 * 1.7 - 8.0,
                0.0,
                (n / 10) as f32 * 1.7 - 8.0,
            );
            let start = std::time::Instant::now();
            world.snow.print(&standing(at + shift));
            prints += start.elapsed().as_secs_f32() * 10.0;
            let start = std::time::Instant::now();
            count += world.snow.take_changes().len();
            meshes += start.elapsed().as_secs_f32() * 10.0;
        }
        println!(
            "{name}: {prints:.3} ms a print, {meshes:.3} ms for its {} meshes",
            count / 100
        );
    }
    let layer = &world.snow.layers[0];
    let grids = layer.tiles.iter().flatten().count();
    let bytes = grids * layer.dims.element_product() as usize * 4;
    println!(
        "{grids} of {} tiles have a grid, {} MB",
        layer.tiles.len(),
        bytes / 1_000_000
    );
}

/// Steepest slope between two neighbours along a line through a print at the middle, and how deep that is.
fn steepest_and_depth(snow: &Snow) -> (f32, f32) {
    let line: Vec<f32> = (-40..=40)
        .map(|n| height(snow, n as f32 * USUAL_CELL, 0.05))
        .collect();
    let slopes = line.windows(2).map(|w| (w[1] - w[0]).abs() / USUAL_CELL);
    let lowest = line.iter().copied().fold(1.0, f32::min);
    (slopes.fold(0.0, f32::max), DEPTH - lowest)
}

#[test]
fn prints_round_out_in_sand_and_stay_in_snow() {
    for substance in [Substance::Snow, Substance::Sand] {
        let mut world = layer_of(substance, 6.0);
        // Across the corner of four tiles.
        world.snow.print(&standing(Vec3::ZERO));
        let fresh = steepest_and_depth(&world.snow);
        assert!(fresh.0 > 1.5 && fresh.1 > 0.12, "{substance:?}: {fresh:?}");
        let mut lasted = 0;
        for step in 0..1200 {
            world.press_snow();
            if !world.snow.layers[0].slump.restless.is_empty() {
                lasted = step;
            }
        }
        let after = steepest_and_depth(&world.snow);
        println!("{substance:?}: {fresh:?}, {after:?} after {lasted} steps");
        if substance == Substance::Snow {
            assert_eq!((after, lasted), (fresh, 0));
        } else {
            assert!(after.0 < 0.75, "still steep: {after:?}");
            assert!((0.015..0.1).contains(&after.1), "{after:?}");
            assert!((20..900).contains(&lasted), "took {lasted} steps");
        }
        assert!((height(&world.snow, 1.5, 0.1) - DEPTH).abs() < 1e-3);
        check_closed(&mut world.snow);
    }
}

#[test]
fn what_takes_no_prints_stays_flat() {
    let mut world = World::default();
    let mut plan = Plan::new(
        BoxShape {
            centre: Vec3::Y * 0.1,
            size: Vec3::new(4.0, DEPTH, 4.0),
            rotation: Quat::IDENTITY,
            round: false,
        },
        USUAL_CELL,
        Substance::Sand,
    );
    plan.imprint = 0.0;
    world.snow.add_layer(&plan);
    world.snow.print(&standing(Vec3::ZERO));
    assert!((height(&world.snow, 0.0, 0.0) - DEPTH).abs() < 1e-3);
}
