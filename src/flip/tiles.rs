//! The grid in tiles of 4 x 4 x 4 cells. Only the tiles close to water are worked on, so a scene costs
//! as much as the water in it, however big it is.

use bevy::math::UVec3;
use std::ops::Range;

/// Cells along each side of a tile.
pub const TILE: u32 = 4;

/// How a grid divides into tiles. Those at the far ends can be cut off.
#[derive(Clone, Copy)]
pub struct Tiling {
    cells: UVec3,
    tiles: UVec3,
}

impl Tiling {
    pub fn new(cells: UVec3) -> Self {
        let tiles = cells.map(|n| n.div_ceil(TILE));
        Self { cells, tiles }
    }

    pub fn count(self) -> usize {
        self.tiles.element_product() as usize
    }

    /// The first cell of a tile, and the one past its last.
    pub fn cells_of(self, tile: usize) -> (UVec3, UVec3) {
        let (n, row) = (tile as u32, self.tiles.x);
        let at = UVec3::new(n % row, n / (row * self.tiles.z), n / row % self.tiles.z);
        (at * TILE, ((at + 1) * TILE).min(self.cells))
    }

    /// The tiles that have any of the cells from `lo` up to `hi` in them.
    pub fn around(self, lo: UVec3, hi: UVec3) -> impl Iterator<Item = usize> {
        let (lo, hi) = (lo / TILE, hi.map(|n| n.div_ceil(TILE)).min(self.tiles));
        super::walls::all(lo, hi).map(move |n| self.index(n))
    }

    fn tile_of(self, cell: UVec3) -> usize {
        self.index(cell / TILE)
    }

    fn index(self, n: UVec3) -> usize {
        (n.x + self.tiles.x * (n.z + self.tiles.z * n.y)) as usize
    }
}

/// A set of tiles.
pub struct Set {
    has: Vec<bool>,
    list: Vec<u32>,
}

impl Set {
    pub fn new(tiling: Tiling) -> Self {
        Self {
            has: vec![false; tiling.count()],
            list: Vec::new(),
        }
    }

    pub fn insert(&mut self, tile: usize) {
        if !std::mem::replace(&mut self.has[tile], true) {
            self.list.push(tile as u32);
        }
    }

    pub fn has(&self, tile: usize) -> bool {
        self.has[tile]
    }

    pub fn iter(&self) -> impl Iterator<Item = usize> {
        self.list.iter().map(|&tile| tile as usize)
    }

    pub fn list(&self) -> &[u32] {
        &self.list
    }

    pub fn clear(&mut self) {
        for tile in self.list.drain(..) {
            self.has[tile as usize] = false;
        }
    }
}

/// The tiles that there is anything to do in.
pub struct Busy {
    tiling: Tiling,
    /// Those with water in them.
    wet: Set,
    /// The lowest and highest wet cell in each of those.
    extents: Vec<(UVec3, UVec3)>,
    /// And those that it can get to or depends on within a step.
    pub near: Set,
    /// These, and the ones of a step ago, where something may have to be cleared.
    lately: Set,
}

impl Busy {
    pub fn new(cells: UVec3) -> Self {
        let tiling = Tiling::new(cells);
        Self {
            tiling,
            wet: Set::new(tiling),
            extents: vec![(UVec3::ZERO, UVec3::ZERO); tiling.count()],
            near: Set::new(tiling),
            lately: Set::new(tiling),
        }
    }

    /// Starts over with these cells, which have water in them. It depends on what is up to `reach`
    /// cells away.
    pub fn update(&mut self, wet: impl Iterator<Item = UVec3>, reach: u32) {
        self.lately.clear();
        for tile in self.near.iter() {
            self.lately.insert(tile);
        }
        self.wet.clear();
        self.near.clear();
        for cell in wet {
            let tile = self.tiling.tile_of(cell);
            let extent = &mut self.extents[tile];
            if self.wet.has(tile) {
                *extent = (extent.0.min(cell), extent.1.max(cell));
            } else {
                *extent = (cell, cell);
                self.wet.insert(tile);
            }
        }
        for (lo, hi) in self.wet.iter().map(|tile| self.extents[tile]) {
            let lo = lo.saturating_sub(UVec3::splat(reach));
            for tile in self.tiling.around(lo, hi + reach + 1) {
                self.near.insert(tile);
            }
        }
        for tile in self.near.iter() {
            self.lately.insert(tile);
        }
    }

    /// Whether any tile that has cells from `lo` up to `hi` in it is wet.
    pub fn is_wet(&self, lo: UVec3, hi: UVec3) -> bool {
        self.tiling.around(lo, hi).any(|tile| self.wet.has(tile))
    }

    /// The indices of all the cells to work on, in short rows along x.
    pub fn rows(&self) -> impl Iterator<Item = Range<usize>> {
        let Tiling { cells, .. } = self.tiling;
        self.lately.iter().flat_map(move |tile| {
            let (lo, hi) = self.tiling.cells_of(tile);
            (lo.y..hi.y).flat_map(move |y| {
                (lo.z..hi.z).map(move |z| {
                    let row = cells.x * (z + cells.z * y);
                    (row + lo.x) as usize..(row + hi.x) as usize
                })
            })
        })
    }

    pub fn cells(&self) -> impl Iterator<Item = usize> {
        self.rows().flatten()
    }
}
