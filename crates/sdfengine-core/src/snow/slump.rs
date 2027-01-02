//! How prints round out in layers that take them less well than snow, such as sand. What is too steep slides down, and what is
//! bent too sharply, as the edge of a print, gets round. The lower the `imprint`, the flatter and rounder it gets.
//!
//! Nothing overhangs in a layer, as a print also takes away what is above it. So all of this is about how high it is in
//! each column of nodes. Those heights are kept in one list for the whole layer, and then put into the grids of the tiles.

use super::{Layer, ROUND, TILE};
use glam::{IVec2, UVec2, UVec3, Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeSet;

/// It only slumps every so many steps, and then goes this many times over all that moves.
const EVERY: u32 = 3;
const TIMES: usize = 5;
/// The steepest slope that stays, as height per width, at an imprint of 0. It gets steeper without end up to 1.
const SLOPE: f32 = 0.42;
/// The sharpest edge that stays there, as its radius in metres. It is 0 at 1.
const BEND: f32 = 0.11;
/// Layers that take prints better than this are as crisp as snow, and never slump.
const CRISP: f32 = 0.99;
/// The share of what is too much that goes each time. More than this would make ripples.
const SLIDES: f32 = 0.16;
const BENDS: f32 = 0.4;
/// It rests once no column moves more than this in a turn, in metres.
const RESTS: f32 = 1e-4;

/// The columns around one, and how far away they are, in cells.
const AROUND: [(IVec2, f32); 8] = [
    (IVec2::new(1, 0), 1.0),
    (IVec2::new(-1, 0), 1.0),
    (IVec2::new(0, 1), 1.0),
    (IVec2::new(0, -1), 1.0),
    (IVec2::new(1, 1), std::f32::consts::SQRT_2),
    (IVec2::new(1, -1), std::f32::consts::SQRT_2),
    (IVec2::new(-1, 1), std::f32::consts::SQRT_2),
    (IVec2::new(-1, -1), std::f32::consts::SQRT_2),
];

/// What moves in a layer.
#[derive(Default)]
pub(super) struct Slump {
    /// How high it is at each column of nodes, along x first. Empty until something is pressed in.
    heights: Vec<f32>,
    /// The tiles in which it may still move.
    pub(super) restless: BTreeSet<usize>,
}

impl Layer {
    /// How many columns of nodes there are along x and z. The outermost are those that the tiles there only look at.
    fn columns(&self) -> UVec2 {
        self.count * TILE + 2
    }

    fn slumps(&self) -> bool {
        self.imprint < CRISP
    }

    /// Where a column is.
    fn column_at(&self, n: UVec2) -> Vec2 {
        (n.as_vec2() - 0.5) * self.cell
    }

    /// Whether a column is at the edge of the layer, which keeps its shape.
    fn is_edge(&self, n: UVec2) -> bool {
        let at = self.column_at(n);
        let margin = ROUND + 2.0 * self.cell;
        at.min_element() < margin || at.cmpgt(self.size.xz() - margin).any()
    }

    /// How high a column of a grid is.
    fn height_in(&self, column: &[f32]) -> f32 {
        let y = |n: usize| (n as f32 - 0.5) * self.cell;
        let top = (0..column.len() - 1).rfind(|&n| column[n] < 0.0 && column[n + 1] >= 0.0);
        top.map_or(0.0, |n| {
            y(n) + self.cell * column[n] / (column[n] - column[n + 1])
        })
    }

    /// Something changed it between these corners, so it may slide there.
    pub(super) fn unsettle(&mut self, (lo, hi): (Vec3, Vec3)) {
        if !self.slumps() {
            return;
        }
        let columns = self.columns();
        if self.slump.heights.is_empty() {
            self.slump.heights = vec![self.size.y; columns.element_product() as usize];
            (0..self.tiles.len()).for_each(|tile| self.look_up_heights(tile));
        }
        for tile in 0..self.tiles.len() {
            let (from, to) = self.square(tile);
            let is_near =
                hi.xz().cmpge(from - self.cell).all() && lo.xz().cmple(to + self.cell).all();
            if is_near && self.tiles[tile].is_some() {
                self.look_up_heights(tile);
                self.slump.restless.insert(tile);
            }
        }
    }

    /// Notes how high the columns of a tile are.
    fn look_up_heights(&mut self, tile: usize) {
        let Some(grid) = self.tiles[tile].take() else {
            return;
        };
        let first = self.place_of(tile) * TILE;
        let across = self.columns().x;
        for (n, column) in grid.chunks_exact(self.dims.y as usize).enumerate() {
            let at = first + UVec2::new(n as u32 % self.dims.x, n as u32 / self.dims.x);
            self.slump.heights[(at.x + across * at.y) as usize] = self.height_in(column);
        }
        self.tiles[tile] = Some(grid);
    }

    /// Lets it slide a little. Returns where anything did, as boxes in its own axes.
    pub(super) fn slump(&mut self, step: u32) -> Vec<(Vec3, Vec3)> {
        if self.slump.restless.is_empty() || !step.is_multiple_of(EVERY) {
            return Vec::new();
        }
        let before = self.slump.restless.clone();
        let mut moved = BTreeSet::new();
        for _ in 0..TIMES {
            // All of it looks at how high it was before, so the order makes no difference.
            let turns: Vec<_> = (self.slump.restless.iter())
                .map(|&tile| (tile, self.slid(tile)))
                .collect();
            for (tile, changes) in turns {
                let first = self.place_of(tile) * TILE + 1;
                for (n, height) in changes {
                    let index = (n.x + self.columns().x * n.y) as usize;
                    if (self.slump.heights[index] - height).abs() > RESTS / TIMES as f32 {
                        moved.insert(tile);
                        // The tiles beside it have the nodes along the edge as well.
                        let inner = (n - first).as_ivec2();
                        let side = |n: i32| i32::from(n >= TILE as i32 - 2) - i32::from(n < 2);
                        self.stir(tile, IVec2::new(side(inner.x), side(inner.y)), &mut moved);
                    }
                    self.slump.heights[index] = height;
                }
            }
            self.slump.restless.extend(&moved);
        }
        let shown: Vec<usize> = before.union(&moved).copied().collect();
        for &tile in &shown {
            self.take_heights(tile);
        }
        self.slump.restless = moved;
        let areas = shown.iter().map(|&tile| {
            let (lo, hi) = self.square(tile);
            (
                Vec3::new(lo.x, 0.0, lo.y),
                Vec3::new(hi.x, self.size.y, hi.y),
            )
        });
        areas.collect()
    }

    /// Adds the tiles on these sides of one, and at the corner between them.
    fn stir(&self, tile: usize, side: IVec2, moved: &mut BTreeSet<usize>) {
        let place = self.place_of(tile).as_ivec2();
        for way in [side.with_y(0), side.with_x(0), side] {
            let to = place + way;
            if way != IVec2::ZERO && to.min_element() >= 0 && to.cmplt(self.count.as_ivec2()).all()
            {
                moved.insert((to.x + self.count.x as i32 * to.y) as usize);
            }
        }
    }

    /// How high the columns of a tile are after a moment, as far as that is another height than now.
    fn slid(&self, tile: usize) -> Vec<(UVec2, f32)> {
        let loose = (1.0 - self.imprint).max(0.0);
        let steepest = SLOPE / loose * self.cell;
        // How far a column is from the middle of the four around it, in an edge of that radius.
        let bent = self.cell * self.cell / (2.0 * BEND * loose);
        let across = self.columns().x;
        let heights = &self.slump.heights;
        let height = |n: UVec2| heights[(n.x + across * n.y) as usize];
        let first = self.place_of(tile) * TILE + 1;
        let columns = (0..TILE * TILE).map(|n| first + UVec2::new(n % TILE, n / TILE));
        let inner = columns.filter(|&n| !self.is_edge(n));
        let moved = inner.filter_map(|n| {
            let here = height(n);
            let (mut slides, mut beside) = (0.0, 0.0);
            for (way, far) in AROUND {
                let to = (n.as_ivec2() + way).as_uvec2();
                let other = height(to) - here;
                if far == 1.0 {
                    beside += other * 0.25;
                }
                let most = steepest * far;
                if other.abs() > most && !self.is_edge(to) {
                    slides += (other - most.copysign(other)) * SLIDES / (far * far);
                }
            }
            let bends = (beside - beside.clamp(-bent, bent)) * BENDS;
            // Sliding makes edges round by itself as long as it goes on.
            let change = if slides == 0.0 { bends } else { slides };
            (change != 0.0).then_some((n, here + change))
        });
        moved.collect()
    }

    /// Puts the heights into the grid of a tile.
    fn take_heights(&mut self, tile: usize) {
        let was_flat = self.tiles[tile].is_none();
        let mut grid = self.tiles[tile]
            .take()
            .unwrap_or_else(|| self.untouched(tile));
        let first = self.place_of(tile) * TILE;
        let columns = self.columns();
        let mut changed = false;
        for (n, column) in grid.chunks_exact_mut(self.dims.y as usize).enumerate() {
            let n = n as u32;
            let at = first + UVec2::new(n % self.dims.x, n / self.dims.x);
            if self.is_edge(at) {
                continue;
            }
            let height = |n: UVec2| self.slump.heights[(n.x + columns.x * n.y) as usize];
            let now = height(at);
            if (self.height_in(column) - now).abs() < 1e-5 {
                continue;
            }
            changed = true;
            let rise = Vec2::new(
                height(at + UVec2::X) - height(at - UVec2::X),
                height(at + UVec2::Y) - height(at - UVec2::Y),
            ) / (2.0 * self.cell);
            let upright = 1.0 / (1.0 + rise.length_squared()).sqrt();
            for (y, d) in column.iter_mut().enumerate() {
                let y = self.node(tile, UVec3::new(0, y as u32, 0)).y;
                *d = (y - now) * upright;
            }
        }
        if changed {
            if !self.waiting.contains(&tile) {
                self.waiting.push_back(tile);
            }
            self.flat_changed |= was_flat;
        }
        if changed || !was_flat {
            self.tiles[tile] = Some(grid);
        }
    }
}
