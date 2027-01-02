//! What a net looks like: smooth, round threads, with a small knot wherever they are bound together or end.

use super::Strings;
use crate::maths;
use glam::Vec3;
use std::f32::consts::{PI, TAU};

/// Corners around a thread, and how many straight bits make the curve of a section.
const SIDES: usize = 8;
const BITS: usize = 2;
/// How much thicker than its thread a knot is.
const KNOT: f32 = 1.5;
/// Rings of corners from one end of a knot to the other.
const RINGS: usize = 4;
/// Whoever walks bumps into threads as if they were at least this thick, in metres.
const BUMPS: f32 = 0.08;

/// A mesh to draw, with triangles that are anticlockwise as seen from outside.
#[derive(Default)]
pub struct StringMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl StringMesh {
    /// Joins each two rings next to each other, which are the last ones that were added.
    fn join_rings(&mut self, rings: usize) {
        let first = self.positions.len() - rings * SIDES;
        for ring in 0..rings - 1 {
            for side in 0..SIDES {
                let next = (side + 1) % SIDES;
                let corner = |ring: usize, side: usize| (first + ring * SIDES + side) as u32;
                let (a, b) = (corner(ring, side), corner(ring, next));
                let (c, d) = (corner(ring + 1, next), corner(ring + 1, side));
                self.indices.extend([a, b, c, a, c, d]);
            }
        }
    }

    fn add_ring(&mut self, middle: Vec3, axes: (Vec3, Vec3), radius: f32) {
        for side in 0..SIDES {
            let (sin, cos) = maths::sin_cos(side as f32 / SIDES as f32 * TAU);
            let out = axes.0 * cos + axes.1 * sin;
            self.positions.push((middle + out * radius).to_array());
            self.normals.push(out.to_array());
        }
    }

    fn add_knot(&mut self, middle: Vec3, radius: f32) {
        for ring in 0..=RINGS {
            let (sin, cos) = maths::sin_cos(ring as f32 / RINGS as f32 * PI);
            for side in 0..SIDES {
                let (z, x) = maths::sin_cos(side as f32 / SIDES as f32 * TAU);
                let out = Vec3::new(x * sin, -cos, -z * sin);
                self.positions.push((middle + out * radius).to_array());
                self.normals.push(out.to_array());
            }
        }
        self.join_rings(RINGS + 1);
    }
}

impl Strings {
    /// The mesh to draw, where it is now.
    pub fn mesh(&self) -> StringMesh {
        let mut mesh = StringMesh::default();
        // The thread goes on through a point that only two sections share, so it bends smoothly there.
        let mut others: Vec<[u32; 2]> = vec![[u32::MAX; 2]; self.nodes.len()];
        let mut counts = vec![0_usize; self.nodes.len()];
        let mut radii = vec![0.0_f32; self.nodes.len()];
        for section in &self.sections {
            let [a, b] = section.ends;
            for (n, other) in [(a, b), (b, a)] {
                let n = n as usize;
                if counts[n] < 2 {
                    others[n][counts[n]] = other;
                }
                counts[n] += 1;
                radii[n] = radii[n].max(section.radius);
            }
        }
        let at = |n: u32| self.nodes[n as usize].at;
        for section in &self.sections {
            let [a, b] = section.ends;
            let (from, to) = (at(a), at(b));
            let along = to - from;
            let length = along.length();
            let Some(dir) = along.try_normalize() else {
                continue;
            };
            let bend = |n: u32| {
                let [one, other] = others[n as usize];
                if counts[n as usize] != 2 {
                    return dir;
                }
                let way = (at(other) - at(one)).normalize_or(dir);
                let way = if way.dot(dir) < 0.0 { -way } else { way };
                // A sharp corner stays one.
                if way.dot(dir) < 0.5 { dir } else { way }
            };
            let (starts, ends) = (bend(a), bend(b));
            let mut across = dir.any_orthonormal_vector();
            for bit in 0..=BITS {
                let t = bit as f32 / BITS as f32;
                let (t2, t3) = (t * t, t * t * t);
                let p = from * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + starts * (length * (t3 - 2.0 * t2 + t))
                    + to * (3.0 * t2 - 2.0 * t3)
                    + ends * (length * (t3 - t2));
                let way = starts * (1.0 - t) * (1.0 - 3.0 * t)
                    + dir * 6.0 * (t - t2)
                    + ends * t * (3.0 * t - 2.0);
                let way = way.normalize_or(dir);
                across = across.reject_from_normalized(way).normalize_or_zero();
                mesh.add_ring(p, (across, way.cross(across)), section.radius);
            }
            mesh.join_rings(BITS + 1);
        }
        for (n, node) in self.nodes.iter().enumerate() {
            let radius = match counts[n] {
                0 | 2 => continue,
                1 if node.held.is_none() => radii[n],
                _ => radii[n] * KNOT,
            };
            mesh.add_knot(node.at, radius);
        }
        mesh
    }

    /// The threads near somebody who walks, as a coarse shape to bump into.
    pub(crate) fn hull(&self) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        let (mut corners, mut triangles) = (Vec::new(), Vec::new());
        for &n in &self.reached {
            let Some(section) = self.sections.get(n as usize) else {
                continue;
            };
            let [a, b] = self.places(section);
            let Some(way) = (b - a).try_normalize() else {
                continue;
            };
            let radius = section.radius.max(BUMPS * 0.5);
            let (x, y) = way.any_orthonormal_pair();
            let first = corners.len() as u32;
            for end in [a, b] {
                corners.extend([x, y, -x, -y].map(|out| end + out * radius));
            }
            for side in 0..4 {
                let next = (side + 1) % 4;
                let (a, b) = (first + side, first + next);
                triangles.extend([[a, b, b + 4], [a, b + 4, a + 4]]);
            }
        }
        (corners, triangles)
    }
}
