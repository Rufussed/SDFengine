//! Props: crates, and whatever else a game throws about that is too light to damage a building. They are ordinary bodies
//! with a fine grid, so that everything that carves, hits or pushes a building does the same to them.
//!
//! They differ from what buildings are made of in a few ways. They don't break under a load, bullets make smaller holes in
//! them and push them, and they don't fade just because something was shot off them. [`Prop`] holds the numbers for that.

use crate::{
    behaviour::{Behaviour, MOST_SOFT},
    elastic::Elastic,
    patch_gun,
    physics::{Body, World},
    piece::Piece,
    substance::Substance,
};
use glam::{Quat, Vec3};
use std::sync::{Mutex, OnceLock};

/// The tower number of a crate, which decides its colour. Those below are free for other props.
pub const CRATE: u32 = patch_gun::LAST_TOWER - 1;

/// That of a crate that is soft, as it can look different from the others. Far from that, where no other prop is.
pub const SOFT_CRATE: u32 = CRATE - 1000;

/// Somewhat lighter than pine.
pub(crate) const CRATE_DENSITY: f32 = 0.2;
/// How far apart the grid nodes are, in metres. It fits the usual size of 1 m.
const CRATE_CELL: f32 = 1.0 / 12.0;
/// How hard a bullet pushes, in tonnes times metres per second, but no more than makes a prop this fast.
const PUSH: f32 = 0.2;
const PUSH_SPEED: f32 = 8.0;

/// How a prop differs from what buildings are made of.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    /// The radius of a bullet hole, in metres. In anything else it is much bigger, see `bullets.rs`.
    pub hole: f32,
    /// What is smaller than this fades, unless it is linked to something. In cubic metres.
    pub scrap: f32,
    /// Whether it is a limb of something that is or was alive. Blades cut those with a thinner slot, and they turn less
    /// freely.
    pub is_limb: bool,
}

const CRATE_PROP: Prop = Prop {
    hole: 0.15,
    scrap: 0.2,
    is_limb: false,
};

/// What a bullet does to a prop.
pub(crate) struct Wound {
    pub hole: f32,
    pub push: f32,
}

impl Body {
    /// Whether it is a crate or a limb, or a bit of one.
    pub fn is_prop(&self) -> bool {
        self.prop.is_some()
    }

    /// Whether it is a limb, or a bit of one. See [`Prop::is_limb`].
    pub fn is_limb(&self) -> bool {
        self.prop.is_some_and(|prop| prop.is_limb)
    }

    /// Whether it is a bit of a prop that is too small to keep.
    pub(crate) fn is_scrap(&self) -> bool {
        let scrap = self.prop.map_or(0.0, |prop| prop.scrap);
        self.piece.mass < scrap * self.piece.density
    }

    /// `None` for everything that isn't a prop.
    pub(crate) fn wound(&self) -> Option<Wound> {
        self.prop.map(|prop| Wound {
            hole: prop.hole,
            push: PUSH.min(PUSH_SPEED * self.piece.mass),
        })
    }
}

/// How big and heavy a thrown crate is. All its sides are this long, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cube {
    pub side: f32,
    /// Where 1 is concrete.
    pub density: f32,
}

impl Default for Cube {
    fn default() -> Self {
        Self {
            side: 1.0,
            density: CRATE_DENSITY,
        }
    }
}

/// A wooden box. Those of the usual size share their grid, until something is cut out of them.
fn crate_piece(size: Vec3) -> Piece {
    static USUAL: OnceLock<Piece> = OnceLock::new();
    if size == Vec3::ONE {
        USUAL.get_or_init(|| wooden(size, CRATE_CELL)).clone()
    } else {
        wooden(size, CRATE_CELL)
    }
}

/// A thrown one. It has as many cells as the usual one, however big it is, and all that were thrown since its
/// size was last changed share their grid.
fn cube_piece(cube: Cube) -> Piece {
    static LAST: Mutex<Option<(f32, Piece)>> = Mutex::new(None);
    if cube.side == 1.0 {
        let mut piece = crate_piece(Vec3::ONE);
        piece.set_density(cube.density);
        return piece;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_ref().is_none_or(|(side, _)| *side != cube.side) {
        let piece = wooden(Vec3::splat(cube.side), CRATE_CELL * cube.side);
        *last = Some((cube.side, piece));
    }
    let known = last.as_ref().map(|(_, piece)| piece.clone());
    let mut piece = known.unwrap_or_else(|| crate_piece(Vec3::ONE));
    piece.set_density(cube.density);
    piece
}

fn wooden(size: Vec3, cell: f32) -> Piece {
    let mut piece = Piece::with_cell(size, cell);
    (piece.density, piece.substance) = (CRATE_DENSITY, Substance::Wood);
    piece.recentre();
    piece
}

impl World {
    /// Adds a crate, and returns its id.
    pub fn add_crate(&mut self, at: Vec3, turn: Quat, size: Vec3, velocity: Vec3) -> u32 {
        self.add_wooden(crate_piece(size), at, turn, velocity)
    }

    /// Adds a crate of any size and weight, and returns its id.
    pub fn add_cube(&mut self, at: Vec3, turn: Quat, cube: Cube, velocity: Vec3) -> u32 {
        self.add_wooden(cube_piece(cube), at, turn, velocity)
    }

    fn add_wooden(&mut self, piece: Piece, at: Vec3, turn: Quat, velocity: Vec3) -> u32 {
        let flammable = piece.substance.flammable();
        let id = self.add_prop(piece, at, turn, CRATE, CRATE_PROP, velocity);
        if let Some(body) = self.bodies.last_mut() {
            body.flammable = flammable;
        }
        id
    }

    /// Makes all rigid crates what they are to be now. Everything else there is to change is in `behaviour.rs`.
    pub fn treat_crates(&mut self, now: &Behaviour) {
        self.treat_thrown(CRATE, now);
    }

    /// The same for anything else that is thrown, such as scoops. `tower` is the number that all of them have.
    pub fn treat_thrown(&mut self, tower: u32, now: &Behaviour) {
        for body in self.bodies.iter_mut().filter(|body| body.tower == tower) {
            body.piece.substance = now.breaks_like;
            body.behave(now);
            body.refine_for_prints();
        }
    }

    /// Makes the crates nearest to a place soft, up to [`MOST_SOFT`], and those rigid that were soft. If `now` isn't soft,
    /// all of them are rigid. What those are like is up to [`Self::treat_crates`].
    pub fn turn_crates(&mut self, now: &Behaviour, near: Vec3) {
        while let Some(n) = self.elastics.iter().position(|e| e.tower == SOFT_CRATE) {
            let elastic = self.elastics.remove(n);
            if let Some(mut piece) = elastic.stiffened() {
                piece.set_density(CRATE_DENSITY);
                let (at, velocity) = (elastic.centre(), elastic.velocity());
                self.add_prop(piece, at, elastic.turn(), CRATE, CRATE_PROP, velocity);
                if let Some(body) = self.bodies.last_mut() {
                    body.spawned = elastic.spawned;
                }
            }
        }
        if now.elastic().is_none() {
            return;
        }
        let crates = self.bodies.iter();
        let crates = crates.filter(|body| body.tower == CRATE && !body.is_fading());
        let mut crates: Vec<(f32, u32)> = crates
            .map(|body| (body.position.distance_squared(near), body.id))
            .collect();
        crates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, id) in crates.into_iter().take(MOST_SOFT) {
            self.soften_crate(id, now);
        }
    }

    /// Makes a crate soft, if it is to be. If there are more than [`MOST_SOFT`] of those then, the oldest one goes.
    pub fn soften_crate(&mut self, id: u32, now: &Behaviour) {
        let Some(elasticity) = now.elastic() else {
            return;
        };
        let Some(body) = self.bodies.iter().find(|body| body.id == id) else {
            return;
        };
        let density = if now.keeps_density {
            body.piece.density
        } else {
            now.density
        };
        let (at, turn) = (body.position, body.rotation);
        let mut elastic = Elastic::new(&body.piece, at, turn, elasticity, Some(density));
        elastic.throw(body.velocity, body.spin);
        elastic.spawned = body.spawned;
        self.remove(id);
        self.add_elastic(elastic, SOFT_CRATE);
        let soft = self.elastics.iter().filter(|e| e.tower == SOFT_CRATE);
        if soft.count() > MOST_SOFT
            && let Some(n) = self.elastics.iter().position(|e| e.tower == SOFT_CRATE)
        {
            self.elastics.remove(n);
        }
    }

    /// Adds any prop, and returns its id. `tower` decides its colour.
    pub fn add_prop(
        &mut self,
        piece: Piece,
        at: Vec3,
        turn: Quat,
        tower: u32,
        prop: Prop,
        velocity: Vec3,
    ) -> u32 {
        let index = self.place(piece, at, turn, false);
        let body = &mut self.bodies[index];
        (body.tower, body.velocity, body.prop) = (tower, velocity, Some(prop));
        body.id
    }
}
