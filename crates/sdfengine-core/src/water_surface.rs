//! The mesh of the water's surface, one chunk of cells at a time.
//!
//! Each cell gets a density, which is over a half inside the water. The surface runs between the
//! middles of the cells, where the density comes to a half, so it is round where blocks would have
//! corners. The method is known as surface nets: every group of 2 x 2 x 2 cells that the surface
//! passes through gets one vertex, in the middle of the spots where it crosses.

use glam::{UVec3, Vec3};

/// How far the surface reaches into the walls around it. Cells don't follow round walls exactly, and
/// this hides the gaps.
const OVERLAP: f32 = 0.3;
/// Cells along the side of a chunk, which is what gets drawn as one mesh.
pub const CHUNK: u32 = 16;
/// Cells on each side of a chunk that its surface depends on.
pub const RIM: i32 = 1;
pub const SIDE: usize = CHUNK as usize + 2 * RIM as usize;

/// Vertices for the renderer. Every three make a triangle.
#[derive(Default)]
pub struct Surface {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Foam, from 0 to 1, and how deep the water is, in metres.
    pub uvs: Vec<[f32; 2]>,
}

/// What the surface needs to know about a cell.
#[derive(Clone, Copy, Default)]
pub struct Sample {
    /// Over 0.5 inside the water.
    pub density: f32,
    pub wall: bool,
    pub wet: bool,
    pub foam: f32,
    /// In metres, if this is at the surface. Otherwise 0.
    pub depth: f32,
}

impl Sample {
    fn is_air(&self) -> bool {
        !self.wall && !self.wet
    }
}

#[derive(Clone, Copy, Default)]
struct Vertex {
    at: Vec3,
    normal: Vec3,
    uv: [f32; 2],
}

/// The cells of a chunk and those around it.
struct Block {
    samples: Vec<Sample>,
    /// World position of the middle of the first of them.
    first: Vec3,
    /// Size of a cell in metres.
    size: f32,
}

/// Where a cell is in the list of them.
fn place(n: UVec3) -> usize {
    n.x as usize + SIDE * (n.z as usize + SIDE * n.y as usize)
}

impl Block {
    fn at(&self, n: UVec3) -> &Sample {
        &self.samples[place(n)]
    }

    /// The vertex between the 8 cells from `n` up. The surface has to pass between them.
    fn vertex(&self, n: UVec3) -> Vertex {
        let corner = |k: u32| UVec3::new(k & 1, k >> 1 & 1, k >> 2 & 1);
        let cells: [Sample; 8] = std::array::from_fn(|k| *self.at(n + corner(k as u32)));

        // Where the surface crosses the lines from cell to cell.
        let (mut sum, mut count) = (Vec3::ZERO, 0.0);
        // How the density changes along each axis, and on which sides there are walls.
        let (mut slope, mut walls) = (Vec3::ZERO, Vec3::ZERO);
        for axis in 0..3 {
            for k in (0..8u32).filter(|k| k >> axis & 1 == 0) {
                let (a, b) = (&cells[k as usize], &cells[(k | 1 << axis) as usize]);
                walls[axis] += f32::from(u8::from(b.wall)) - f32::from(u8::from(a.wall));
                // A wall can be so thin that there is air right behind it. That's not a surface.
                if a.wall && b.is_air() || b.wall && a.is_air() {
                    continue;
                }
                slope[axis] += b.density - a.density;
                if (a.density > 0.5) != (b.density > 0.5) {
                    let mut p = corner(k).as_vec3();
                    p[axis] = (0.5 - a.density) / (b.density - a.density);
                    sum += p;
                    count += 1.0;
                }
            }
        }
        let reach = walls.with_y(0.0).clamp(Vec3::NEG_ONE, Vec3::ONE) * OVERLAP;

        let wet = cells.iter().filter(|cell| cell.wet);
        let (foam, depth, wet) = wet.fold((0.0, 0.0, 0.0), |(foam, depth, n), cell| {
            (foam + cell.foam, cell.depth.max(depth), n + 1.0)
        });
        let wet = f32::max(wet, 1.0);
        Vertex {
            at: self.first + (n.as_vec3() + sum / f32::max(count, 1.0) + reach) * self.size,
            normal: (-slope).normalize_or(Vec3::Y),
            uv: [foam / wet, depth],
        }
    }
}

/// Whether the surface between the cell `inside` the water and the one outside can be seen.
fn shows(inside: &Sample, outside: &Sample, upwards: bool) -> bool {
    // Where water stands less than half a cell deep, its surface is between that and the ground.
    let shallow = inside.wall && outside.wet && upwards;
    shallow || !inside.wall && !outside.wall
}

/// Builds the surface of the water in one chunk, in world space. `samples` are for the cells of the
/// chunk and `RIM` more on each side, x varying fastest, then z, then y, `first` is the middle of the first of them, and `size` that of a cell in metres.
pub fn build(samples: Vec<Sample>, first: Vec3, size: f32) -> Surface {
    let block = Block {
        samples,
        first,
        size,
    };
    block.surface()
}

impl Block {
    fn surface(&self) -> Surface {
        let block = self;
        let mut surface = Surface::default();
        let axes = [UVec3::X, UVec3::Y, UVec3::Z];
        // Up to six squares share a vertex.
        let mut known: Vec<Option<Vertex>> = vec![None; SIDE.pow(3)];
        let mut vertex = |n: UVec3| *known[place(n)].get_or_insert_with(|| block.vertex(n));
        let cells = 1..=CHUNK;
        for y in cells.clone() {
            for z in cells.clone() {
                for x in cells.clone() {
                    let n = UVec3::new(x, y, z);
                    let cell = block.at(n);
                    for axis in 0..3 {
                        let next = block.at(n + axes[axis]);
                        let inside = cell.density > 0.5;
                        if inside == (next.density > 0.5) {
                            continue;
                        }
                        let (wet, dry) = if inside { (cell, next) } else { (next, cell) };
                        if !shows(wet, dry, inside && axis == 1) {
                            continue;
                        }
                        // The four vertices around the line between the two cells, anticlockwise as seen
                        // from the far end of the axis.
                        let (u, v) = (axes[(axis + 1) % 3], axes[(axis + 2) % 3]);
                        let around = [n - u - v, n - v, n, n - u].map(&mut vertex);
                        let order = if inside {
                            [0, 1, 2, 0, 2, 3]
                        } else {
                            [0, 2, 1, 0, 3, 2]
                        };
                        for vertex in order.map(|k| around[k]) {
                            surface.positions.push(vertex.at.to_array());
                            surface.normals.push(vertex.normal.to_array());
                            surface.uvs.push(vertex.uv);
                        }
                    }
                }
            }
        }
        surface
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        flip::{Flip, tests::flow},
        structure::tests::{from_glb, shoot},
    };

    fn surfaces(water: &Flip) -> Vec<Surface> {
        let chunks = water.dims.map(|n| n.div_ceil(CHUNK));
        let mut surfaces = Vec::new();
        for n in 0..chunks.element_product() {
            let at = UVec3::new(
                n % chunks.x,
                n / (chunks.x * chunks.z),
                n / chunks.x % chunks.z,
            );
            let start = (at * CHUNK).as_ivec3() - RIM;
            let first = water.origin + (start.as_vec3() + 0.5) * water.cell;
            let samples = water.samples(start);
            surfaces.extend(samples.map(|samples| build(samples, first, water.cell)));
        }
        surfaces
    }

    /// Triangles have to face the way their normals point, or they would be invisible. The odd one
    /// may be folded over where thin streams meet.
    pub fn check(surfaces: &[Surface]) -> usize {
        let (mut count, mut wrong) = (0, 0);
        for surface in surfaces {
            let corners = surface.positions.chunks_exact(3);
            for (corners, normals) in corners.zip(surface.normals.chunks_exact(3)) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(corners[k]));
                let facing = (b - a).cross(c - a);
                let normal: Vec3 = normals.iter().map(|n| Vec3::from(*n)).sum();
                wrong += usize::from(facing.dot(normal) < -1e-4);
                count += 1;
            }
        }
        assert!(wrong * 50 <= count, "{wrong} of {count}");
        count
    }

    #[test]
    fn still_water_is_flat_and_flowing_water_has_no_wrong_sides() {
        let (mut world, level) = from_glb(include_bytes!("../tests/data/water-chambers.glb"));
        let mut water = Flip::new(&level.water, &world, level.water_cell).unwrap();
        let still = surfaces(&water);
        assert!(check(&still) > 100);
        for [_, y, _] in still.iter().flat_map(|surface| &surface.positions) {
            // It is 17 m deep.
            assert!((y - 17.0).abs() < 0.3, "{y}");
        }

        let down = Vec3::new(1.0, -1.0, 0.0).normalize();
        shoot(&mut world, Vec3::new(-15.0, 14.0, 0.0), down);
        flow(&mut world, &mut water, 2.0);
        assert!(check(&surfaces(&water)) > 100);
    }
}
