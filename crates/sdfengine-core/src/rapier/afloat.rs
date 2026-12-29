//! Finds things that float: those that don't touch anything that leads down to the ground. For tests and
//! for the example `engines`, as it takes far too long for a game.
//!
//! It doesn't trust the contacts of either physics. It moves things a little and looks for solid points of
//! one thing inside another.

use super::{Engine, lab::Lab};
use crate::{
    physics::{Body, World},
    piece::Bounds,
};
use glam::Vec3;
use rapier3d::prelude::Collider;

/// Things that are closer together than this touch each other, in metres.
const CLOSE: f32 = 0.06;

/// Something that hangs in the air.
#[derive(Debug)]
pub struct Afloat {
    /// Which body it is. `None` for a crate or a limb.
    pub id: Option<u32>,
    pub at: Vec3,
    pub volume: f32,
    pub asleep: bool,
    pub anchored: bool,
}

enum Thing<'a> {
    Body(&'a Body),
    /// With points on its surface.
    Other(&'a Collider, Vec<Vec3>),
}

impl Thing<'_> {
    fn bounds(&self) -> Bounds {
        match self {
            Self::Body(body) => body.bounds(),
            Self::Other(collider, _) => {
                let aabb = collider.compute_aabb();
                (aabb.mins, aabb.maxs)
            }
        }
    }

    fn points(&self) -> Vec<Vec3> {
        match self {
            Self::Body(body) => (body.piece.shell.iter())
                .map(|&p| body.to_world(p))
                .collect(),
            Self::Other(_, points) => points.clone(),
        }
    }

    fn contains(&self, p: Vec3) -> bool {
        match self {
            Self::Body(body) => body.piece.distance(body.to_local(p)) < 0.0,
            Self::Other(collider, _) => collider.shape().contains_point(collider.position(), p),
        }
    }
}

/// Everything that nothing connects with the ground, no matter whether it sleeps or falls.
pub fn floating(world: &World, engine: Option<&Engine>, lab: &Lab) -> Vec<Afloat> {
    let mut things: Vec<Thing> = world.bodies.iter().map(Thing::Body).collect();
    for thing in &lab.things {
        let collider = engine.and_then(|e| e.rapier.colliders.get(thing.collider));
        things.extend(collider.map(|c| Thing::Other(c, surface_points(c))));
    }
    let bounds: Vec<Bounds> = things.iter().map(Thing::bounds).collect();
    let points: Vec<Vec<Vec3>> = things.iter().map(Thing::points).collect();
    let on_solid = |i: usize| {
        points[i].iter().any(|&p| {
            (world.ground && p.y < CLOSE)
                || world.solids.iter().any(|s| {
                    let near = (p + CLOSE).cmpge(s.min).all() && (p - CLOSE).cmple(s.max).all();
                    near && s.surface(p).0 < CLOSE
                })
        })
    };
    let ways = [
        Vec3::ZERO,
        Vec3::NEG_Y,
        Vec3::Y,
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Z,
        Vec3::NEG_Z,
    ];
    let touch = |i: usize, j: usize| {
        let (lo, hi) = (bounds[i].0 - CLOSE, bounds[i].1 + CLOSE);
        let (other_lo, other_hi) = (bounds[j].0 - CLOSE, bounds[j].1 + CLOSE);
        if !(lo.cmple(other_hi).all() && other_lo.cmple(hi).all()) {
            return false;
        }
        let (lo, hi) = (lo.max(other_lo), hi.min(other_hi));
        let inside = |points: &[Vec3], thing: &Thing| {
            (points.iter())
                .filter(|p| p.cmpge(lo).all() && p.cmple(hi).all())
                .any(|&p| ways.iter().any(|&way| thing.contains(p + way * CLOSE)))
        };
        inside(&points[i], &things[j]) || inside(&points[j], &things[i])
    };
    let cluster = |i: usize| match things[i] {
        Thing::Body(body) => Some(body.cluster),
        Thing::Other(..) => None,
    };
    let mut held: Vec<bool> = (0..things.len()).map(on_solid).collect();
    let mut next: Vec<usize> = (0..things.len()).filter(|&i| held[i]).collect();
    while let Some(i) = next.pop() {
        for j in 0..things.len() {
            let joined = cluster(i).is_some() && cluster(i) == cluster(j);
            if !held[j] && (joined || touch(i, j)) {
                held[j] = true;
                next.push(j);
            }
        }
    }
    (0..things.len())
        .filter(|&i| !held[i])
        .map(|i| match &things[i] {
            Thing::Body(body) => Afloat {
                id: Some(body.id),
                at: body.position,
                volume: body.piece.mass / body.piece.density,
                asleep: body.asleep,
                anchored: body.anchored,
            },
            Thing::Other(collider, _) => Afloat {
                id: None,
                at: collider.translation(),
                volume: collider.volume(),
                asleep: (collider.parent())
                    .and_then(|h| engine?.rapier.bodies.get(h))
                    .is_some_and(|b| b.is_sleeping()),
                anchored: false,
            },
        })
        .collect()
}

/// Points of a crate or a limb that touch what they lie on.
fn surface_points(collider: &Collider) -> Vec<Vec3> {
    let mut points = Vec::new();
    let aabb = collider.shape().compute_local_aabb();
    let (middle, half) = (aabb.center(), aabb.half_extents());
    for x in -4..=4 {
        for y in -4..=4 {
            for z in -4..=4 {
                let p = middle + Vec3::new(x as f32, y as f32, z as f32) * 0.25 * half;
                let on_surface = collider.shape().project_local_point(p, false).point;
                points.push(collider.position() * on_surface);
            }
        }
    }
    points
}
