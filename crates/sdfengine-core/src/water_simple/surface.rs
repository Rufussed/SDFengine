//! What the simple water looks like to `water_surface.rs`, which makes the mesh.

use super::{Look, Water};
use crate::water_surface::{self, RIM, SIDE, Sample, Surface};
use glam::IVec3;

/// Water that isn't falling is drawn at least this deep, in metres.
const SHALLOWEST: f32 = 0.04;

/// The density that puts the surface at this height in a cell, from 0 to 1, if the cell below is all
/// water and the one above all air.
fn density_at(level: f32) -> f32 {
    if level > 0.5 {
        0.5 / (1.5 - level)
    } else {
        level / (level + 0.5)
    }
}

/// Whether the water in a cell is on its way down, because there is room for it below.
fn falls(water: &Water, cell: IVec3) -> bool {
    match water.look(cell - IVec3::Y) {
        Look::Wall => false,
        Look::Dry => true,
        Look::Wet { level, .. } => level < 0.9,
    }
}

/// The density of falling water. The less there is, the thinner the stream.
fn stream(level: f32) -> f32 {
    0.55 + 0.9 * level.sqrt()
}

/// The density of a wet cell.
fn wet_density(water: &Water, cell: IVec3, level: f32) -> f32 {
    if falls(water, cell) {
        stream(level)
    } else if water.look(cell + IVec3::Y).is_wet() {
        1.0
    } else {
        density_at(level.max(SHALLOWEST))
    }
}

fn sample(water: &Water, cell: IVec3) -> Sample {
    match water.look(cell) {
        Look::Wet { level, stir } => Sample {
            density: wet_density(water, cell, level),
            wall: false,
            wet: true,
            foam: if falls(water, cell) { 1.0 } else { stir },
            depth: if water.look(cell + IVec3::Y).is_wet() {
                0.0
            } else {
                // Cells are a metre high. Past that many, it is dark anyway.
                let below = (1..32).map(|n| water.look(cell - IVec3::Y * n));
                level + below.take_while(|look| look.is_wet()).count() as f32
            },
        },
        // Falling water leaves gaps, which would make it look like a string of beads.
        Look::Dry => match water.look(cell + IVec3::Y) {
            Look::Wet { level, .. } => Sample {
                density: 0.95 * stream(level),
                wet: true,
                foam: 1.0,
                depth: 1.0,
                ..Sample::default()
            },
            _ => Sample::default(),
        },
        Look::Wall => Sample {
            density: wall_density(water, cell),
            wall: true,
            ..Sample::default()
        },
    }
}

/// Walls go on where the water leaves off, so that the surface runs straight up to them.
fn wall_density(water: &Water, cell: IVec3) -> f32 {
    if water.look(cell + IVec3::Y).is_wet() {
        return 1.0;
    }
    let (mut sum, mut count) = (0.0, 0.0);
    for z in -1..=1 {
        for x in -1..=1 {
            let near = cell + IVec3::new(x, 0, z);
            if let Look::Wet { level, .. } = water.look(near) {
                sum += wet_density(water, near, level);
                count += 1.0;
            }
        }
    }
    if count > 0.0 { sum / count } else { 0.0 }
}

impl Water {
    /// Builds the surface of the water in one chunk, in world space.
    pub fn surface(&self, chunk: usize) -> Surface {
        let start = self.chunk_start(chunk).as_ivec3() - RIM;
        let cells = || {
            let side = 0..SIDE as i32;
            let rows = side
                .clone()
                .flat_map(move |y| (0..SIDE as i32).map(move |z| (y, z)));
            rows.flat_map(move |(y, z)| side.clone().map(move |x| start + IVec3::new(x, y, z)))
        };
        // One layer more on top, because water there falls into this chunk.
        let above = IVec3::Y;
        if !cells().any(|cell| self.look(cell).is_wet() || self.look(cell + above).is_wet()) {
            return Surface::default();
        }
        let samples = cells().map(|cell| sample(self, cell)).collect();
        water_surface::build(samples, self.origin + start.as_vec3() + 0.5, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        structure::tests::{from_glb, shoot},
        water_surface::tests::check,
    };
    use glam::Vec3;

    #[test]
    fn still_water_is_flat_and_flowing_water_has_no_wrong_sides() {
        let (mut world, level) = from_glb(include_bytes!("../../tests/data/tanks.glb"));
        let mut water = Water::new(&level.water, &world).unwrap();
        let surfaces = |water: &mut Water| -> Vec<Surface> {
            let chunks = water.take_dirty(usize::MAX);
            chunks
                .into_iter()
                .map(|chunk| water.surface(chunk))
                .collect()
        };
        let still = surfaces(&mut water);
        check(&still);
        for [_, y, _] in still.iter().flat_map(|surface| &surface.positions) {
            // The glass tower is a little lower than the skyscrapers.
            assert!((y - 108.5).abs() < 1e-3 || (y - 103.5).abs() < 1e-3, "{y}");
        }

        shoot(&mut world, Vec3::new(45.0, 106.0, 100.0), Vec3::NEG_Z);
        for _ in 0..90 {
            let changed = std::mem::take(&mut world.changed);
            water.step(&world, &changed);
        }
        assert!(check(&surfaces(&mut water)) > 100);
    }
}
