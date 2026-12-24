//! One solid chunk of tower: a box with holes cut out of it.
//!
//! The box itself is exact. The holes live in a grid of signed distances, positive in empty space
//! and negative in solid. Rendering and collision both read this one grid, so they always agree.

use crate::holes::{self, Hole, MAX_HOLES};
use bevy::math::{IVec3, Mat3, UVec3, Vec2, Vec3};

/// Distance between grid nodes, in metres.
pub const CELL: f32 = 0.5;
/// Distances are only tracked this close to a hole. Uncut material holds `-BAND`.
pub const BAND: f32 = 4.0;
/// Severed bits smaller than this many cubic metres are discarded as dust.
const MIN_VOLUME: f32 = 8.0;
/// Strength of the material, as the height in metres of a column that would crush its own base.
const MAX_LOAD: f32 = 350.0;
/// Collision points are spread out at one per block of this many nodes per side.
const SHELL_BLOCK: u32 = 4;

/// Fraction of a node's cell that lies inside the box, along an axis with `count` nodes.
fn share(i: u32, count: u32) -> f32 {
    if i == 0 || i + 1 == count { 0.5 } else { 1.0 }
}

#[derive(Clone)]
pub struct Piece {
    /// Number of grid nodes along each axis. The outermost nodes lie on the box faces.
    pub dims: UVec3,
    /// Signed distances, x varying fastest, then y, then z.
    pub grid: Vec<f32>,
    /// Corner of the box, relative to the centre of mass.
    pub min: Vec3,
    /// The same corner, relative to the corner of the tower this was cut from. Keeps surface
    /// patterns in place when a tower breaks up.
    pub tower_corner: Vec3,
    /// Solid volume in cubic metres. Density is 1, so this is also the mass.
    pub mass: f32,
    pub inv_inertia: Mat3,
    /// Points on the surface used to detect contacts, relative to the centre of mass.
    pub shell: Vec<Vec3>,
    /// Holes too narrow for the grid to show, oldest first. They are relative to the corner of the
    /// original tower, so they stay in place when it breaks up.
    holes: Vec<Hole>,
}

impl Piece {
    /// A solid box of at least `size`, rounded to whole cells.
    pub fn cuboid(size: Vec3) -> Self {
        let dims = (size / CELL).round().as_uvec3().max(UVec3::ONE) + 1;
        let grid = vec![-BAND; dims.element_product() as usize];
        let mut piece = Self {
            dims,
            grid,
            min: Vec3::ZERO,
            tower_corner: Vec3::ZERO,
            mass: 0.0,
            inv_inertia: Mat3::ZERO,
            shell: Vec::new(),
            holes: Vec::new(),
        };
        piece.recentre();
        piece
    }

    pub fn size(&self) -> Vec3 {
        (self.dims - 1).as_vec3() * CELL
    }

    pub fn box_centre(&self) -> Vec3 {
        self.min + self.size() * 0.5
    }

    fn index(&self, n: UVec3) -> usize {
        (n.x + self.dims.x * (n.y + self.dims.y * n.z)) as usize
    }

    fn nodes(&self) -> impl Iterator<Item = UVec3> + use<> {
        let d = self.dims;
        (0..d.z).flat_map(move |z| {
            (0..d.y).flat_map(move |y| (0..d.x).map(move |x| UVec3::new(x, y, z)))
        })
    }

    fn position(&self, n: UVec3) -> Vec3 {
        self.min + n.as_vec3() * CELL
    }

    /// Volume a node stands for: nodes on the box faces own only the half of their cell inside it.
    fn node_volume(&self, n: UVec3) -> f32 {
        let d = self.dims;
        CELL.powi(3) * share(n.x, d.x) * share(n.y, d.y) * share(n.z, d.z)
    }

    fn neighbours(&self, n: UVec3) -> impl Iterator<Item = UVec3> + use<> {
        let dims = self.dims.as_ivec3();
        [
            IVec3::X,
            IVec3::NEG_X,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::Z,
            IVec3::NEG_Z,
        ]
        .into_iter()
        .map(move |o| n.as_ivec3() + o)
        .filter(move |m| m.cmpge(IVec3::ZERO).all() && m.cmplt(dims).all())
        .map(|m| m.as_uvec3())
    }

    /// Subtracts a cylinder between two points given relative to the centre of mass.
    /// Returns whether any solid was removed.
    pub fn carve_cylinder(&mut self, a: Vec3, b: Vec3, radius: f32) -> bool {
        let axis = (b - a).normalize_or(Vec3::Y);
        let length = (b - a).length();
        self.carve(a, b, radius, |p| {
            let p = p - a;
            let along = p.dot(axis);
            let radial = (p - axis * along).length() - radius;
            radial.max(-along).max(along - length)
        })
    }

    /// Subtracts the hole of a round, given relative to the centre of mass, and remembers it.
    /// Returns whether any node of the grid was removed. That is rare for something so narrow, but
    /// a node stands for more material than one hole, so on average the right amount goes.
    pub fn carve_hole(&mut self, hole: Hole) -> bool {
        if self.holes.len() == MAX_HOLES {
            self.holes.remove(0);
        }
        self.holes.push(Hole {
            start: hole.start - self.min + self.tower_corner,
            ..hole
        });
        self.carve(hole.start, hole.tip(), holes::RADIUS, |p| hole.distance(p))
    }

    /// The narrow holes, relative to the centre of mass.
    pub fn holes(&self) -> impl Iterator<Item = Hole> {
        self.holes.iter().map(|hole| Hole {
            start: hole.start - self.tower_corner + self.min,
            ..*hole
        })
    }

    /// Subtracts a shape that lies within `radius` of the line from `a` to `b`. `shape` gives the
    /// distance to it, negative inside: exact there, and a safe underestimate outside.
    fn carve(&mut self, a: Vec3, b: Vec3, radius: f32, shape: impl Fn(Vec3) -> f32) -> bool {
        let to_node = |p: Vec3| (p - self.min) / CELL;
        let reach = Vec3::splat((radius + BAND) / CELL);
        let last = (self.dims - 1).as_ivec3();
        let lo = (to_node(a.min(b)) - reach).as_ivec3().max(IVec3::ZERO);
        let hi = (to_node(a.max(b)) + reach).ceil().as_ivec3().min(last);

        let mut removed = false;
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let n = IVec3::new(x, y, z).as_uvec3();
                    let hole = shape(self.position(n));
                    let i = self.index(n);
                    if -hole > self.grid[i] {
                        removed |= self.grid[i] <= 0.0 && hole < 0.0;
                        self.grid[i] = -hole;
                    }
                }
            }
        }
        removed
    }

    /// Distance held by the grid at a point inside the box.
    fn sample_grid(&self, p: Vec3) -> f32 {
        let g = ((p - self.min) / CELL).clamp(Vec3::ZERO, (self.dims - 1).as_vec3());
        let base = g.as_uvec3().min(self.dims - 2);
        let f = g - base.as_vec3();
        let at = |x, y, z| self.grid[self.index(base + UVec3::new(x, y, z))];
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let row = |y, z| lerp(at(0, y, z), at(1, y, z), f.x);
        lerp(
            lerp(row(0, 0), row(1, 0), f.y),
            lerp(row(0, 1), row(1, 1), f.y),
            f.z,
        )
    }

    fn grid_gradient(&self, p: Vec3) -> Vec3 {
        let d = |o: Vec3| self.sample_grid(p + o * CELL) - self.sample_grid(p - o * CELL);
        Vec3::new(d(Vec3::X), d(Vec3::Y), d(Vec3::Z)).normalize_or_zero()
    }

    /// If the point is inside solid material: how deep it is, and the way out.
    pub fn penetration(&self, p: Vec3) -> Option<(f32, Vec3)> {
        let q = p - self.box_centre();
        let to_face = q.abs() - self.size() * 0.5;
        let box_distance = to_face.max_element();
        if box_distance >= 0.0 {
            return None;
        }
        let grid_distance = self.sample_grid(p);
        if grid_distance >= 0.0 {
            return None;
        }
        if grid_distance > box_distance {
            let normal = self.grid_gradient(p);
            if normal != Vec3::ZERO {
                return Some((-grid_distance, normal));
            }
        }
        let normal = if to_face.x == box_distance {
            Vec3::X * q.x.signum()
        } else if to_face.y == box_distance {
            Vec3::Y * q.y.signum()
        } else {
            Vec3::Z * q.z.signum()
        };
        Some((-box_distance, normal))
    }

    /// Distance from a point to the nearest solid, negative inside it, and the direction away.
    /// Away from holes this is exact. Near them it can be an underestimate.
    pub fn clearance(&self, p: Vec3) -> (f32, Vec3) {
        if let Some((depth, normal)) = self.penetration(p) {
            return (-depth, normal);
        }
        let on_box = p.clamp(self.min, self.min + self.size());
        let gap = p - on_box;
        let hole = self.sample_grid(on_box);
        if hole > gap.length() {
            (hole, self.grid_gradient(on_box))
        } else {
            (gap.length(), gap.normalize_or(Vec3::Y))
        }
    }

    /// Whether a point on the surface is on the original outside, and not on a cut.
    pub fn on_outside(&self, p: Vec3) -> bool {
        let to_face = (p - self.box_centre()).abs() - self.size() * 0.5;
        to_face.max_element() > -0.05
    }

    /// The first material on a line, as a distance from `origin` between `from` and `to`. Unlike
    /// the other queries, this one goes by the narrow holes too.
    pub fn first_material(&self, origin: Vec3, dir: Vec3, from: f32, to: f32) -> Option<f32> {
        const STEP: f32 = 0.02;
        let mut t = from;
        while t <= to {
            let p = origin + dir * t;
            let (distance, _) = self.clearance(p);
            if distance <= 0.0 && !self.holes().any(|hole| hole.distance(p) < 0.0) {
                return Some(t);
            }
            t += distance.max(STEP);
        }
        None
    }

    /// For a tower standing upright: finds the horizontal cross-section under the most stress, and
    /// if that is more than the material can take, removes that one layer of nodes
    /// and returns its middle.
    pub fn snap_weak_layer(&mut self) -> Option<Vec3> {
        const DIRECTIONS: usize = 16;
        let directions: [Vec2; DIRECTIONS] = std::array::from_fn(|i| {
            Vec2::from_angle(i as f32 / DIRECTIONS as f32 * std::f32::consts::TAU)
        });
        #[derive(Clone)]
        struct Layer {
            volume: f32,
            moment: Vec2,
            /// Sums of x * x, z * z and x * z, each times volume.
            spread: Vec3,
            /// How far the solid part reaches in each direction.
            extent: [f32; DIRECTIONS],
        }
        let empty = Layer {
            volume: 0.0,
            moment: Vec2::ZERO,
            spread: Vec3::ZERO,
            extent: [f32::NEG_INFINITY; DIRECTIONS],
        };
        let mut layers = vec![empty; self.dims.y as usize];
        for n in self.nodes() {
            if self.grid[self.index(n)] > 0.0 {
                continue;
            }
            let p = self.position(n);
            let p = Vec2::new(p.x, p.z);
            let volume = self.node_volume(n);
            let layer = &mut layers[n.y as usize];
            layer.volume += volume;
            layer.moment += p * volume;
            layer.spread += Vec3::new(p.x * p.x, p.y * p.y, p.x * p.y) * volume;
            // Only the ends of a run of solid nodes can be outermost.
            let solid_beside = |step: i32| {
                n.x.checked_add_signed(step)
                    .filter(|&x| x < self.dims.x)
                    .is_some_and(|x| self.grid[self.index(UVec3::new(x, n.y, n.z))] <= 0.0)
            };
            if !(solid_beside(-1) && solid_beside(1)) {
                for (extent, dir) in layer.extent.iter_mut().zip(directions) {
                    *extent = extent.max(p.dot(dir));
                }
            }
        }

        let mut above = 0.0;
        let mut moment = Vec2::ZERO;
        let mut worst: Option<(f32, usize, Vec2)> = None;
        for (y, layer) in layers.iter().enumerate().rev() {
            if above > MIN_VOLUME && layer.volume > 0.0 && y > 0 {
                // Beam theory: weight W, centred a distance e from the middle of a section with
                // area A and second moment I, loads the point p by W * (1 / A + e * p / I).
                let centre = layer.moment / layer.volume;
                let lean = moment / above - centre;
                let spread = layer.spread
                    - Vec3::new(
                        centre.x * centre.x,
                        centre.y * centre.y,
                        centre.x * centre.y,
                    ) * layer.volume;
                let det = (spread.x * spread.y - spread.z * spread.z).max(1e-3);
                let slope = Vec2::new(
                    spread.y * lean.x - spread.z * lean.y,
                    spread.x * lean.y - spread.z * lean.x,
                ) / det;
                let nearest = (0..DIRECTIONS)
                    .max_by(|&i, &j| {
                        directions[i]
                            .dot(slope)
                            .total_cmp(&directions[j].dot(slope))
                    })
                    .unwrap_or(0);
                let reach = layer.extent[nearest] - centre.dot(directions[nearest]);
                let stress = above * CELL * (1.0 / layer.volume + slope.length() * reach);
                if stress > MAX_LOAD && worst.is_none_or(|(s, ..)| stress > s) {
                    worst = Some((stress, y, centre));
                }
            }
            above += layer.volume;
            moment += layer.moment;
        }
        let (_, y, centre) = worst?;
        // Subtract a thin slab, keeping true distances around it.
        let (nx, ny) = (self.dims.x as usize, self.dims.y as usize);
        for (row, distances) in self.grid.chunks_exact_mut(nx).enumerate() {
            let slab = CELL * 0.5 - (row % ny).abs_diff(y) as f32 * CELL;
            for d in distances {
                *d = d.max(slab);
            }
        }
        let height = self.min.y + y as f32 * CELL;
        Some(Vec3::new(centre.x, height, centre.y))
    }

    /// Breaks the piece in two along a slightly jagged plane. Results are as for [`Self::split`].
    pub fn crack(self, point: Vec3, normal: Vec3) -> Vec<(Piece, Vec3)> {
        let (across, along) = normal.any_orthonormal_pair();
        let side = |p: Vec3| {
            let p = p - point;
            let (u, v) = (p.dot(across), p.dot(along));
            let jagged = 0.45 * (1.1 * u + 0.6 * v).sin() + 0.3 * (1.9 * v - 0.8 * u).sin();
            // Scaled down so the slopes can't make it overestimate the distance.
            (p.dot(normal) + jagged) * 0.75
        };
        let mut other = self.clone();
        let mut piece = self;
        for (i, n) in piece.nodes().enumerate() {
            let d = side(piece.position(n)).clamp(-BAND, BAND);
            piece.grid[i] = piece.grid[i].max(d);
            other.grid[i] = other.grid[i].max(-d);
        }
        let mut chunks = piece.split();
        chunks.extend(other.split());
        chunks
    }

    /// Breaks the piece into its connected chunks. Each comes with the position of its centre of
    /// mass, relative to this piece's old one. Dust is dropped, so the result can be empty.
    pub fn split(self) -> Vec<(Piece, Vec3)> {
        const EMPTY: u32 = u32::MAX;
        struct Chunk {
            label: u32,
            volume: f32,
            lo: UVec3,
            hi: UVec3,
        }

        // Label each solid node, merging with the neighbours already visited on each axis.
        // `parent` forms trees of labels that turned out to be the same chunk.
        fn root(parent: &mut [u32], mut label: u32) -> u32 {
            while parent[label as usize] != label {
                parent[label as usize] = parent[parent[label as usize] as usize];
                label = parent[label as usize];
            }
            label
        }
        let strides = [1, self.dims.x, self.dims.x * self.dims.y].map(|s| s as usize);
        let mut labels = vec![EMPTY; self.grid.len()];
        let mut parent: Vec<u32> = Vec::new();
        for (i, n) in self.nodes().enumerate() {
            if self.grid[i] > 0.0 {
                continue;
            }
            let mut label = EMPTY;
            for (coordinate, stride) in n.to_array().into_iter().zip(strides) {
                if coordinate == 0 || labels[i - stride] == EMPTY {
                    continue;
                }
                let other = labels[i - stride];
                if label == EMPTY {
                    label = other;
                } else if label != other {
                    let (a, b) = (root(&mut parent, label), root(&mut parent, other));
                    parent[a.max(b) as usize] = a.min(b);
                    label = a.min(b);
                }
            }
            if label == EMPTY {
                label = parent.len() as u32;
                parent.push(label);
            }
            labels[i] = label;
        }

        let roots: Vec<u32> = (0..parent.len() as u32)
            .map(|label| root(&mut parent, label))
            .collect();
        let mut chunks: Vec<Chunk> = roots
            .iter()
            .map(|&label| Chunk {
                label,
                volume: 0.0,
                lo: UVec3::MAX,
                hi: UVec3::ZERO,
            })
            .collect();
        for (i, n) in self.nodes().enumerate() {
            if labels[i] != EMPTY {
                labels[i] = roots[labels[i] as usize];
                let chunk = &mut chunks[labels[i] as usize];
                chunk.volume += self.node_volume(n);
                chunk.lo = chunk.lo.min(n);
                chunk.hi = chunk.hi.max(n);
            }
        }

        chunks
            .iter()
            .filter(|chunk| chunk.volume >= MIN_VOLUME)
            .map(|chunk| {
                // Keep one layer of empty nodes around the chunk, for the surface to sit in.
                let lo = chunk.lo.saturating_sub(UVec3::ONE);
                let hi = (chunk.hi + 1).min(self.dims - 1);
                let mut piece = Piece {
                    dims: hi - lo + 1,
                    grid: Vec::new(),
                    min: self.position(lo),
                    tower_corner: self.tower_corner + lo.as_vec3() * CELL,
                    mass: 0.0,
                    inv_inertia: Mat3::ZERO,
                    shell: Vec::new(),
                    holes: Vec::new(),
                };
                let corner = piece.tower_corner;
                let inside = |hole: &&Hole| hole.touches(corner, corner + piece.size());
                piece.holes = self.holes.iter().filter(inside).copied().collect();
                let mut deleted = Vec::new();
                piece.grid = piece
                    .nodes()
                    .map(|n| {
                        let i = self.index(n + lo);
                        if labels[i] == chunk.label || labels[i] == EMPTY {
                            self.grid[i]
                        } else {
                            deleted.push(n);
                            BAND
                        }
                    })
                    .collect();
                piece.repair_distances(deleted);
                let com = piece.recentre();
                (piece, com)
            })
            .collect()
    }

    /// Smooths out the jump in distance left around nodes whose chunk was deleted, working outwards
    /// from them. Never changes which nodes are solid.
    fn repair_distances(&mut self, mut pending: Vec<UVec3>) {
        while let Some(n) = pending.pop() {
            let d = self.grid[self.index(n)];
            for m in self.neighbours(n) {
                let i = self.index(m);
                let other = self.grid[i];
                // True distances never differ by more than the spacing between nodes.
                if (d - other).abs() <= CELL * 1.01 {
                    continue;
                }
                if (d > 0.0) != (other > 0.0) {
                    // The surface runs between these two.
                    self.grid[i] = other.abs().min(CELL * 0.5).copysign(other);
                    let here = self.index(n);
                    self.grid[here] = d.abs().min(CELL * 0.5).copysign(d);
                    pending.push(m);
                    pending.push(n);
                    break;
                }
                // Whichever is farther from a surface is the one that is out of date.
                if other.abs() > d.abs() {
                    self.grid[i] = d + CELL.copysign(other);
                    pending.push(m);
                } else {
                    let here = self.index(n);
                    self.grid[here] = other + CELL.copysign(d);
                    pending.push(n);
                    break;
                }
            }
        }
    }

    /// Recomputes mass, inertia and contact points, and moves the origin to the centre of mass.
    /// Returns where that is relative to the old origin.
    pub fn recentre(&mut self) -> Vec3 {
        let mut mass = 0.0;
        let mut moment = Vec3::ZERO;
        // Sum of p * p^T * volume, about the middle of the box to keep the numbers small.
        let middle = self.box_centre();
        let mut spread = Mat3::ZERO;
        let nx = self.dims.x;
        for (row, distances) in self.grid.chunks_exact(nx as usize).enumerate() {
            let (y, z) = (row as u32 % self.dims.y, row as u32 / self.dims.y);
            // Every node in a row shares y and z, so only sums over x are needed.
            let (mut count, mut sum_x, mut sum_xx) = (0.0, 0.0, 0.0);
            for (x, &d) in distances.iter().enumerate() {
                if d <= 0.0 {
                    let weight = share(x as u32, nx);
                    let px = x as f32 * CELL;
                    count += weight;
                    sum_x += weight * px;
                    sum_xx += weight * px * px;
                }
            }
            if count == 0.0 {
                continue;
            }
            let volume = CELL.powi(3) * share(y, self.dims.y) * share(z, self.dims.z);
            let start = self.position(UVec3::new(0, y, z)) - middle;
            let (m, mx) = (volume * count, volume * (sum_x + start.x * count));
            let mxx = volume * (sum_xx + 2.0 * start.x * sum_x + start.x * start.x * count);
            mass += m;
            moment += Vec3::new(mx, m * start.y, m * start.z);
            let (xy, xz, yz) = (mx * start.y, mx * start.z, m * start.y * start.z);
            spread += Mat3::from_cols(
                Vec3::new(mxx, xy, xz),
                Vec3::new(xy, m * start.y * start.y, yz),
                Vec3::new(xz, yz, m * start.z * start.z),
            );
        }
        self.mass = mass;
        if mass <= 0.0 {
            return Vec3::ZERO;
        }
        let from_middle = moment / mass;
        let com = middle + from_middle;
        self.min -= com;

        let shift = Mat3::from_cols(
            from_middle * from_middle.x,
            from_middle * from_middle.y,
            from_middle * from_middle.z,
        );
        let spread = spread - shift * mass;
        let trace = spread.x_axis.x + spread.y_axis.y + spread.z_axis.z;
        let inertia = Mat3::from_diagonal(Vec3::splat(trace)) - spread;
        self.inv_inertia = inertia.inverse();
        self.rebuild_shell();
        com
    }

    fn rebuild_shell(&mut self) {
        let blocks = self.dims.map(|d| d.div_ceil(SHELL_BLOCK));
        let mut best: Vec<Option<(f32, UVec3)>> = vec![None; blocks.element_product() as usize];
        for (n, &d) in self.nodes().zip(&self.grid) {
            if d > 0.0 {
                continue;
            }
            let on_box = n.cmpeq(UVec3::ZERO).any() || n.cmpeq(self.dims - 1).any();
            if !on_box && d < -CELL * 1.01 {
                // Too far from any hole to have an empty neighbour.
                continue;
            }
            let exposed = on_box || self.neighbours(n).any(|m| self.grid[self.index(m)] > 0.0);
            if !exposed {
                continue;
            }
            let b = n / SHELL_BLOCK;
            let slot = &mut best[(b.x + blocks.x * (b.y + blocks.y * b.z)) as usize];
            // The farthest node out is the one that touches first, and always catches corners.
            let reach = self.position(n).length_squared();
            if slot.is_none_or(|(r, _)| reach > r) {
                *slot = Some((reach, n));
            }
        }
        let (lo, hi) = (self.min, self.min + self.size());
        self.shell = best
            .into_iter()
            .flatten()
            .map(|(_, n)| {
                let p = self.position(n);
                let d = self.grid[self.index(n)];
                if d < -CELL {
                    return p;
                }
                // Slide from the node to the actual surface of the hole beside it.
                (p - self.grid_gradient(p) * d).clamp(lo, hi)
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tower() -> Piece {
        Piece::cuboid(Vec3::new(12.0, 40.0, 12.0))
    }

    /// Shoots a horizontal hole along z at the given offset and height.
    fn shoot(piece: &mut Piece, x: f32, y: f32) -> bool {
        piece.carve_cylinder(Vec3::new(x, y, -20.0), Vec3::new(x, y, 20.0), 3.0)
    }

    #[test]
    fn cuboid_has_the_right_mass_and_inertia() {
        let piece = tower();
        let mass = 12.0 * 40.0 * 12.0;
        assert!((piece.mass - mass).abs() / mass < 1e-3);
        let expected = mass / 12.0 * (40.0f32.powi(2) + 12.0f32.powi(2));
        assert!((1.0 / piece.inv_inertia.x_axis.x / expected - 1.0).abs() < 0.02);
        assert!((piece.box_centre()).length() < 1e-3);
    }

    #[test]
    fn collision_reads_the_carved_grid() {
        let mut piece = tower();
        assert!(piece.penetration(Vec3::ZERO).is_some());
        assert!(shoot(&mut piece, 0.0, 0.0));
        assert!(piece.penetration(Vec3::ZERO).is_none());
        // Just above the hole the way out is down into it.
        let (depth, normal) = piece.penetration(Vec3::new(0.0, 3.4, 0.0)).unwrap();
        assert!((depth - 0.4).abs() < 0.1, "depth {depth}");
        assert!(normal.y < -0.95, "normal {normal}");
        // Shooting through the same hole again removes nothing.
        assert!(!shoot(&mut piece, 0.0, 0.0));
    }

    #[test]
    fn clearance_knows_about_holes() {
        let mut piece = tower();
        let (distance, away) = piece.clearance(Vec3::new(9.0, 0.0, 0.0));
        assert!((distance - 3.0).abs() < 1e-3 && away.x > 0.99);
        assert!(piece.clearance(Vec3::ZERO).0 < 0.0);
        shoot(&mut piece, 0.0, 0.0);
        let (distance, _) = piece.clearance(Vec3::ZERO);
        assert!((distance - 3.0).abs() < 0.3, "distance {distance}");
    }

    #[test]
    fn hole_volume_matches_a_cylinder() {
        let mut piece = tower();
        let before = piece.mass;
        shoot(&mut piece, 0.0, 0.0);
        piece.recentre();
        let expected = std::f32::consts::PI * 9.0 * 12.0;
        assert!(((before - piece.mass) / expected - 1.0).abs() < 0.05);
    }

    #[test]
    fn one_central_hole_leaves_the_tower_standing() {
        let mut piece = tower();
        shoot(&mut piece, 0.0, 0.0);
        assert!(piece.snap_weak_layer().is_none());
        assert_eq!(piece.split().len(), 1);
    }

    #[test]
    fn losing_almost_half_is_survivable() {
        let mut piece = Piece::cuboid(Vec3::new(14.0, 70.0, 14.0));
        shoot(&mut piece, -4.6, -6.0);
        assert!(piece.snap_weak_layer().is_none());
    }

    #[test]
    fn undercutting_one_side_snaps_the_tower_in_two() {
        let mut piece = tower();
        shoot(&mut piece, -4.0, 0.0);
        shoot(&mut piece, 0.5, 0.0);
        assert!(piece.snap_weak_layer().is_some());
        let chunks = piece.split();
        assert_eq!(chunks.len(), 2);
        let mut heights: Vec<f32> = chunks.iter().map(|c| c.1.y).collect();
        heights.sort_by(f32::total_cmp);
        assert!(heights[0] < -5.0 && heights[1] > 5.0, "{heights:?}");
        for (chunk, com) in &chunks {
            // The tower's own corner must still be where it was.
            let corner = *com + chunk.min - chunk.tower_corner;
            assert!(
                (corner - Vec3::new(-6.0, -20.0, -6.0)).length() < 1.5,
                "{corner}"
            );
        }
    }

    #[test]
    fn a_sliver_cannot_hold_up_a_tower() {
        let mut piece = Piece::cuboid(Vec3::new(12.0, 70.0, 12.0));
        // Leaves one side standing, plus a pillar under a metre thick between the holes.
        shoot(&mut piece, 6.3, 0.0);
        shoot(&mut piece, -0.4, 0.0);
        assert!(piece.penetration(Vec3::new(2.95, 0.0, 0.0)).is_some());
        assert!(piece.snap_weak_layer().is_some());
    }

    #[test]
    fn a_crack_makes_two_halves_and_loses_nothing() {
        let piece = tower();
        let mass = piece.mass;
        let chunks = piece.crack(
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(0.3, 1.0, 0.0).normalize(),
        );
        assert_eq!(chunks.len(), 2);
        let total: f32 = chunks.iter().map(|c| c.0.mass).sum();
        assert!((total / mass - 1.0).abs() < 0.02, "{total} of {mass}");
        assert!(chunks[0].1.y < 0.0 && chunks[1].1.y > 5.0);
    }

    #[test]
    fn split_chunks_do_not_collide_with_deleted_neighbours() {
        let mut piece = tower();
        for x in [-5.0, 0.0, 5.0] {
            shoot(&mut piece, x, 0.0);
        }
        let mass = {
            let mut whole = piece.clone();
            whole.recentre();
            whole.mass
        };
        let chunks = piece.split();
        assert_eq!(chunks.len(), 2);
        // The cusps between neighbouring holes may shed a little dust.
        let total: f32 = chunks.iter().map(|c| c.0.mass).sum();
        assert!((total / mass - 1.0).abs() < 0.02);
        for (i, (chunk, com)) in chunks.iter().enumerate() {
            assert!(chunk.penetration(Vec3::ZERO).is_some());
            assert!(chunk.penetration(chunks[1 - i].1 - *com).is_none());
        }
    }
}
