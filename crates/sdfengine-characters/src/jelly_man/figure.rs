//! The usual figure as somebody soft: the limbs of a ragdoll that stands with its arms stretched out, grown together into
//! one body. So whoever walks can turn into jelly wherever they are.

use super::{
    JellyMan,
    build::{Build, Standing},
    side,
};
use crate::{
    boot,
    ragdoll::{ARMS, FORE_ARMS, LEGS, LIMBS, Limb, UP_LEGS},
};
use glam::{Quat, Vec3};
use sdfengine_core::{
    elastic::{Elastic, Elasticity},
    physics::World,
    piece::Piece,
};
use std::{array, sync::OnceLock};

/// The distance between the nodes of its grid, in metres.
const CELL: f32 = 0.035;
/// How much the limbs grow together where they meet, in metres. Without that, its neck would be too thin to hold.
const MELTS: f32 = 0.08;
/// How thick its bones are, as a radius in metres.
const BONES: f32 = 0.03;
/// It tears no sooner than this, as a share of its length, or it would lose its toes and fingers when it runs.
const TEARS_AT: f32 = 4.0;

/// How far a place is from a limb, as seen from between the feet, and negative in it.
fn to_limb(limb: &Limb, p: Vec3) -> f32 {
    let p = p - limb.at;
    if limb.is_boot() {
        return boot::distance(p + (boot::LOW + boot::HIGH) * 0.5);
    }
    let p = Quat::from_rotation_z(-limb.lies) * p;
    // Hands are flat, but too thin that way for a grid like this.
    p.with_y(p.y - p.y.clamp(-limb.half, limb.half)).length() - limb.radius
}

/// The smaller one, with the corner between them filled.
fn melted(a: f32, b: f32) -> f32 {
    let close = (MELTS - (a - b).abs()).max(0.0);
    a.min(b) - close * close * 0.25 / MELTS
}

/// The whole figure. Its origin is the middle of its box, and that is so high above the ground.
fn piece() -> &'static (Piece, Vec3) {
    static KNOWN: OnceLock<(Piece, Vec3)> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let reach = |limb: &Limb| {
            if limb.is_boot() {
                return (boot::HIGH - boot::LOW) * 0.5;
            }
            let along = Quat::from_rotation_z(limb.lies) * Vec3::Y * limb.half;
            along.abs() + limb.radius
        };
        let first = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let (lo, hi) = LIMBS.iter().fold(first, |(lo, hi), limb| {
            (lo.min(limb.at - reach(limb)), hi.max(limb.at + reach(limb)))
        });
        let middle = (lo + hi) * 0.5;
        let mut piece = Piece::with_cell(hi - lo + 4.0 * CELL, CELL);
        piece.carve_everywhere(|p| {
            let to = LIMBS.iter().map(|limb| to_limb(limb, p + middle));
            -to.fold(f32::INFINITY, melted)
        });
        let moved = piece.recentre();
        (piece, middle + moved)
    })
}

/// Where its joints are.
fn build() -> Build {
    let high = |limb: usize| {
        let limb = &LIMBS[limb];
        limb.at + Vec3::Y * limb.half
    };
    Build {
        arms: array::from_fn(|n| {
            let end = |limb: usize, out: f32| {
                let limb = &LIMBS[limb];
                limb.at + Vec3::X * (side(n) * limb.half * out)
            };
            [
                end(ARMS[n], -1.0),
                (end(ARMS[n], 1.0) + end(FORE_ARMS[n], -1.0)) * 0.5,
                end(FORE_ARMS[n], 1.0),
            ]
        }),
        legs: array::from_fn(|n| {
            let knee = &LIMBS[UP_LEGS[n]];
            let knee = (knee.at - Vec3::Y * knee.half + high(LEGS[n])) * 0.5;
            [
                high(UP_LEGS[n]),
                knee,
                boot::ANKLE.with_x(LIMBS[LEGS[n]].at.x),
            ]
        }),
        ..Build::default()
    }
}

impl JellyMan {
    /// Puts one who looks like the usual figure into the world, standing at `feet` and facing `faces`, as an angle about y
    /// from +z. `tower` decides what they look like.
    pub fn of_figure(
        world: &mut World,
        feet: Vec3,
        faces: f32,
        elasticity: Elasticity,
        density: f32,
        tower: u32,
    ) -> Result<Self, String> {
        let (piece, middle) = piece();
        let turn = Quat::from_rotation_y(faces);
        let at = feet + turn * *middle;
        let elasticity = Elasticity {
            tears_at: elasticity.tears_at.max(TEARS_AT),
            ..elasticity
        };
        let elastic = Elastic::new(piece, at, turn, elasticity, Some(density));
        let id = world.add_elastic(elastic, tower);
        let stood = Standing { at: feet, faces };
        let made = Self::put_in(world, id, BONES, build(), stood);
        if made.is_err() {
            world.elastics.retain(|elastic| elastic.id != id);
        }
        made
    }
}
