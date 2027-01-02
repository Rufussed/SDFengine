//! What her parts are like from the outside, so that none of them goes through another. Each segment has the distance
//! fields of its pieces, and a chain of balls along its longest side that fills it. The gap between two segments is how
//! far the balls of one are from the surface of the other.

use super::{Place, rig::Rig};
use glam::Vec3;
use sdfengine_core::piece::Piece;

/// The distance between two balls of a chain at most, in metres, and how many there are at most.
const APART: f32 = 0.08;
const MOST: usize = 28;
/// Parts that are closer than this when she stands belong together there, such as both sides of a joint.
const TOUCHING: f32 = 0.06;
/// Gaps aren't measured beyond this.
pub(super) const FAR: f32 = 0.16;

struct Shape {
    pieces: Vec<(Place, Piece)>,
    balls: Vec<(Vec3, f32)>,
    /// A ball around all of it.
    middle: Vec3,
    radius: f32,
    /// How far its ends are from the middle.
    reach: f32,
}

pub(super) struct Shapes {
    all: Vec<Shape>,
    /// Which ones each could run into.
    pub others: Vec<Vec<usize>>,
}

impl Shape {
    /// From its pieces, and where they are in the segment.
    fn new(pieces: Vec<(Place, Piece)>) -> Self {
        let points: Vec<Vec3> = (pieces.iter())
            .flat_map(|(at, piece)| piece.shell.iter().map(move |&p| *at * p))
            .collect();
        let furthest = |from: Vec3| {
            let far = points.iter().copied();
            far.max_by(|a, b| a.distance(from).total_cmp(&b.distance(from)))
                .unwrap_or(from)
        };
        // Its longest side, more or less.
        let start = furthest(points.first().copied().unwrap_or(Vec3::ZERO));
        let end = furthest(start);
        let way = end - start;
        let count = ((way.length() / APART).ceil() as usize).clamp(1, MOST);
        let step = way.length() / count as f32;
        let along = way.normalize_or(Vec3::Y);
        let mut slices = vec![(Vec3::ZERO, 0); count];
        let slice = |p: Vec3| (((p - start).dot(along) / step) as usize).min(count - 1);
        for &p in &points {
            let sum = &mut slices[slice(p)];
            *sum = (sum.0 + p.reject_from_normalized(along), sum.1 + 1);
        }
        let mut balls: Vec<(Vec3, f32)> = (slices.iter().enumerate())
            .map(|(n, &(sum, number))| {
                let aside = sum / number.max(1) as f32;
                let at = start + along * ((n as f32 + 0.5) * step);
                (at.project_onto_normalized(along) + aside, 0.0)
            })
            .collect();
        for &p in &points {
            let (at, radius) = &mut balls[slice(p)];
            let out = (p - *at).reject_from_normalized(along).length();
            *radius = radius.max(out);
        }
        balls.retain(|ball| ball.1 > 0.0);
        let middle = (start + end) * 0.5;
        // The balls stick out a little at the ends.
        let ends = balls
            .iter()
            .map(|&(at, radius)| at.distance(middle) + radius);
        let radius = (points.iter().map(|p| p.distance(middle)))
            .chain(ends)
            .fold(0.0, f32::max);
        Self {
            pieces,
            balls,
            middle,
            radius,
            reach: way.length() * 0.5,
        }
    }
}

impl Shapes {
    /// `pieces` are those of each segment, and where they are in it.
    pub fn new(rig: &Rig, pieces: Vec<Vec<(Place, Piece)>>) -> Self {
        let mut shapes = Self {
            all: pieces.into_iter().map(Shape::new).collect(),
            others: Vec::new(),
        };
        let count = shapes.all.len();
        let meet = |a: usize, b: usize| {
            let linked = rig.holders[a] == Some(b) || rig.holders[b] == Some(a);
            a != b && !linked && shapes.gap(a, rig.rest[a], b, rig.rest[b]) > TOUCHING
        };
        shapes.others = (0..count)
            .map(|a| (0..count).filter(|&b| meet(a, b)).collect())
            .collect();
        shapes
    }

    /// How deep a segment is in something, in metres, or zero, and where it is deepest. `gap` is how far a point is from
    /// the surface of that, and `leaves_out` says which points don't count.
    pub fn depth(
        &self,
        a: usize,
        at: Place,
        leaves_out: impl Fn(Vec3) -> bool,
        gap: impl Fn(Vec3) -> f32,
    ) -> (f32, Vec3) {
        let shape = &self.all[a];
        let middle = at * shape.middle;
        if gap(middle) > shape.radius {
            return (0.0, middle);
        }
        (shape.balls.iter())
            .map(|&(p, radius)| (at * p, radius))
            .filter(|&(p, _)| !leaves_out(p))
            .map(|(p, radius)| (radius - gap(p), p))
            .fold((0.0, middle), |a, b| if b.0 > a.0 { b } else { a })
    }

    /// Points along the middle of a segment that are at least `deep` from its outside, more or less.
    pub fn middle(&self, a: usize, deep: f32) -> impl Iterator<Item = Vec3> {
        let shape = &self.all[a];
        let inside = move |&&(p, radius): &&(Vec3, f32)| {
            radius > deep && p.distance(shape.middle) < shape.reach - deep
        };
        shape.balls.iter().filter(inside).map(|ball| ball.0)
    }

    /// How far two segments are apart, or how deep one is in the other if that is below zero.
    pub fn gap(&self, a: usize, at_a: Place, b: usize, at_b: Place) -> f32 {
        let (one, two) = (&self.all[a], &self.all[b]);
        let far = (at_a * one.middle).distance(at_b * two.middle) - one.radius - two.radius;
        if far > FAR {
            return FAR;
        }
        // The balls of the more slender one fit it better.
        let slender = |shape: &Shape| {
            let widest = shape.balls.iter().map(|ball| ball.1).fold(0.0, f32::max);
            widest / shape.radius.max(1e-3)
        };
        let (one, two, place) = if slender(one) <= slender(two) {
            (one, two, at_b.inv_mul(&at_a))
        } else {
            (two, one, at_a.inv_mul(&at_b))
        };
        let mut least = FAR;
        for &(p, radius) in &one.balls {
            let p = place * p;
            if p.distance(two.middle) - two.radius - radius >= least {
                continue;
            }
            for (at, piece) in &two.pieces {
                least = least.min(piece.distance(at.inverse_transform_point(p)) - radius);
            }
        }
        least
    }
}
