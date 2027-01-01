//! The soot that fireballs leave on what can't be carved or moved. Carvable things have it in their grid, see `fire.rs`.

use crate::solid::{Solid, disc};
use glam::Vec3;
use std::collections::VecDeque;

/// With more than this many marks, the oldest goes.
const MOST: usize = 160;
/// How far in front of the surface they are, in metres, so that they don't flicker.
const LIFT: f32 = 0.004;

/// A mark, as triangles that lie on the surfaces around a hit.
struct Mark {
    corners: Vec<Corner>,
}

/// A corner of a triangle.
#[derive(Clone, Copy, Debug)]
pub struct Corner {
    pub position: Vec3,
    pub normal: Vec3,
    /// Where it is, seen from the middle of its mark, as a share of the mark's radius.
    pub place: Vec3,
}

/// All marks in a world.
#[derive(Default)]
pub struct Soot {
    marks: VecDeque<Mark>,
    /// Goes up with every new one.
    pub version: u32,
}

impl Soot {
    /// Leaves a mark wherever something solid is in a ball around a point. `out` is the way out of what was hit.
    pub(crate) fn add(&mut self, at: Vec3, out: Vec3, radius: f32, solids: &[Solid], ground: bool) {
        let faces = solids
            .iter()
            .flat_map(|s| s.faces_in_ball(at, radius, out, LIFT));
        let floor = ground.then(|| disc(Vec3::Y, at.y, at, radius)).flatten();
        let faces = faces.chain(floor.map(|corners| (corners, Vec3::Y)));
        let mut corners = Vec::new();
        for (polygon, normal) in faces {
            let corner = |p: Vec3| Corner {
                position: p + normal * LIFT,
                normal,
                place: (p - at) / radius,
            };
            for pair in polygon[1..].windows(2) {
                corners.extend([polygon[0], pair[0], pair[1]].map(corner));
            }
        }
        if corners.is_empty() {
            return;
        }
        if self.marks.len() == MOST {
            self.marks.pop_front();
        }
        self.marks.push_back(Mark { corners });
        self.version += 1;
    }

    /// Every three make a triangle.
    pub fn corners(&self) -> impl Iterator<Item = Corner> + '_ {
        self.marks
            .iter()
            .flat_map(|mark| mark.corners.iter().copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from -1 to 1.
    fn cube() -> Solid {
        let mut triangles = Vec::new();
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = side;
                let (a, b) = n.any_orthonormal_pair();
                let b = if a.cross(b).dot(n) > 0.0 { b } else { -b };
                let [p, q, r, s] = [-a - b, a - b, a + b, b - a].map(|p| p + n);
                triangles.extend([[p, q, r], [p, r, s]]);
            }
        }
        Solid::from_triangles(&triangles).unwrap()
    }

    fn area(soot: &Soot, normal: Vec3) -> f32 {
        let corners: Vec<Corner> = soot.corners().collect();
        let triangles = corners.chunks(3).filter(|t| t[0].normal.dot(normal) > 0.9);
        triangles
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|c| c.position);
                let across = (b - a).cross(c - a);
                assert!(across.dot(normal) > -1e-6, "inside out");
                across.length() / 2.0
            })
            .sum()
    }

    #[test]
    fn a_mark_is_round_and_goes_around_an_edge() {
        let solids = [cube()];
        let mut soot = Soot::default();
        soot.add(Vec3::Y, Vec3::Y, 0.5, &solids, false);
        let all = std::f32::consts::PI * 0.25;
        assert!((area(&soot, Vec3::Y) / all - 1.0).abs() < 0.03);
        assert_eq!(area(&soot, Vec3::X), 0.0);

        let mut soot = Soot::default();
        soot.add(Vec3::new(1.0, 0.9, 0.0), Vec3::X, 0.5, &solids, false);
        let (side, top) = (area(&soot, Vec3::X), area(&soot, Vec3::Y));
        assert!(
            side < 0.7 * all && side > 0.5 * all && top > 0.3 * all,
            "{side} {top}"
        );
        assert!(soot.corners().all(|c| c.place.length() < 1.01));
        assert!(
            soot.corners()
                .all(|c| c.position.abs().max_element() < 1.0 + 2.0 * LIFT)
        );
    }

    #[test]
    fn there_is_a_limit() {
        let mut soot = Soot::default();
        soot.add(Vec3::Y * 3.0, Vec3::Y, 0.5, &[cube()], true);
        assert_eq!((soot.version, soot.corners().count()), (0, 0));
        for _ in 0..MOST + 5 {
            soot.add(Vec3::ZERO, Vec3::Y, 0.5, &[], true);
        }
        assert_eq!((soot.marks.len(), soot.version as usize), (MOST, MOST + 5));
    }
}
