//! Carrying speeds from the particles to the grid and back.

use super::Flip;
use bevy::math::{UVec3, Vec3};

/// The speed of the water across the face between two cells.
#[derive(Clone, Copy, Default)]
pub struct Face {
    pub speed: f32,
    /// What the particles alone made of it, before there was any pressure.
    before: f32,
    /// How many particles counted. A face without any knows nothing.
    weight: f32,
}

/// The 8 points around `p` on a grid with one point per cell, and how much each counts.
pub fn corners(p: Vec3, dims: UVec3) -> [(usize, f32); 8] {
    let base = p.floor();
    let f = p - base;
    let n = base.as_uvec3();
    let start = (n.x + dims.x * (n.z + dims.z * n.y)) as usize;
    let (row, layer) = (dims.x as usize, (dims.x * dims.z) as usize);
    let g = 1.0 - f;
    [
        (start, g.x * g.y * g.z),
        (start + 1, f.x * g.y * g.z),
        (start + row, g.x * g.y * f.z),
        (start + row + 1, f.x * g.y * f.z),
        (start + layer, g.x * f.y * g.z),
        (start + layer + 1, f.x * f.y * g.z),
        (start + layer + row, g.x * f.y * f.z),
        (start + layer + row + 1, f.x * f.y * f.z),
    ]
}

/// Where a particle is among the faces across an axis. Those lie in the middle of a cell along the
/// other two axes, and on its edge along this one.
fn among_faces(p: Vec3, axis: usize) -> Vec3 {
    let mut p = p - 0.5;
    p[axis] += 0.5;
    p
}

/// The speed at a point, and how much the pressure changed that. `None` if no face knows.
pub fn read(faces: &[Face], p: Vec3, axis: usize, dims: UVec3) -> Option<(f32, f32)> {
    let (mut speed, mut change, mut sum) = (0.0, 0.0, 0.0);
    for (i, weight) in corners(among_faces(p, axis), dims) {
        let face = &faces[i];
        if face.weight > 0.0 {
            speed += weight * face.speed;
            change += weight * (face.speed - face.before);
            sum += weight;
        }
    }
    (sum > 1e-4).then(|| (speed / sum, change / sum))
}

impl Flip {
    /// Averages the speeds of the particles around each face.
    pub(super) fn to_grid(&mut self) {
        for (axis, faces) in self.faces.iter_mut().enumerate() {
            for row in self.busy.iter() {
                faces[row].fill(Face::default());
            }
            for (&p, velocity) in self.positions.iter().zip(&self.velocities) {
                for (i, weight) in corners(among_faces(p, axis), self.dims) {
                    faces[i].speed += weight * velocity[axis];
                    faces[i].weight += weight;
                }
            }
            for row in self.busy.iter() {
                for face in faces[row].iter_mut().filter(|face| face.weight > 0.0) {
                    face.speed /= face.weight;
                    face.before = face.speed;
                }
            }
        }
    }
}
