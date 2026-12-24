//! Where the solid things are, as the simulated water sees them: a grid of distances to the nearest
//! solid, with points every half metre. Holes that are shot in something show up in it at once.

use crate::physics::World;
use bevy::{
    math::{UVec3, Vec3},
    platform::collections::HashMap,
};

/// Points per metre.
const FINE: u32 = 2;
/// Distances past this don't matter.
const FAR: f32 = 1.5;
/// A body has to move this far before the water takes notice, in metres.
const NOTICEABLE: f32 = 0.2;

pub struct Walls {
    origin: Vec3,
    /// Points along each axis.
    points: UVec3,
    /// Cells along each axis.
    cells: UVec3,
    /// Distance to the nearest solid at each point, negative inside.
    distance: Vec<f32>,
    /// How much of the face on the low x, y and z side of each cell is open, from 0 to 1.
    openings: [Vec<f32>; 3],
    /// The share of each cell that is open.
    share: Vec<f32>,
    /// How dense a cell counts as when all around is full of water, compared to one in the open.
    room: Vec<f32>,
    /// Whether anything solid is in or close to a cell.
    near: Vec<bool>,
    /// The bounds of each body when that was last looked at.
    bodies: HashMap<u32, (Vec3, Vec3)>,
}

impl Walls {
    pub fn new(origin: Vec3, cells: UVec3, world: &World) -> Self {
        let points = cells * FINE + 1;
        let count = cells.element_product() as usize;
        let mut walls = Self {
            origin,
            points,
            cells,
            distance: vec![FAR; points.element_product() as usize],
            openings: std::array::from_fn(|_| vec![1.0; count]),
            share: vec![1.0; count],
            room: vec![1.0; count],
            near: vec![false; count],
            bodies: world.bodies.iter().map(|b| (b.id, b.bounds())).collect(),
        };
        walls.measure(world, origin, origin + cells.as_vec3());
        walls
    }

    /// Takes in what broke or moved since last time. Returns whether anything did.
    pub fn update(&mut self, world: &World, changed: &[(Vec3, Vec3)]) -> bool {
        let mut areas = changed.to_vec();
        let mut bodies = HashMap::default();
        for body in &world.bodies {
            let now = body.bounds();
            let before = self.bodies.remove(&body.id);
            let moved =
                |b: (Vec3, Vec3)| (now.0 - b.0).abs().max((now.1 - b.1).abs()).max_element();
            let kept = match before {
                Some(before) if moved(before) < NOTICEABLE => before,
                Some(before) => {
                    areas.extend([before, now]);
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
        for &(lo, hi) in &areas {
            self.measure(world, lo - FAR, hi + FAR);
        }
        !areas.is_empty()
    }

    fn point(&self, n: UVec3) -> usize {
        (n.x + self.points.x * (n.z + self.points.z * n.y)) as usize
    }

    fn cell(&self, n: UVec3) -> usize {
        (n.x + self.cells.x * (n.z + self.cells.z * n.y)) as usize
    }

    /// Works out everything again in part of the world.
    fn measure(&mut self, world: &World, lo: Vec3, hi: Vec3) {
        let bounds = |last: UVec3, scale: f32| {
            let at = |p: Vec3| ((p - self.origin) * scale).max(Vec3::ZERO);
            let lo = at(lo).floor().as_uvec3().min(last);
            (lo, at(hi).ceil().as_uvec3().min(last))
        };
        let (from, to) = bounds(self.points, FINE as f32);
        let bodies: Vec<_> = world.bodies.iter().map(|b| (b, b.bounds())).collect();
        for n in all(from, to) {
            let p = self.origin + n.as_vec3() / FINE as f32;
            let within = |lo: Vec3, hi: Vec3| p.cmpgt(lo - FAR).all() && p.cmplt(hi + FAR).all();
            let mut nearest = if world.ground { p.y.min(FAR) } else { FAR };
            for solid in world.solids.iter().filter(|s| within(s.min, s.max)) {
                nearest = nearest.min(solid.surface(p).0);
            }
            for (body, _) in bodies.iter().filter(|(_, (lo, hi))| within(*lo, *hi)) {
                nearest = nearest.min(body.piece.clearance(body.to_local(p)).0);
            }
            let i = self.point(n);
            self.distance[i] = nearest;
        }

        let (from, to) = bounds(self.cells, 1.0);
        let from = from.saturating_sub(UVec3::ONE);
        let to = (to + 1).min(self.cells);
        for n in all(from, to) {
            let i = self.cell(n);
            for axis in 0..3 {
                self.openings[axis][i] = self.face(n, axis);
            }
            let middle = n.as_vec3() + 0.5;
            self.near[i] = self.distance(middle) < FAR - 0.1;
            self.share[i] =
                (lattice(n).filter(|&p| self.distance(p) > 0.0).count() as f32) / super::PER_CELL;
        }
        self.close_and_count();
    }

    /// Closes the faces of cells that count as walls, and works out `room` for the others.
    fn close_and_count(&mut self) {
        // Both depend on the cells further on, so it's simplest to go through all of them.
        let steps = [
            1,
            (self.cells.x * self.cells.z) as usize,
            self.cells.x as usize,
        ];
        for i in 0..self.share.len() {
            for (axis, step) in steps.into_iter().enumerate() {
                if self.fills(i) || i >= step && self.fills(i - step) {
                    self.openings[axis][i] = 0.0;
                }
            }
        }
        self.room.fill(0.0);
        for n in all(UVec3::ONE, self.cells - 1) {
            let i = self.cell(n);
            if !self.near[i] {
                self.room[i] = 1.0;
            }
        }
        let mut room = vec![0.0; self.room.len()];
        for n in all(UVec3::splat(2), self.cells - 2).filter(|&n| self.touches_near(n)) {
            for p in lattice(n).filter(|&p| self.distance(p) > 0.0) {
                for (i, weight) in self.spread(p) {
                    room[i] += weight / super::PER_CELL;
                }
            }
        }
        for (i, room) in room.into_iter().enumerate() {
            if self.near[i] {
                self.room[i] = room;
            }
        }
    }

    /// Whether a cell or one next to it is close to something solid.
    fn touches_near(&self, n: UVec3) -> bool {
        all(n - 1, n + 2).any(|n| self.near[self.cell(n)])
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

    pub fn room(&self, cell: usize) -> f32 {
        self.room[cell]
    }

    /// Whether there is no room for water in a cell.
    pub fn fills(&self, cell: usize) -> bool {
        self.share[cell] < 0.35
    }

    /// Whether a point could be close to something solid.
    pub fn near(&self, p: Vec3) -> bool {
        self.near[self.cell(p.as_uvec3())]
    }
}

/// Where the particles are in a cell that is full of water.
fn lattice(n: UVec3) -> impl Iterator<Item = Vec3> {
    let side = super::PER_SIDE;
    all(UVec3::ZERO, UVec3::splat(side))
        .map(move |k| n.as_vec3() + (k.as_vec3() + 0.5) / side as f32)
}

/// All the points from `lo` up to `hi`, without that itself.
fn all(lo: UVec3, hi: UVec3) -> impl Iterator<Item = UVec3> {
    (lo.y..hi.y).flat_map(move |y| {
        (lo.z..hi.z).flat_map(move |z| (lo.x..hi.x).map(move |x| UVec3::new(x, y, z)))
    })
}
