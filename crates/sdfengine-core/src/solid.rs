//! Indestructible colliders that never move: any convex mesh, or a flat one such as a ground plane.

use crate::collections::{HashMap, HashSet};
use crate::maths;
use crate::piece::{Bounds, group_bounds};
use glam::{IVec3, Vec3};

/// A flat mesh has no inside, so it is treated as being this thick, in metres, behind its front.
const FLAT_THICKNESS: f32 = 4.0;
/// Something that is this deep in a solid is planted there, and stays. In metres.
pub const PLANTED: f32 = 0.5;
/// Distance between the points along the edges that are tested against carvable pieces.
const POINT_SPACING: f32 = 2.0;

/// The outside of a solid lies on the side the normal points to.
#[derive(Clone)]
struct Plane {
    normal: Vec3,
    offset: f32,
}

impl Plane {
    fn through(point: Vec3, normal: Vec3) -> Self {
        Self {
            normal,
            offset: normal.dot(point),
        }
    }

    fn distance(&self, p: Vec3) -> f32 {
        self.normal.dot(p) - self.offset
    }
}

/// Where a plane cuts through a ball, as a polygon. `far` is how far the middle of the ball is in front of the plane.
pub(crate) fn disc(normal: Vec3, far: f32, centre: Vec3, radius: f32) -> Option<Vec<Vec3>> {
    const CORNERS: u32 = 20;
    let wide = (far.abs() < radius).then(|| (radius * radius - far * far).sqrt())?;
    let middle = centre - normal * far;
    let (a, b) = normal.any_orthonormal_pair();
    // Anticlockwise, seen from the side that the normal points to.
    let b = if a.cross(b).dot(normal) > 0.0 { b } else { -b };
    let corner = |n| {
        let (sin, cos) = maths::sin_cos(n as f32 / CORNERS as f32 * std::f32::consts::TAU);
        middle + (a * cos + b * sin) * wide
    };
    Some((0..CORNERS).map(corner).collect())
}

/// What of a convex polygon is behind a plane, or less than `past` in front of it.
fn cut_off(corners: &[Vec3], plane: &Plane, past: f32) -> Vec<Vec3> {
    let mut left = Vec::with_capacity(corners.len() + 1);
    for (i, &p) in corners.iter().enumerate() {
        let q = corners[(i + 1) % corners.len()];
        let (here, there) = (plane.distance(p) - past, plane.distance(q) - past);
        if here <= 0.0 {
            left.push(p);
        }
        if (here > 0.0) != (there > 0.0) {
            left.push(p.lerp(q, here / (here - there)));
        }
    }
    left
}

/// The space behind a set of planes, in world space.
#[derive(Clone)]
pub struct Solid {
    planes: Vec<Plane>,
    /// Points on the corners and edges, which could poke into the faces of a carvable piece.
    pub points: Vec<Vec3>,
    /// As given by [`group_bounds`].
    pub point_groups: Vec<Bounds>,
    pub min: Vec3,
    pub max: Vec3,
}

impl Solid {
    /// Builds a collider from a mesh whose triangles run anticlockwise seen from outside.
    pub fn from_triangles(triangles: &[[Vec3; 3]]) -> Result<Self, &'static str> {
        // Twice the area, along the normal. Triangles without any area have no normal to use.
        let cross = |[a, b, c]: &[Vec3; 3]| (b - a).cross(c - a);
        let triangles: Vec<_> = triangles
            .iter()
            .copied()
            .filter(|t| cross(t).length() > 1e-8)
            .collect();
        let corners = || triangles.iter().flatten().copied();
        let Some(first) = triangles.first() else {
            return Err("has no faces");
        };
        let (min, max) = corners().fold((first[0], first[0]), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let tolerance = 1e-3 + 1e-5 * (max - min).length();

        let faces = triangles
            .iter()
            .map(|t| Plane::through(t[0], cross(t).normalize()));
        let front = Plane::through(first[0], cross(first).normalize());
        let flat = corners().all(|p| front.distance(p).abs() < tolerance)
            && triangles.iter().all(|t| cross(t).dot(front.normal) > 0.0);

        let mut solid = Self {
            planes: Vec::new(),
            points: Vec::new(),
            point_groups: Vec::new(),
            min,
            max,
        };
        if flat {
            let back = -front.normal * FLAT_THICKNESS;
            solid.min = min.min(min + back);
            solid.max = max.max(max + back);
            solid.add(Plane::through(first[0] + back, -front.normal), tolerance);
            for (a, b) in outline(&triangles, tolerance) {
                let out = (b - a).cross(front.normal).normalize();
                solid.add(Plane::through(a, out), tolerance);
            }
            solid.add(front, tolerance);
        } else {
            let volume: f32 = triangles
                .iter()
                .map(|[a, b, c]| (a - min).dot((b - min).cross(c - min)) / 6.0)
                .sum();
            if volume < 1e-6 {
                return Err("is not closed, or is inside out");
            }
            for face in faces {
                solid.add(face, tolerance);
            }
            // Keeps the solid from going on forever if the mesh has a face missing.
            for axis in Vec3::AXES {
                solid.add(Plane::through(max, axis), tolerance);
                solid.add(Plane::through(min, -axis), tolerance);
            }
            solid.points = points_along_edges(&triangles, tolerance);
            solid.point_groups = group_bounds(&solid.points);
        }
        if corners().any(|p| solid.surface(p).0 > tolerance * 2.0) {
            return Err("has a dent or hole in it, so split it into convex parts");
        }
        Ok(solid)
    }

    /// Adds a plane, unless it is already there because several triangles share a face.
    fn add(&mut self, plane: Plane, tolerance: f32) {
        let known = self.planes.iter().any(|p| {
            p.normal.dot(plane.normal) > 0.99999 && (p.offset - plane.offset).abs() < tolerance
        });
        if !known {
            self.planes.push(plane);
        }
    }

    /// What of its surface is inside of a ball: the corners of each face, anticlockwise seen from outside, and the way
    /// out there. Only faces that don't look away from `out`. They go on for `past` at the edges.
    pub fn faces_in_ball(
        &self,
        centre: Vec3,
        radius: f32,
        out: Vec3,
        past: f32,
    ) -> Vec<(Vec<Vec3>, Vec3)> {
        if (self.min - radius).cmpgt(centre).any() || (self.max + radius).cmplt(centre).any() {
            return Vec::new();
        }
        // Of a flat mesh only the front is really there. It comes last.
        let hidden = match self.points.is_empty() {
            true => self.planes.len().saturating_sub(1),
            false => 0,
        };
        let faces = self.planes.iter().enumerate().skip(hidden);
        let faces = faces.filter_map(|(i, plane)| {
            if plane.normal.dot(out) < -0.1 {
                return None;
            }
            let others = self.planes.iter().enumerate().filter(|(j, _)| *j != i);
            let mut corners = disc(plane.normal, plane.distance(centre), centre, radius)?;
            for (_, other) in others {
                corners = cut_off(&corners, other, past);
            }
            (corners.len() >= 3).then_some((corners, plane.normal))
        });
        faces.collect()
    }

    /// Distance to the surface, negative inside, and the direction of the nearest way out.
    /// Outside, past an edge, the distance is an underestimate.
    pub fn surface(&self, p: Vec3) -> (f32, Vec3) {
        self.planes
            .iter()
            .map(|plane| (plane.distance(p), plane.normal))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((f32::INFINITY, Vec3::Y))
    }

    /// The same, but right past an edge too, for round things that go over one. Only past a corner it is still an
    /// underestimate.
    pub fn round_surface(&self, p: Vec3) -> (f32, Vec3) {
        let mut nearest = self.surface(p);
        if nearest.0 <= 0.0 {
            return nearest;
        }
        // The edge between two planes is the nearest place if the way there leads away from both.
        for (i, one) in self.planes.iter().enumerate() {
            let d1 = one.distance(p);
            if d1 <= 0.0 {
                continue;
            }
            for two in &self.planes[i + 1..] {
                let d2 = two.distance(p);
                let cos = one.normal.dot(two.normal);
                let square = 1.0 - cos * cos;
                if d2 <= 0.0 || square < 1e-4 {
                    continue;
                }
                let (a, b) = ((d1 - cos * d2) / square, (d2 - cos * d1) / square);
                if a <= 0.0 || b <= 0.0 {
                    continue;
                }
                let way = one.normal * a + two.normal * b;
                let distance = way.length();
                if distance > nearest.0 {
                    nearest = (distance, way / distance);
                }
            }
        }
        nearest
    }

    /// How far a ball can fly before it touches this, and the direction the surface faces there.
    pub fn stops_ball(&self, origin: Vec3, dir: Vec3, radius: f32) -> Option<(f32, Vec3)> {
        // Fired from right beside it, a ball shouldn't stop at once. Follow its middle instead.
        let radius = if self.surface(origin).0 < radius {
            0.0
        } else {
            radius
        };
        let (mut enter, mut exit) = ((f32::NEG_INFINITY, Vec3::Y), f32::INFINITY);
        for plane in &self.planes {
            let distance = plane.distance(origin) - radius;
            let speed = plane.normal.dot(dir);
            if speed.abs() < 1e-6 {
                if distance > 0.0 {
                    return None;
                }
            } else if speed < 0.0 {
                if -distance / speed > enter.0 {
                    enter = (-distance / speed, plane.normal);
                }
            } else {
                exit = exit.min(-distance / speed);
            }
        }
        (enter.0 >= 0.0 && enter.0 < exit).then_some(enter)
    }
}

/// Something with a level top and upright sides, such as a platform.
#[derive(Clone, Debug, PartialEq)]
pub struct Slab {
    pub top: f32,
    /// The sides: which way each faces, as x and z, and how far it is from the origin that way. Those that only
    /// touch a corner come last.
    pub sides: Vec<Vec3>,
    /// The distance across, where that is the least, and from the top to the bottom, in metres.
    pub width: f32,
    pub thickness: f32,
}

impl Slab {
    /// Whether a place is above or below it, instead of past one of its sides.
    pub fn spans(&self, p: Vec3) -> bool {
        let mut sides = self.sides.iter();
        sides.all(|side| side.x * p.x + side.y * p.z <= side.z)
    }
}

impl Solid {
    /// What this is as a slab, if it is one.
    pub fn slab(&self) -> Option<Slab> {
        const STRAIGHT: f32 = 1e-3;
        let mut sides = Vec::new();
        for plane in &self.planes {
            let n = plane.normal;
            if n.y.abs() < STRAIGHT {
                sides.push(Vec3::new(n.x, n.z, plane.offset));
            } else if n.y.abs() < 1.0 - STRAIGHT {
                return None;
            }
        }
        let across = |side: &Vec3| {
            // The corner that is the furthest from this side.
            let along = |p: &Vec3| side.x * p.x + side.y * p.z;
            let corners = [self.min.x, self.max.x]
                .into_iter()
                .flat_map(|x| [self.min.z, self.max.z].map(|z| Vec3::new(x, 0.0, z)));
            let opposite = sides
                .iter()
                .find(|o| (o.truncate() + side.truncate()).length() < 0.01);
            opposite.map_or_else(
                || side.z - corners.map(|p| along(&p)).fold(f32::INFINITY, f32::min),
                |opposite| side.z + opposite.z,
            )
        };
        let width = sides.iter().map(across).fold(f32::INFINITY, f32::min);
        (sides.len() >= 3).then_some(Slab {
            top: self.max.y,
            width,
            thickness: self.max.y - self.min.y,
            sides,
        })
    }
}

/// Rounds a point, so that corners shared between triangles compare as equal.
fn key(p: Vec3, tolerance: f32) -> IVec3 {
    (p / tolerance).round().as_ivec3()
}

/// The edges that belong to only one triangle.
fn outline(triangles: &[[Vec3; 3]], tolerance: f32) -> Vec<(Vec3, Vec3)> {
    let mut edges = HashMap::default();
    for [a, b, c] in triangles {
        for (from, to) in [(a, b), (b, c), (c, a)] {
            // The neighbouring triangle has the same edge, running the other way.
            let (start, end) = (key(*from, tolerance), key(*to, tolerance));
            if edges.swap_remove(&(end, start)).is_none() {
                edges.insert((start, end), (*from, *to));
            }
        }
    }
    edges.into_values().collect()
}

fn points_along_edges(triangles: &[[Vec3; 3]], tolerance: f32) -> Vec<Vec3> {
    let mut seen = HashSet::default();
    let mut points = Vec::new();
    for [a, b, c] in triangles {
        for (from, to) in [(a, b), (b, c), (c, a)] {
            let steps = (from.distance(*to) / POINT_SPACING).ceil().max(1.0) as u32;
            for i in 0..=steps {
                let p = from.lerp(*to, i as f32 / steps as f32);
                if seen.insert(key(p, tolerance)) {
                    points.push(p);
                }
            }
        }
    }
    points
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use glam::Quat;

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

    fn unit_box() -> Vec<[Vec3; 3]> {
        box_triangles(Vec3::NEG_ONE, Vec3::ONE)
    }

    #[test]
    fn a_box_has_six_sides_and_stops_balls() {
        let solid = Solid::from_triangles(&unit_box()).unwrap();
        assert_eq!(solid.planes.len(), 6);
        assert_eq!(
            solid.surface(Vec3::new(0.9, 0.0, 0.0)),
            (-0.100000024, Vec3::X)
        );
        let hit = |origin, dir| solid.stops_ball(origin, dir, 0.5);
        assert_eq!(
            hit(Vec3::new(10.0, 0.0, 0.0), Vec3::NEG_X),
            Some((8.5, Vec3::X))
        );
        assert_eq!(hit(Vec3::new(10.0, 2.0, 0.0), Vec3::NEG_X), None);
        assert_eq!(hit(Vec3::new(10.0, 0.0, 0.0), Vec3::X), None);
        // Fired from closer than its radius, but not at the box.
        assert_eq!(hit(Vec3::new(0.0, 1.2, 0.0), Vec3::X), None);
    }

    #[test]
    fn a_flat_mesh_is_solid_behind_its_front_only() {
        let (a, b, c, d) = (
            Vec3::new(-9.0, 0.0, 9.0),
            Vec3::new(9.0, 0.0, 9.0),
            Vec3::new(9.0, 0.0, -9.0),
            Vec3::new(-9.0, 0.0, -9.0),
        );
        let solid = Solid::from_triangles(&[[a, b, c], [a, c, d]]).unwrap();
        assert_eq!(solid.surface(Vec3::Y), (1.0, Vec3::Y));
        assert!(solid.surface(Vec3::NEG_Y).0 < 0.0);
        assert!(solid.surface(Vec3::new(10.0, -1.0, 0.0)).0 > 0.9);
        assert!(solid.surface(Vec3::NEG_Y * 5.0).0 > 0.9);
    }

    #[test]
    fn dented_and_inside_out_meshes_are_refused() {
        let mut two = unit_box();
        two.extend(box_triangles(Vec3::splat(2.0), Vec3::splat(3.0)));
        assert!(Solid::from_triangles(&two).is_err());
        let inside_out: Vec<_> = unit_box().iter().map(|&[a, b, c]| [a, c, b]).collect();
        assert!(Solid::from_triangles(&inside_out).is_err());
        assert!(Solid::from_triangles(&[]).is_err());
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

    #[test]
    fn a_platform_is_a_slab() {
        let slab = |triangles: &[[Vec3; 3]]| Solid::from_triangles(triangles).unwrap().slab();
        let hexagon = slab(&hexagon(20.0, 5.0)).unwrap();
        // The box around it touches two of its corners as well.
        assert_eq!(hexagon.sides.len(), 8);
        assert!((hexagon.width - 34.64).abs() < 0.01 && hexagon.thickness == 5.0);
        assert!(hexagon.top.abs() < 1e-5);
        for (x, z, is_on) in [
            (17.0, 0.0, true),
            (17.5, 0.0, false),
            (0.0, 19.9, true),
            (9.0, 16.0, false),
        ] {
            assert_eq!(hexagon.spans(Vec3::new(x, 3.0, z)), is_on, "{x} {z}");
        }
        let square = slab(&box_triangles(Vec3::ZERO, Vec3::new(9.0, 1.0, 7.0))).unwrap();
        assert_eq!((square.sides.len(), square.width), (4, 7.0));
        let ramp = Quat::from_rotation_x(0.3);
        let tilted: Vec<_> = unit_box().iter().map(|t| t.map(|p| ramp * p)).collect();
        assert_eq!(slab(&tilted), None);
    }

    #[test]
    fn a_ball_goes_around_an_edge() {
        let solid = Solid::from_triangles(&box_triangles(-Vec3::ONE, Vec3::ONE)).unwrap();
        for (at, distance, out) in [
            (Vec3::new(1.3, 1.4, 0.0), 0.5, Vec3::new(0.6, 0.8, 0.0)),
            (Vec3::new(1.3, 0.9, 0.0), 0.3, Vec3::X),
            (Vec3::new(0.8, 0.9, 0.0), -0.1, Vec3::Y),
        ] {
            let (d, n) = solid.round_surface(at);
            assert!(
                (d - distance).abs() < 1e-5 && n.distance(out) < 1e-5,
                "{at}: {d} {n}"
            );
        }
    }
}
