//! One solid chunk of tower: a box with holes cut out of it.
//!
//! The box itself is exact. The holes live in a grid of signed distances, positive in empty space
//! and negative in solid. Rendering and collision both read this one grid, so they always agree.

use crate::{
    chisel::CutShape,
    impact::{Pattern, REACH, RING},
    maths,
    substance::Substance,
    surface_style::SurfaceStyles,
};
use glam::{IVec3, Mat3, Quat, UVec3, Vec2, Vec3};
use std::sync::Arc;

/// Distance between grid nodes, in metres, for objects that don't ask for another.
pub const CELL: f32 = 0.5;
/// Distances are only tracked this close to a hole. Uncut material holds `-BAND`.
pub const BAND: f32 = 4.0;
/// Severed bits smaller than this many grid cells are discarded as dust.
const LEAST_CELLS: f32 = 32.0;
/// Material has to be this deep, in grid cells, to join what is on either side of it. Grid nodes on the
/// very surface are solid too, but a string of them is drawn so thin that it can't be seen.
const VISIBLE_DEPTH: f32 = 0.2;
/// In grids with smaller cells than this, in metres, welds hold on to points inside of the material, this
/// deep in grid cells. That is more than [`VISIBLE_DEPTH`].
const FINE_GRIP: f32 = 0.2;
const GRIP_DEPTH: f32 = 0.25;
/// Two meshes that overlap by less than this only touch, in grid cells.
const TOUCHING: f32 = 0.3;
/// Half the width of a crack that is cut into a piece, in grid cells.
const CRACK_WIDTH: f32 = 0.6;
/// Collision points are spread out at one per block of this many nodes per side.
const SHELL_BLOCK: u32 = 4;
/// Pieces with more grid nodes than this have them twice as far apart, to keep phones fast.
const BIG: usize = 60_000;
/// Nodes that are closer together than this belong to something small and round, like the limbs of a ragdoll.
/// Those get twice as many points along each side, or they would sink in between them. In metres.
const FINE: f32 = 0.05;

/// Fraction of a node's cell that lies inside the box, along an axis with `count` nodes.
fn share(i: u32, count: u32) -> f32 {
    if i == 0 || i + 1 == count { 0.5 } else { 1.0 }
}

/// Something that rests on a piece, in the piece's own space.
pub struct Burden {
    /// Heights between which its weight is spread evenly.
    pub bottom: f32,
    pub top: f32,
    pub mass: f32,
    /// Where its middle is, seen from above.
    pub centre: Vec2,
}

impl Burden {
    pub fn mass_above(&self, y: f32) -> f32 {
        let height = (self.top - self.bottom).max(CELL);
        self.mass * ((self.top - y) / height).clamp(0.0, 1.0)
    }
}

/// Solid nodes next to each other along the x axis.
pub struct Run {
    /// The first and the last of them.
    pub ends: [Vec3; 2],
    /// The middle of the area they stand for.
    pub middle: Vec3,
    pub area: f32,
    /// How far from the middle that area is, as the root of the mean square.
    pub spread: f32,
}

/// Where a tower gave way.
pub struct Snap {
    /// The middle of the cross-section.
    pub point: Vec3,
    /// The direction from there, seen from above, in which the stress was highest.
    pub towards: Vec2,
    /// Whether the weight above isn't over what was left of the cross-section, but beside it.
    pub overhangs: bool,
}

#[derive(Clone)]
pub struct Piece {
    /// Distance between grid nodes, in metres. Everything about the piece that depends on how fine it
    /// is follows from this.
    pub cell: f32,
    /// Number of grid nodes along each axis. The outermost nodes lie on the box faces.
    pub dims: UVec3,
    /// Signed distances, x varying fastest, then y, then z. Identical pieces can share one grid.
    pub grid: Arc<Vec<f32>>,
    /// Corner of the box, relative to the centre of mass.
    pub min: Vec3,
    /// The same corner, relative to the corner of the tower this was cut from. Keeps surface
    /// patterns in place when a tower breaks up.
    pub tower_corner: Vec3,
    /// Mass, where 1 is a cubic metre of concrete.
    pub mass: f32,
    /// Mass of a cubic metre of it.
    pub density: f32,
    pub inv_inertia: Mat3,
    /// Points on the surface used to detect contacts, relative to the centre of mass.
    /// Copies of a piece share them, like the grid.
    pub shell: Arc<Vec<Vec3>>,
    /// As given by [`group_bounds`].
    pub shell_groups: Arc<Vec<Bounds>>,
    /// Decides how rough the holes shot in it are.
    pub substance: Substance,
    /// Whether its surface is smooth or faceted, and its cuts too.
    pub style: SurfaceStyles,
    /// Where its outside was before anything broke it, if that isn't just the box.
    pub skin: Option<Arc<Skin>>,
}

/// The grid of a piece as it was when the level started. What is left of the piece can look up there
/// whether a point is on the original outside, or on the inside that a cut laid open.
pub struct Skin {
    pub dims: UVec3,
    pub grid: Arc<Vec<f32>>,
    /// Its corner, relative to that of the tower. See [`Piece::tower_corner`].
    pub corner: Vec3,
    /// What it looks like in detail, as long as nothing is cut from it.
    pub model: Option<Arc<Model>>,
}

/// The value of a grid between its nodes. Points outside get that of the nearest side.
pub(crate) fn interpolate(grid: &[f32], dims: UVec3, node: Vec3) -> f32 {
    let g = node.clamp(Vec3::ZERO, (dims - 1).as_vec3());
    let base = g.as_uvec3().min(dims - 2);
    let f = g - base.as_vec3();
    let at = |x, y, z| {
        let n = base + UVec3::new(x, y, z);
        grid[(n.x + dims.x * (n.y + dims.y * n.z)) as usize]
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let row = |y, z| lerp(at(0, y, z), at(1, y, z), f.x);
    lerp(
        lerp(row(0, 0), row(1, 0), f.y),
        lerp(row(0, 1), row(1, 1), f.y),
        f.z,
    )
}

/// The mesh that a grid was made from. Drawing that is a lot faster than looking for the surface in the grid.
pub struct Model {
    /// Relative to the middle of the piece's box. Every three corners make a triangle.
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
}

/// What is left of a piece that broke up.
pub struct Split {
    /// Each comes with the position of its centre of mass, relative to the old piece's.
    pub chunks: Vec<(Piece, Vec3)>,
    /// The middle and the volume of the bits too small to keep.
    pub crumbs: Vec<(Vec3, f32)>,
}

/// The area of a shape that has no end.
pub(crate) const EVERYWHERE: Bounds = (Vec3::NEG_INFINITY, Vec3::INFINITY);

/// Points that are looked at together, to skip those that can't touch something.
const GROUP: usize = 16;

/// The space that a group of points takes up, as its lowest and highest corner.
pub type Bounds = (Vec3, Vec3);

/// The bounds of every [`GROUP`] of points.
pub fn group_bounds(points: &[Vec3]) -> Vec<Bounds> {
    let around = |group: &[Vec3]| {
        let first = (group[0], group[0]);
        group
            .iter()
            .fold(first, |(lo, hi), &p| (lo.min(p), hi.max(p)))
    };
    points.chunks(GROUP).map(around).collect()
}

/// The points in the groups that `may_touch` lets through.
pub fn points_in_groups(
    points: &[Vec3],
    groups: &[Bounds],
    may_touch: impl Fn(Bounds) -> bool,
) -> impl Iterator<Item = Vec3> {
    let groups = points.chunks(GROUP).zip(groups);
    groups
        .filter(move |&(_, &bounds)| may_touch(bounds))
        .flat_map(|(points, _)| points.iter().copied())
}

/// The points that lie in a box.
pub fn points_within(
    points: &[Vec3],
    groups: &[Bounds],
    (lo, hi): Bounds,
) -> impl Iterator<Item = Vec3> {
    let overlaps = move |(a, b): Bounds| a.cmple(hi).all() && b.cmpge(lo).all();
    points_in_groups(points, groups, overlaps)
        .filter(move |p| p.cmpge(lo).all() && p.cmple(hi).all())
}

impl Piece {
    /// A solid box of at least `size`, rounded to whole cells of the usual size.
    pub fn cuboid(size: Vec3) -> Self {
        Self::with_cell(size, CELL)
    }

    /// The same with grid nodes this far apart.
    pub fn with_cell(size: Vec3, cell: f32) -> Self {
        let dims = (size / cell).round().as_uvec3().max(UVec3::ONE) + 1;
        let grid = vec![-BAND; dims.element_product() as usize];
        let mut piece = Self {
            cell,
            dims,
            grid: Arc::new(grid),
            min: Vec3::ZERO,
            tower_corner: Vec3::ZERO,
            mass: 0.0,
            density: 1.0,
            inv_inertia: Mat3::ZERO,
            shell: Arc::default(),
            shell_groups: Arc::default(),
            substance: Substance::default(),
            style: SurfaceStyles::default(),
            skin: None,
        };
        piece.recentre();
        piece
    }

    /// A piece with this grid. Its origin is the middle of the box until it is [recentred](Self::recentre),
    /// which also works out its mass.
    pub fn from_grid(dims: UVec3, cell: f32, grid: Vec<f32>) -> Self {
        assert_eq!(grid.len(), dims.element_product() as usize);
        Self {
            cell,
            dims,
            grid: Arc::new(grid),
            min: (dims - 1).as_vec3() * cell * -0.5,
            tower_corner: Vec3::ZERO,
            mass: 0.0,
            density: 1.0,
            inv_inertia: Mat3::ZERO,
            shell: Arc::default(),
            shell_groups: Arc::default(),
            substance: Substance::default(),
            style: SurfaceStyles::default(),
            skin: None,
        }
    }

    /// Makes it lighter or heavier. A new piece is as heavy as concrete.
    pub fn set_density(&mut self, density: f32) {
        let factor = density / self.density;
        self.density = density;
        self.mass *= factor;
        self.inv_inertia *= 1.0 / factor;
    }

    /// The part between two nodes, as a piece of its own that isn't recentred yet.
    pub fn section(&self, lo: UVec3, hi: UVec3) -> Self {
        let dims = hi - lo + 1;
        let mut grid = Vec::with_capacity(dims.element_product() as usize);
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                let start = self.index(UVec3::new(lo.x, y, z));
                grid.extend_from_slice(&self.grid[start..start + dims.x as usize]);
            }
        }
        Self::from_grid(dims, self.cell, grid)
    }

    /// Remembers what it looks like now as its [`Skin`].
    pub fn keep_skin(&mut self) {
        self.skin = Some(Arc::new(Skin {
            dims: self.dims,
            grid: self.grid.clone(),
            corner: self.tower_corner,
            model: None,
        }));
    }

    /// The mesh it was made from, until the first cut. Cutting it gives it a grid of its own, because its
    /// [`Skin`] keeps the one it had, so nothing has to remember to swap the two.
    pub fn model(&self) -> Option<&Arc<Model>> {
        let skin = self.skin.as_ref()?;
        let is_uncut = Arc::ptr_eq(&skin.grid, &self.grid);
        skin.model.as_ref().filter(|_| is_uncut)
    }

    /// Whether another piece has the same grid, and the same mesh to draw. Copies usually share them.
    pub fn looks_like(&self, other: &Self) -> bool {
        let same_model = match (self.model(), other.model()) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        same_model
            && self.dims == other.dims
            && (Arc::ptr_eq(&self.grid, &other.grid) || self.grid == other.grid)
    }

    /// The nodes inside it, each with the radius of a ball around it that is all material.
    pub fn solid_balls(&self) -> impl Iterator<Item = (Vec3, f32)> {
        let inside = self
            .nodes()
            .zip(self.grid.iter())
            .filter(|(_, d)| **d <= 0.0);
        inside.map(|(n, d)| {
            let p = self.position(n);
            (p, -d.max(self.to_faces(p)))
        })
    }

    /// Whether any of it is thick enough to hold together.
    pub fn has_depth(&self) -> bool {
        self.grid.iter().any(|&d| d <= -self.visible_depth())
    }

    /// Points all over its surface, about one for each square of `cell` by `cell`, each moved from the
    /// nearest node. Many more than there are in the shell. Those outside of these bounds may be left out.
    pub fn surface_points(&self, (lo, hi): Bounds) -> impl Iterator<Item = Vec3> {
        // Each is at most half a cell from its node.
        let last = (self.dims - 1).as_vec3();
        let lo = ((lo - self.min) / self.cell).floor().max(Vec3::ZERO);
        let hi = ((hi - self.min) / self.cell).ceil().min(last);
        let is_near = lo.cmple(hi).all();
        let (lo, hi) = (lo.as_uvec3(), hi.max(Vec3::ZERO).as_uvec3());
        let rows = (lo.z..=hi.z).flat_map(move |z| (lo.y..=hi.y).map(move |y| (y, z)));
        let nodes = rows.flat_map(move |(y, z)| (lo.x..=hi.x).map(move |x| UVec3::new(x, y, z)));
        nodes.filter(move |_| is_near).filter_map(|n| {
            let d = self.grid[self.index(n)];
            let p = self.position(n);
            (d.abs() <= 0.5 * self.cell).then(|| p - self.grid_gradient(p) * d)
        })
    }

    /// The points of its surface that a cut laid open, as for [`Self::surface_points`], each with the way out of
    /// the material. None if it doesn't remember its [`Skin`].
    pub fn fresh_points(&self) -> impl Iterator<Item = (Vec3, Vec3)> {
        /// How far below the old outside a point has to be, in grid cells.
        const BELOW: f32 = 0.5;
        let skin = self.skin.as_deref();
        let is_fresh = move |p: &Vec3| {
            skin.is_some_and(|skin| {
                let node = (self.to_pattern(*p) - skin.corner) / self.cell;
                interpolate(&skin.grid, skin.dims, node) < -BELOW * self.cell
            })
        };
        let points = self.surface_points(EVERYWHERE).filter(is_fresh);
        points.map(|p| (p, self.grid_gradient(p)))
    }

    /// Where a point is in the tower that it was cut from. That stays the same when the piece breaks up.
    pub fn to_pattern(&self, p: Vec3) -> Vec3 {
        p - self.min + self.tower_corner
    }

    #[cfg(test)]
    pub fn node_positions(&self) -> impl Iterator<Item = Vec3> {
        self.nodes().map(|n| self.position(n))
    }

    /// A solid sphere, in a box that leaves a margin of this width around it.
    pub fn ball(radius: f32, margin: f32, cell: f32, density: f32) -> Self {
        let mut piece = Self::with_cell(Vec3::splat((radius + margin) * 2.0), cell);
        piece.density = density;
        piece.carve_shape(EVERYWHERE, |p| radius - p.length());
        piece.recentre();
        piece
    }

    /// The same for a capsule along the y axis, whose straight part is twice `half` long.
    pub fn capsule(radius: f32, half: f32, margin: f32, cell: f32) -> Self {
        let size = (Vec3::splat(radius + margin) + Vec3::Y * half) * 2.0;
        let mut piece = Self::with_cell(size, cell);
        piece.carve_shape(EVERYWHERE, |p| {
            radius - p.with_y(p.y - p.y.clamp(-half, half)).length()
        });
        piece.recentre();
        piece
    }

    /// How deep material has to be to hold anything, in metres.
    fn visible_depth(&self) -> f32 {
        VISIBLE_DEPTH * self.cell
    }

    /// Severed bits smaller than this are discarded as dust, in cubic metres.
    pub fn least_volume(&self) -> f32 {
        LEAST_CELLS * maths::powi(self.cell, 3)
    }

    pub fn size(&self) -> Vec3 {
        (self.dims - 1).as_vec3() * self.cell
    }

    pub fn box_centre(&self) -> Vec3 {
        self.min + self.size() * 0.5
    }

    pub(crate) fn index(&self, n: UVec3) -> usize {
        (n.x + self.dims.x * (n.y + self.dims.y * n.z)) as usize
    }

    fn nodes(&self) -> impl Iterator<Item = UVec3> + use<> {
        let d = self.dims;
        (0..d.z).flat_map(move |z| {
            (0..d.y).flat_map(move |y| (0..d.x).map(move |x| UVec3::new(x, y, z)))
        })
    }

    fn position(&self, n: UVec3) -> Vec3 {
        self.min + n.as_vec3() * self.cell
    }

    /// Volume a node stands for: nodes on the box faces own only the half of their cell inside it.
    fn node_volume(&self, n: UVec3) -> f32 {
        let d = self.dims;
        maths::powi(self.cell, 3) * share(n.x, d.x) * share(n.y, d.y) * share(n.z, d.z)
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

    /// What its holes and cracks look like.
    fn cut_shape(&self) -> CutShape {
        CutShape::of(self.substance, self.style.inside)
    }

    /// Subtracts a cylinder between two points given relative to the centre of mass. Its sides come
    /// out as rough as the substance makes them. Returns whether any solid was removed.
    pub fn carve_cylinder(&mut self, a: Vec3, b: Vec3, radius: f32) -> bool {
        let axis = (b - a).normalize_or(Vec3::Y);
        let length = (b - a).length();
        let (shape, to_pattern) = (self.cut_shape(), self.tower_corner - self.min);
        let cell = self.cell;
        let reach = radius + shape.roughness(radius, self.cell);
        self.carve(a, b, reach, |p, d| {
            let from_a = p - a;
            let along = from_a.dot(axis);
            let radial = (from_a - axis * along).length() - radius;
            let caps = (-along).max(along - length);
            // Most nodes are too far away for the roughness to matter.
            let least = shape.least_to_hole(radial, radius, cell).max(caps);
            if -least <= d {
                return least;
            }
            let (p, centre) = (p + to_pattern, a + to_pattern);
            let rough = shape.roughen_hole(radial, p, centre, axis, radius, cell);
            rough.max(caps)
        })
    }

    /// Subtracts a shape that lies within `radius` of the line from `a` to `b`. `shape` gives the
    /// distance to it, negative inside: exact there, and a safe underestimate outside. It also gets the
    /// distance that is in the grid, below minus which its own no longer matters.
    fn carve(&mut self, a: Vec3, b: Vec3, radius: f32, shape: impl Fn(Vec3, f32) -> f32) -> bool {
        let to_node = |p: Vec3| (p - self.min) / self.cell;
        let reach = Vec3::splat((radius + BAND) / self.cell);
        let last = (self.dims - 1).as_ivec3();
        let lo = (to_node(a.min(b)) - reach).as_ivec3().max(IVec3::ZERO);
        let hi = (to_node(a.max(b)) + reach).ceil().as_ivec3().min(last);

        let mut removed = false;
        let (min, dims, cell, visible) = (self.min, self.dims, self.cell, self.visible_depth());
        let grid = Arc::make_mut(&mut self.grid);
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let n = IVec3::new(x, y, z).as_uvec3();
                    let i = (n.x + dims.x * (n.y + dims.y * n.z)) as usize;
                    let hole = shape(min + n.as_vec3() * cell, grid[i]);
                    if -hole > grid[i] {
                        // Thinning a link until it can't be seen breaks it too.
                        let crosses = |level: f32| grid[i] <= level && -hole > level;
                        removed |= crosses(0.0) || crosses(-visible);
                        grid[i] = -hole;
                    }
                }
            }
        }
        removed
    }

    /// Subtracts a box, given relative to the centre of mass. Returns whether any solid was
    /// removed. Leaves the piece as it was if not.
    pub fn carve_box(&mut self, centre: Vec3, rotation: Quat, half_size: Vec3) -> bool {
        let reach = self.size().length() * 0.5 + half_size.length();
        if centre.distance(self.box_centre()) > reach {
            return false;
        }
        let back = rotation.inverse();
        // Further away than this it changes nothing.
        let near = Mat3::from_quat(rotation).abs() * half_size + BAND + self.cell;
        self.carve_shape((centre - near, centre + near), |p| {
            let to_face = (back * (p - centre)).abs() - half_size;
            to_face.max(Vec3::ZERO).length() + to_face.max_element().min(0.0)
        })
    }

    /// Subtracts everything that isn't in at least one of these boxes, which are upright in the piece's
    /// own space and given by their centres and half sizes. The opposite of cutting them all out.
    pub fn keep_boxes(&mut self, boxes: &[(Vec3, Vec3)]) {
        self.carve_shape(EVERYWHERE, |p| {
            let outside = boxes.iter().map(|&(centre, half_size)| {
                let to_face = (p - centre).abs() - half_size;
                to_face.max(Vec3::ZERO).length() + to_face.max_element().min(0.0)
            });
            -outside.fold(BAND, f32::min)
        });
    }

    /// Subtracts an upright cylinder, as wide as `half_size.x` is long. Otherwise as for
    /// [`Self::carve_box`].
    pub fn carve_round(&mut self, centre: Vec3, rotation: Quat, half_size: Vec3) -> bool {
        let reach = self.size().length() * 0.5 + half_size.length();
        if centre.distance(self.box_centre()) > reach {
            return false;
        }
        let back = rotation.inverse();
        self.carve_shape(EVERYWHERE, |p| {
            let p = back * (p - centre);
            let to_side = Vec2::new(p.x, p.z).length() - half_size.x;
            let to_side = Vec2::new(to_side, p.y.abs() - half_size.y);
            to_side.max(Vec2::ZERO).length() + to_side.max_element().min(0.0)
        })
    }

    /// Subtracts another piece, whose origin is at `centre`. Otherwise as for [`Self::carve_box`]. Does
    /// nothing if the two only touch: the edges of meshes are up to a fraction of a cell off, and the
    /// blocks of a tower would all lose something different.
    pub fn carve_piece(&mut self, centre: Vec3, rotation: Quat, other: &Piece) -> bool {
        if !self.overlaps(centre, rotation, other) {
            return false;
        }
        let back = rotation.inverse();
        self.carve_shape(EVERYWHERE, |p| other.distance(back * (p - centre)))
    }

    /// Whether another piece takes up some of the space of this one, and doesn't just touch it. See
    /// [`Self::carve_piece`].
    pub(crate) fn overlaps(&self, centre: Vec3, rotation: Quat, other: &Piece) -> bool {
        let to_middle = rotation * other.box_centre();
        let reach = (self.size().length() + other.size().length()) * 0.5;
        if (centre + to_middle).distance(self.box_centre()) > reach {
            return false;
        }
        let deep = -TOUCHING * self.cell.min(other.cell);
        self.nodes_in_box_of(centre, rotation, other, 0.0)
            .any(|(_, d, q)| d < deep && other.distance(q) < deep)
    }

    /// The nodes that lie in the box of another piece, or at most `margin` outside of it: where each is, the
    /// distance that it holds, and where it is for the other one. Looking at every node would take far too long
    /// with a thousand things that nearly touch.
    pub(crate) fn nodes_in_box_of(
        &self,
        centre: Vec3,
        rotation: Quat,
        other: &Piece,
        margin: f32,
    ) -> impl Iterator<Item = (Vec3, f32, Vec3)> {
        // Matrices are faster than quaternions for many points.
        let turn = Mat3::from_quat(rotation);
        let (back, middle) = (turn.transpose(), other.box_centre());
        let half = other.size() * 0.5 + margin + 1e-4;
        // The upright box around the other's, in nodes.
        let reach = turn.x_axis.abs() * half.x + turn.y_axis.abs() * half.y;
        let reach = reach + turn.z_axis.abs() * half.z;
        let to_node = |p: Vec3| (p - self.min) / self.cell;
        let last = (self.dims - 1).as_vec3();
        let lo = to_node(centre + turn * middle - reach).ceil();
        let hi = to_node(centre + turn * middle + reach).floor();
        let is_near = lo.cmple(last).all() && hi.cmpge(Vec3::ZERO).all();
        let lo = lo.clamp(Vec3::ZERO, last).as_uvec3();
        let hi = hi.clamp(Vec3::ZERO, last).as_uvec3();
        let layers = (lo.z..=hi.z).filter(move |_| is_near);
        let rows = layers.flat_map(move |z| (lo.y..=hi.y).map(move |y| (y, z)));
        rows.flat_map(move |(y, z)| {
            // A row of nodes is a line, which goes into the other box at one place and leaves it at another.
            let from = back * (self.position(UVec3::new(0, y, z)) - centre) - middle;
            let along = back.x_axis * self.cell;
            let (mut first, mut end) = (lo.x as f32, hi.x as f32);
            for axis in 0..3 {
                if along[axis].abs() > 1e-6 {
                    let sides = [-half[axis], half[axis]].map(|s| (s - from[axis]) / along[axis]);
                    first = first.max(sides[0].min(sides[1]));
                    end = end.min(sides[0].max(sides[1]));
                } else if from[axis].abs() > half[axis] {
                    end = f32::NEG_INFINITY;
                }
            }
            let nodes = if first.ceil() <= end.floor() {
                first.ceil() as u32..end.floor() as u32 + 1
            } else {
                0..0
            };
            let start = self.index(UVec3::new(0, y, z));
            nodes.map(move |x| {
                let d = self.grid[start + x as usize];
                let q = from + along * x as f32 + middle;
                (self.position(UVec3::new(x, y, z)), d, q)
            })
        })
    }

    /// Subtracts everything outside an endless cylinder of this radius along the y axis through
    /// `centre`. This is how a box becomes a cylinder.
    pub fn make_round(&mut self, centre: Vec3, radius: f32) -> bool {
        self.carve_shape(EVERYWHERE, |p| {
            let p = p - centre;
            radius - Vec2::new(p.x, p.z).length()
        })
    }

    /// Subtracts any shape, given by the distance to it from a point relative to the centre of mass,
    /// negative inside. It has to be at least [`BAND`] away from everything outside `area`. Leaves the
    /// piece as it was if that removes nothing.
    pub(crate) fn carve_shape(&mut self, (lo, hi): Bounds, shape: impl Fn(Vec3) -> f32) -> bool {
        let last = (self.dims - 1).as_vec3();
        let lo = ((lo - self.min) / self.cell).floor().max(Vec3::ZERO);
        let hi = ((hi - self.min) / self.cell).ceil().min(last);
        if lo.cmpgt(hi).any() {
            return false;
        }
        let (lo, hi) = (lo.as_uvec3(), hi.as_uvec3());
        let rows = (lo.z..=hi.z).flat_map(|z| (lo.y..=hi.y).map(move |y| (y, z)));
        let row_length = (hi.x - lo.x + 1) as usize;
        let mut holes = Vec::with_capacity(rows.clone().count() * row_length);
        let mut removed = false;
        for (y, z) in rows.clone() {
            let start = self.index(UVec3::new(lo.x, y, z));
            for (x, &d) in (lo.x..=hi.x).zip(&self.grid[start..]) {
                let hole = shape(self.position(UVec3::new(x, y, z)));
                // Rounding shouldn't decide whether a node right on the surface is solid.
                let hole = if hole.abs() < 1e-3 { 0.0 } else { hole };
                removed |= hole < 0.0 && d <= 0.0;
                holes.push(hole);
            }
        }
        if removed {
            let starts = rows.map(|(y, z)| self.index(UVec3::new(lo.x, y, z)));
            let starts: Vec<usize> = starts.collect();
            let grid = Arc::make_mut(&mut self.grid);
            for (start, holes) in starts.into_iter().zip(holes.chunks_exact(row_length)) {
                for (d, hole) in grid[start..].iter_mut().zip(holes) {
                    *d = d.max(-hole);
                }
            }
            for d in grid {
                *d = d.min(BAND);
            }
        }
        removed
    }

    /// [`Self::carve_shape`] all over the piece, for a shape that gives true distances. That way whole blocks of nodes can be
    /// skipped that are too far from it to change.
    pub(crate) fn carve_near(&mut self, shape: impl Fn(Vec3) -> f32) -> bool {
        const BLOCK: u32 = 8;
        // From the middle of a block to its corners.
        let radius = Vec3::splat((BLOCK - 1) as f32 * 0.5 * self.cell).length();
        let blocks = self.dims.map(|n| n.div_ceil(BLOCK));
        let mut changes = Vec::new();
        let mut removed = false;
        for block in 0..blocks.element_product() {
            let across = blocks.x * blocks.y;
            let block = UVec3::new(block % blocks.x, block % across / blocks.x, block / across);
            let lo = block * BLOCK;
            let middle = self.position(lo) + (BLOCK - 1) as f32 * 0.5 * self.cell;
            if shape(middle) - radius >= BAND {
                continue;
            }
            let hi = (lo + BLOCK).min(self.dims);
            for (z, y) in (lo.z..hi.z).flat_map(|z| (lo.y..hi.y).map(move |y| (z, y))) {
                let start = self.index(UVec3::new(lo.x, y, z));
                for x in lo.x..hi.x {
                    let i = start + (x - lo.x) as usize;
                    let hole = shape(self.position(UVec3::new(x, y, z)));
                    // As in `carve_shape`.
                    let hole = if hole.abs() < 1e-3 { 0.0 } else { hole };
                    if -hole > self.grid[i] {
                        removed |= hole < 0.0 && self.grid[i] <= 0.0;
                        changes.push((i, (-hole).min(BAND)));
                    }
                }
            }
        }
        if removed {
            let grid = Arc::make_mut(&mut self.grid);
            changes.into_iter().for_each(|(i, d)| grid[i] = d);
        }
        removed
    }

    /// [`Self::carve_shape`] all over the piece.
    pub fn carve_everywhere(&mut self, shape: impl Fn(Vec3) -> f32) -> bool {
        self.carve_shape(EVERYWHERE, shape)
    }

    /// Subtracts a thin sheet along a plane, as jagged as the substance breaks, but only between
    /// `lo` and `hi`. It is just wide enough for what is on both sides to come apart. Returns whether
    /// any solid was removed.
    pub fn carve_crack(&mut self, point: Vec3, normal: Vec3, (lo, hi): Bounds) -> bool {
        let (across, along) = normal.any_orthonormal_pair();
        let (shape, to_pattern) = (self.cut_shape(), self.tower_corner - self.min);
        let (cell, scale) = (self.cell, (self.cell / CELL).min(1.0));
        let (middle, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
        self.carve_shape((lo - BAND, hi + BAND), |p| {
            let distance = (p - point).dot(normal);
            let to_box = ((p - middle).abs() - half).max_element();
            if to_box >= BAND || Substance::is_far_from_crack(distance, scale, BAND + cell) {
                // Too far to change anything.
                return BAND;
            }
            let distance = shape.roughen_crack(distance, p + to_pattern, across, along, scale);
            (distance.abs() - CRACK_WIDTH * cell).max(to_box)
        })
    }

    /// How far a point is outside the side of the ring of an impact, negative inside. That is as rough
    /// as the substance breaks, but the same all the way along the line of the shot.
    fn to_side(&self, pattern: &Pattern) -> impl Fn(Vec3) -> f32 + use<> {
        let (shape, to_pattern) = (self.cut_shape(), self.tower_corner - self.min);
        let (scale, from, axis) = ((self.cell / CELL).min(1.0), pattern.point, pattern.axis);
        let pattern = *pattern;
        move |p| {
            let radial = pattern.outside(p, RING);
            if Substance::is_far_from_crack(radial, scale, BAND) {
                return radial;
            }
            let ((p, steepness), ring) = (pattern.rounded(p), RING * pattern.width());
            let (p, centre) = (p + to_pattern, from + to_pattern);
            shape.roughen_ring(radial * steepness, p, centre, axis, ring, scale) / steepness
        }
    }

    /// How far a point is outside the whole cylinder of an impact, negative inside.
    fn to_ring(&self, pattern: &Pattern) -> impl Fn(Vec3) -> f32 + use<> {
        let (to_side, to_ends) = (self.to_side(pattern), Self::to_ends(pattern));
        move |p| {
            let ends = to_ends(p);
            if ends >= BAND {
                ends
            } else {
                to_side(p).max(ends)
            }
        }
    }

    /// How far a point is outside the depth of an impact. That starts well before the surface, in case
    /// it is uneven.
    fn to_ends(pattern: &Pattern) -> impl Fn(Vec3) -> f32 + use<> {
        let (from, inwards, deepest) = (pattern.point, pattern.inwards, pattern.depth());
        move |p| {
            let depth = (p - from).dot(inwards);
            (depth - deepest).max(-deepest - depth)
        }
    }

    /// Whether the piece goes on behind an impact, which holds whatever is in the ring in place.
    pub fn goes_on_behind(&self, pattern: &Pattern) -> bool {
        self.nodes().any(|n| {
            let p = self.position(n);
            let past = (p - pattern.point).dot(pattern.inwards) - pattern.depth();
            (0.0..self.cell * 2.0).contains(&past)
                && pattern.outside(p, RING) < 0.0
                && self.grid[self.index(n)] <= -self.visible_depth()
        })
    }

    /// Which share of what once was inside the ring of an impact is gone, such as in older cracks.
    pub fn share_gone(&self, pattern: &Pattern) -> f32 {
        let to_ends = Self::to_ends(pattern);
        let was_solid = |p: Vec3| {
            self.skin.as_ref().is_none_or(|skin| {
                let at = (p - self.min + self.tower_corner - skin.corner) / self.cell;
                let n = at.round().max(Vec3::ZERO).as_uvec3().min(skin.dims - 1);
                skin.grid[(n.x + skin.dims.x * (n.y + skin.dims.y * n.z)) as usize] < 0.0
            })
        };
        let (mut all, mut gone) = (0, 0);
        for n in self.nodes() {
            let p = self.position(n);
            if to_ends(p) < 0.0 && pattern.outside(p, RING) < 0.0 && was_solid(p) {
                all += 1;
                gone += u32::from(self.grid[self.index(n)] >= 0.0);
            }
        }
        gone as f32 / all.max(1) as f32
    }

    /// The bits that an impact breaks out, as for [`Split::chunks`].
    pub fn wedges(&self, pattern: &Pattern) -> Vec<(Piece, Vec3)> {
        let mut plug = self.clone();
        let to_ring = self.to_ring(pattern);
        plug.carve_shape(EVERYWHERE, |p| -to_ring(p));
        let mut chunks = plug.split(self.least_volume()).chunks;
        for normal in pattern.normals {
            let halve = |(piece, com): (Piece, Vec3)| {
                let halves = piece.crack_along(pattern.point - com, normal, pattern.axis);
                let halves = halves.into_iter();
                halves.map(move |(half, shift)| (half, com + shift))
            };
            chunks = chunks.into_iter().flat_map(halve).collect();
        }
        chunks
    }

    /// Takes away everything inside the ring of an impact. Returns whether there was anything.
    pub fn carve_ring(&mut self, pattern: &Pattern) -> bool {
        self.carve_shape(Self::around(pattern), self.to_ring(pattern))
    }

    /// Cuts the ring and the two planes of an impact as thin cracks, just wide enough for what is on
    /// both sides to come apart. Returns whether that removed anything.
    pub fn carve_impact(&mut self, pattern: &Pattern) -> bool {
        let to_side = self.to_side(pattern);
        let to_ends = Self::to_ends(pattern);
        let (shape, to_pattern) = (self.cut_shape(), self.tower_corner - self.min);
        let (half_width, scale) = (CRACK_WIDTH * self.cell, (self.cell / CELL).min(1.0));
        let (from, axis, normals) = (pattern.point, pattern.axis, pattern.normals);
        self.carve_shape(Self::around(pattern), |p| {
            let ends = to_ends(p);
            let past = pattern.outside(p, REACH);
            if ends.max(past) >= BAND {
                return BAND;
            }
            let at = p + to_pattern;
            let at = at - axis * at.dot(axis);
            let to_plane = |normal: Vec3| {
                let (across, along) = normal.any_orthonormal_pair();
                let distance = (p - from).dot(normal);
                shape
                    .roughen_crack(distance, at, across, along, scale)
                    .abs()
            };
            let planes = to_plane(normals[0]).min(to_plane(normals[1]));
            let planes = (planes - half_width).max(past);
            planes.min(to_side(p).abs() - half_width).max(ends)
        })
    }

    /// A box around an impact, with a margin for what it changes.
    fn around(pattern: &Pattern) -> Bounds {
        // The line of the shot can be at an angle to the way in.
        let across = pattern.scale.x.max(pattern.scale.y);
        let reach = REACH * across * 2.0 + pattern.depth() + BAND;
        (pattern.point - reach, pattern.point + reach)
    }

    /// Whether a point is inside solid material that water can't get through. Leaves out what is too
    /// thin to see.
    pub fn holds_water(&self, p: Vec3) -> bool {
        let inside = p.cmpgt(self.min).all() && p.cmplt(self.min + self.size()).all();
        inside && self.sample_grid(p) < -self.visible_depth()
    }

    /// Whether nothing was ever cut from it.
    pub fn is_whole(&self) -> bool {
        self.grid.iter().all(|&d| d == -BAND)
    }

    /// Distance held by the grid at a point inside the box.
    fn sample_grid(&self, p: Vec3) -> f32 {
        interpolate(&self.grid, self.dims, (p - self.min) / self.cell)
    }

    /// The same, for other files.
    pub(crate) fn grid_distance(&self, p: Vec3) -> f32 {
        self.sample_grid(p)
    }

    fn grid_gradient(&self, p: Vec3) -> Vec3 {
        let d = |o: Vec3| self.sample_grid(p + o * self.cell) - self.sample_grid(p - o * self.cell);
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

    /// Distance to the surface and the way out, as for [`Self::clearance`], but only within `margin` of it.
    pub fn near_surface(&self, p: Vec3, margin: f32) -> Option<(f32, Vec3)> {
        let to_box = self.to_faces(p);
        if to_box >= margin {
            return None;
        }
        let on_box = p.clamp(self.min, self.min + self.size());
        let to_cut = self.sample_grid(on_box);
        if to_cut >= margin {
            return None;
        }
        if to_cut > to_box {
            let normal = self.grid_gradient(on_box);
            if normal != Vec3::ZERO {
                return Some((to_cut, normal));
            }
        }
        if to_box > 1e-6 {
            return Some((to_box, (p - on_box) / to_box));
        }
        let out = p - self.box_centre();
        let to_face = out.abs() - self.size() * 0.5;
        let axis = to_face.max_position();
        let mut normal = Vec3::ZERO;
        normal[axis] = 1f32.copysign(out[axis]);
        Some((to_box, normal))
    }

    /// The distance alone, negative inside. Much quicker.
    pub fn distance(&self, p: Vec3) -> f32 {
        let on_box = p.clamp(self.min, self.min + self.size());
        self.sample_grid(on_box).max(self.to_faces(p))
    }

    /// Distance to the box around the piece, negative inside.
    pub(crate) fn to_faces(&self, p: Vec3) -> f32 {
        let out = (p - self.box_centre()).abs() - self.size() * 0.5;
        out.max(Vec3::ZERO).length() + out.max_element().min(0.0)
    }

    /// Calls `visit` with every row of solid nodes in the layer nearest to a height.
    pub fn each_run_in_layer(&self, y: f32, mut visit: impl FnMut(Run)) {
        let layer = ((y - self.min.y) / self.cell).round().max(0.0) as u32;
        let layer = layer.min(self.dims.y - 1);
        let nx = self.dims.x as usize;
        for z in 0..self.dims.z {
            let row = &self.grid[self.index(UVec3::new(0, layer, z))..][..nx];
            let mut start = 0;
            while let Some(gap) = row[start..].iter().position(|&d| d <= 0.0) {
                let first = start + gap;
                let length = row[first..].iter().take_while(|&&d| d <= 0.0).count();
                start = first + length;
                // Sums over the nodes of 1, of their distance from the first, and of its square.
                let last = (length - 1) as f32;
                let mut count = length as f32;
                let mut sum = last * (last + 1.0) / 2.0;
                let mut squares = sum * (2.0 * last + 1.0) / 3.0;
                // Nodes on the faces of the box only stand for half as much.
                if first == 0 {
                    count -= 0.5;
                }
                if start == nx {
                    count -= 0.5;
                    sum -= 0.5 * last;
                    squares -= 0.5 * last * last;
                }
                let mean = sum / count;
                let from = self.position(UVec3::new(first as u32, layer, z));
                visit(Run {
                    ends: [from, from + Vec3::X * last * self.cell],
                    middle: from + Vec3::X * mean * self.cell,
                    area: maths::powi(self.cell, 2) * count * share(z, self.dims.z),
                    spread: (squares / count - mean * mean).max(0.0).sqrt() * self.cell,
                });
            }
        }
    }

    /// Where a weld at a point near the surface holds on to this piece. In a fine grid, that is a little inside
    /// of the material, so that a cut through the point takes it away. A blade leaves a slot wider than a cell,
    /// so what is on one side of a cut never holds on to what is on the other.
    pub fn grip_point(&self, p: Vec3) -> Vec3 {
        if self.cell >= FINE_GRIP {
            return p;
        }
        let inside = GRIP_DEPTH * self.cell;
        let mut p = p;
        // The distance isn't exact near edges and cuts, so go there in a few steps.
        for _ in 0..3 {
            let (distance, out) = self.clearance(p);
            if distance <= -inside {
                break;
            }
            p -= out * (distance + inside);
        }
        p
    }

    /// Whether there is material right beside a point on the surface, enough to hold on to. In a fine grid, the
    /// point has to be a [`Self::grip_point`].
    pub fn holds_at(&self, p: Vec3) -> bool {
        const REACH: f32 = 0.4;
        const DEPTH: f32 = 0.25;
        if self.cell < FINE_GRIP {
            // Looking around as below would find what is on the far side of a cut.
            return self.distance(p) <= -self.visible_depth();
        }
        // Thin meshes aren't that deep anywhere.
        let depth = if self.skin.is_some() {
            DEPTH.min(0.5 * self.cell)
        } else {
            DEPTH
        };
        let sides = [Vec3::X, Vec3::Y, Vec3::Z].into_iter();
        sides.flat_map(|axis| [axis, -axis]).any(|side| {
            let q = p + side * REACH;
            let to_face = (q - self.box_centre()).abs() - self.size() * 0.5;
            // Contacts often run along the edges of a box, so only holes count against the depth.
            to_face.max_element() < 0.05 && self.sample_grid(q) <= -depth
        })
    }

    /// If a point is on the surface of a cut: the way out of the material there.
    pub fn touches_cut(&self, p: Vec3) -> Option<Vec3> {
        let near = 0.25 * self.cell;
        let inside = p.cmpge(self.min - near).all() && p.cmple(self.min + self.size() + near).all();
        (inside && self.sample_grid(p).abs() < near).then(|| self.grid_gradient(p))
    }

    /// How many nodes a block of its shell has per side.
    fn shell_block(&self) -> u32 {
        if self.grid.len() > BIG {
            SHELL_BLOCK * 2
        } else if self.cell < FINE {
            SHELL_BLOCK / 2
        } else {
            SHELL_BLOCK
        }
    }

    /// About how far apart the points of its shell are.
    pub fn shell_spacing(&self) -> f32 {
        self.shell_block() as f32 * self.cell
    }

    /// Whether a point on the surface is on the original outside, and not on a cut.
    pub fn on_outside(&self, p: Vec3) -> bool {
        let to_face = (p - self.box_centre()).abs() - self.size() * 0.5;
        to_face.max_element() > -0.05
    }

    /// The first material on a line, as a distance from `origin` between `from` and `to`.
    pub fn first_material(&self, origin: Vec3, dir: Vec3, from: f32, to: f32) -> Option<f32> {
        const STEP: f32 = 0.02;
        let mut t = from;
        while t <= to {
            let p = origin + dir * t;
            let (distance, _) = self.clearance(p);
            if distance <= 0.0 {
                return Some(t);
            }
            t += distance.max(STEP);
        }
        None
    }

    /// For a tower standing upright: finds the horizontal cross-section under the most stress, and
    /// if that is more than `strength`, removes that one layer of nodes. `load` is what the tower
    /// carries besides itself.
    pub fn snap_weak_layer(&mut self, load: &[Burden], strength: f32) -> Option<Snap> {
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
        let mut worst: Option<(f32, usize, Vec2, Vec2, bool)> = None;
        for (y, layer) in layers.iter().enumerate().rev() {
            let (own, own_moment) = (above, moment);
            let height = self.min.y + y as f32 * self.cell;
            for burden in load {
                let mass = burden.mass_above(height);
                above += mass;
                moment += burden.centre * mass;
            }
            if above > self.least_volume() && layer.volume > 0.0 && y > 0 {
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
                let stress = above * self.cell * (1.0 / layer.volume + slope.length() * reach);
                if stress > strength && worst.is_none_or(|(s, ..)| stress > s) {
                    let overhangs = lean.dot(directions[nearest]) > reach;
                    worst = Some((stress, y, centre, directions[nearest], overhangs));
                }
            }
            above = own + layer.volume;
            moment = own_moment + layer.moment;
        }
        let (_, y, centre, towards, overhangs) = worst?;
        // Subtract a thin slab, keeping true distances around it.
        let (nx, ny) = (self.dims.x as usize, self.dims.y as usize);
        for (row, distances) in Arc::make_mut(&mut self.grid)
            .chunks_exact_mut(nx)
            .enumerate()
        {
            let slab = self.cell * 0.5 - (row % ny).abs_diff(y) as f32 * self.cell;
            for d in distances {
                *d = d.max(slab);
            }
        }
        let height = self.min.y + y as f32 * self.cell;
        Some(Snap {
            point: Vec3::new(centre.x, height, centre.y),
            towards,
            overhangs,
        })
    }

    /// Breaks the piece in two along a slightly jagged plane. Results are as for [`Split::chunks`].
    pub fn crack(self, point: Vec3, normal: Vec3) -> Vec<(Piece, Vec3)> {
        self.crack_along(point, normal, Vec3::ZERO)
    }

    /// The same, but the crack doesn't change along the direction `grain`, so that the halves can
    /// slide along each other that way.
    pub fn crack_along(self, point: Vec3, normal: Vec3, grain: Vec3) -> Vec<(Piece, Vec3)> {
        let (across, along) = normal.any_orthonormal_pair();
        let (shape, to_pattern) = (self.cut_shape(), self.tower_corner - self.min);
        let scale = (self.cell / CELL).min(1.0);
        let side = |p: Vec3| {
            let distance = (p - point).dot(normal);
            if Substance::is_far_from_crack(distance, scale, BAND) {
                return distance;
            }
            let p = p + to_pattern;
            let p = p - grain * p.dot(grain);
            shape.roughen_crack(distance, p, across, along, scale)
        };
        let mut other = self.clone();
        let mut piece = self;
        let sides: Vec<f32> = piece.nodes().map(|n| side(piece.position(n))).collect();
        let grids = (
            Arc::make_mut(&mut piece.grid),
            Arc::make_mut(&mut other.grid),
        );
        for ((d, one), two) in sides.into_iter().zip(grids.0).zip(grids.1) {
            let d = d.clamp(-BAND, BAND);
            *one = one.max(d);
            *two = two.max(-d);
        }
        let least = piece.least_volume();
        let mut chunks = piece.split(least).chunks;
        chunks.extend(other.split(least).chunks);
        chunks
    }

    /// Breaks the piece into the chunks that are visibly connected. Those of less than `least` cubic metres become
    /// crumbs, so there can be no chunks at all.
    pub fn split(self, least: f32) -> Split {
        const EMPTY: u32 = u32::MAX;
        // Solid, but not joined to anything.
        const FILM: u32 = u32::MAX - 1;
        struct Chunk {
            label: u32,
            volume: f32,
            lo: UVec3,
            hi: UVec3,
        }

        // Label each node that is deep enough, merging with the neighbours already visited on each
        // axis.
        // `parent` forms trees of labels that turned out to be the same chunk.
        fn root(parent: &mut [u32], mut label: u32) -> u32 {
            while parent[label as usize] != label {
                parent[label as usize] = parent[parent[label as usize] as usize];
                label = parent[label as usize];
            }
            label
        }
        // Works on runs of nodes that are next to each other along x, because there are far fewer of
        // those.
        let [nx, ny, _] = self.dims.to_array().map(|d| d as usize);
        let deep = -self.visible_depth();
        let mut labels = vec![EMPTY; self.grid.len()];
        let mut parent: Vec<u32> = Vec::new();
        let mut shallow: Vec<UVec3> = Vec::new();
        for (row, distances) in self.grid.chunks_exact(nx).enumerate() {
            let (start, y, z) = (row * nx, row % ny, row / ny);
            let (before, here) = labels.split_at_mut(start);
            let below = (y > 0).then(|| &before[start - nx..][..nx]);
            let behind = (z > 0).then(|| &before[start - nx * ny..][..nx]);
            let mut x = 0;
            while x < nx {
                if distances[x] > deep {
                    if distances[x] <= 0.0 {
                        shallow.push(UVec3::new(x as u32, y as u32, z as u32));
                    }
                    x += 1;
                    continue;
                }
                let length = distances[x..].iter().take_while(|d| **d <= deep).count();
                let mut label = EMPTY;
                let mut last = EMPTY;
                for beside in [below, behind].into_iter().flatten() {
                    for &other in &beside[x..x + length] {
                        if other == last || other == EMPTY {
                            continue;
                        }
                        last = other;
                        let other = root(&mut parent, other);
                        if label == EMPTY {
                            label = other;
                        } else if label != other {
                            parent[label.max(other) as usize] = label.min(other);
                            label = label.min(other);
                        }
                    }
                }
                if label == EMPTY {
                    label = parent.len() as u32;
                    parent.push(label);
                }
                here[x..x + length].fill(label);
                x += length;
            }
        }

        // Nodes near the surface go with the material next to them, spreading outwards from it. They
        // don't join chunks to each other.
        loop {
            let mut reached = Vec::new();
            shallow.retain(|&n| {
                let mut beside = self.neighbours(n).map(|m| labels[self.index(m)]);
                let label = beside.find(|&label| label != EMPTY);
                reached.extend(label.map(|label| (self.index(n), label)));
                label.is_none()
            });
            if reached.is_empty() {
                break;
            }
            for (i, label) in reached {
                labels[i] = label;
            }
        }
        for n in shallow {
            labels[self.index(n)] = FILM;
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
        for (row, labels) in labels.chunks_exact_mut(nx).enumerate() {
            let (y, z) = ((row % ny) as u32, (row / ny) as u32);
            let volume = self.node_volume(UVec3::new(0, y, z)) / share(0, self.dims.x);
            for (x, label) in (0..).zip(labels) {
                if *label != EMPTY && *label != FILM {
                    *label = roots[*label as usize];
                    let chunk = &mut chunks[*label as usize];
                    let n = UVec3::new(x, y, z);
                    chunk.volume += volume * share(x, self.dims.x);
                    chunk.lo = chunk.lo.min(n);
                    chunk.hi = chunk.hi.max(n);
                }
            }
        }

        // The labels that were merged into others are left with nothing.
        let (whole, crumbs): (Vec<_>, Vec<_>) = chunks
            .iter()
            .filter(|chunk| chunk.volume > 0.0)
            .partition(|chunk| chunk.volume >= least);
        let crumbs = crumbs
            .into_iter()
            .map(|crumb| {
                let middle = (self.position(crumb.lo) + self.position(crumb.hi)) * 0.5;
                (middle, crumb.volume)
            })
            .collect();
        let chunks = whole
            .into_iter()
            .map(|chunk| {
                // Keep one layer of empty nodes around the chunk, for the surface to sit in.
                let lo = chunk.lo.saturating_sub(UVec3::ONE);
                let hi = (chunk.hi + 1).min(self.dims - 1);
                let mut piece = Piece {
                    cell: self.cell,
                    dims: hi - lo + 1,
                    grid: Arc::default(),
                    min: self.position(lo),
                    tower_corner: self.tower_corner + lo.as_vec3() * self.cell,
                    mass: 0.0,
                    density: self.density,
                    inv_inertia: Mat3::ZERO,
                    shell: Arc::default(),
                    shell_groups: Arc::default(),
                    substance: self.substance,
                    style: self.style,
                    skin: self.skin.clone(),
                };
                let mut deleted = Vec::new();
                let mut grid = Vec::with_capacity(piece.dims.element_product() as usize);
                for z in 0..piece.dims.z {
                    for y in 0..piece.dims.y {
                        let start = self.index(lo + UVec3::new(0, y, z));
                        let row = start..start + piece.dims.x as usize;
                        let nodes = self.grid[row.clone()].iter().zip(&labels[row]);
                        grid.extend((0..).zip(nodes).map(|(x, (&d, &label))| {
                            if label == chunk.label || label == EMPTY {
                                d
                            } else {
                                deleted.push(UVec3::new(x, y, z));
                                BAND
                            }
                        }));
                    }
                }
                piece.grid = Arc::new(grid);
                piece.repair_distances(deleted);
                let com = piece.recentre();
                (piece, com)
            })
            .collect();
        Split { chunks, crumbs }
    }

    /// Smooths out the jump in distance left around nodes whose chunk was deleted, working outwards
    /// from them. Never changes which nodes are solid.
    pub(crate) fn repair_distances(&mut self, mut pending: Vec<UVec3>) {
        let mut grid = std::mem::take(Arc::make_mut(&mut self.grid));
        while let Some(n) = pending.pop() {
            let d = grid[self.index(n)];
            for m in self.neighbours(n) {
                let i = self.index(m);
                let other = grid[i];
                // True distances never differ by more than the spacing between nodes.
                if (d - other).abs() <= self.cell * 1.01 {
                    continue;
                }
                if (d > 0.0) != (other > 0.0) {
                    // The surface runs between these two.
                    grid[i] = other.abs().min(self.cell * 0.5).copysign(other);
                    let here = self.index(n);
                    grid[here] = d.abs().min(self.cell * 0.5).copysign(d);
                    pending.push(m);
                    pending.push(n);
                    break;
                }
                // Whichever is farther from a surface is the one that is out of date.
                if other.abs() > d.abs() {
                    grid[i] = d + self.cell.copysign(other);
                    pending.push(m);
                } else {
                    let here = self.index(n);
                    grid[here] = other + self.cell.copysign(d);
                    pending.push(n);
                    break;
                }
            }
        }
        self.grid = Arc::new(grid);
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
                    let px = x as f32 * self.cell;
                    count += weight;
                    sum_x += weight * px;
                    sum_xx += weight * px * px;
                }
            }
            if count == 0.0 {
                continue;
            }
            let volume = maths::powi(self.cell, 3) * share(y, self.dims.y) * share(z, self.dims.z);
            let start = self.position(UVec3::new(0, y, z)) - middle;
            let weight = volume * self.density;
            let (m, mx) = (weight * count, weight * (sum_x + start.x * count));
            let mxx = weight * (sum_xx + 2.0 * start.x * sum_x + start.x * start.x * count);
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
        // Each node stands for a cube, not a point. Otherwise a splinter that is a single row of nodes
        // would not resist being spun at all.
        let cube = Mat3::from_diagonal(Vec3::splat(self.cell * self.cell / 12.0));
        let spread = spread - shift * mass + cube * mass;
        let trace = spread.x_axis.x + spread.y_axis.y + spread.z_axis.z;
        let inertia = Mat3::from_diagonal(Vec3::splat(trace)) - spread;
        self.inv_inertia = inertia.inverse();
        self.rebuild_shell();
        com
    }

    /// Whether a solid node is on a top or bottom end, with solid on all sides of it.
    fn is_mid_cap(&self, n: UVec3) -> bool {
        let solid = |offset: IVec3| {
            let m = n.as_ivec3() + offset;
            m.cmpge(IVec3::ZERO).all()
                && m.cmplt(self.dims.as_ivec3()).all()
                && self.grid[self.index(m.as_uvec3())] <= 0.0
        };
        !(solid(IVec3::Y) && solid(IVec3::NEG_Y))
            && solid(IVec3::X)
            && solid(IVec3::NEG_X)
            && solid(IVec3::Z)
            && solid(IVec3::NEG_Z)
    }

    fn rebuild_shell(&mut self) {
        let block = self.shell_block();
        let blocks = self.dims.map(|d| d.div_ceil(block));
        let mut best: Vec<Option<(f32, UVec3)>> = vec![None; blocks.element_product() as usize];
        // Thin walls standing on end need points in the middle of their ends as well. Those at the
        // corners would slide past an identical wall below.
        let mut caps = best.clone();
        let caps_matter = self.dims.y > self.dims.x.min(self.dims.z);
        let last = self.dims - 1;
        let row_length = self.dims.x as usize;
        let deep = -self.cell * 1.01;
        for (i, &d) in self.grid.iter().enumerate() {
            // First what can be seen without working out where the node is.
            if d > 0.0 {
                continue;
            }
            let (row, x) = ((i / row_length) as u32, (i % row_length) as u32);
            let n = UVec3::new(x, row % self.dims.y, row / self.dims.y);
            let on_box = n.cmpeq(UVec3::ZERO).any() || n.cmpeq(last).any();
            if !on_box && d < deep {
                // Too far from any hole to have an empty neighbour.
                continue;
            }
            let exposed = on_box || self.neighbours(n).any(|m| self.grid[self.index(m)] > 0.0);
            if !exposed {
                continue;
            }
            let b = n / block;
            let slot = (b.x + blocks.x * (b.y + blocks.y * b.z)) as usize;
            if caps_matter && caps[slot].is_none() && self.is_mid_cap(n) {
                caps[slot] = Some((0.0, n));
            }
            let slot = &mut best[slot];
            // The farthest node out is the one that touches first, and always catches corners.
            let reach = self.position(n).length_squared();
            if slot.is_none_or(|(r, _)| reach > r) {
                *slot = Some((reach, n));
            }
        }
        let (lo, hi) = (self.min, self.min + self.size());
        let shell = best
            .into_iter()
            .chain(caps)
            .flatten()
            .map(|(_, n)| {
                let p = self.position(n);
                let d = self.grid[self.index(n)];
                if d < -self.cell {
                    return p;
                }
                // Slide from the node to the actual surface of the hole beside it.
                (p - self.grid_gradient(p) * d).clamp(lo, hi)
            })
            .collect();
        self.shell = Arc::new(shell);
        self.shell_groups = Arc::new(group_bounds(&self.shell));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRENGTH: f32 = 350.0;

    fn split(piece: Piece) -> Split {
        let least = piece.least_volume();
        piece.split(least)
    }

    fn tower() -> Piece {
        Piece::cuboid(Vec3::new(12.0, 40.0, 12.0))
    }

    #[test]
    fn only_pieces_whose_boxes_overlap_are_carved() {
        let turn = Quat::from_rotation_y(0.5);
        for (gap, carved) in [(12.5, false), (11.0, true)] {
            let mut piece = tower();
            // Turned with it, so that it is still a side that faces the other.
            let mut turned = tower();
            assert_eq!(
                piece.carve_piece(Vec3::X * gap, Quat::IDENTITY, &tower()),
                carved
            );
            let other = Piece::cuboid(Vec3::new(12.0, 2.0, 12.0));
            let reach = 6.0 + 6.0 * (maths::cos(0.5f32) + maths::sin(0.5f32));
            let away = reach + if carved { -1.5 } else { 0.5 };
            assert_eq!(turned.carve_piece(Vec3::X * away, turn, &other), carved);
        }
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
        let expected = mass / 12.0 * (maths::powi(40.0f32, 2) + maths::powi(12.0f32, 2));
        assert!((1.0 / piece.inv_inertia.x_axis.x / expected - 1.0).abs() < 0.02);
        assert!((piece.box_centre()).length() < 1e-3);
    }

    #[test]
    fn runs_add_up_to_the_layer() {
        let mut piece = Piece::cuboid(Vec3::new(12.0, 20.0, 9.0));
        assert!(piece.carve_cylinder(Vec3::new(1.0, 2.0, -20.0), Vec3::new(2.0, 2.0, 20.0), 3.0));
        let layer = ((2.0 - piece.min.y) / piece.cell).round() as u32;
        let (mut area, mut moment, mut second) = (0.0, 0.0, 0.0);
        for n in piece.nodes().filter(|n| n.y == layer) {
            if piece.grid[piece.index(n)] <= 0.0 {
                let share = piece.node_volume(n) / piece.cell;
                let x = piece.position(n).x;
                area += share;
                moment += share * x;
                second += share * x * x;
            }
        }
        let mut runs = 0;
        piece.each_run_in_layer(2.0, |run| {
            runs += 1;
            let x = run.middle.x;
            area -= run.area;
            moment -= run.area * x;
            second -= run.area * (x * x + run.spread * run.spread);
        });
        // The hole splits the rows in two.
        assert!(runs > piece.dims.z);
        assert!(area.abs() < 0.01 && moment.abs() < 0.1 && second.abs() < 1.0);
    }

    #[test]
    fn even_a_splinter_resists_being_spun() {
        // Carved down to a single row of nodes.
        let mut piece = Piece::cuboid(Vec3::new(10.0, 4.0, 4.0));
        let ends = [Vec3::new(-6.0, 0.0, 0.0), Vec3::new(6.0, 0.0, 0.0)];
        for side in [Vec3::Y, Vec3::Z] {
            for sign in [-1.0, 1.0] {
                let [a, b] = ends.map(|end| end + side * sign * 1.7);
                let half = Vec3::new(6.0, 5.0, 5.0) - side.abs() * 3.6;
                piece.carve_box((a + b) * 0.5, Quat::IDENTITY, half);
            }
        }
        let splinter = piece.split(0.5).chunks.remove(0).0;
        assert!(splinter.mass < 5.0, "{}", splinter.mass);
        assert!(splinter.inv_inertia.is_finite());
    }

    #[test]
    fn collision_reads_the_carved_grid() {
        let mut piece = tower();
        assert!(piece.penetration(Vec3::ZERO).is_some());
        assert!(shoot(&mut piece, 0.0, 0.0));
        assert!(piece.penetration(Vec3::ZERO).is_none());
        // Just above the hole the way out is down into it.
        let (depth, normal) = piece.penetration(Vec3::new(0.0, 3.4, 0.0)).unwrap();
        // The hole is a little wider than the ball in some places.
        assert!((0.0..0.45).contains(&depth), "depth {depth}");
        assert!(normal.y < -0.6, "normal {normal}");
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
        // Never longer than it is, but it can be shorter. See `substance.rs`.
        assert!((2.2..3.9).contains(&distance), "distance {distance}");
    }

    #[test]
    fn hole_volume_is_a_bit_more_than_a_cylinder() {
        let mut piece = tower();
        let before = piece.mass;
        shoot(&mut piece, 0.0, 0.0);
        piece.recentre();
        let expected = std::f32::consts::PI * 9.0 * 12.0;
        let ratio = (before - piece.mass) / expected;
        assert!((1.05..1.5).contains(&ratio), "{ratio}");
    }

    #[test]
    fn one_central_hole_leaves_the_tower_standing() {
        let mut piece = tower();
        shoot(&mut piece, 0.0, 0.0);
        assert!(piece.snap_weak_layer(&[], STRENGTH).is_none());
        assert_eq!(split(piece).chunks.len(), 1);
    }

    #[test]
    fn losing_almost_half_is_survivable() {
        let mut piece = Piece::cuboid(Vec3::new(14.0, 70.0, 14.0));
        shoot(&mut piece, -4.6, -6.0);
        assert!(piece.snap_weak_layer(&[], STRENGTH).is_none());
    }

    #[test]
    fn undercutting_one_side_snaps_the_tower_in_two() {
        let mut piece = tower();
        shoot(&mut piece, -4.0, 0.0);
        shoot(&mut piece, 0.5, 0.0);
        assert!(piece.snap_weak_layer(&[], STRENGTH).is_some());
        let chunks = split(piece).chunks;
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
        shoot(&mut piece, 6.8, 0.0);
        shoot(&mut piece, -0.4, 0.0);
        assert!(piece.penetration(Vec3::new(3.2, 0.0, 0.0)).is_some());
        assert!(piece.snap_weak_layer(&[], STRENGTH).is_some());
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

    /// Two blocks with only a bridge between them, whose lower side is cut away up to `bottom`.
    fn bridge(bottom: f32) -> usize {
        let mut piece = Piece::cuboid(Vec3::new(20.0, 10.0, 10.0));
        let half = Vec3::new(3.0, 5.0, 6.0);
        piece.carve_box(Vec3::new(0.0, 5.1, 0.0), Quat::IDENTITY, half);
        // The bridge now reaches up to 0.1.
        piece.carve_box(Vec3::new(0.0, bottom - 5.0, 0.0), Quat::IDENTITY, half);
        split(piece).chunks.len()
    }

    #[test]
    fn a_link_too_thin_to_see_joins_nothing() {
        assert_eq!(bridge(-1.0), 1);
        // One layer of nodes is left, but hardly any depth.
        assert_eq!(bridge(-0.05), 2);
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
        let chunks = split(piece).chunks;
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
