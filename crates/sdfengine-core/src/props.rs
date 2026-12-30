//! Props: crates and ragdolls. They are ordinary bodies with a fine grid, so that everything that carves,
//! hits or pushes a building does the same to them.
//!
//! They differ from what buildings are made of in a few ways. They are too light to damage anything and
//! don't break under a load, bullets make smaller holes in them and push them, and they don't fade just
//! because something was shot off them. The limbs of a ragdoll hang together by links, which only the
//! physics engine Rapier can solve, see `rapier/joints.rs`. A link belongs to the bit of a limb that it is in,
//! so limbs can be shot off.

use crate::{
    patch_gun,
    physics::{Body, World},
    piece::Piece,
    substance::Substance,
};
use glam::{Quat, Vec3};
use std::{
    f32::consts::PI,
    sync::{Mutex, OnceLock},
};

/// The tower numbers of props, which decide their colour: a crate, a ragdoll, and the one that the player
/// becomes when knocked over.
pub const CRATE: u32 = patch_gun::LAST_TOWER - 1;
pub const DOLL: u32 = CRATE - 1;
pub const FALLEN_PLAYER: u32 = CRATE - 2;

/// Somewhat lighter than pine, and somewhat heavier than people are.
const CRATE_DENSITY: f32 = 0.2;
const DOLL_DENSITY: f32 = 0.45;
/// How far apart the grid nodes are, in metres. That of a crate fits its usual size of 1 m.
const CRATE_CELL: f32 = 1.0 / 12.0;
const DOLL_CELL: f32 = 0.025;
/// The radius of a bullet hole, in metres. In anything else it is much bigger, see `bullets.rs`.
const CRATE_HOLE: f32 = 0.15;
const DOLL_HOLE: f32 = 0.06;
/// How hard a bullet pushes, in tonnes times metres per second, but no more than makes a limb this fast.
const PUSH: f32 = 0.2;
const PUSH_SPEED: f32 = 8.0;
/// What is smaller than this fades, unless it is linked to something. In cubic metres.
const CRATE_SCRAP: f32 = 0.2;
const DOLL_SCRAP: f32 = 0.0012;
/// A link belongs to a bit of a limb that is this close to it, in metres.
const NEAR: f32 = 0.08;

/// A limb of a ragdoll that stands with its arms stretched out to the sides: a capsule.
pub struct Limb {
    /// Its middle, as seen from between the feet.
    pub at: Vec3,
    pub radius: f32,
    /// Half the length of its straight part.
    pub half: f32,
    /// How far it is turned from upright about the z axis, in radians.
    pub lies: f32,
}

const fn limb(at: [f32; 3], radius: f32, half: f32, lies: f32) -> Limb {
    Limb {
        at: Vec3::from_array(at),
        radius,
        half,
        lies: lies * PI,
    }
}

/// Which limb of [`LIMBS`] is which. Of a pair, the left one has the lower x.
pub const CHEST: usize = 0;
pub const BELLY: usize = 1;
pub const HEAD: usize = 2;
pub const UPPER_ARMS: [usize; 2] = [3, 4];
pub const LOWER_ARMS: [usize; 2] = [5, 6];
pub const THIGHS: [usize; 2] = [7, 8];
pub const SHINS: [usize; 2] = [9, 10];

/// A figure that is 2 m tall.
pub const LIMBS: [Limb; 11] = [
    limb([0.0, 1.42, 0.0], 0.165, 0.11, 0.0),
    limb([0.0, 1.11, 0.0], 0.155, 0.055, 0.5),
    limb([0.0, 1.835, 0.0], 0.13, 0.035, 0.0),
    limb([-0.365, 1.575, 0.0], 0.06, 0.13, 0.5),
    limb([0.365, 1.575, 0.0], 0.06, 0.13, 0.5),
    limb([-0.685, 1.575, 0.0], 0.055, 0.13, 0.5),
    limb([0.685, 1.575, 0.0], 0.055, 0.13, 0.5),
    limb([-0.12, 0.765, 0.0], 0.085, 0.175, 0.0),
    limb([0.12, 0.765, 0.0], 0.085, 0.175, 0.0),
    limb([-0.12, 0.265, 0.0], 0.07, 0.195, 0.0),
    limb([0.12, 0.265, 0.0], 0.07, 0.195, 0.0),
];

/// Where two limbs meet, and how far they bend about x, y and z, in radians.
pub(crate) struct Joint {
    pub limbs: [usize; 2],
    pub at: [f32; 3],
    pub limits: [[f32; 2]; 3],
}

const fn joint(limbs: [usize; 2], at: [f32; 3], limits: [[f32; 2]; 3]) -> Joint {
    Joint { limbs, at, limits }
}

const SHOULDER: [[f32; 2]; 3] = [[-1.4, 1.4], [-1.2, 1.2], [-1.4, 1.4]];
const KNEE: [[f32; 2]; 3] = [[0.0, 2.2], [-0.05, 0.05], [-0.05, 0.05]];

pub(crate) const JOINTS: [Joint; 10] = [
    joint(
        [CHEST, BELLY],
        [0.0, 1.245, 0.0],
        [[-0.4, 0.8], [-0.4, 0.4], [-0.3, 0.3]],
    ),
    joint(
        [CHEST, HEAD],
        [0.0, 1.69, 0.0],
        [[-0.6, 0.6], [-0.9, 0.9], [-0.4, 0.4]],
    ),
    joint([CHEST, UPPER_ARMS[0]], [-0.2, 1.575, 0.0], SHOULDER),
    joint([CHEST, UPPER_ARMS[1]], [0.2, 1.575, 0.0], SHOULDER),
    joint(
        [UPPER_ARMS[0], LOWER_ARMS[0]],
        [-0.53, 1.575, 0.0],
        [[-0.1, 0.1], [0.0, 2.3], [-0.1, 0.1]],
    ),
    joint(
        [UPPER_ARMS[1], LOWER_ARMS[1]],
        [0.53, 1.575, 0.0],
        [[-0.1, 0.1], [-2.3, 0.0], [-0.1, 0.1]],
    ),
    joint(
        [BELLY, THIGHS[0]],
        [-0.12, 1.02, 0.0],
        [[-1.8, 0.4], [-0.4, 0.4], [-0.5, 0.2]],
    ),
    joint(
        [BELLY, THIGHS[1]],
        [0.12, 1.02, 0.0],
        [[-1.8, 0.4], [-0.4, 0.4], [-0.2, 0.5]],
    ),
    joint([THIGHS[0], SHINS[0]], [-0.12, 0.52, 0.0], KNEE),
    joint([THIGHS[1], SHINS[1]], [0.12, 0.52, 0.0], KNEE),
];

/// Holds a point of one body at a point of another one, and lets them turn only so far.
#[derive(Clone)]
pub(crate) struct Link {
    pub ids: [u32; 2],
    /// That point as each body sees it, and how the axes of `limits` are turned there.
    pub places: [(Vec3, Quat); 2],
    pub limits: [[f32; 2]; 3],
}

/// Which part of which ragdoll a body is. All that is left of a limb that was cut has the same one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LimbPart {
    /// The number of the ragdoll, which is the id that its chest had at first.
    pub doll: u32,
    /// Its place in [`LIMBS`].
    pub limb: usize,
    /// From the middle that the whole limb had to that of this part, as the body sees it.
    pub shift: Vec3,
}

/// What a bullet does to a prop.
pub(crate) struct Wound {
    pub hole: f32,
    pub push: f32,
}

impl Body {
    /// Whether it is a crate or a limb, or a bit of one.
    pub fn is_prop(&self) -> bool {
        (FALLEN_PLAYER..=CRATE).contains(&self.tower)
    }

    /// Whether it is a limb of a ragdoll, or a bit of one.
    pub fn is_limb(&self) -> bool {
        (FALLEN_PLAYER..=DOLL).contains(&self.tower)
    }

    /// Whether it is a bit of a prop that is too small to keep.
    pub(crate) fn is_scrap(&self) -> bool {
        let least = if self.is_limb() {
            DOLL_SCRAP
        } else {
            CRATE_SCRAP
        };
        self.piece.mass < least * self.piece.density
    }

    /// `None` for everything that isn't a prop.
    pub(crate) fn wound(&self) -> Option<Wound> {
        self.is_prop().then(|| Wound {
            hole: if self.is_limb() {
                DOLL_HOLE
            } else {
                CRATE_HOLE
            },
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

/// How heavy ragdolls are, where 1 is concrete.
pub const USUAL_DOLL_DENSITY: f32 = DOLL_DENSITY;

/// How much a ragdoll with the density of concrete weighs, where 1 is a cubic metre of it.
pub fn doll_volume() -> f32 {
    let volume =
        |limb: &Limb| PI * limb.radius * limb.radius * (2.0 * limb.half + 4.0 / 3.0 * limb.radius);
    LIMBS.iter().map(volume).sum()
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

/// The limbs, each with its middle as its origin. All ragdolls share their grids.
fn limb_pieces() -> &'static [Piece] {
    static LIMB_PIECES: OnceLock<Vec<Piece>> = OnceLock::new();
    LIMB_PIECES.get_or_init(|| {
        let make = |limb: &Limb| {
            let mut piece = Piece::capsule(limb.radius, limb.half, 2.0 * DOLL_CELL, DOLL_CELL);
            (piece.density, piece.substance) = (DOLL_DENSITY, Substance::Wood);
            piece.recentre();
            // Cuts look different from the outside, and bleed. See `blood.rs`.
            piece.keep_skin();
            piece
        };
        LIMBS.iter().map(make).collect()
    })
}

impl World {
    /// Adds a crate, and returns its id.
    pub fn add_crate(&mut self, at: Vec3, turn: Quat, size: Vec3, velocity: Vec3) -> u32 {
        self.add_prop(crate_piece(size), at, turn, CRATE, velocity)
    }

    /// Adds a crate of any size and weight, and returns its id.
    pub fn add_cube(&mut self, at: Vec3, turn: Quat, cube: Cube, velocity: Vec3) -> u32 {
        self.add_prop(cube_piece(cube), at, turn, CRATE, velocity)
    }

    fn add_prop(&mut self, piece: Piece, at: Vec3, turn: Quat, tower: u32, velocity: Vec3) -> u32 {
        let index = self.place(piece, at, turn, false);
        let body = &mut self.bodies[index];
        (body.tower, body.velocity) = (tower, velocity);
        body.id
    }

    /// Somebody without any strength, 2 m tall, who stands at `feet`. Returns the ids of their
    /// [limbs](LIMBS). `tower` is [`DOLL`] or [`FALLEN_PLAYER`].
    pub fn add_doll(&mut self, feet: Vec3, turn: Quat, tower: u32, velocity: Vec3) -> Vec<u32> {
        self.add_doll_of(DOLL_DENSITY, feet, turn, tower, velocity)
    }

    /// The same with another density, where 1 is concrete.
    pub fn add_doll_of(
        &mut self,
        density: f32,
        feet: Vec3,
        turn: Quat,
        tower: u32,
        velocity: Vec3,
    ) -> Vec<u32> {
        let upright = |limb: &Limb| Quat::from_rotation_z(limb.lies);
        let ids: Vec<u32> = (LIMBS.iter().zip(limb_pieces()))
            .map(|(limb, piece)| {
                let (at, turn) = (feet + turn * limb.at, turn * upright(limb));
                let mut piece = piece.clone();
                piece.set_density(density);
                self.add_prop(piece, at, turn, tower, velocity)
            })
            .collect();
        if tower == DOLL {
            for (limb, &id) in ids.iter().enumerate() {
                let (doll, shift) = (ids[CHEST], Vec3::ZERO);
                self.limbs.insert(id, LimbPart { doll, limb, shift });
            }
        }
        for joint in &JOINTS {
            // Both ends are upright where the doll stands, whichever way the limbs lie.
            let place = |n: usize| {
                let back = upright(&LIMBS[n]).inverse();
                (back * (Vec3::from_array(joint.at) - LIMBS[n].at), back)
            };
            self.links.push(Link {
                ids: joint.limbs.map(|n| ids[n]),
                places: joint.limbs.map(place),
                limits: joint.limits,
            });
        }
        ids
    }

    /// Whether a body is linked to another one.
    pub(crate) fn is_linked(&self, id: u32) -> bool {
        self.links.iter().any(|link| link.ids.contains(&id))
    }

    /// The bodies that a body is linked to.
    pub(crate) fn linked_to(&self, id: u32) -> impl Iterator<Item = u32> {
        self.links.iter().filter_map(move |link| match link.ids {
            [a, b] if a == id => Some(b),
            [a, b] if b == id => Some(a),
            _ => None,
        })
    }

    /// Gives the links of a body that broke to the chunks that they are in. Each chunk comes with its
    /// position relative to the old centre of mass.
    pub(crate) fn pass_on_links(&mut self, old: u32, chunks: &[(u32, Vec3)]) {
        if let Some(part) = self.limbs.remove(&old) {
            for &(id, shift) in chunks {
                let shift = part.shift + shift;
                self.limbs.insert(id, LimbPart { shift, ..part });
            }
        }
        let bodies = &self.bodies;
        self.links.retain_mut(|link| {
            let Some(side) = link.ids.iter().position(|&id| id == old) else {
                return true;
            };
            let (at, _) = link.places[side];
            let gaps = chunks.iter().filter_map(|&(id, shift)| {
                let chunk = bodies.iter().find(|b| b.id == id)?;
                Some((chunk.piece.distance(at - shift), id, shift))
            });
            let nearest = gaps.min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, id, shift)) = nearest.filter(|(gap, ..)| *gap < NEAR) else {
                return false;
            };
            link.ids[side] = id;
            link.places[side].0 -= shift;
            true
        });
    }

    /// Forgets the links of what is gone, and lets those who hang together only sleep together.
    pub(crate) fn tend_links(&mut self) {
        if self.links.is_empty() && self.limbs.is_empty() {
            return;
        }
        let index: crate::collections::HashMap<u32, usize> =
            (self.bodies.iter().enumerate().map(|(i, b)| (b.id, i))).collect();
        self.limbs.retain(|id, _| index.contains_key(id));
        self.links
            .retain(|link| link.ids.iter().all(|id| index.contains_key(id)));
        loop {
            let mut changed = false;
            for link in &self.links {
                let ends = link.ids.map(|id| index[&id]);
                if self.bodies[ends[0]].asleep != self.bodies[ends[1]].asleep {
                    for i in ends {
                        // It doesn't forget how long it has been still, or they would never all be.
                        self.bodies[i].asleep = false;
                    }
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
}
