//! Things that stretch, bend and wobble, and can still be carved: jelly and rubber.
//!
//! Each has two grids. The fine one holds distances, as in any [`Piece`], but for its shape at rest: it never bends, so
//! cuts are as simple as elsewhere. Around it lies a coarse lattice of points that can move. Every cell of that
//! pulls its eight corners back towards its shape at rest, and resists being squeezed to another volume. The fine
//! shape is drawn, touched and cut wherever the lattice carries it.
//!
//! A cut that goes through a cell of the lattice doesn't remove it. Each part of the material in there gets a
//! cell of its own, which only shares corners with the neighbours that it is still joined to. So even a thin slit
//! lets the two sides part, and what isn't joined any more is a thing of its own.
//!
//! - `elastic/lattice.rs` builds the lattice, and splits up what fell apart.
//! - `elastic/skin.rs` makes the mesh to draw.
//! - `elastic/motion.rs` moves the points.
//! - `elastic/limits.rs` keeps hard blows from crumpling it.
//! - `elastic/bones.rs` has bones inside move it, for creatures.
//! - `elastic/contact.rs` is what happens where it touches other things.
//! - `elastic/cuts.rs` is what weapons do to it, and tearing.

mod bones;
pub(crate) mod contact;
mod cuts;
mod lattice;
mod limits;
mod motion;
mod skin;
#[cfg(test)]
mod tests;

use crate::{
    maths,
    physics::{SEA, World, splash},
    piece::{Bounds, Piece},
    solid::Solid,
};
use bones::Skeleton;
use glam::{Quat, UVec3, Vec3};
use lattice::Element;
use skin::Skin;

pub use bones::{Bone, Shift};
pub use contact::Pusher;
pub use skin::ElasticMesh;

/// Stands for no element.
const NONE: u32 = u32::MAX;
/// The lattice gets about this many cells, if the fine grid allows for that.
const CELLS: f32 = 1000.0;
/// A cell of the lattice is at least this many cells of the fine grid wide.
const LEAST_PER: u32 = 3;
/// The fine grid has no more nodes than this. All of them are looked at after each cut.
const MAX_SAMPLES: f32 = 150_000.0;
/// Masses are in cubic metres of concrete, which weigh this much, in kilograms.
const CONCRETE: f32 = 2400.0;
/// Mass of a cubic metre of jelly, which is mostly water.
pub(crate) const DENSITY: f32 = 1000.0 / CONCRETE;
/// Something slower than this for that long falls asleep, in metres a second and seconds.
const SLEEP_SPEED: f32 = 0.03;
const SLEEP_DELAY: f32 = 1.0;

/// How something stretches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elasticity {
    /// How hard it is to stretch, as Young's modulus in kilopascals: 30 for wobbly jelly, 1000 for soft rubber.
    pub stiffness: f32,
    /// It tears where it is stretched to this many times its length.
    pub tears_at: f32,
    /// From rigid to soft: how far any part of it can get from where it would be if it were rigid, as a share of its
    /// longest side. At 0 it doesn't bend at all.
    pub flex: f32,
}

impl Default for Elasticity {
    fn default() -> Self {
        Self {
            stiffness: 60.0,
            tears_at: 2.2,
            flex: 0.3,
        }
    }
}

/// A corner of the lattice.
#[derive(Clone, Copy, Debug, Default)]
struct Node {
    /// Where it is in the shape at rest.
    rest: Vec3,
    /// From [`Elastic::origin`]. Far from there, the tiny steps would be lost to rounding.
    at: Vec3,
    /// Where it was at the start of this substep.
    before: Vec3,
    /// Where it was at the start of the whole step, for drawing what is between two of them.
    was: Vec3,
    velocity: Vec3,
    mass: f32,
    /// 0 for one that is held by something indestructible.
    inv_mass: f32,
    pinned: bool,
}

/// One elastic thing, or a part of one that was cut off.
pub struct Elastic {
    pub id: u32,
    /// The number of the shape in the level that it came from.
    pub tower: u32,
    /// Goes up whenever its shape at rest changes, and with that the triangles of its mesh.
    pub version: u32,
    pub elasticity: Elasticity,
    pub asleep: bool,
    density: f32,
    /// Distance between the nodes of the fine grid, and how many of them go along one cell of the lattice.
    cell: f32,
    per: u32,
    /// The fine grid at rest: how many nodes, where its corner is, and the distances, which are negative inside.
    /// Each node is in the middle of its cell.
    dims: UVec3,
    corner: Vec3,
    distances: Vec<f32>,
    /// Which element of the lattice each of them moves with, or `NONE` outside.
    element_of: Vec<u32>,
    /// Which of them a cut or a tear took away.
    gone: Vec<bool>,
    /// A place in the world nearby.
    origin: Vec3,
    nodes: Vec<Node>,
    /// How it is turned as a whole.
    turn: Quat,
    elements: Vec<Element>,
    /// The sides of elements that have no neighbour, anticlockwise as seen from outside.
    faces: Vec<[u32; 4]>,
    skin: Skin,
    still_for: f32,
    /// Whether something was cut since the lattice was built.
    is_cut: bool,
    /// Steps until it can tear again.
    tear_pause: u32,
    /// What moves it from the inside, if anything does.
    skeleton: Option<Box<Skeleton>>,
    /// Shots and blades go past it, and it isn't what anybody aims at. For the body of whoever fires them.
    pub is_spared: bool,
}

impl Elastic {
    /// Where its nodes are, from some place nearby.
    pub(crate) fn node_places(&self) -> impl Iterator<Item = Vec3> {
        self.nodes.iter().map(|node| node.at)
    }

    /// Turns a piece into something elastic, at rest where it is.
    pub fn new(
        piece: &Piece,
        position: Vec3,
        rotation: Quat,
        elasticity: Elasticity,
        density: Option<f32>,
    ) -> Self {
        let size = piece.size();
        let volume = size.element_product();
        let cell = piece.cell.max(maths::cbrt(volume / MAX_SAMPLES));
        let per = (maths::cbrt(volume / CELLS) / cell).round() as u32;
        // Thin things need several cells across to bend well.
        let thin = (size.min_element() / cell / 3.0).round() as u32;
        let per = per.min(thin.max(1)).max(LEAST_PER);
        let dims = (size / cell).round().as_uvec3().max(UVec3::ONE);
        // Whole cells may not quite add up to its size.
        let corner = piece.box_centre() - dims.as_vec3() * cell * 0.5;
        let mut elastic = Self {
            id: 0,
            tower: 0,
            version: 0,
            elasticity,
            asleep: false,
            density: density.unwrap_or(DENSITY),
            cell,
            per,
            dims,
            corner,
            distances: Vec::with_capacity(dims.element_product() as usize),
            element_of: Vec::new(),
            gone: vec![false; dims.element_product() as usize],
            origin: Vec3::ZERO,
            nodes: Vec::new(),
            turn: rotation,
            elements: Vec::new(),
            faces: Vec::new(),
            skin: Skin::default(),
            still_for: 0.0,
            is_cut: false,
            tear_pause: 0,
            skeleton: None,
            is_spared: false,
        };
        for i in 0..dims.element_product() {
            let p = elastic.rest_place(elastic.sample(i as usize));
            elastic.distances.push(piece.distance(p));
        }
        elastic.build_lattice();
        elastic.origin = position;
        for node in &mut elastic.nodes {
            node.at = rotation * node.at;
            (node.before, node.was) = (node.at, node.at);
        }
        for element in &mut elastic.elements {
            element.turn = rotation;
        }
        elastic.build_skin();
        elastic
    }

    fn index(&self, s: UVec3) -> usize {
        (s.x + self.dims.x * (s.y + self.dims.y * s.z)) as usize
    }

    fn sample(&self, i: usize) -> UVec3 {
        let i = i as u32;
        let (x, i) = (i % self.dims.x, i / self.dims.x);
        UVec3::new(x, i % self.dims.y, i / self.dims.y)
    }

    /// Where a node of the fine grid is in the shape at rest.
    fn rest_place(&self, s: UVec3) -> Vec3 {
        self.corner + (s.as_vec3() + 0.5) * self.cell
    }

    /// The length of a cell of the lattice at rest.
    fn length(&self) -> f32 {
        self.per as f32 * self.cell
    }

    /// Where a point of the shape at rest is within a cell of the lattice: from 0 to 1 along each axis.
    fn share_in(&self, element: &Element, rest: Vec3) -> Vec3 {
        (rest - self.corner) / self.length() - element.cell.as_vec3()
    }

    /// A box around it.
    pub fn bounds(&self) -> Bounds {
        let first = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let nodes = self.nodes.iter();
        let (lo, hi) = nodes.fold(first, |(lo, hi), node| (lo.min(node.at), hi.max(node.at)));
        (self.origin + lo, self.origin + hi)
    }

    fn bounds_of(&self, element: &Element) -> Bounds {
        let corners = element.corners.map(|n| self.nodes[n as usize].at);
        let first = (corners[0], corners[0]);
        let (lo, hi) = (corners.iter()).fold(first, |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        (self.origin + lo, self.origin + hi)
    }

    /// Its volume at rest, in cubic metres.
    pub fn volume(&self) -> f32 {
        self.elements.iter().map(|e| e.volume).sum()
    }

    pub fn mass(&self) -> f32 {
        self.volume() * self.density
    }

    pub fn centre(&self) -> Vec3 {
        let total: f32 = self.nodes.iter().map(|n| n.mass).sum();
        self.origin + self.nodes.iter().map(|n| n.at * n.mass).sum::<Vec3>() / total
    }

    /// How many points and cells its lattice has.
    pub fn count(&self) -> (usize, usize) {
        (self.nodes.len(), self.elements.len())
    }

    /// The sides of its lattice, as a coarse shape to walk on: the corners, and the triangles between them.
    pub fn hull(&self) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        let corners = self
            .nodes
            .iter()
            .map(|node| self.origin + node.at)
            .collect();
        let halves = |&[a, b, c, d]: &[u32; 4]| [[a, b, c], [a, c, d]];
        (corners, self.faces.iter().flat_map(halves).collect())
    }

    /// Holds on to whatever is inside of something indestructible.
    fn pin(&mut self, solids: &[Solid]) {
        let mut held = vec![false; self.nodes.len()];
        for (i, &element) in self.element_of.iter().enumerate() {
            if element == NONE {
                continue;
            }
            let rest = self.rest_place(self.sample(i));
            let element = &self.elements[element as usize];
            let weights = lattice::weights(self.share_in(element, rest));
            let at = self.blend(element, &weights);
            if solids.iter().any(|s| s.surface(at).0 < -0.5 * self.cell) {
                for (n, weight) in element.corners.iter().zip(weights) {
                    held[*n as usize] |= weight > 0.12;
                }
            }
        }
        for (node, held) in self.nodes.iter_mut().zip(held) {
            node.pinned = held;
        }
        self.weigh();
    }

    /// Makes it softer, stiffer or heavier.
    pub(crate) fn become_like(&mut self, elasticity: Elasticity, density: f32) {
        if (self.elasticity, self.density) != (elasticity, density) {
            (self.elasticity, self.density) = (elasticity, density);
            self.weigh();
            self.wake();
        }
    }

    /// Lets go of what sleeps.
    pub fn wake(&mut self) {
        self.asleep = false;
        self.still_for = 0.0;
    }
}

impl World {
    /// Puts something elastic into the world. Where it is inside of something indestructible, it is held.
    pub fn add_elastic(&mut self, mut elastic: Elastic, tower: u32) -> u32 {
        let id = self.next_id();
        (elastic.id, elastic.tower) = (id, tower);
        elastic.pin(&self.solids);
        self.elastics.push(elastic);
        id
    }

    /// Moves everything elastic by one step, and pushes what it touches. Comes before the bodies move.
    pub(crate) fn step_elastics(&mut self, dt: f32) {
        let drowned = &mut self.drowned;
        self.elastics.retain(|e| {
            let (lo, hi) = e.bounds();
            let is_above = lo.y + hi.y > 2.0 * SEA;
            if !is_above {
                drowned.push(splash(e.bounds()));
            }
            is_above
        });
        if self.elastics.is_empty() {
            return;
        }
        self.tear_elastics();
        self.mend_elastics();
        self.move_elastics(dt);
    }
}
