//! The mesh of the water's surface, one chunk of cells at a time.
//!
//! Each cell gets a density, which is over a half inside the water. The surface runs between the
//! middles of the cells, where the density comes to a half, so it is round where blocks would have
//! corners. The method is known as surface nets: every group of 2 x 2 x 2 cells that the surface
//! passes through gets one vertex, in the middle of the spots where it crosses.

use crate::water::{CHUNK, Look, Water};
use bevy::math::{IVec3, UVec3, Vec3};

/// How far the surface reaches into the walls around it. Cells don't follow round walls exactly, and
/// this hides the gaps.
const OVERLAP: f32 = 0.3;
/// Water that isn't falling is drawn at least this deep, in metres.
const SHALLOWEST: f32 = 0.04;
/// Cells on each side of a chunk that its surface depends on.
pub const RIM: i32 = 1;
pub const SIDE: usize = CHUNK as usize + 2 * RIM as usize;

/// Vertices for the renderer. Every three make a triangle.
#[derive(Default)]
pub struct Surface {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Foam, from 0 to 1, and how deep the water is, up to 1.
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
            depth: if water.look(cell - IVec3::Y).is_wet() {
                1.0
            } else {
                level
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

/// The cells of a chunk and those around it.
struct Block {
    samples: Vec<Sample>,
    /// World position of the middle of the first of them.
    first: Vec3,
    /// Size of a cell in metres.
    size: f32,
}

impl Block {
    /// `None` if there is no water in it.
    fn new(water: &Water, chunk: usize) -> Option<Self> {
        let start = water.chunk_start(chunk).as_ivec3() - RIM;
        let cells = || {
            let side = 0..SIDE as i32;
            let rows = side
                .clone()
                .flat_map(move |y| (0..SIDE as i32).map(move |z| (y, z)));
            rows.flat_map(move |(y, z)| side.clone().map(move |x| start + IVec3::new(x, y, z)))
        };
        // One layer more on top, because water there falls into this chunk.
        let above = IVec3::Y;
        if !cells().any(|cell| water.look(cell).is_wet() || water.look(cell + above).is_wet()) {
            return None;
        }
        Some(Self {
            samples: cells().map(|cell| sample(water, cell)).collect(),
            first: water.origin + start.as_vec3() + 0.5,
            size: 1.0,
        })
    }

    fn at(&self, n: UVec3) -> &Sample {
        &self.samples[n.x as usize + SIDE * (n.z as usize + SIDE * n.y as usize)]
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
            (foam + cell.foam, depth + cell.depth, n + 1.0)
        });
        let wet = f32::max(wet, 1.0);
        Vertex {
            at: self.first + (n.as_vec3() + sum / f32::max(count, 1.0) + reach) * self.size,
            normal: (-slope).normalize_or(Vec3::Y),
            uv: [foam / wet, depth / wet],
        }
    }
}

/// Whether the surface between the cell `inside` the water and the one outside can be seen.
fn shows(inside: &Sample, outside: &Sample, upwards: bool) -> bool {
    // Where water stands less than half a cell deep, its surface is between that and the ground.
    let shallow = inside.wall && outside.wet && upwards;
    shallow || !inside.wall && !outside.wall
}

/// Builds the surface of the water in one chunk, in world space.
pub fn build(water: &Water, chunk: usize) -> Surface {
    Block::new(water, chunk).map_or_else(Surface::default, |block| block.surface())
}

/// The same for any other water. `samples` are for the cells of the chunk and `RIM` more on each side,
/// x varying fastest, then z, then y, `first` is the middle of the first of them, and `size` that of a cell in metres.
pub fn build_from(samples: Vec<Sample>, first: Vec3, size: f32) -> Surface {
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
                        let around = [n - u - v, n - v, n, n - u].map(|n| block.vertex(n));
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
mod tests {
    use super::*;
    use crate::structure::tests::{from_glb, shoot};

    /// Triangles have to face the way their normals point, or they would be invisible. The odd one
    /// may be folded over where thin streams meet.
    fn check(water: &Water, chunks: &[usize]) -> usize {
        let (mut count, mut wrong) = (0, 0);
        for &chunk in chunks {
            let surface = build(water, chunk);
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
