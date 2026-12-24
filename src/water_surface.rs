//! The mesh of the water's surface, one chunk of cells at a time.

use crate::water::{CHUNK, Look, Water};
use bevy::math::{IVec3, Vec3};

/// How far the surface reaches into the walls around it. Cells don't follow round walls exactly, and
/// this hides the gaps.
const OVERLAP: f32 = 0.3;
/// Water this full, with nothing under it, isn't drawn any narrower than its cell.
const FULL_STREAM: f32 = 0.5;

/// Vertices for the renderer. Every three make a triangle.
#[derive(Default)]
pub struct Surface {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Foam, from 0 to 1, and how deep the water is, up to 1.
    pub uvs: Vec<[f32; 2]>,
}

impl Surface {
    fn quad(&mut self, corners: [Vec3; 4], normals: [Vec3; 4], uv: [f32; 2]) {
        for k in [0, 1, 2, 0, 2, 3] {
            self.positions.push(corners[k].to_array());
            self.normals.push(normals[k].to_array());
            self.uvs.push(uv);
        }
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

/// One corner of the surface in a cell, relative to the cell's lowest corner.
#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    normal: Vec3,
}

/// Works out the corner of the surface at the lowest x and z of a cell. All four cells around it come
/// to the same answer, so there are no cracks.
fn corner(water: &Water, cell: IVec3) -> Corner {
    let (mut sum, mut count, mut full) = (0.0, 0.0, false);
    let (mut walls, mut slope) = (Vec3::ZERO, Vec3::ZERO);
    for (x, z) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
        let near = cell + IVec3::new(x, 0, z);
        let side = Vec3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5) * 2.0;
        let level = match water.look(near) {
            Look::Wall => {
                walls += side;
                continue;
            }
            // The surface slopes down to dry ground, but it doesn't reach out over an edge.
            Look::Dry if falls(water, near) => continue,
            Look::Dry => 0.0,
            Look::Wet { level, .. } => {
                full |= water.look(near + IVec3::Y).is_wet() || falls(water, near);
                level
            }
        };
        sum += level;
        count += 1.0;
        slope -= side * level * 0.5;
    }
    let height = if full {
        1.0
    } else {
        sum / f32::max(count, 1.0)
    };
    // Walls on opposite sides cancel out.
    let reach = walls.clamp(Vec3::NEG_ONE, Vec3::ONE) * OVERLAP;
    let flat = walls != Vec3::ZERO || full;
    Corner {
        at: reach.with_y(height.max(0.04)),
        normal: if flat {
            Vec3::Y
        } else {
            (slope + Vec3::Y).normalize()
        },
    }
}

/// Builds the surface of the water in one chunk, in world space.
pub fn build(water: &Water, chunk: usize) -> Surface {
    let mut surface = Surface::default();
    let start = water.chunk_start(chunk).as_ivec3();
    for y in 0..CHUNK as i32 {
        for z in 0..CHUNK as i32 {
            for x in 0..CHUNK as i32 {
                let cell = start + IVec3::new(x, y, z);
                if let Look::Wet { level, stir } = water.look(cell) {
                    add_cell(&mut surface, water, cell, level, stir);
                }
            }
        }
    }
    surface
}

fn add_cell(surface: &mut Surface, water: &Water, cell: IVec3, level: f32, stir: f32) {
    // Going round, so that each side lies between a corner and the next one.
    const SIDES: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];
    let covered = water.look(cell + IVec3::Y).is_wet();
    let looks = SIDES.map(|side| water.look(cell + side));
    if covered && looks.iter().all(|look| *look != Look::Dry) {
        return;
    }
    let falling = falls(water, cell);
    let foam = if falling { 1.0 } else { stir };
    let deep = water.look(cell - IVec3::Y).is_wet();
    let uv = [foam, if deep { 1.0 } else { level }];
    let base = water.origin + cell.as_vec3();
    let offsets = [IVec3::ZERO, IVec3::X, IVec3::new(1, 0, 1), IVec3::Z];
    let mut corners = offsets.map(|offset| {
        let mut corner = corner(water, cell + offset);
        corner.at += offset.as_vec3();
        corner
    });
    if falling && level < FULL_STREAM && !looks.iter().any(|look| look.is_wet()) {
        // A trickle on its own is thinner than a cell.
        let width = (level / FULL_STREAM).sqrt().max(0.15);
        for (corner, offset) in corners.iter_mut().zip(offsets) {
            let middle = Vec3::new(0.5, 0.0, 0.5);
            let out = (offset.as_vec3() - middle) * width;
            corner.at = (middle + out).with_y(corner.at.y);
        }
    }

    if !covered {
        // Anticlockwise from above.
        let order = [0, 3, 2, 1];
        surface.quad(
            order.map(|k| base + corners[k].at),
            order.map(|k| corners[k].normal),
            uv,
        );
    }
    // Falling water leaves gaps, which would make it look like a stack of bricks.
    let bottom = if falling { -1.0 } else { 0.0 };
    for (k, side) in SIDES.into_iter().enumerate() {
        if looks[k] != Look::Dry {
            continue;
        }
        let (a, b) = (corners[k].at, corners[(k + 1) % 4].at);
        let wall = [a.with_y(bottom), a, b, b.with_y(bottom)];
        surface.quad(wall.map(|p| base + p), [side.as_vec3(); 4], uv);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::tests::{from_glb, shoot};

    /// Every triangle has to face the way its normals point, or it would be invisible.
    fn check(water: &Water, chunks: &[usize]) -> usize {
        let mut count = 0;
        for &chunk in chunks {
            let surface = build(water, chunk);
            let corners = surface.positions.chunks_exact(3);
            for (corners, normals) in corners.zip(surface.normals.chunks_exact(3)) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(corners[k]));
                let facing = (b - a).cross(c - a);
                assert!(facing.dot(Vec3::from(normals[0])) > -1e-4);
                count += 1;
            }
        }
        count
    }

    #[test]
    fn still_water_is_flat_and_flowing_water_has_no_wrong_sides() {
        let (mut world, level) = from_glb(include_bytes!("../assets/scenes/scene4.glb"));
        let mut water = Water::new(&level.water, &world).unwrap();
        let chunks = water.take_dirty(usize::MAX);
        check(&water, &chunks);
        for chunk in chunks {
            for [_, y, _] in build(&water, chunk).positions {
                // The glass tower is a little lower than the skyscrapers.
                assert!((y - 108.5).abs() < 1e-3 || (y - 103.5).abs() < 1e-3, "{y}");
            }
        }

        shoot(&mut world, Vec3::new(45.0, 106.0, 100.0), Vec3::NEG_Z);
        for _ in 0..90 {
            let changed = std::mem::take(&mut world.changed);
            water.step(&world, &changed);
        }
        let chunks = water.take_dirty(usize::MAX);
        assert!(check(&water, &chunks) > 100);
    }
}
