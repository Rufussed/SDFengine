//! What shape a cut gets. That is up to the substance, as described in `substance.rs`, unless the object asks
//! for another. Jagged cuts are those of glass. Chiselled ones have flat sides that meet in edges, as if
//! somebody had knocked off big flakes.
//!
//! The same rules hold as for the substances: a hole only ever gets wider than what made it, and no distance is
//! longer than the way to the cut really is.

use crate::{
    substance::{MAX_ROUGHNESS, SAFETY, Substance, random, scale_of, zigzag},
    surface_style::SurfaceStyle,
};
use glam::{IVec3, Vec2, Vec3};
use std::f32::consts::TAU;

/// How many flat sides go around a hole.
const SIDES: i32 = 7;
/// How far the directions of those stray from being evenly spread, as a share of the angle between two.
const UNEVEN: f32 = 0.15;
/// The sides of a big hole lean in and out by this much along its way, in metres, and take this long for it.
const LEAN: f32 = 0.5;
const LEAN_LENGTH: f32 = 3.6;
/// Size of the triangles that a crack is made of, and how far their corners are from its plane, in metres.
const FLAKE: f32 = 2.4;
const FLAKE_HEIGHT: f32 = 0.55;

/// How holes and cracks in one object come out.
#[derive(Clone, Copy)]
pub struct CutShape {
    /// The one that it breaks like, which can be another than what it is made of.
    substance: Substance,
    chiselled: bool,
}

impl CutShape {
    pub fn of(substance: Substance, style: SurfaceStyle) -> Self {
        let substance = match style {
            SurfaceStyle::Jagged => Substance::Glass,
            _ => substance,
        };
        Self {
            substance,
            chiselled: style == SurfaceStyle::Chiselled,
        }
    }

    /// See [`Substance::roughness`].
    pub fn roughness(self, radius: f32, cell: f32) -> f32 {
        if self.chiselled {
            // Small holes stay round here as well, as the grid can't show their sides.
            MAX_ROUGHNESS * scale_of(radius) * (radius / (6.0 * cell)).min(1.0)
        } else {
            self.substance.roughness(radius, cell)
        }
    }

    /// See [`Substance::roughen_hole`].
    pub fn roughen_hole(
        self,
        hole: f32,
        p: Vec3,
        centre: Vec3,
        axis: Vec3,
        radius: f32,
        cell: f32,
    ) -> f32 {
        if !self.chiselled {
            return (self.substance).roughen_hole(hole, p, centre, axis, radius, cell);
        }
        let from = p - centre;
        let (across, along) = axis.any_orthonormal_pair();
        let scale = scale_of(radius);
        let lean = Lean {
            depth: p.dot(axis) / (LEAN_LENGTH * scale),
            by: LEAN * scale,
        };
        let from = Vec2::new(from.dot(across), from.dot(along));
        let flat = to_sides(from, radius, seed(centre, axis, scale), Some(lean));
        // Leaning sides are a little further apart than they are high.
        let slope = 2.0 * LEAN / LEAN_LENGTH;
        flat.max(hole - self.roughness(radius, cell)) / (1.0 + slope * slope).sqrt()
    }

    /// See [`Substance::least_to_hole`].
    pub fn least_to_hole(self, hole: f32, radius: f32, cell: f32) -> f32 {
        let least = hole - self.roughness(radius, cell);
        least.min(least * SAFETY)
    }

    /// See [`Substance::roughen_crack`].
    pub fn roughen_crack(
        self,
        distance: f32,
        p: Vec3,
        across: Vec3,
        along: Vec3,
        scale: f32,
    ) -> f32 {
        if !self.chiselled {
            return (self.substance).roughen_crack(distance, p, across, along, scale);
        }
        let at = Vec2::new(p.dot(across), p.dot(along)) / (FLAKE * scale);
        (distance + FLAKE_HEIGHT * scale * flakes(at)) * SAFETY
    }

    /// Bends the distance to a round crack, `radial`, that goes along `axis` around `centre` at this `radius`.
    /// It is the same all along the axis. `scale` is as for cracks.
    pub fn roughen_ring(
        self,
        radial: f32,
        p: Vec3,
        centre: Vec3,
        axis: Vec3,
        radius: f32,
        scale: f32,
    ) -> f32 {
        let (across, along) = axis.any_orthonormal_pair();
        if self.chiselled {
            let from = Vec2::new((p - centre).dot(across), (p - centre).dot(along));
            // Halfway between the circles inside and outside its corners. Cracks can go either way.
            let radius = radius * 0.95;
            return to_sides(from, radius, seed(centre, axis, scale), None);
        }
        let p = p - axis * p.dot(axis);
        (self.substance).roughen_crack(radial, p, across, along, scale)
    }
}

/// Makes the sides of a hole lean in and out.
#[derive(Clone, Copy)]
struct Lean {
    /// How far along the hole it is, where 1 is once in and out.
    depth: f32,
    by: f32,
}

/// Each hole gets sides of its own, which don't change when what it is in breaks up.
fn seed(centre: Vec3, axis: Vec3, scale: f32) -> IVec3 {
    ((centre - axis * centre.dot(axis)) / scale)
        .round()
        .as_ivec3()
}

/// The distance to a shape with flat sides around a circle, seen along its axis. No side cuts into the circle.
fn to_sides(from: Vec2, radius: f32, seed: IVec3, lean: Option<Lean>) -> f32 {
    let mut most = f32::NEG_INFINITY;
    for side in 0..SIDES {
        let chance = |k| random(seed + IVec3::new(side * 31, k, 0));
        let stray = UNEVEN * (2.0 * chance(1) - 1.0);
        let out = Vec2::from_angle((side as f32 + stray) / SIDES as f32 * TAU);
        let further = lean.map_or(0.0, |lean| {
            lean.by * (0.5 + 0.5 * zigzag(lean.depth + chance(2)))
        });
        most = most.max(from.dot(out) - radius - further);
    }
    most
}

/// A surface of flat triangles over a plane, from -1 to 1 high. Their corners are at whole numbers.
fn flakes(at: Vec2) -> f32 {
    let corner = at.floor();
    let f = at - corner;
    let height = |x: i32, y: i32| {
        let n = corner.as_ivec2();
        random(IVec3::new(n.x + x, n.y + y, 57)) * 2.0 - 1.0
    };
    let (near, far) = (height(0, 0), height(1, 1));
    // Every square is two triangles.
    if f.x >= f.y {
        let side = height(1, 0);
        near + f.x * (side - near) + f.y * (far - side)
    } else {
        let side = height(0, 1);
        near + f.y * (side - near) + f.x * (far - side)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHISEL: CutShape = CutShape {
        substance: Substance::Concrete,
        chiselled: true,
    };

    fn spot(i: i32, k: i32) -> Vec3 {
        let one = |n| random(IVec3::new(i, k + n, 7)) * 2.0 - 1.0;
        Vec3::new(one(0), one(1), one(2))
    }

    #[test]
    fn chiselled_holes_are_never_narrower_nor_much_wider() {
        let (centre, axis) = (Vec3::new(20.3, 41.0, 6.1), Vec3::new(0.6, 0.0, 0.8));
        for (radius, cell) in [(3.0, 0.5), (0.35, 0.25)] {
            let mut widest = 0.0f32;
            for i in 0..100_000 {
                let from = spot(i, 0) * 9.0;
                let radial = (from - axis * from.dot(axis)).length() - radius;
                let hole = CHISEL.roughen_hole(radial, centre + from, centre, axis, radius, cell);
                assert!(CHISEL.least_to_hole(radial, radius, cell) <= hole + 1e-4);
                assert!(radial > 0.0 || hole <= 1e-4);
                if hole <= 0.0 {
                    widest = widest.max(radial);
                }
            }
            assert!(widest <= CHISEL.roughness(radius, cell) + 1e-4);
            assert!(widest > 0.5 * CHISEL.roughness(radius, cell));
        }
    }

    /// As for the substances: drawing and collision both rely on it.
    #[test]
    fn chiselled_distances_never_change_faster_than_the_way_there() {
        let centre = Vec3::new(20.3, 41.0, 6.1);
        let axis = Vec3::new(0.2, -0.3, 1.0).normalize();
        let (across, along) = axis.any_orthonormal_pair();
        let shapes = |p: Vec3| {
            let from = p - centre;
            let radial = (from - axis * from.dot(axis)).length() - 3.0;
            [
                CHISEL.roughen_hole(radial, p, centre, axis, 3.0, 0.5),
                CHISEL.roughen_crack(from.dot(axis), p, across, along, 1.0),
                CHISEL.roughen_ring(radial, p, centre, axis, 3.0, 1.0),
            ]
        };
        for i in 0..100_000 {
            let p = centre + spot(i, 0) * 6.0;
            let step = spot(i, 3).normalize_or(Vec3::X) * 0.01;
            for (one, other) in shapes(p).into_iter().zip(shapes(p + step)) {
                assert!((one - other).abs() <= 0.0102, "{} at {p}", one - other);
            }
        }
    }

    #[test]
    fn anything_can_break_like_glass() {
        let (centre, axis) = (Vec3::new(20.3, 41.0, 6.1), Vec3::Z);
        let hole = |substance, style, p: Vec3| {
            let radial = p.truncate().length() - 3.0;
            CutShape::of(substance, style).roughen_hole(radial, centre + p, centre, axis, 3.0, 0.5)
        };
        let mut differ = 0;
        for i in 0..1000 {
            let p = spot(i, 0) * 5.0;
            let glass = hole(Substance::Glass, SurfaceStyle::Smooth, p);
            assert_eq!(hole(Substance::Iron, SurfaceStyle::Jagged, p), glass);
            let concrete = hole(Substance::Concrete, SurfaceStyle::Smooth, p);
            differ += usize::from((concrete - glass).abs() > 0.05);
        }
        assert!(differ > 500);
    }

    #[test]
    fn cracks_stay_near_their_plane() {
        for i in 0..100_000 {
            let p = spot(i, 0) * 20.0;
            let crack = CHISEL.roughen_crack(p.y, p, Vec3::X, Vec3::Z, 1.0);
            if Substance::is_far_from_crack(p.y, 1.0, 1.0) {
                assert!(crack.abs() >= 1.0 && crack.signum() == p.y.signum());
            }
        }
    }
}
