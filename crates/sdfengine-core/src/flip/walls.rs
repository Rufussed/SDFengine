//! Where the solid things are, as the simulated water sees them: a grid of distances to the nearest
//! solid, with points every half cell. Holes that are shot in something show up in it at once.
//!
//! It is only kept up to date close to water. Elsewhere it is just noted what is out of date, or a
//! falling building would take longer than the water itself.

use super::tiles::{Set, Tiling};
use crate::collections::HashMap;
use crate::physics::{Body, World};
use glam::{Mat3, UVec3, Vec3};

/// Cells with fewer places for particles than this count as walls.
const FEWEST: u32 = 3;
/// Points per cell.
pub const FINE: u32 = 2;
/// Distances past this many cells don't matter.
const FAR: f32 = 1.5;
/// Stands for the ground and anything else that can't be moved.
const NOBODY: u32 = u32::MAX;
/// A body has to move this far before the water takes notice, in cells.
const NOTICEABLE: f32 = 0.2;

pub struct Walls {
    /// Size of a cell in metres.
    size: f32,
    origin: Vec3,
    /// Points along each axis.
    pub points: UVec3,
    /// Cells along each axis.
    pub cells: UVec3,
    pub tiling: Tiling,
    /// Tiles that nobody looked at since something in them changed.
    stale: Vec<bool>,
    /// Distance to the nearest solid at each point, in cells and negative inside.
    pub distance: Vec<f32>,
    /// The body that is nearest to each point, or `NOBODY`.
    owner: Vec<u32>,
    /// How much of the face on the low x, y and z side of each cell is open, from 0 to 1.
    openings: [Vec<f32>; 3],
    /// Which of the places for particles in each cell are open, one bit for each, as in `lattice`.
    open: Vec<u8>,
    /// How dense a cell counts as when all around is full of water, compared to one in the open.
    room: Vec<f32>,
    /// Whether anything solid is in or close to a cell.
    near: Vec<bool>,
    /// Cells in which water is taken away.
    drains: Vec<bool>,
    /// Cells that only do so for one step, now and in the next one. See [`Self::sip`].
    sipped: Vec<usize>,
    to_sip: Vec<usize>,
    /// How fast the solid in or next to a cell moves, and the cells where it does.
    pub motion: Vec<Vec3>,
    moving: Vec<usize>,
    /// The tiles that those are in.
    moving_tiles: Set,
    /// The bounds of each body when that was last looked at.
    bodies: HashMap<u32, (Vec3, Vec3)>,
    /// The tiles in which anything changed since the graphics chip was told.
    pub changes: Set,
}

impl Walls {
    pub fn new(origin: Vec3, cells: UVec3, size: f32, world: &World) -> Self {
        let points = cells * FINE + 1;
        let count = cells.element_product() as usize;
        let tiling = Tiling::new(cells);
        Self {
            size,
            origin,
            points,
            cells,
            tiling,
            stale: vec![true; tiling.count()],
            distance: vec![FAR; points.element_product() as usize],
            owner: vec![NOBODY; points.element_product() as usize],
            openings: std::array::from_fn(|_| vec![1.0; count]),
            open: vec![u8::MAX; count],
            room: vec![1.0; count],
            near: vec![false; count],
            drains: vec![false; count],
            sipped: Vec::new(),
            to_sip: Vec::new(),
            motion: vec![Vec3::ZERO; count],
            moving: Vec::new(),
            moving_tiles: Set::new(tiling),
            bodies: world.bodies.iter().map(|b| (b.id, b.bounds())).collect(),
            changes: Set::new(tiling),
        }
    }

    /// Marks the cells in which these meshes take water away: all that their surfaces go through. They can
    /// have any shape.
    pub fn add_drains(&mut self, removers: &[Vec<[Vec3; 3]>]) {
        // From the middle of a cell to its corners, so that no water can slip through between two.
        let far = 0.87 * self.size;
        for corners in removers.iter().flatten() {
            let [a, b, c] = *corners;
            let (lo, hi) = (a.min(b).min(c) - far, a.max(b).max(c) + far);
            let (lo, hi) = self.around(lo, hi, self.cells, 1);
            for n in all(lo, hi) {
                let p = self.origin + (n.as_vec3() + 0.5) * self.size;
                if distance_to_triangle(p, corners) < far {
                    let i = self.cell(n);
                    self.drains[i] = true;
                }
            }
        }
    }

    /// Takes away the water in a cell during the next step.
    pub fn sip(&mut self, i: usize) {
        if !self.drains[i] && !self.to_sip.contains(&i) {
            self.to_sip.push(i);
        }
    }

    /// Call it at the start of each step. Returns whether there is anything to take away.
    pub fn start_sipping(&mut self) -> bool {
        let now = std::mem::take(&mut self.to_sip);
        for (cells, drains) in [
            (std::mem::take(&mut self.sipped), false),
            (now.clone(), true),
        ] {
            for i in cells {
                self.drains[i] = drains;
                self.changes.insert(self.tiling.tile_of(self.place(i)));
            }
        }
        self.sipped = now;
        !self.sipped.is_empty()
    }

    /// Whether water is taken away in the cell with this index.
    pub fn drains(&self, i: usize) -> bool {
        self.drains[i]
    }

    /// Takes in what broke or moved since last time, in the tiles that are `near` water. Returns
    /// whether anything did there.
    pub fn update(&mut self, world: &World, changed: &[(Vec3, Vec3)], near: &Set) -> bool {
        let mut areas = changed.to_vec();
        let mut bodies = HashMap::default();
        for body in &world.bodies {
            let now = body.bounds();
            let before = self.bodies.swap_remove(&body.id);
            let moved =
                |b: (Vec3, Vec3)| (now.0 - b.0).abs().max((now.1 - b.1).abs()).max_element();
            let kept = match before {
                Some(before) if moved(before) < NOTICEABLE * self.size => before,
                Some(before) => {
                    areas.push((before.0.min(now.0), before.1.max(now.1)));
                    now
                }
                None => {
                    areas.push(now);
                    now
                }
            };
            bodies.insert(body.id, kept);
        }
        // Those that are left are gone.
        areas.extend(self.bodies.values());
        self.bodies = bodies;
        // A cell more than distances go, because cells also depend on the ones next to them.
        let far = (FAR + 1.0) * self.size;
        for (lo, hi) in areas {
            let (lo, hi) = self.around(lo - far, hi + far, self.cells, 1);
            for tile in self.tiling.around(lo, hi) {
                self.stale[tile] = true;
            }
        }
        let any = self.refresh(world, near);
        self.follow(world, near);
        any
    }

    /// Works out the tiles that are out of date among those `near` water. Returns whether there were
    /// any.
    pub fn refresh(&mut self, world: &World, near: &Set) -> bool {
        let stale: Vec<usize> = near.iter().filter(|&tile| self.stale[tile]).collect();
        if stale.is_empty() {
            return false;
        }
        let bodies = placed(world);
        for &tile in &stale {
            self.stale[tile] = false;
            self.measure_distances(world, &bodies, tile);
        }
        for &tile in &stale {
            self.measure_cells(tile);
        }
        // What is open to a cell also depends on those around it.
        let mut affected = Set::new(self.tiling);
        for &tile in &stale {
            let (lo, hi) = self.tiling.cells_of(tile);
            let lo = lo.saturating_sub(UVec3::splat(2));
            for tile in self.tiling.around(lo, hi + 2) {
                if near.has(tile) {
                    affected.insert(tile);
                }
            }
        }
        for tile in affected.iter() {
            self.measure_openings(tile);
            self.measure_room(tile);
            self.changes.insert(tile);
        }
        true
    }

    /// Finds out where walls move and how fast, so that they push the water along.
    fn follow(&mut self, world: &World, near: &Set) {
        // What moved a step ago has to be reset, and what moves now set.
        for tile in self.moving_tiles.iter() {
            self.changes.insert(tile);
        }
        self.moving_tiles.clear();
        for i in self.moving.drain(..) {
            self.motion[i] = Vec3::ZERO;
        }
        for body in world.bodies.iter().filter(|b| b.velocity_matters()) {
            let (lo, hi) = body.bounds();
            let (from, to) = self.around(lo - self.size, hi + self.size, self.cells, 1);
            for tile in self.tiling.around(from, to).filter(|&tile| near.has(tile)) {
                let (lo, hi) = self.tiling.cells_of(tile);
                for n in all(from.max(lo), to.min(hi)) {
                    let p = self.origin + (n.as_vec3() + 0.5) * self.size;
                    if body.piece.distance(body.to_local(p)) < self.size {
                        let i = self.cell(n);
                        self.motion[i] = body.velocity_at(p) / self.size;
                        self.moving.push(i);
                        self.moving_tiles.insert(tile);
                    }
                }
            }
        }
        for tile in self.moving_tiles.iter() {
            self.changes.insert(tile);
        }
    }

    /// The points or cells between two places in the world, of which there are `per_cell` along each
    /// side of a cell and `last` in all.
    fn around(&self, lo: Vec3, hi: Vec3, last: UVec3, per_cell: u32) -> (UVec3, UVec3) {
        let at = |p: Vec3| ((p - self.origin) / self.size * per_cell as f32).max(Vec3::ZERO);
        let lo = at(lo).floor().as_uvec3().min(last);
        (lo, at(hi).ceil().as_uvec3().min(last))
    }

    pub fn point(&self, n: UVec3) -> usize {
        (n.x + self.points.x * (n.z + self.points.z * n.y)) as usize
    }

    pub fn cell(&self, n: UVec3) -> usize {
        (n.x + self.cells.x * (n.z + self.cells.z * n.y)) as usize
    }

    /// Where the cell with this index is.
    pub fn place(&self, cell: usize) -> UVec3 {
        let (n, row) = (cell as u32, self.cells.x);
        UVec3::new(n % row, n / (row * self.cells.z), n / row % self.cells.z)
    }

    fn measure_distances(&mut self, world: &World, bodies: &[Placed], tile: usize) {
        let far = FAR * self.size;
        let (from, to) = self.tiling.cells_of(tile);
        // The points on the far sides belong to the next tiles, but the cells here need them too.
        let (from, to) = (from * FINE, to * FINE + 1);
        for n in all(from, to) {
            let y = self.origin.y + n.y as f32 / FINE as f32 * self.size;
            let i = self.point(n);
            self.distance[i] = if world.ground { y.min(far) } else { far };
            self.owner[i] = NOBODY;
        }
        for solid in &world.solids {
            let near = (solid.min - far, solid.max + far);
            self.add_solid((from, to), near, NOBODY, |p| solid.surface(p).0);
        }
        let place = |n: UVec3| self.origin + n.as_vec3() / FINE as f32 * self.size;
        let (first, last) = (place(from) - far, place(to) + far);
        for placed in bodies {
            // Most of them are nowhere near this tile.
            if placed.lo.cmpgt(last).any() || placed.hi.cmplt(first).any() {
                continue;
            }
            let (body, turn) = (placed.body, placed.turn);
            let near = (placed.lo - far, placed.hi + far);
            self.add_solid((from, to), near, body.id, |p| {
                body.piece.distance(turn * (p - body.position))
            });
        }
        for n in all(from, to) {
            let i = self.point(n);
            self.distance[i] /= self.size;
        }
    }

    /// Takes in the distance to one solid, at the points from `from` up to `to` that are also
    /// between two places in the world.
    fn add_solid(
        &mut self,
        (from, to): (UVec3, UVec3),
        near: (Vec3, Vec3),
        owner: u32,
        distance: impl Fn(Vec3) -> f32,
    ) {
        let (lo, hi) = self.around(near.0, near.1, self.points, FINE);
        let (from, to) = (from.max(lo), to.min(hi));
        let place = |n: Vec3| self.origin + n / FINE as f32 * self.size;
        // Most of what is near isn't near enough, so this first looks at whole blocks of points.
        let blocks = (to.saturating_sub(from)).map(|n| n.div_ceil(BLOCK));
        for block in all(UVec3::ZERO, blocks) {
            let from = from + block * BLOCK;
            let to = (from + BLOCK).min(to);
            let half = (to - 1 - from).as_vec3() * 0.5;
            let reach = half.length() / FINE as f32 + FAR;
            if distance(place(from.as_vec3() + half)) > reach * self.size {
                continue;
            }
            for n in all(from, to) {
                let i = self.point(n);
                let distance = distance(place(n.as_vec3()));
                if distance < self.distance[i] {
                    self.distance[i] = distance;
                    self.owner[i] = owner;
                }
            }
        }
    }

    /// Works out which parts of each cell are open, from the distances.
    fn measure_cells(&mut self, tile: usize) {
        let (from, to) = self.tiling.cells_of(tile);
        for n in all(from, to) {
            let i = self.cell(n);
            let middle = self.middle(n);
            self.near[i] = middle < FAR - 0.1;
            // Distances don't change faster than this lets them, on the way to the places.
            self.open[i] = if middle.abs() < 0.45 {
                let places = lattice(n).enumerate();
                places.fold(0, |open, (k, p)| {
                    open | u8::from(self.distance(p) > 0.0) << k
                })
            } else if middle > 0.0 {
                u8::MAX
            } else {
                0
            };
        }
    }

    /// Works out how open the faces are. Those of cells that count as walls are closed.
    fn measure_openings(&mut self, tile: usize) {
        let (from, to) = self.tiling.cells_of(tile);
        let steps = [
            1,
            (self.cells.x * self.cells.z) as usize,
            self.cells.x as usize,
        ];
        for n in all(from, to) {
            let i = self.cell(n);
            // As above: nothing solid is close enough to matter.
            let clear = self.middle(n) > 0.9;
            for (axis, step) in steps.into_iter().enumerate() {
                self.openings[axis][i] = if clear {
                    1.0
                } else if self.fills(i) || n[axis] > 0 && self.fills(i - step) {
                    0.0
                } else {
                    self.face(n, axis)
                };
            }
        }
    }

    /// Works out `room`: what the particles in and around a cell would count for in it if every open
    /// place had one.
    fn measure_room(&mut self, tile: usize) {
        let (from, to) = self.tiling.cells_of(tile);
        for n in all(from, to) {
            let i = self.cell(n);
            if !self.near[i] || !self.touches_solid(n) {
                self.room[i] = 1.0;
                continue;
            }
            // Eight blocks of places reach into this cell, one around each of its corners. Those in
            // a block are between the same eight cells, and share what walls don't take.
            let mut room = 0.0;
            for k in 0..8 {
                let first = n + corner(k) - 1;
                let around: [usize; 8] = std::array::from_fn(|c| self.cell(first + corner(c)));
                let me = 7 - k;
                for place in 0..8 {
                    // This place is in the cell on its own side of the corner, at the far end.
                    if self.open[around[place]] >> (7 - place) & 1 == 0 {
                        continue;
                    }
                    let weights = &WEIGHTS[place];
                    let free = (0..8).filter(|&c| !self.fills(around[c]));
                    let sum: f32 = free.map(|c| weights[c]).sum();
                    if !self.fills(around[me]) {
                        room += weights[me] / sum.max(1e-3);
                    }
                }
            }
            self.room[i] = room / super::PER_CELL;
        }
    }

    /// Whether anything solid is in a cell or one next to it. Those at the edge of the grid don't
    /// matter, because water never gets there.
    fn touches_solid(&self, n: UVec3) -> bool {
        n.cmpgt(UVec3::ZERO).all()
            && (n + 1).cmplt(self.cells).all()
            && all(n - 1, n + 2).any(|n| self.open[self.cell(n)] != u8::MAX)
    }

    /// The cells around a point that a particle there counts for, and how much for each. Walls don't
    /// take any, so what would be theirs goes to the others.
    pub fn spread(&self, p: Vec3) -> [(usize, f32); 8] {
        let mut corners = super::corners(p - 0.5, self.cells);
        if self.near(p) {
            let mut sum = 0.0;
            for (i, weight) in &mut corners {
                if self.fills(*i) {
                    *weight = 0.0;
                }
                sum += *weight;
            }
            for (_, weight) in &mut corners {
                *weight /= f32::max(sum, 1e-3);
            }
        }
        corners
    }

    /// How open the face on the low side of a cell is.
    fn face(&self, n: UVec3, axis: usize) -> f32 {
        let mut sum = 0.0;
        for k in 0..4 {
            let mut p = n.as_vec3();
            p[(axis + 1) % 3] += 0.25 + 0.5 * (k & 1) as f32;
            p[(axis + 2) % 3] += 0.25 + 0.5 * (k >> 1) as f32;
            sum += (self.distance(p) * 2.0 + 0.5).clamp(0.0, 1.0) * 0.25;
        }
        // Hardly open at all would make for wild speeds.
        if sum < 0.1 { 0.0 } else { sum }
    }

    /// Distance to the nearest solid, negative inside it. `p` is relative to the grid.
    pub fn distance(&self, p: Vec3) -> f32 {
        let g = (p * FINE as f32).clamp(Vec3::ZERO, (self.points - 1).as_vec3() - 0.01);
        super::corners(g, self.points)
            .into_iter()
            .map(|(i, weight)| self.distance[i] * weight)
            .sum()
    }

    /// The way out of the nearest solid.
    pub fn away(&self, p: Vec3) -> Vec3 {
        let e = 0.25;
        let slope = |axis: Vec3| self.distance(p + axis * e) - self.distance(p - axis * e);
        Vec3::new(slope(Vec3::X), slope(Vec3::Y), slope(Vec3::Z)).normalize_or(Vec3::Y)
    }

    /// How open the face on the low side of a cell is, from 0 to 1.
    pub fn opening(&self, axis: usize, cell: usize) -> f32 {
        self.openings[axis][cell]
    }

    /// How fast the solid close to a point moves.
    pub fn motion(&self, p: Vec3) -> Vec3 {
        self.motion[self.cell(p.as_uvec3())]
    }

    /// How fast the wall in the face between two cells moves along an axis.
    pub fn push(&self, axis: usize, cell: usize, other: usize) -> f32 {
        let (a, b) = (self.motion[cell][axis], self.motion[other][axis]);
        if a.abs() > b.abs() { a } else { b }
    }

    /// The body that closes the face on the low side of a cell, if it is one, and the middle of that
    /// face.
    pub fn owner(&self, axis: usize, cell: usize) -> Option<(u32, Vec3)> {
        let mut point = self.place(cell) * FINE + FINE / 2;
        point[axis] -= FINE / 2;
        let owner = self.owner[self.point(point)];
        (owner != NOBODY).then(|| (owner, point.as_vec3() / FINE as f32))
    }

    /// The body that is nearest to a point, if it is one that can be moved.
    pub fn owner_at(&self, p: Vec3) -> Option<u32> {
        let point = (p * FINE as f32).round().max(Vec3::ZERO).as_uvec3();
        let owner = self.owner[self.point(point.min(self.points - 1))];
        (owner != NOBODY).then_some(owner)
    }

    pub fn room(&self, cell: usize) -> f32 {
        self.room[cell]
    }

    /// Whether there is no room for water in a cell.
    pub fn fills(&self, cell: usize) -> bool {
        self.open[cell].count_ones() < FEWEST
    }

    pub fn is_near(&self, cell: usize) -> bool {
        self.near[cell]
    }

    /// Whether a point could be close to something solid.
    pub fn near(&self, p: Vec3) -> bool {
        self.near[self.cell(p.as_uvec3())]
    }

    /// The distance in the middle of a cell, where there is a point.
    fn middle(&self, n: UVec3) -> f32 {
        self.distance[self.point(n * FINE + FINE / 2)]
    }
}

/// A body, and what every tile needs to know about where it is.
struct Placed<'a> {
    body: &'a Body,
    lo: Vec3,
    hi: Vec3,
    /// Turns directions in the world into those of the body.
    turn: Mat3,
}

fn placed(world: &World) -> Vec<Placed<'_>> {
    let place = |body| {
        let (lo, hi) = Body::bounds(body);
        let turn = Mat3::from_quat(body.rotation.inverse());
        Placed { body, lo, hi, turn }
    };
    world.bodies.iter().map(place).collect()
}

/// Points along the sides of the blocks that are looked at as a whole first.
const BLOCK: u32 = 4;

/// Where the particles are in a cell that is full of water, in the order of `corner`.
fn lattice(n: UVec3) -> impl Iterator<Item = Vec3> {
    let side = super::PER_SIDE as f32;
    (0..8).map(move |k| n.as_vec3() + (corner(k).as_vec3() + 0.5) / side)
}

/// The corners of a cube of eight.
fn corner(k: usize) -> UVec3 {
    let k = k as u32;
    UVec3::new(k & 1, k >> 2, k >> 1 & 1)
}

/// How much a particle counts for the eight cells around it, for each of the eight places it can have
/// between their middles when all cells are full. Those are a quarter of the way in from either side.
const WEIGHTS: [[f32; 8]; 8] = {
    let mut weights = [[0.0; 8]; 8];
    let mut place = 0;
    while place < 8 {
        let mut cell = 0;
        while cell < 8 {
            let apart = ((place ^ cell) as u32).count_ones();
            weights[place][cell] = [0.421_875, 0.140_625, 0.046_875, 0.015_625][apart as usize];
            cell += 1;
        }
        place += 1;
    }
    weights
};

/// All the points from `lo` up to `hi`, without that itself.
pub fn all(lo: UVec3, hi: UVec3) -> impl Iterator<Item = UVec3> {
    (lo.y..hi.y).flat_map(move |y| {
        (lo.z..hi.z).flat_map(move |z| (lo.x..hi.x).map(move |x| UVec3::new(x, y, z)))
    })
}

/// How far a point is from the nearest point of a triangle.
fn distance_to_triangle(p: Vec3, &[a, b, c]: &[Vec3; 3]) -> f32 {
    let normal = (b - a).cross(c - a);
    let edges = [(a, b), (b, c), (c, a)];
    // Straight above or below it, if it is on the inner side of all edges.
    let above = |&(from, to): &(Vec3, Vec3)| (to - from).cross(p - from).dot(normal) >= 0.0;
    if normal != Vec3::ZERO && edges.iter().all(above) {
        return (p - a).dot(normal.normalize()).abs();
    }
    let to_edge = |(from, to): (Vec3, Vec3)| {
        let along = to - from;
        let share = (p - from).dot(along) / along.length_squared().max(1e-12);
        p.distance(from + along * share.clamp(0.0, 1.0))
    };
    edges.map(to_edge).into_iter().fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::tests::from_glb;

    /// `measure_room` takes a short cut. This goes the long way: it puts a particle in every open
    /// place, and spreads each out like the simulation does.
    #[test]
    fn room_is_what_full_cells_would_count_for() {
        let (world, _) = from_glb(include_bytes!("../../tests/data/small-tanks.glb"));
        let mut walls = Walls::new(Vec3::new(-4.1, 8.0, -4.2), UVec3::splat(16), 0.5, &world);
        let mut all_tiles = Set::new(walls.tiling);
        (0..walls.tiling.count()).for_each(|tile| all_tiles.insert(tile));
        walls.refresh(&world, &all_tiles);
        let mut room = vec![0.0; walls.room.len()];
        for n in all(UVec3::ONE, walls.cells - 1) {
            for p in lattice(n).filter(|&p| walls.distance(p) > 0.0) {
                for (i, weight) in walls.spread(p) {
                    room[i] += weight / super::super::PER_CELL;
                }
            }
        }
        let mut partly = 0;
        for n in all(UVec3::splat(2), walls.cells - 2) {
            let i = walls.cell(n);
            if walls.near[i] && !walls.fills(i) {
                assert!(
                    (walls.room[i] - room[i]).abs() < 1e-3,
                    "{n}: {} {}",
                    walls.room[i],
                    room[i]
                );
                partly += u32::from((room[i] - 1.0).abs() > 0.1);
            }
        }
        assert!(partly > 100, "{partly}");
    }
}
