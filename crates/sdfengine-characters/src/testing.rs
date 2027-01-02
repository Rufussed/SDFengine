//! What several tests need. The engine has the same for its own.

use glam::Vec3;
use sdfengine_core::maths;
use sdfengine_core::water_surface::Surface;

/// The twelve triangles of a box.
pub fn box_triangles(min: Vec3, max: Vec3) -> Vec<[Vec3; 3]> {
    let mut triangles = Vec::new();
    for axis in 0..3 {
        for (side, flip) in [(min, true), (max, false)] {
            let corner = |u: bool, v: bool| {
                let mut p = side;
                let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
                p[i] = if u { max[i] } else { min[i] };
                p[j] = if v { max[j] } else { min[j] };
                p
            };
            let quad = [
                corner(false, false),
                corner(true, false),
                corner(true, true),
                corner(false, true),
            ];
            for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
                let (b, c) = if flip { (c, b) } else { (b, c) };
                triangles.push([quad[a], quad[b], quad[c]]);
            }
        }
    }
    triangles
}

/// A hexagon with its corners this far from the middle, two of them on the z axis.
pub fn hexagon(radius: f32, thickness: f32) -> Vec<[Vec3; 3]> {
    let corner = |n: usize, y: f32| {
        let angle = n as f32 * std::f32::consts::FRAC_PI_3;
        Vec3::new(maths::sin(angle) * radius, y, maths::cos(angle) * radius)
    };
    let mut triangles = Vec::new();
    for n in 0..6 {
        let [a, b] = [corner(n, 0.0), corner(n + 1, 0.0)];
        let [c, d] = [corner(n, -thickness), corner(n + 1, -thickness)];
        triangles.push([Vec3::ZERO, a, b]);
        triangles.push([Vec3::NEG_Y * thickness, d, c]);
        triangles.extend([[a, c, d], [a, d, b]]);
    }
    triangles
}

/// Triangles have to face the way their normals point, or they would be invisible. The odd one
/// may be folded over where thin streams meet.
pub fn check(surfaces: &[Surface]) -> usize {
    let (mut count, mut wrong) = (0, 0);
    for surface in surfaces {
        let corners = surface.positions.chunks_exact(3);
        for (corners, normals) in corners.zip(surface.normals.chunks_exact(3)) {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(corners[k]));
            let facing = (b - a).cross(c - a);
            let normal: Vec3 = normals.iter().map(|n| Vec3::from(*n)).sum();
            wrong += usize::from(facing.dot(normal) < -1e-4);
            count += 1;
        }
    }
    assert!(wrong * 50 <= count, "{wrong} of {count}");
    count
}
