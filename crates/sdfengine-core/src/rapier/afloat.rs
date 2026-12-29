//! Finds bodies that float: those that don't touch anything that leads down to the ground. For the example
//! `engines`, as it takes far too long for a game.
//!
//! It doesn't trust the contacts of either physics. It moves things a little and looks for solid points of
//! one thing inside another.

use crate::{
    physics::{Body, World},
    piece::Bounds,
};
use glam::Vec3;

/// Things that are closer together than this touch each other, in metres.
const CLOSE: f32 = 0.06;
/// The ways in which they are moved.
const WAYS: [Vec3; 7] = [
    Vec3::ZERO,
    Vec3::NEG_Y,
    Vec3::Y,
    Vec3::X,
    Vec3::NEG_X,
    Vec3::Z,
    Vec3::NEG_Z,
];

/// Something that hangs in the air.
#[derive(Debug)]
pub struct Afloat {
    pub id: u32,
    pub at: Vec3,
    pub volume: f32,
    pub asleep: bool,
    pub anchored: bool,
}

/// Everything that nothing connects with the ground, no matter whether it sleeps or falls.
pub fn floating(world: &World) -> Vec<Afloat> {
    let bodies = &world.bodies;
    let bounds: Vec<Bounds> = bodies.iter().map(Body::bounds).collect();
    let points: Vec<Vec<Vec3>> = (bodies.iter())
        .map(|b| b.piece.shell.iter().map(|&p| b.to_world(p)).collect())
        .collect();
    let on_solid = |i: usize| {
        points[i].iter().any(|&p| {
            (world.ground && p.y < CLOSE)
                || world.solids.iter().any(|s| {
                    let near = (p + CLOSE).cmpge(s.min).all() && (p - CLOSE).cmple(s.max).all();
                    near && s.surface(p).0 < CLOSE
                })
        })
    };
    let touch = |i: usize, j: usize| {
        let (lo, hi) = (bounds[i].0 - CLOSE, bounds[i].1 + CLOSE);
        let (other_lo, other_hi) = (bounds[j].0 - CLOSE, bounds[j].1 + CLOSE);
        if !(lo.cmple(other_hi).all() && other_lo.cmple(hi).all()) {
            return false;
        }
        let (lo, hi) = (lo.max(other_lo), hi.min(other_hi));
        let contains = |b: &Body, p: Vec3| b.piece.distance(b.to_local(p)) < 0.0;
        let inside = |points: &[Vec3], body: &Body| {
            (points.iter())
                .filter(|p| p.cmpge(lo).all() && p.cmple(hi).all())
                .any(|&p| WAYS.iter().any(|&way| contains(body, p + way * CLOSE)))
        };
        inside(&points[i], &bodies[j]) || inside(&points[j], &bodies[i])
    };
    let mut held: Vec<bool> = (0..bodies.len()).map(on_solid).collect();
    let mut next: Vec<usize> = (0..bodies.len()).filter(|&i| held[i]).collect();
    while let Some(i) = next.pop() {
        for j in 0..bodies.len() {
            let joined = bodies[i].cluster == bodies[j].cluster
                || world.linked_to(bodies[i].id).any(|id| id == bodies[j].id);
            if !held[j] && (joined || touch(i, j)) {
                held[j] = true;
                next.push(j);
            }
        }
    }
    let afloat = bodies.iter().zip(held).filter(|(_, held)| !held);
    let describe = |(body, _): (&Body, bool)| Afloat {
        id: body.id,
        at: body.position,
        volume: body.piece.mass / body.piece.density,
        asleep: body.asleep,
        anchored: body.anchored,
    };
    afloat.map(describe).collect()
}
