//! A coarse picture of a piece, for working out what carries what: the solid in it divided into
//! blocks of a few metres, and how much of it joins each block to the next.
//!
//! `strain.rs` uses it. A building of millions of grid nodes comes down to some thousands of blocks.

use crate::maths;
use crate::piece::Piece;
use glam::{UVec3, Vec3};

/// A block is at least this many grid cells wide, unless the piece is thinner than that.
const CELLS: u32 = 8;
/// No block is empty or joined for less than this share of a cell.
const LEAST: f32 = 0.5;

/// The solid in one part of a piece.
#[derive(Clone)]
pub struct Block {
    pub mass: f32,
    /// Its centre of mass, relative to that of the piece.
    pub centre: Vec3,
    /// The middle of the space that the block has, solid or not.
    pub middle: Vec3,
}

/// What joins two blocks: the thinnest cross-section between their middles.
#[derive(Clone)]
pub struct Joint {
    pub blocks: [usize; 2],
    /// The direction from the first to the second: 0, 1 or 2 for the x, y or z axis.
    pub axis: usize,
    pub patch: Patch,
}

/// A flat patch of material, square to one of the axes.
#[derive(Clone, Copy, Default)]
pub struct Patch {
    /// In square metres.
    pub area: f32,
    /// Its middle, relative to the centre of mass of the piece.
    pub centre: Vec3,
    /// The mean square distance from the middle, along each axis.
    pub spread: Vec3,
    /// How far it reaches from the middle, along each axis.
    pub half: Vec3,
}

#[derive(Clone)]
pub struct Blocks {
    pub blocks: Vec<Block>,
    pub joints: Vec<Joint>,
    /// The size of a block, in metres.
    pub size: Vec3,
    count: UVec3,
    /// Which block is where, or `NONE`.
    at: Vec<u32>,
}

const NONE: u32 = u32::MAX;

impl Blocks {
    pub fn new(piece: &Piece) -> Self {
        let cells = piece.dims - 1;
        let count = (cells / CELLS).max(UVec3::ONE);
        let grid = Layers::count(piece, count);

        let slots = count.element_product() as usize;
        let mut at = vec![NONE; slots];
        let mut blocks = Vec::new();
        let size = piece.size() / count.as_vec3();
        for (slot, &(volume, moment)) in grid.volumes.iter().enumerate() {
            if volume > LEAST {
                at[slot] = blocks.len() as u32;
                blocks.push(Block {
                    mass: volume * maths::powi(piece.cell, 3) * piece.density,
                    centre: piece.min + moment / volume * piece.cell,
                    middle: piece.min + (place_of(slot, count).as_vec3() + 0.5) * size,
                });
            }
        }
        let mut found = Self {
            blocks,
            joints: Vec::new(),
            size,
            count,
            at,
        };
        for axis in 0..3 {
            found.join_along(piece, &grid, axis);
        }
        found
    }

    /// The block that a point is in, or the nearest one beside it.
    pub fn block_at(&self, piece: &Piece, p: Vec3) -> Option<usize> {
        let last = self.count.as_ivec3() - 1;
        let n = ((p - piece.min) / self.size).floor().as_ivec3();
        let n = n.clamp(glam::IVec3::ZERO, last);
        let block = |n: glam::IVec3| {
            let inside = n.cmpge(glam::IVec3::ZERO).all() && n.cmple(last).all();
            let slot = inside.then(|| slot_of(n.as_uvec3(), self.count))?;
            (self.at[slot] != NONE).then_some(self.at[slot] as usize)
        };
        block(n).or_else(|| {
            let around = (-1..=1).flat_map(|z| {
                (-1..=1).flat_map(move |y| (-1..=1).map(move |x| glam::IVec3::new(x, y, z)))
            });
            let to_block = |i: &usize| self.blocks[*i].centre.distance_squared(p);
            around
                .filter_map(|step| block(n + step))
                .min_by(|a, b| to_block(a).total_cmp(&to_block(b)))
        })
    }

    /// Finds the joints between blocks that are next to each other along an axis.
    fn join_along(&mut self, piece: &Piece, grid: &Layers, axis: usize) {
        let mut step = UVec3::ZERO;
        step[axis] = 1;
        for slot in 0..self.at.len() {
            let n = place_of(slot, self.count);
            if n[axis] + 1 >= self.count[axis] {
                continue;
            }
            let pair = [slot, slot_of(n + step, self.count)].map(|slot| self.at[slot]);
            if pair.contains(&NONE) {
                continue;
            }
            // From the middle of one to the middle of the other.
            let cells = piece.dims[axis] - 1;
            let middle = |i: u32| (2 * i + 1) * cells / (2 * self.count[axis]);
            let area = |layer: u32| grid.area(axis, n, layer);
            // Of equal layers, the one closest to the boundary between the two.
            let boundary = (n[axis] + 1) * cells / self.count[axis];
            let (from, to) = (middle(n[axis]), middle(n[axis] + 1));
            let thinnest = (from..=to).min_by(|&a, &b| {
                let by_area = area(a).total_cmp(&area(b));
                by_area.then(a.abs_diff(boundary).cmp(&b.abs_diff(boundary)))
            });
            let Some(layer) = thinnest.filter(|&layer| area(layer) > LEAST) else {
                continue;
            };
            self.joints.push(Joint {
                blocks: pair.map(|i| i as usize),
                axis,
                patch: measure(piece, self.count, n, axis, layer),
            });
        }
    }
}

fn slot_of(n: UVec3, count: UVec3) -> usize {
    (n.x + count.x * (n.y + count.y * n.z)) as usize
}

fn place_of(slot: usize, count: UVec3) -> UVec3 {
    let slot = slot as u32;
    UVec3::new(
        slot % count.x,
        slot / count.x % count.y,
        slot / count.x / count.y,
    )
}

/// Which block each node along one axis is in.
fn blocks_along(nodes: u32, count: u32) -> Vec<u32> {
    let cells = nodes - 1;
    let block = |i: u32| (i * count / cells).min(count - 1);
    (0..nodes).map(block).collect()
}

/// Nodes on the outside of the box only stand for the half of their cell that is inside.
fn share(i: u32, nodes: u32) -> f32 {
    if i == 0 || i + 1 == nodes { 0.5 } else { 1.0 }
}

/// How much solid there is in every layer of nodes of every block, along each of the axes.
struct Layers {
    count: UVec3,
    dims: UVec3,
    /// In cells. The number along the axis itself is that of the node, and not that of the block.
    areas: [Vec<f32>; 3],
    /// Of each block, in cells, and the sum of where that is.
    volumes: Vec<(f32, Vec3)>,
}

impl Layers {
    fn count(piece: &Piece, count: UVec3) -> Self {
        let dims = piece.dims;
        let size = |axis: usize| {
            let mut size = count;
            size[axis] = dims[axis];
            size.element_product() as usize
        };
        let mut areas = [0, 1, 2].map(|axis| vec![0.0; size(axis)]);
        let mut volumes = vec![(0.0, Vec3::ZERO); count.element_product() as usize];
        let [bx, by, bz] = [0, 1, 2].map(|axis| blocks_along(dims[axis], count[axis]));
        // Material too thin to be seen carries nothing.
        let deep = -0.2 * piece.cell;
        for (row, distances) in piece.grid.chunks_exact(dims.x as usize).enumerate() {
            let (y, z) = (row as u32 % dims.y, row as u32 / dims.y);
            let (block_y, block_z) = (by[y as usize], bz[z as usize]);
            let (sy, sz) = (share(y, dims.y), share(z, dims.z));
            let along_x = (dims.x * (block_y + count.y * block_z)) as usize;
            let along_y = (count.x * (y + dims.y * block_z)) as usize;
            let along_z = (count.x * (block_y + count.y * z)) as usize;
            let blocks = (count.x * (block_y + count.y * block_z)) as usize;
            let mut start = 0;
            for block in 0..count.x as usize {
                let length = bx[start..]
                    .iter()
                    .take_while(|&&b| b == block as u32)
                    .count();
                let (mut solid, mut sum) = (0.0, 0.0);
                for (x, &d) in (start..).zip(&distances[start..start + length]) {
                    if d <= deep {
                        let sx = share(x as u32, dims.x);
                        areas[0][along_x + x] += sy * sz;
                        solid += sx;
                        sum += sx * x as f32;
                    }
                }
                start += length;
                areas[1][along_y + block] += solid * sz;
                areas[2][along_z + block] += solid * sy;
                let weight = sy * sz;
                let (volume, moment) = &mut volumes[blocks + block];
                *volume += solid * weight;
                *moment += Vec3::new(sum, solid * y as f32, solid * z as f32) * weight;
            }
        }
        Self {
            count,
            dims,
            areas,
            volumes,
        }
    }

    /// The solid part of one layer of nodes, among those of block `n` across the axis, in cells.
    fn area(&self, axis: usize, mut n: UVec3, layer: u32) -> f32 {
        let mut size = self.count;
        size[axis] = self.dims[axis];
        n[axis] = layer;
        self.areas[axis][slot_of(n, size)]
    }
}

/// Looks at the layer that joins block `n` to the next one more closely.
fn measure(piece: &Piece, count: UVec3, n: UVec3, axis: usize, layer: u32) -> Patch {
    let cells = piece.dims - 1;
    let mut lo = UVec3::ZERO;
    let mut hi = UVec3::ZERO;
    for i in 0..3 {
        // The same nodes as `blocks_along` gives the block.
        lo[i] = (n[i] * cells[i]).div_ceil(count[i]);
        hi[i] = if n[i] + 1 == count[i] {
            cells[i]
        } else {
            ((n[i] + 1) * cells[i]).div_ceil(count[i]) - 1
        };
    }
    (lo[axis], hi[axis]) = (layer, layer);
    let deep = -0.2 * piece.cell;
    let (mut area, mut sum, mut squares) = (0.0, Vec3::ZERO, Vec3::ZERO);
    let (mut first, mut last) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for z in lo.z..=hi.z {
        for y in lo.y..=hi.y {
            let row = (piece.dims.x * (y + piece.dims.y * z)) as usize;
            for x in lo.x..=hi.x {
                if piece.grid[row + x as usize] > deep {
                    continue;
                }
                let p = UVec3::new(x, y, z);
                let weight: f32 = (0..3)
                    .filter(|&i| i != axis)
                    .map(|i| share(p[i], piece.dims[i]))
                    .product();
                let p = p.as_vec3();
                area += weight;
                sum += p * weight;
                squares += p * p * weight;
                first = first.min(p - 0.5);
                last = last.max(p + 0.5);
            }
        }
    }
    let area = area.max(1e-3);
    let centre = sum / area;
    let mut across = Vec3::ONE;
    across[axis] = 0.0;
    // Every node stands for a square, and not for a point.
    let spread = (squares / area - centre * centre + 1.0 / 12.0).max(Vec3::ZERO) * across;
    let (first, last) = (first.max(Vec3::ZERO), last.min(cells.as_vec3()));
    Patch {
        area: area * maths::powi(piece.cell, 2),
        centre: piece.min + centre * piece.cell,
        spread: spread * maths::powi(piece.cell, 2),
        half: (centre - first).max(last - centre) * across * piece.cell,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    #[test]
    fn a_whole_piece_is_joined_all_through() {
        let piece = Piece::cuboid(Vec3::new(12.0, 40.0, 8.0));
        let blocks = Blocks::new(&piece);
        assert_eq!(blocks.blocks.len(), 3 * 10 * 2);
        assert_eq!(blocks.joints.len(), 2 * 10 * 2 + 3 * 9 * 2 + 3 * 10);
        let mass: f32 = blocks.blocks.iter().map(|b| b.mass).sum();
        assert!((mass / piece.mass - 1.0).abs() < 1e-3, "{mass}");
        for y in [-18.0, 0.0, 18.0] {
            let area: f32 = (blocks.joints.iter())
                .filter(|j| j.axis == 1 && (j.patch.centre.y - y).abs() <= 2.0)
                .map(|j| j.patch.area)
                .sum();
            assert!(area > 80.0, "{area} at {y}");
        }
    }

    #[test]
    fn a_neck_is_found_wherever_it_is_and_measured() {
        for at in [-3.3, 0.1, 4.6] {
            let mut piece = Piece::cuboid(Vec3::new(24.0, 8.0, 8.0));
            // Leaves 2 x 2 m in the middle.
            for side in [Vec3::Y, Vec3::Z] {
                for sign in [-1.0, 1.0] {
                    let half = Vec3::new(0.8, 6.0, 6.0) - side * 3.0;
                    piece.carve_box(Vec3::X * at + side * sign * 4.0, Quat::IDENTITY, half);
                }
            }
            piece.recentre();
            let blocks = Blocks::new(&piece);
            let at = at + piece.box_centre().x;
            let through = |j: &&Joint| j.axis == 0 && (j.patch.centre.x - at).abs() < 1.0;
            let area: f32 = blocks
                .joints
                .iter()
                .filter(through)
                .map(|j| j.patch.area)
                .sum();
            assert!((2.0..7.0).contains(&area), "{area} at {at}");
        }
    }
}
