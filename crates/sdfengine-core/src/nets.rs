//! Turns distances to a surface, on a grid of nodes, into a mesh of that surface.
//!
//! The method is known as surface nets, as for the water: every group of 2 x 2 x 2 nodes that the surface passes
//! through gets one vertex, in the middle of the spots where it crosses the lines between them.

use glam::{UVec3, Vec3};

/// A mesh. Every three indices make a triangle, which is seen from outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Net {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl Net {
    /// Adds a square of two triangles that all face the same way, with its corners anticlockwise.
    pub fn add_square(&mut self, corners: [Vec3; 4], normal: Vec3) {
        let first = self.positions.len() as u32;
        self.positions.extend(corners.map(|p| p.to_array()));
        self.normals.extend([normal.to_array(); 4]);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|n| first + n));
    }
}

/// Builds the surface where the distances are zero. They are negative inside.
///
/// `first` is the place of the first of `dims` nodes, which are `cell` apart. The nodes at the faces of the grid only
/// help: the mesh covers the box from half a cell inside the first node to half a cell inside the last one. So two
/// grids that share their last two layers of nodes make meshes that fit together.
pub fn build(dims: UVec3, first: Vec3, cell: f32, distance: impl Fn(UVec3) -> f32) -> Net {
    let place = |n: UVec3| (n.y + dims.y * (n.x + dims.x * n.z)) as usize;
    let mut distances = Vec::with_capacity(dims.element_product() as usize);
    for (z, x) in (0..dims.z).flat_map(|z| (0..dims.x).map(move |x| (z, x))) {
        distances.extend((0..dims.y).map(|y| distance(UVec3::new(x, y, z))));
    }
    let mut net = Net::default();
    // The number of the vertex between the 8 nodes from this one up, once it is known.
    let mut known = vec![u32::MAX; distances.len()];
    let axes = [UVec3::X, UVec3::Y, UVec3::Z];
    let inner = |size: u32| 1..size.saturating_sub(1);
    for (z, x) in inner(dims.z).flat_map(|z| inner(dims.x).map(move |x| (z, x))) {
        for y in inner(dims.y) {
            let n = UVec3::new(x, y, z);
            let inside = distances[place(n)] < 0.0;
            for axis in 0..3 {
                if inside == (distances[place(n + axes[axis])] < 0.0) {
                    continue;
                }
                // The four vertices around the line between the two nodes, anticlockwise as seen from the far
                // end of the axis.
                let (u, v) = (axes[(axis + 1) % 3], axes[(axis + 2) % 3]);
                let around = [n - u - v, n - v, n, n - u].map(|n| {
                    let number = &mut known[place(n)];
                    if *number == u32::MAX {
                        *number = net.positions.len() as u32;
                        let corners = std::array::from_fn(|k| distances[place(n + corner(k))]);
                        let (at, normal) = vertex(&corners);
                        let at = first + (n.as_vec3() + at) * cell;
                        net.positions.push(at.to_array());
                        net.normals.push(normal.to_array());
                    }
                    *number
                });
                let order = if inside {
                    [0, 1, 2, 0, 2, 3]
                } else {
                    [0, 2, 1, 0, 3, 2]
                };
                net.indices.extend(order.map(|k| around[k]));
            }
        }
    }
    net
}

fn corner(k: usize) -> UVec3 {
    let k = k as u32;
    UVec3::new(k & 1, k >> 1 & 1, k >> 2 & 1)
}

/// Where the surface passes between 8 nodes, in cells from the first of them, and the way out of it there.
fn vertex(distances: &[f32; 8]) -> (Vec3, Vec3) {
    let (mut sum, mut count, mut slope) = (Vec3::ZERO, 0.0, Vec3::ZERO);
    for axis in 0..3 {
        for k in (0..8).filter(|k| k >> axis & 1 == 0) {
            let (a, b) = (distances[k], distances[k | 1 << axis]);
            slope[axis] += b - a;
            if (a < 0.0) != (b < 0.0) {
                let mut p = corner(k).as_vec3();
                p[axis] = a / (a - b);
                sum += p;
                count += 1.0;
            }
        }
    }
    (sum / f32::max(count, 1.0), slope.normalize_or(Vec3::Y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ball_is_round_closed_and_seen_from_outside() {
        let cell = 0.1;
        let first = Vec3::splat(-1.3);
        let net = build(UVec3::splat(27), first, cell, |n| {
            (first + n.as_vec3() * cell).length() - 1.0
        });
        for (at, normal) in net.positions.iter().zip(&net.normals) {
            let (at, normal) = (Vec3::from(*at), Vec3::from(*normal));
            assert!((at.length() - 1.0).abs() < 0.01, "{at}");
            assert!(at.normalize().dot(normal) > 0.99);
        }
        let mut volume = 0.0;
        for t in net.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(net.positions[t[k] as usize]));
            volume += a.dot(b.cross(c)) / 6.0;
        }
        // Only a closed mesh with all triangles the right way around has the volume of the ball.
        let ball = 4.0 / 3.0 * std::f32::consts::PI;
        assert!((volume / ball - 1.0).abs() < 0.02, "{volume}");
    }
}
