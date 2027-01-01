//! Props: crates and ragdolls. They are ordinary bodies with a fine grid, so that everything that carves,
//! hits or pushes a building does the same to them.
//!
//! They differ from what buildings are made of in a few ways. They are too light to damage anything and
//! don't break under a load, bullets make smaller holes in them and push them, and they don't fade just
//! because something was shot off them. The limbs of a ragdoll hang together by links, which only the
//! physics engine Rapier can solve, see `rapier/joints.rs`. A link belongs to the bit of a limb that it is in,
//! so limbs can be shot off.

use crate::{
    boot,
    collections::HashMap,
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
pub(crate) const CRATE_DENSITY: f32 = 0.2;
const DOLL_DENSITY: f32 = 0.45;
/// How far apart the grid nodes are, in metres. That of a crate fits its usual size of 1 m.
const CRATE_CELL: f32 = 1.0 / 12.0;
const DOLL_CELL: f32 = 0.025;
/// How tall [`LIMBS`] are together, in metres, and the steps in which other ragdolls differ from that.
pub const DOLL_HEIGHT: f32 = 2.0;
const HEIGHT_STEP: f32 = 0.25;
/// The radius of a bullet hole, in metres. In anything else it is much bigger, see `bullets.rs`.
const CRATE_HOLE: f32 = 0.15;
const DOLL_HOLE: f32 = 0.06;
/// How hard a bullet pushes, in tonnes times metres per second, but no more than makes a limb this fast.
const PUSH: f32 = 0.2;
const PUSH_SPEED: f32 = 8.0;
/// What is smaller than this fades, unless it is linked to something. In cubic metres.
const CRATE_SCRAP: f32 = 0.2;
const DOLL_SCRAP: f32 = 0.0012;
/// A link belongs to a bit of a limb that is as close to it as the whole limb was, give or take this much, in metres
/// for a ragdoll of the usual size. Whatever cuts more than that away around a joint takes the limb off.
const NEAR: f32 = 0.012;

/// A limb of a ragdoll that stands with its arms stretched out to the sides: a capsule, except for the feet, which
/// are the boots of `boot.rs`.
pub struct Limb {
    /// The bone that it is in a humanoid rig, as Mixamo and many other tools call it.
    pub name: &'static str,
    /// Its middle, as seen from between the feet.
    pub at: Vec3,
    /// Zero for a boot.
    pub radius: f32,
    /// Half the length of its straight part.
    pub half: f32,
    /// How far it is turned from upright about the z axis, in radians.
    pub lies: f32,
}

const fn limb(name: &'static str, at: [f32; 3], radius: f32, half: f32, lies: f32) -> Limb {
    Limb {
        name,
        at: Vec3::from_array(at),
        radius,
        half,
        lies: lies * PI,
    }
}

const fn foot(name: &'static str, x: f32) -> Limb {
    let at = [x, boot::MIDDLE.y, boot::MIDDLE.z];
    limb(name, at, 0.0, 0.0, 0.0)
}

impl Limb {
    pub fn is_boot(&self) -> bool {
        self.radius == 0.0
    }

    /// In cubic metres.
    pub(crate) fn volume(&self) -> f32 {
        if self.is_boot() {
            return boot::VOLUME;
        }
        PI * self.radius * self.radius * (2.0 * self.half + 4.0 / 3.0 * self.radius)
    }
}

/// Which limb of [`LIMBS`] is which, named like the bones of a humanoid rig: `SPINE2` is the chest, `UP_LEGS` are
/// the thighs and `LEGS` the shins. Of a pair, the right one comes first and has the lower x, as a ragdoll faces +z.
pub const SPINE2: usize = 0;
pub const HIPS: usize = 1;
pub const HEAD: usize = 2;
pub const ARMS: [usize; 2] = [3, 4];
pub const FORE_ARMS: [usize; 2] = [5, 6];
pub const UP_LEGS: [usize; 2] = [7, 8];
pub const LEGS: [usize; 2] = [9, 10];
pub const FEET: [usize; 2] = [11, 12];

/// A figure that is [`DOLL_HEIGHT`] tall.
pub const LIMBS: [Limb; 13] = [
    limb("Spine2", [0.0, 1.42, 0.0], 0.165, 0.11, 0.0),
    limb("Hips", [0.0, 1.11, 0.0], 0.155, 0.055, 0.5),
    limb("Head", [0.0, 1.835, 0.0], 0.13, 0.035, 0.0),
    limb("RightArm", [-0.365, 1.575, 0.0], 0.06, 0.13, 0.5),
    limb("LeftArm", [0.365, 1.575, 0.0], 0.06, 0.13, 0.5),
    limb("RightForeArm", [-0.685, 1.575, 0.0], 0.055, 0.13, 0.5),
    limb("LeftForeArm", [0.685, 1.575, 0.0], 0.055, 0.13, 0.5),
    limb("RightUpLeg", [-0.12, 0.765, 0.0], 0.085, 0.175, 0.0),
    limb("LeftUpLeg", [0.12, 0.765, 0.0], 0.085, 0.175, 0.0),
    limb("RightLeg", [-0.12, 0.3, 0.0], 0.07, 0.16, 0.0),
    limb("LeftLeg", [0.12, 0.3, 0.0], 0.07, 0.16, 0.0),
    foot("RightFoot", -0.12),
    foot("LeftFoot", 0.12),
];

/// The eyes, as seen from the middle of the head of somebody who faces +z, and their radius. In metres for the
/// usual size.
pub const EYES: [Vec3; 2] = [Vec3::new(-0.05, 0.04, 0.112), Vec3::new(0.05, 0.04, 0.112)];
pub const EYE_RADIUS: f32 = 0.028;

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
/// The toes go down further than up.
const ANKLE: [[f32; 2]; 3] = [[-0.8, 1.3], [-0.2, 0.2], [-0.2, 0.2]];

pub(crate) const JOINTS: [Joint; 12] = [
    joint(
        [SPINE2, HIPS],
        [0.0, 1.245, 0.0],
        [[-0.4, 0.8], [-1.5, 1.5], [-0.3, 0.3]],
    ),
    joint(
        [SPINE2, HEAD],
        [0.0, 1.69, 0.0],
        [[-0.6, 0.6], [-1.5, 1.5], [-0.4, 0.4]],
    ),
    joint([SPINE2, ARMS[0]], [-0.2, 1.575, 0.0], SHOULDER),
    joint([SPINE2, ARMS[1]], [0.2, 1.575, 0.0], SHOULDER),
    joint(
        [ARMS[0], FORE_ARMS[0]],
        [-0.53, 1.575, 0.0],
        [[-0.1, 0.1], [0.0, 2.3], [-0.1, 0.1]],
    ),
    joint(
        [ARMS[1], FORE_ARMS[1]],
        [0.53, 1.575, 0.0],
        [[-0.1, 0.1], [-2.3, 0.0], [-0.1, 0.1]],
    ),
    joint(
        [HIPS, UP_LEGS[0]],
        [-0.12, 1.02, 0.0],
        [[-1.8, 0.4], [-0.4, 0.4], [-0.5, 0.2]],
    ),
    joint(
        [HIPS, UP_LEGS[1]],
        [0.12, 1.02, 0.0],
        [[-1.8, 0.4], [-0.4, 0.4], [-0.2, 0.5]],
    ),
    joint([UP_LEGS[0], LEGS[0]], [-0.12, 0.52, 0.0], KNEE),
    joint([UP_LEGS[1], LEGS[1]], [0.12, 0.52, 0.0], KNEE),
    joint([LEGS[0], FEET[0]], [-0.12, boot::ANKLE.y, 0.0], ANKLE),
    joint([LEGS[1], FEET[1]], [0.12, boot::ANKLE.y, 0.0], ANKLE),
];

/// Holds a point of one body at a point of another one, and lets them turn only so far.
#[derive(Clone)]
pub(crate) struct Link {
    pub ids: [u32; 2],
    /// That point as each body sees it, and how the axes of `limits` are turned there.
    pub places: [(Vec3, Quat); 2],
    /// How far that is from the material of each, in metres.
    pub gaps: [f32; 2],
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
    /// How many times bigger than [`LIMBS`] the ragdoll is.
    pub size: f32,
    /// Whether it has been dead for long enough to fade, see [`World::bury`].
    pub fades: bool,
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

/// How tall and heavy a ragdoll is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Build {
    /// In metres. It is rounded to steps of 25 cm, so that ragdolls can share their grids.
    pub height: f32,
    /// Where 1 is concrete.
    pub density: f32,
}

impl Build {
    /// How many times bigger than [`LIMBS`] it is.
    fn size(&self) -> f32 {
        let steps = (self.height / HEIGHT_STEP).round().max(1.0);
        steps * HEIGHT_STEP / DOLL_HEIGHT
    }
}

impl Default for Build {
    fn default() -> Self {
        Self {
            height: DOLL_HEIGHT,
            density: DOLL_DENSITY,
        }
    }
}

/// How heavy ragdolls are, where 1 is concrete.
pub const USUAL_DOLL_DENSITY: f32 = DOLL_DENSITY;

/// How much a ragdoll with the density of concrete weighs, where 1 is a cubic metre of it.
pub fn doll_volume() -> f32 {
    LIMBS.iter().map(Limb::volume).sum()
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

impl Piece {
    /// A boot for somebody who is this many times bigger than usual.
    fn boot(size: f32, cell: f32) -> Self {
        let middle = (boot::LOW + boot::HIGH) * 0.5;
        let box_size = (boot::HIGH - boot::LOW) * size + 4.0 * cell;
        let mut piece = Self::with_cell(box_size, cell);
        piece.carve_everywhere(|p| -size * boot::distance(p / size + middle));
        piece
    }
}

/// The limbs, each with its middle as its origin. All ragdolls of the same size share their grids.
pub(crate) fn limb_pieces(size: f32) -> Vec<Piece> {
    static KNOWN: Mutex<Vec<(f32, Vec<Piece>)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, pieces)) = known.iter().find(|(s, _)| *s == size) {
        return pieces.clone();
    }
    let pieces: Vec<Piece> = {
        // Bigger ones have more cells, but not as many as if those stayed the same.
        let cell = DOLL_CELL * size.sqrt();
        let make = |limb: &Limb| {
            let mut piece = if limb.is_boot() {
                Piece::boot(size, cell)
            } else {
                Piece::capsule(limb.radius * size, limb.half * size, 2.0 * cell, cell)
            };
            (piece.density, piece.substance) = (DOLL_DENSITY, Substance::Wood);
            piece.recentre();
            // Cuts look different from the outside, and bleed. See `blood.rs`.
            piece.keep_skin();
            piece
        };
        LIMBS.iter().map(make).collect()
    };
    known.push((size, pieces.clone()));
    pieces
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
        // Limbs count as wood when they are cut, but nobody is set on fire.
        if tower == CRATE {
            body.flammable = body.piece.substance.flammable();
        }
        body.id
    }

    /// Somebody without any strength, 2 m tall, who stands at `feet`. Returns the ids of their
    /// [limbs](LIMBS). `tower` is [`DOLL`] or [`FALLEN_PLAYER`].
    pub fn add_doll(&mut self, feet: Vec3, turn: Quat, tower: u32, velocity: Vec3) -> Vec<u32> {
        self.add_doll_of(Build::default(), feet, turn, tower, velocity)
    }

    /// The same for somebody of another height and weight.
    pub fn add_doll_of(
        &mut self,
        build: Build,
        feet: Vec3,
        turn: Quat,
        tower: u32,
        velocity: Vec3,
    ) -> Vec<u32> {
        let upright = |limb: &Limb| Quat::from_rotation_z(limb.lies);
        let size = build.size();
        let pieces = limb_pieces(size);
        let ids: Vec<u32> = (LIMBS.iter().zip(&pieces))
            .map(|(limb, piece)| {
                let mut piece = piece.clone();
                let (at, turn) = (feet + turn * limb.at * size, turn * upright(limb));
                piece.set_density(build.density);
                self.add_prop(piece, at, turn, tower, velocity)
            })
            .collect();
        if tower == DOLL {
            for (limb, &id) in ids.iter().enumerate() {
                let part = LimbPart {
                    doll: ids[SPINE2],
                    limb,
                    shift: Vec3::ZERO,
                    size,
                    fades: false,
                };
                self.limbs.insert(id, part);
            }
        }
        for joint in &JOINTS {
            // Both ends are upright where the doll stands, whichever way the limbs lie.
            let place = |n: usize| {
                let back = upright(&LIMBS[n]).inverse();
                let from_middle = Vec3::from_array(joint.at) - LIMBS[n].at;
                (back * from_middle * size, back)
            };
            let places = joint.limbs.map(place);
            let gap = |side: usize| {
                let piece = &pieces[joint.limbs[side]];
                piece.distance(places[side].0).max(0.0)
            };
            self.links.push(Link {
                ids: joint.limbs.map(|n| ids[n]),
                places,
                gaps: [gap(0), gap(1)],
                limits: joint.limits,
            });
        }
        ids
    }

    /// The eyes that ragdolls have, as far as there is still some head behind them: the body and which of
    /// [`EYES`] it is, its middle and its radius. `player` is the head of the fallen player, who faces -z.
    pub fn eyes(&self, player: Option<u32>) -> Vec<(u32, usize, Vec3, f32)> {
        let mut eyes = Vec::new();
        for body in self.bodies.iter().filter(|b| b.is_limb()) {
            let (size, shift, front) = match self.limbs.get(&body.id) {
                Some(part) if part.limb == HEAD => (part.size, part.shift, 1.0),
                None if player == Some(body.id) => (1.0, Vec3::ZERO, -1.0),
                _ => continue,
            };
            for (n, eye) in EYES.into_iter().enumerate() {
                let place = |eye: Vec3| {
                    let eye = Vec3::new(eye.x, eye.y, eye.z * front) * size;
                    (eye - shift) * body.scale
                };
                let behind = place(eye.with_z(eye.z - EYE_RADIUS));
                if body.piece.distance(behind) < 0.0 {
                    let radius = EYE_RADIUS * size * body.scale;
                    eyes.push((body.id, n, body.to_world(place(eye)), radius));
                }
            }
        }
        eyes
    }

    /// Lets everything that is left of a ragdoll fade, also what was cut off it, and its blood.
    pub(crate) fn bury(&mut self, doll: u32) {
        for part in self.limbs.values_mut().filter(|part| part.doll == doll) {
            part.fades = true;
        }
        let limbs = &self.limbs;
        let is_of_it = |id: &u32| limbs.get(id).is_some_and(|part| part.doll == doll);
        // What shrinks doesn't hold together.
        self.links.retain(|link| !link.ids.iter().any(is_of_it));
        self.buried.push(doll);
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
        let mut near = NEAR;
        if let Some(part) = self.limbs.remove(&old) {
            near *= part.size;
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
            let Some((_, id, shift)) = nearest.filter(|(gap, ..)| *gap < link.gaps[side] + near)
            else {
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
        let index: HashMap<u32, usize> =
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
