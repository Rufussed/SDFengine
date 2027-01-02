//! Turns any closed mesh into the grid of distances that everything carvable is made of.
//!
//! The grid's box fits around the mesh, and its nodes lie on multiples of the cell size from the
//! object's origin. So corners that were snapped to the grid in Blender end up exactly on nodes.
//!
//! 1. Nodes next to a triangle get their exact distance to it. The rest find their nearest triangle by
//!    asking the nodes beside them, over and over ("fast sweeping").
//! 2. Lines through all nodes, along each of the three axes, tell inside from outside by counting the
//!    faces they go through. The axes vote, which mends small gaps in a mesh.

use crate::{
    level::BoxShape,
    piece::{BAND, Model, Piece, Skin},
};
use glam::{IVec3, Quat, UVec3, Vec3};
use std::sync::Arc;

/// No box is thinner than this many cells, or longer than the last, along any axis.
const LEAST_CELLS: i32 = 2;
/// Corners this close to a node, in cells, count as lying on it.
const SNAP: f32 = 2e-3;
/// A mesh has gaps worth mentioning if more than this share of the lines find them.
const GAPS: f32 = 0.02;
const NONE: u32 = u32::MAX;

/// A mesh as a solid.
pub struct Solidified {
    /// The box around it.
    pub shape: BoxShape,
    /// All of it as one piece, with the middle of the box as its origin.
    pub piece: Arc<Piece>,
    /// Whether there are gaps in the mesh, so that its inside is partly a guess.
    pub has_gaps: bool,
}

/// Meshes that were made solid already. Things built of many copies, such as walls, load faster this way,
/// and the copies share their memory.
#[derive(Default)]
pub struct Copies(Vec<Known>);

struct Known {
    /// As seen from its object.
    triangles: Vec<[Vec3; 3]>,
    normals: Vec<Vec3>,
    cell: f32,
    made: Solidified,
}

impl Copies {
    /// Does the same as [`solidify`], unless it knows the shape. The triangles are given as seen from the
    /// object, as by [`to_object`], and so are the normals of their corners. The piece remembers both as its
    /// [`Model`].
    pub fn solidify(
        &mut self,
        triangles: Vec<[Vec3; 3]>,
        normals: Vec<Vec3>,
        origin: Vec3,
        rotation: Quat,
        cell: f32,
    ) -> Result<Solidified, &'static str> {
        /// Rounding moves corners by less than this, in cells.
        const SAME: f32 = 1e-3;
        /// The same for the directions of normals.
        const SAME_WAY: f32 = 1e-2;
        let same = |known: &&Known| {
            let mut pairs = known
                .triangles
                .iter()
                .flatten()
                .zip(triangles.iter().flatten());
            known.cell == cell
                && known.triangles.len() == triangles.len()
                && pairs.all(|(a, b)| a.abs_diff_eq(*b, SAME * cell))
                && (known.normals.iter().zip(&normals)).all(|(a, b)| a.abs_diff_eq(*b, SAME_WAY))
        };
        let at = match self.0.iter().position(|known| same(&known)) {
            Some(at) => at,
            None => {
                let mut made = solidify(&triangles, Vec3::ZERO, Quat::IDENTITY, cell)?;
                // The grid mends gaps, so the mesh would look different.
                if !made.has_gaps {
                    let model = model_of(&triangles, &normals, made.shape.centre);
                    let piece = Arc::make_mut(&mut made.piece);
                    piece.skin = Some(Arc::new(Skin {
                        dims: piece.dims,
                        grid: piece.grid.clone(),
                        corner: piece.tower_corner,
                        model: Some(Arc::new(model)),
                    }));
                }
                self.0.push(Known {
                    triangles,
                    normals,
                    cell,
                    made,
                });
                self.0.len() - 1
            }
        };
        let made = &self.0[at].made;
        Ok(Solidified {
            shape: BoxShape {
                centre: origin + rotation * made.shape.centre,
                rotation,
                ..made.shape
            },
            piece: made.piece.clone(),
            has_gaps: made.has_gaps,
        })
    }
}

/// A mesh as it is drawn, with `middle` as its origin.
fn model_of(triangles: &[[Vec3; 3]], normals: &[Vec3], middle: Vec3) -> Model {
    let volume: f32 = (triangles.iter())
        .map(|&[a, b, c]| (a - middle).dot((b - middle).cross(c - middle)))
        .sum();
    let mut positions: Vec<Vec3> = triangles.iter().flatten().map(|&p| p - middle).collect();
    let mut normals = normals.to_vec();
    if volume < 0.0 {
        // It is inside out, which the grid doesn't mind.
        for corners in positions.chunks_exact_mut(3) {
            corners.swap(1, 2);
        }
        for corners in normals.chunks_exact_mut(3) {
            corners.swap(1, 2);
        }
        for normal in &mut normals {
            *normal = -*normal;
        }
    }
    Model { positions, normals }
}

/// The box of whole cells around a mesh, in the object's own space.
pub struct Fit {
    lo: IVec3,
    hi: IVec3,
}

impl Fit {
    /// `triangles` are relative to the object's origin, along its own axes, but in metres.
    pub fn around(triangles: &[[Vec3; 3]], cell: f32) -> Self {
        let mut corners = triangles.iter().flatten().map(|&p| p / cell);
        let first = corners.next().unwrap_or_default();
        let (min, max) = corners.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let lo = (min + SNAP).floor().as_ivec3();
        let hi = (max - SNAP).ceil().as_ivec3();
        Self {
            lo,
            hi: hi.max(lo + LEAST_CELLS),
        }
    }

    pub fn cells(&self) -> UVec3 {
        (self.hi - self.lo).as_uvec3()
    }

    pub fn nodes(&self) -> f32 {
        (self.cells() + 1).as_vec3().element_product()
    }
}

/// Fills the inside of a mesh, given in world space. `origin` and `rotation` are those of its object.
/// Fails if nothing would be left of it.
pub fn solidify(
    triangles: &[[Vec3; 3]],
    origin: Vec3,
    rotation: Quat,
    cell: f32,
) -> Result<Solidified, &'static str> {
    let local = to_object(triangles, origin, rotation);
    let fit = Fit::around(&local, cell);
    // From here on everything is in cells, counted from the first node.
    let corner = fit.lo.as_vec3();
    let scaled: Vec<[Vec3; 3]> = local.iter().map(|t| t.map(|p| p / cell - corner)).collect();
    let dims = fit.cells() + 1;

    let (inside, open) = find_inside(&scaled, dims);
    let mut grid = distances(&scaled, dims, BAND / cell);
    for (d, &inside) in grid.iter_mut().zip(&inside) {
        *d = if inside { -*d } else { *d };
    }
    close_gaps(&mut grid, dims);
    for d in &mut grid {
        *d = (*d * cell).clamp(-BAND, BAND);
        // Rounding shouldn't decide whether a node right on the surface is solid.
        if d.abs() < 1e-3 * cell {
            *d = 0.0;
        }
    }
    let size = fit.cells().as_vec3() * cell;
    let piece = Piece::from_grid(dims, cell, grid);
    if !piece.has_depth() {
        return Err("is thinner than its cells everywhere, or has no inside");
    }
    Ok(Solidified {
        shape: BoxShape {
            centre: origin + rotation * ((corner * cell) + size * 0.5),
            size,
            rotation,
            round: false,
        },
        piece: Arc::new(piece),
        has_gaps: open > GAPS,
    })
}

/// The triangles relative to the object's origin and along its axes.
pub fn to_object(triangles: &[[Vec3; 3]], origin: Vec3, rotation: Quat) -> Vec<[Vec3; 3]> {
    let back = rotation.inverse();
    let place = |t: &[Vec3; 3]| t.map(|p| back * (p - origin));
    triangles.iter().map(place).collect()
}

fn index(n: UVec3, dims: UVec3) -> usize {
    (n.x + dims.x * (n.y + dims.y * n.z)) as usize
}

/// Whether a triangle lies in one of the faces of the box. The box itself is exact already, and
/// leaving these out of the grid keeps the edges around them sharp.
fn is_flush(t: &[Vec3; 3], last: Vec3) -> bool {
    (0..3).any(|axis| {
        t.iter().all(|p| p[axis].abs() < SNAP)
            || t.iter().all(|p| (p[axis] - last[axis]).abs() < SNAP)
    })
}

/// Distance of every node to the nearest triangle, in cells. Infinite for some that are further away
/// than `reach`.
fn distances(triangles: &[[Vec3; 3]], dims: UVec3, reach: f32) -> Vec<f32> {
    let last = (dims - 1).as_vec3();
    let mut nearest = vec![NONE; dims.element_product() as usize];
    let mut distance = vec![f32::INFINITY; nearest.len()];
    for (t, triangle) in triangles.iter().enumerate() {
        if is_flush(triangle, last) {
            continue;
        }
        let [a, b, c] = *triangle;
        let lo = (a.min(b).min(c).floor() - 1.0)
            .clamp(Vec3::ZERO, last)
            .as_uvec3();
        let hi = (a.max(b).max(c).ceil() + 1.0)
            .clamp(Vec3::ZERO, last)
            .as_uvec3();
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let n = UVec3::new(x, y, z);
                    let d = to_triangle(n.as_vec3(), triangle);
                    let i = index(n, dims);
                    if d < distance[i] {
                        (distance[i], nearest[i]) = (d, t as u32);
                    }
                }
            }
        }
    }

    // Each sweep carries the nearest triangles along in one of the eight diagonal directions.
    let strides = [1, dims.x as isize, (dims.x * dims.y) as isize];
    for sweep in 0..8 {
        let forward = [0, 1, 2].map(|axis| (sweep >> axis) & 1 == 0);
        let along = |axis: usize, i: u32| if forward[axis] { i } else { dims[axis] - 1 - i };
        let back = [0, 1, 2].map(|axis| {
            if forward[axis] {
                -strides[axis]
            } else {
                strides[axis]
            }
        });
        for k in 0..dims.z {
            for j in 0..dims.y {
                for i in 0..dims.x {
                    let n = UVec3::new(along(0, i), along(1, j), along(2, k));
                    let at = index(n, dims);
                    let p = n.as_vec3();
                    for (axis, first) in [i == 0, j == 0, k == 0].into_iter().enumerate() {
                        if first {
                            continue;
                        }
                        let beside = at.wrapping_add_signed(back[axis]);
                        let other = nearest[beside];
                        if other == NONE || other == nearest[at] || distance[beside] > reach {
                            continue;
                        }
                        let d = to_triangle(p, &triangles[other as usize]);
                        if d < distance[at] {
                            (distance[at], nearest[at]) = (d, other);
                        }
                    }
                }
            }
        }
    }
    distance
}

/// Which nodes are inside, and the share of the lines that found a gap in the mesh.
fn find_inside(triangles: &[[Vec3; 3]], dims: UVec3) -> (Vec<bool>, f32) {
    let last = (dims - 1).to_array().map(f64::from);
    // Lines through corners and along faces would be hard to judge, so they go just beside the nodes.
    // At the sides of the box that has to be inwards.
    let beside = |axis: usize, i: u32| {
        let off = [2.3e-3, 3.1e-3, 1.7e-3][axis];
        (f64::from(i) + off).min(last[axis] - off)
    };
    let mut votes = vec![0_i8; dims.element_product() as usize];
    let (mut lines, mut open) = (0_u32, 0_u32);
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        // How many more faces are entered than left between one node and the next. There is one more
        // place at the end of each line.
        let length = dims[axis] as usize + 1;
        let mut passed = vec![0_i32; length * (dims[u] * dims[v]) as usize];
        for t in triangles {
            let [a, b, c] = t.map(|p| p.to_array().map(f64::from));
            let area = (b[u] - a[u]) * (c[v] - a[v]) - (b[v] - a[v]) * (c[u] - a[u]);
            if area == 0.0 {
                continue;
            }
            let range = |w: usize| {
                let lo = a[w].min(b[w]).min(c[w]).floor().max(1.0) as u32 - 1;
                (
                    lo,
                    (a[w].max(b[w]).max(c[w]).ceil().max(0.0) as u32).min(dims[w] - 1),
                )
            };
            let ((u0, u1), (v0, v1)) = (range(u), range(v));
            for j in v0..=v1 {
                for i in u0..=u1 {
                    let (x, y) = (beside(u, i), beside(v, j));
                    let side = |p: [f64; 3], q: [f64; 3]| {
                        ((q[u] - p[u]) * (y - p[v]) - (q[v] - p[v]) * (x - p[u])) / area
                    };
                    let (wa, wb, wc) = (side(b, c), side(c, a), side(a, b));
                    if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                        continue;
                    }
                    let at = wa * a[axis] + wb * b[axis] + wc * c[axis];
                    // The first node past it.
                    let mut next = at.ceil().clamp(0.0, last[axis]) as u32;
                    while next > 0 && beside(axis, next - 1) >= at {
                        next -= 1;
                    }
                    while next < dims[axis] && beside(axis, next) < at {
                        next += 1;
                    }
                    let line = (i + dims[u] * j) as usize * length;
                    // The normal of a face that is entered points back at where the line came from.
                    passed[line + next as usize] += if area < 0.0 { 1 } else { -1 };
                }
            }
        }
        for (line, passed) in passed.chunks_exact(length).enumerate() {
            let total: i32 = passed.iter().sum();
            lines += 1;
            open += u32::from(total != 0);
            // Lines that go in as often as out know best.
            let say = if total == 0 { 4 } else { 1 };
            let (i, j) = (line as u32 % dims[u], line as u32 / dims[u]);
            let mut depth = 0;
            for (n, step) in (0..dims[axis]).zip(passed) {
                depth += step;
                let is_inside = depth != 0 && (total == 0 || depth != total);
                let mut node = UVec3::ZERO;
                (node[axis], node[u], node[v]) = (n, i, j);
                votes[index(node, dims)] += if is_inside { say } else { -say };
            }
        }
    }
    let inside = votes.into_iter().map(|vote| vote > 0).collect();
    (inside, open as f32 / lines as f32)
}

/// Where a gap in the mesh was closed, there is a surface that no triangle is near. This makes the
/// distances around it fit. In cells, as all the above.
fn close_gaps(grid: &mut [f32], dims: UVec3) {
    let strides = [1, dims.x as usize, (dims.x * dims.y) as usize];
    let place = |i: usize| {
        let i = i as u32;
        UVec3::new(i % dims.x, i / dims.x % dims.y, i / (dims.x * dims.y))
    };
    let mut found = false;
    for i in 0..grid.len() {
        let n = place(i);
        for (axis, stride) in strides.into_iter().enumerate() {
            if n[axis] + 1 == dims[axis] {
                continue;
            }
            let [a, b] = [grid[i], grid[i + stride]];
            // Distances on both sides of a real surface never add up to more than the way between.
            if (a > 0.0) != (b > 0.0) && a.abs() + b.abs() > 1.01 {
                found = true;
                grid[i] = a.abs().min(0.5).copysign(a);
                grid[i + stride] = b.abs().min(0.5).copysign(b);
            }
        }
    }
    if !found {
        return;
    }
    let mut lower = |i: usize, other: usize| {
        let most = grid[other].abs() + 1.0;
        if grid[i].abs() > most {
            grid[i] = most.copysign(grid[i]);
        }
    };
    let count = dims.element_product() as usize;
    for i in 0..count {
        let n = place(i);
        for axis in (0..3).filter(|&axis| n[axis] > 0) {
            lower(i, i - strides[axis]);
        }
    }
    for i in (0..count).rev() {
        let n = place(i);
        for axis in (0..3).filter(|&axis| n[axis] + 1 < dims[axis]) {
            lower(i, i + strides[axis]);
        }
    }
}

/// Distance from a point to a triangle. From "Real-Time Collision Detection" by Christer Ericson.
fn to_triangle(p: Vec3, &[a, b, c]: &[Vec3; 3]) -> f32 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return ap.length();
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return bp.length();
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 && d1 > d3 {
        return p.distance(a + ab * (d1 / (d1 - d3)));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return cp.length();
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 && d2 > d6 {
        return p.distance(a + ac * (d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 >= d3 && d5 >= d6 && d4 - d3 + d5 - d6 > 0.0 {
        return p.distance(b + (c - b) * ((d4 - d3) / (d4 - d3 + d5 - d6)));
    }
    let sum = va + vb + vc;
    if sum <= 0.0 {
        // It has no area, and is nowhere nearer than its corners.
        return ap.length().min(bp.length()).min(cp.length());
    }
    p.distance(a + ab * (vb / sum) + ac * (vc / sum))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::solid::tests::box_triangles;
    use std::f32::consts::{PI, TAU};

    /// A torus around the y axis.
    pub fn ring(radius: f32, tube: f32) -> Vec<[Vec3; 3]> {
        const N: usize = 64;
        let at = |i: usize, j: usize| {
            let (a, b) = (i as f32 / N as f32 * TAU, j as f32 / N as f32 * TAU);
            let out = radius + tube * crate::maths::cos(b);
            Vec3::new(
                out * crate::maths::cos(a),
                tube * crate::maths::sin(b),
                out * crate::maths::sin(a),
            )
        };
        let quads = (0..N).flat_map(|i| (0..N).map(move |j| (i, j)));
        quads
            .flat_map(|(i, j)| {
                let [a, b, c, d] = [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)];
                [[a, b, c], [a, c, d]]
            })
            .collect()
    }

    fn solid(triangles: &[[Vec3; 3]], cell: f32) -> Solidified {
        solidify(triangles, Vec3::ZERO, Quat::IDENTITY, cell).unwrap_or_else(|e| panic!("{e}"))
    }

    fn mass(made: &Solidified) -> f32 {
        let mut piece = (*made.piece).clone();
        piece.recentre();
        piece.mass
    }

    #[test]
    fn a_ring_gets_the_right_distances_everywhere() {
        let made = solid(&ring(6.0, 2.0), 0.25);
        assert!(!made.has_gaps);
        assert!((mass(&made) / (2.0 * PI * PI * 6.0 * 4.0) - 1.0).abs() < 0.03);
        let middle = made.shape.centre;
        for p in made.piece.node_positions() {
            let q = p + middle;
            let to_ring = Vec3::new(q.x, 0.0, q.z).length() - 6.0;
            let exact = (crate::maths::hypot(to_ring, q.y) - 2.0).clamp(-BAND, BAND);
            let d = made.piece.distance(p);
            // Sweeping is a little less exact far from the surface.
            let off = if exact.abs() < 0.5 { 0.03 } else { 0.05 };
            assert!((d - exact).abs() < off, "{q}: {d}, not {exact}");
        }
    }

    #[test]
    fn models_lie_on_the_surface_and_face_outwards() {
        let ring = ring(3.0, 1.0);
        let turned_in = ring.iter().map(|&[a, b, c]| [a, c, b]).collect::<Vec<_>>();
        for triangles in [ring, turned_in] {
            let normal = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).normalize();
            let normals = triangles.iter().flat_map(|t| [normal(t); 3]).collect();
            let made =
                Copies::default().solidify(triangles, normals, Vec3::X, Quat::IDENTITY, 0.25);
            let piece = made.unwrap_or_else(|e| panic!("{e}")).piece;
            let model = piece.model().unwrap();
            let corners = model.positions.chunks_exact(3);
            for (t, n) in corners.zip(model.normals.chunks_exact(3)) {
                let middle = (t[0] + t[1] + t[2]) / 3.0;
                let d = piece.distance(middle);
                assert!(d.abs() < 0.05, "{d} at {middle}");
                let d = piece.distance(middle + n[0] * 0.3);
                // Beyond the box, only the distance to that counts.
                assert!(d > 0.1, "{d} above {middle}");
                assert!(normal(&[t[0], t[1], t[2]]).dot(n[0]) > 0.99);
            }
        }
    }

    #[test]
    fn a_box_on_the_grid_stays_exact() {
        let made = solid(&box_triangles(Vec3::ONE, Vec3::new(3.0, 5.0, 2.0)), 0.5);
        assert_eq!(made.shape.size, Vec3::new(2.0, 4.0, 1.0));
        assert!(made.shape.centre.distance(Vec3::new(2.0, 3.0, 1.5)) < 1e-5);
        assert!(made.piece.is_whole());
    }

    #[test]
    fn gaps_overlaps_and_wrong_normals_are_mended() {
        let whole = mass(&solid(&ring(6.0, 2.0), 0.25));
        let near = |triangles: &[[Vec3; 3]], gaps: bool| {
            let made = solid(triangles, 0.25);
            assert!((mass(&made) / whole - 1.0).abs() < 0.03, "{}", mass(&made));
            assert_eq!(made.has_gaps, gaps);
        };
        let mut torn = ring(6.0, 2.0);
        torn.drain(1000..1012);
        near(&torn, false);
        let inside_out: Vec<_> = ring(6.0, 2.0).iter().map(|&[a, b, c]| [a, c, b]).collect();
        near(&inside_out, false);
        let mut twice = ring(6.0, 2.0);
        twice.extend(box_triangles(
            Vec3::new(5.0, -1.0, -1.0),
            Vec3::new(7.0, 1.0, 1.0),
        ));
        near(&twice, false);
    }

    #[test]
    fn nodes_follow_the_objects_own_grid() {
        let turn = Quat::from_rotation_y(0.7);
        let origin = Vec3::new(3.3, 1.7, -8.1);
        let placed: Vec<_> = box_triangles(Vec3::splat(-1.0), Vec3::splat(1.5))
            .iter()
            .map(|t| t.map(|p| origin + turn * p))
            .collect();
        let made = solidify(&placed, origin, turn, 0.5).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(made.shape.size, Vec3::splat(2.5));
        assert!(made.piece.is_whole());
    }

    #[test]
    fn what_is_too_thin_is_refused() {
        let sheet = box_triangles(Vec3::new(0.0, 0.1, 0.0), Vec3::new(4.0, 0.15, 4.0));
        assert!(solidify(&sheet, Vec3::ZERO, Quat::IDENTITY, 0.5).is_err());
    }
}
