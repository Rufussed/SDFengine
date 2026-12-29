//! Tells whether the game sees the same in two scenes, whatever the order of their objects. For checking
//! that a scene survives a trip through Blender.
//!
//! `cargo run --release -p sdfengine-core --example same -- <one.glb> <other.glb>`

use sdfengine_core::{
    glam::Vec3,
    level::{BoxShape, Level},
    surface::Surface,
};

/// Rounded, as Blender stores angles and sizes in its own way.
fn spot(v: Vec3) -> String {
    let round = |n: f32| (n * 100.0).round() / 100.0 + 0.0;
    format!("{} {} {}", round(v.x), round(v.y), round(v.z))
}

/// The box as its middle and half diagonals, so that it doesn't matter which side is called the front.
fn shape(shape: &BoxShape) -> String {
    let reach = [Vec3::X, Vec3::Y, Vec3::Z]
        .map(|axis| (shape.rotation * (axis * shape.size)).abs())
        .into_iter()
        .sum::<Vec3>();
    format!(
        "at {} size {} round {}",
        spot(shape.centre),
        spot(reach),
        shape.round
    )
}

fn look(surface: &Surface, level: &Level) -> String {
    if !surface.is_own() {
        // The rest is up to the game.
        return format!("{:?} {}", surface.finish, spot(surface.color));
    }
    let maps = surface
        .maps
        .all()
        .map(|map| map.map(|n| level.images[n].len()));
    format!(
        "{:?} {} opacity {:.2} metal {:.2} rough {:.2} glow {} cutout {:?} images {maps:?} bump {:.2} size {:.1} tile {:?}",
        surface.finish,
        spot(surface.color),
        surface.opacity,
        surface.metallic,
        surface.roughness,
        spot(surface.glow),
        surface.cutout,
        surface.maps.bump,
        surface.image_size,
        surface.tile,
    )
}

/// One line for each thing in a scene.
fn lines(path: &str) -> Vec<String> {
    let bytes = std::fs::read(path).expect("the file can be read");
    let level = Level::from_glb(&bytes).expect("the scene can be read");
    let mut lines = Vec::new();
    for one in &level.carvables {
        lines.push(format!(
            "carvable {} mesh {:?} cell {} style {:?} breaks like {:?} density {:?} strength {:?} crumble {:?} friction {:?} {:?} inset {} unbreakable {} hinge {} look {} INSIDE {:?}",
            shape(&one.shape), one.mesh.as_ref().map(|mesh| mesh.grid.len()), one.cell, one.style, one.breaks_like,
            one.density, one.strength,
            one.crumble, one.friction, one.bonds, one.inset, one.unbreakable, one.hinge.is_some(),
            look(&one.surface, &level), one.inside.as_ref().map(|inside| look(inside, &level)),
        ));
    }
    for cut in &level.cuts {
        let mesh = cut.mesh.as_ref().map(|mesh| mesh.grid.len());
        lines.push(format!("cut {} mesh {mesh:?}", shape(&cut.shape)));
    }
    for one in &level.visuals {
        let middle = one.positions.iter().sum::<Vec3>() / one.positions.len().max(1) as f32;
        lines.push(format!(
            "visual {} corners around {} look {}",
            one.positions.len(),
            spot(middle),
            look(&one.surface, &level)
        ));
    }
    lines.push(format!(
        "water {} simple {} cell {} solids {} fade {:?} patches {:?}",
        level.water.len(),
        level.simple_water,
        level.water_cell,
        level.solids.len(),
        level.fade,
        level.patch_limits
    ));
    lines.push(format!(
        "start {:?}",
        level.start.map(|(at, ahead)| (spot(at), spot(ahead)))
    ));
    lines.extend(
        level
            .problems
            .iter()
            .map(|problem| format!("problem {problem}")),
    );
    lines.sort();
    lines
}

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    let [one, other] = paths.as_slice() else {
        panic!("give the paths of two GLB files");
    };
    let (one, mut other) = (lines(one), lines(other));
    let mut missing = Vec::new();
    for line in &one {
        match other.iter().position(|found| found == line) {
            Some(at) => drop(other.swap_remove(at)),
            None => missing.push(line),
        }
    }
    missing
        .iter()
        .for_each(|line| println!("only in the first:  {line}"));
    other
        .iter()
        .for_each(|line| println!("only in the second: {line}"));
    println!("{} of {} the same", one.len() - missing.len(), one.len());
    if !missing.is_empty() || !other.is_empty() {
        std::process::exit(1);
    }
}
