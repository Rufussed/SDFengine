//! Gives small pieces a finer grid when a blade cuts them. A slot is never narrower than a cell, and bits of few cells
//! are discarded, so in a grid that is only a few cells across, both halves would be gone.

use crate::{
    piece::{Piece, Skin, interpolate},
    surface_style::SurfaceStyle,
};
use glam::{UVec3, Vec3};
use std::sync::Arc;

/// A piece gets a finer grid until it is about this many cells across, where it is thinnest...
const ACROSS: f32 = 8.0;
/// ...but never one with nodes closer together than this, in metres, which is as fine as ragdolls are...
const FINEST: f32 = 0.025;
/// ...nor one with more nodes than this, to keep cuts fast.
const MOST_NODES: u32 = 12_000;
/// Every cell can become this many along each axis at once.
const MOST_PARTS: u32 = 8;

impl Piece {
    /// Into how many cells along each axis its cells should be cut up before a blade goes through. 1 if they are fine
    /// enough.
    pub(crate) fn parts_for_blade(&self) -> u32 {
        // Its box is big enough. This settles it for everything big without looking at the grid.
        let fits = |parts: u32| {
            let nodes = ((self.dims - 1) * parts + 1).as_vec3().element_product();
            nodes <= MOST_NODES as f32 && self.cell / parts as f32 > FINEST * 0.99
        };
        if !fits(2) {
            return 1;
        }
        let across = self.extent().min_element() / self.cell;
        let mut parts = 1;
        while parts < MOST_PARTS && across * (parts as f32) < ACROSS && fits(parts * 2) {
            parts *= 2;
        }
        parts
    }

    /// The same shape in a finer grid, with every cell cut into this many along each axis. It isn't recentred.
    pub(crate) fn refined(&self, parts: u32) -> Self {
        let dims = (self.dims - 1) * parts + 1;
        let cell = self.cell / parts as f32;
        // Flat triangles stay as big as they were.
        let has_facets = matches!(
            self.style.outside,
            SurfaceStyle::Faceted | SurfaceStyle::FlatShaded
        );
        // The values of a grid that starts at `corner` in the tower, at the new nodes.
        let sample = |grid: &[f32], from: UVec3, corner: Vec3| {
            let corner_node = (corner / self.cell).round();
            let shift = (self.tower_corner - corner) / self.cell;
            let nodes = (0..dims.z).flat_map(|z| {
                (0..dims.y).flat_map(move |y| (0..dims.x).map(move |x| UVec3::new(x, y, z)))
            });
            let values = nodes.map(|n| {
                let node = n.as_vec3() / parts as f32 + shift;
                if has_facets {
                    faceted(grid, from, node, corner_node)
                } else {
                    interpolate(grid, from, node)
                }
            });
            Arc::new(values.collect::<Vec<f32>>())
        };
        // Only the part of the old outside that this piece is from, so that both grids are equally fine.
        let skin = self.skin.as_deref().map(|skin| {
            Arc::new(Skin {
                dims,
                grid: sample(&skin.grid, skin.dims, skin.corner),
                corner: self.tower_corner,
                model: None,
            })
        });
        Self {
            cell,
            dims,
            grid: sample(&self.grid, self.dims, self.tower_corner),
            skin,
            ..self.clone()
        }
    }
}

/// The value between the nodes of a grid that is drawn with flat triangles, as in `faceted` of the game's `piece.wesl`.
fn faceted(grid: &[f32], dims: UVec3, node: Vec3, corner: Vec3) -> f32 {
    let last = (dims - 1).as_vec3();
    let node = node.clamp(Vec3::ZERO, last);
    let cell = node.floor().min(last - 1.0);
    let odd = (cell + corner).rem_euclid(Vec3::splat(2.0));
    let even = cell + odd;
    let way = 1.0 - 2.0 * odd;
    let f = (node - even).abs();
    // Along the axes to the opposite corner of the cell, the longest way first.
    let mut axes = [0, 1, 2];
    axes.sort_by(|&a, &b| f[b].total_cmp(&f[a]));
    let value = |n: Vec3| {
        let n = n.round().as_uvec3();
        grid[(n.x + dims.x * (n.y + dims.y * n.z)) as usize]
    };
    let mut at = even;
    let mut before = value(at);
    let mut sum = before;
    for axis in axes {
        at[axis] += way[axis];
        let here = value(at);
        sum += (here - before) * f[axis];
        before = here;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::EVERYWHERE;

    fn rock() -> Piece {
        let mut rock = Piece::with_cell(Vec3::new(1.0, 0.8, 0.9), 0.1);
        rock.carve_shape(EVERYWHERE, |p| {
            0.42 - (p * Vec3::new(1.0, 1.2, 1.1)).length()
        });
        rock.keep_skin();
        rock
    }

    #[test]
    fn a_finer_grid_has_the_same_shape() {
        for style in [SurfaceStyle::Smooth, SurfaceStyle::Faceted] {
            let mut rock = rock();
            rock.style.outside = style;
            let fine = rock.refined(4);
            assert_eq!((fine.size() - rock.size()).abs().max_element() < 1e-5, true);
            for (n, &d) in rock.grid.iter().enumerate() {
                let n = n as u32;
                let across = rock.dims.x * rock.dims.y;
                let n = UVec3::new(n % rock.dims.x, n % across / rock.dims.x, n / across);
                let same = fine.grid[fine.index(n * 4)];
                assert!((same - d).abs() < 1e-5, "{style:?} at {n}: {same}, not {d}");
            }
            let skin = fine.skin.as_ref().unwrap();
            assert!(skin.dims == fine.dims && skin.grid == fine.grid);
        }
    }

    #[test]
    fn only_small_pieces_get_a_finer_grid() {
        let parts = |size: Vec3, cell: f32| Piece::with_cell(size, cell).parts_for_blade();
        // A leg of a bench, a block of a castle, a crate, a tower.
        assert_eq!(parts(Vec3::new(0.3, 0.5, 0.5), 0.1), 4);
        assert_eq!(parts(Vec3::new(4.0, 2.0, 2.0), 0.5), 2);
        assert_eq!(parts(Vec3::ONE, 1.0 / 12.0), 1);
        assert_eq!(parts(Vec3::new(10.0, 40.0, 10.0), 0.5), 1);
        // As fine as it gets.
        assert_eq!(parts(Vec3::splat(0.1), 0.025), 1);
    }
}
