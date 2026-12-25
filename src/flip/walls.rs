//! Where the solid things are, as the simulated water sees them: a grid of distances to the nearest
//! solid, with points every half cell. Holes that are shot in something show up in it at once.

use crate::physics::World;
use bevy::{
    math::{UVec3, Vec3},
    platform::collections::HashMap,
};

/// Points per cell.
const FINE: u32 = 2;
/// Distances past this many cells don't matter.
const FAR: f32 = 1.5;
/// Stands for the ground and anything else that can't be moved.
const NOBODY: u32 = u32::MAX;
/// A body has to move this far before the water takes notice, in cells.
const NOTICEABLE: f32 = 0.2;

/// The parts of the walls that changed, each from one corner up to another.
#[derive(Default)]
pub struct Changes {
    pub cells: Vec<(UVec3, UVec3)>,
    /// Of the finer grid of distances.
    pub points: Vec<(UVec3, UVec3)>,
    /// Cells in which the motion is different.
    pub motion: Option<(UVec3, UVec3)>,
}

pub struct Walls {
    /// Size of a cell in metres.
    size: f32,
    origin: Vec3,
    /// Points along each axis.
    pub points: UVec3,
    /// Cells along each axis.
    pub cells: UVec3,
    /// Distance to the nearest solid at each point, in cells and negative inside.
    pub distance: Vec<f32>,
    /// The body that is nearest to each point, or `NOBODY`.
    owner: Vec<u32>,
    /// How much of the face on the low x, y and z side of each cell is open, from 0 to 1.
    openings: [Vec<f32>; 3],
    /// The share of each cell that is open.
    share: Vec<f32>,
    /// How dense a cell counts as when all around is full of water, compared to one in the open.
    room: Vec<f32>,
    /// Whether anything solid is in or close to a cell.
    near: Vec<bool>,
    /// How fast the solid in or next to a cell moves, and the cells where it does.
    pub motion: Vec<Vec3>,
    moving: Vec<usize>,
    /// The box that those are in.
    moving_box: Option<(UVec3, UVec3)>,
    /// The bounds of each body when that was last looked at.
    bodies: HashMap<u32, (Vec3, Vec3)>,
    /// What changed since this was last taken, for the graphics chip.
    changes: Changes,
}

impl Walls {
    pub fn new(origin: Vec3, cells: UVec3, size: f32, world: &World) -> Self {
        let points = cells * FINE + 1;
        let count = cells.element_product() as usize;
        let mut walls = Self {
            size,
            origin,
            points,
            cells,
            distance: vec![FAR; points.element_product() as usize],
            owner: vec![NOBODY; points.element_product() as usize],
            openings: std::array::from_fn(|_| vec![1.0; count]),
            share: vec![1.0; count],
            room: vec![1.0; count],
            near: vec![false; count],
            motion: vec![Vec3::ZERO; count],
            moving: Vec::new(),
            moving_box: None,
            bodies: world.bodies.iter().map(|b| (b.id, b.bounds())).collect(),
            changes: Changes::default(),
        };
        walls.measure(
            world,
            [(origin, origin + cells.as_vec3() * size)].into_iter(),
        );
        walls
    }

    pub fn take_changes(&mut self) -> Changes {
        std::mem::take(&mut self.changes)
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
        let far = FAR * self.size;
        self.measure(world, areas.iter().map(|&(lo, hi)| (lo - far, hi + far)));
        self.follow(world);
        !areas.is_empty()
    }

    /// Finds out where walls move and how fast, so that they push the water along.
    fn follow(&mut self, world: &World) {
        // What moved a step ago has to be reset, and what moves now set.
        let mut touched = self.moving_box.take();
        for i in self.moving.drain(..) {
            self.motion[i] = Vec3::ZERO;
        }
        for body in world.bodies.iter().filter(|b| b.velocity_matters()) {
            let (lo, hi) = body.bounds();
            let (from, to) = self.around(lo - self.size, hi + self.size, self.cells, 1);
            for n in all(from, to) {
                let p = self.origin + (n.as_vec3() + 0.5) * self.size;
                if body.piece.distance(body.to_local(p)) < self.size {
                    let i = self.cell(n);
                    self.motion[i] = body.velocity_at(p) / self.size;
                    self.moving.push(i);
                }
            }
            self.moving_box = Some(join(self.moving_box, (from, to)));
        }
        if let Some(now) = self.moving_box {
            touched = Some(join(touched, now));
        }
        if let Some(touched) = touched {
            self.changes.motion = Some(join(self.changes.motion, touched));
        }
    }

    /// The points or cells between two places in the world, of which there are `per_cell` along each
    /// side of a cell and `last` in all.
    fn around(&self, lo: Vec3, hi: Vec3, last: UVec3, per_cell: u32) -> (UVec3, UVec3) {
        let at = |p: Vec3| ((p - self.origin) / self.size * per_cell as f32).max(Vec3::ZERO);
        let lo = at(lo).floor().as_uvec3().min(last);
        (lo, at(hi).ceil().as_uvec3().min(last))
    }

    fn point(&self, n: UVec3) -> usize {
        (n.x + self.points.x * (n.z + self.points.z * n.y)) as usize
    }

    fn cell(&self, n: UVec3) -> usize {
        (n.x + self.cells.x * (n.z + self.cells.z * n.y)) as usize
    }

    /// Works out everything again in parts of the world.
    fn measure(&mut self, world: &World, areas: impl Iterator<Item = (Vec3, Vec3)>) {
        // Bodies that break up are close together, so most areas overlap.
        let mut merged: Vec<(Vec3, Vec3)> = Vec::new();
        for mut area in areas {
            while let Some(k) = merged.iter().position(|other| overlap(*other, area)) {
                let other = merged.swap_remove(k);
                area = (area.0.min(other.0), area.1.max(other.1));
            }
            merged.push(area);
        }
        for (lo, hi) in merged {
            self.measure_distances(world, lo, hi);
            let (from, to) = self.around(lo, hi, self.cells, 1);
            let from = from.saturating_sub(UVec3::ONE);
            let to = (to + 1).min(self.cells);
            self.measure_cells(from, to);
        }
    }

    fn measure_distances(&mut self, world: &World, lo: Vec3, hi: Vec3) {
        let far = FAR * self.size;
        let (from, to) = self.around(lo, hi, self.points, FINE);
        self.changes.points.push((from, to));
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
        for body in &world.bodies {
            let (lo, hi) = body.bounds();
            self.add_solid((from, to), (lo - far, hi + far), body.id, |p| {
                body.piece.distance(body.to_local(p))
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
        for n in all(from.max(lo), to.min(hi)) {
            let p = self.origin + n.as_vec3() / FINE as f32 * self.size;
            let i = self.point(n);
            let distance = distance(p);
            if distance < self.distance[i] {
                self.distance[i] = distance;
                self.owner[i] = owner;
            }
        }
    }

    /// Works out what follows from the distances, for some of the cells.
    fn measure_cells(&mut self, from: UVec3, to: UVec3) {
        for n in all(from, to) {
            let i = self.cell(n);
            for axis in 0..3 {
                self.openings[axis][i] = self.face(n, axis);
            }
            self.near[i] = self.distance(n.as_vec3() + 0.5) < FAR - 0.1;
            self.share[i] = if self.near[i] {
                lattice(n).filter(|&p| self.distance(p) > 0.0).count() as f32 / super::PER_CELL
            } else {
                1.0
            };
        }

        // Closes the faces of cells that count as walls. Those just past the end have one, too.
        let steps = [
            1,
            (self.cells.x * self.cells.z) as usize,
            self.cells.x as usize,
        ];
        for n in all(from, (to + 1).min(self.cells)) {
            let i = self.cell(n);
            for (axis, step) in steps.into_iter().enumerate() {
                if self.fills(i) || n[axis] > 0 && self.fills(i - step) {
                    self.openings[axis][i] = 0.0;
                }
            }
        }

        // Works out `room`, which depends on the cells around.
        let from = from.max(UVec3::splat(2)) - 1;
        let to = (to + 1).min(self.cells - 1);
        for n in all(from, to) {
            let i = self.cell(n);
            self.room[i] = if self.near[i] { 0.0 } else { 1.0 };
        }
        let mut room = std::mem::take(&mut self.room);
        let around = (from.max(UVec3::splat(3)) - 1, (to + 1).min(self.cells - 2));
        for n in all(around.0, around.1).filter(|&n| self.touches_near(n)) {
            for p in lattice(n).filter(|&p| self.distance(p) > 0.0) {
                for (i, weight) in self.spread(p) {
                    let (n, row) = (i as u32, self.cells.x);
                    let at = UVec3::new(n % row, n / (row * self.cells.z), n / row % self.cells.z);
                    // Those further out are as they were.
                    if self.near[i] && at.cmpge(from).all() && at.cmplt(to).all() {
                        room[i] += weight / super::PER_CELL;
                    }
                }
            }
        }
        self.room = room;
        self.changes
            .cells
            .push((from - 1, (to + 1).min(self.cells)));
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
        let (n, row) = (cell as u32, self.cells.x);
        let cell = UVec3::new(n % row, n / (row * self.cells.z), n / row % self.cells.z);
        let mut point = cell * FINE + FINE / 2;
        point[axis] -= FINE / 2;
        let owner = self.owner[self.point(point)];
        (owner != NOBODY).then(|| (owner, point.as_vec3() / FINE as f32))
    }

    pub fn room(&self, cell: usize) -> f32 {
        self.room[cell]
    }

    /// Whether there is no room for water in a cell.
    pub fn fills(&self, cell: usize) -> bool {
        self.share[cell] < 0.35
    }

    pub fn is_near(&self, cell: usize) -> bool {
        self.near[cell]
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

/// The smallest box around another, if there is one, and a second.
fn join(a: Option<(UVec3, UVec3)>, b: (UVec3, UVec3)) -> (UVec3, UVec3) {
    a.map_or(b, |a| (a.0.min(b.0), a.1.max(b.1)))
}

fn overlap(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all()
}
