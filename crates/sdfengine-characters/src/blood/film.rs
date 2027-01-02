//! The surface of the blood: a fine grid of distances to it, positive outside, in blocks that only exist where there
//! is blood. Only blocks in which something moved are worked out again.
//!
//! Puddles are thinner than a cell. That is no problem for distances: the surface runs between the last node in the
//! floor and the first one above it, at whatever height they say. For each node, the drops around it tell how
//! deep the blood is there and how high the node is above the surface that they lie on. Drops in the air
//! are short streaks that melt together where they come close.

use super::{Drop, HOVER, REACH, spread_squared};
use glam::{IVec3, Vec3};
use sdfengine_core::{
    collections::{HashMap, HashSet},
    maths,
    water_surface::{self, CHUNK, RIM, SIDE, Sample, Surface},
};
use std::collections::VecDeque;

/// Distance between the nodes, in metres.
const CELL: f32 = 0.01;
/// Size of a block.
const BLOCK: f32 = CELL * CHUNK as f32;
/// Blocks that are worked out again per step, at most: those that something flies or moves fast through, and those
/// with puddles, which change slowly. The others wait for their turn. If many of the first kind wait, it is one in
/// [`HURRY`] of them, up to `MOST_HURRIED`, so that what is drawn doesn't trail behind. Blocks that all blood has left don't wait, or it would seem to hang
/// in the air there.
const MOST_MOVING: usize = 20;
const MOST_HURRIED: usize = 60;
const HURRY: usize = 4;
const MOST_LYING: usize = 8;
/// Distances are only tracked this close to the surface.
const BAND: f32 = 2.0 * CELL;
/// Film that is thinner than this doesn't show, in metres. Up to the second depth it looks thinner than it is, which
/// gives puddles a rounder edge.
const THINNEST: f32 = 0.0006;
const FULL: f32 = 0.003;
/// Drops in the air: their radius in metres, how long their streaks are in seconds of flight, and how close they
/// have to be to melt together. Any thinner, and they would slip between the nodes.
const RADIUS: f32 = 0.0095;
const STREAK: f32 = 0.012;
const MELT: f32 = 0.003;
/// Further away than this, they don't count.
const MELT_REACH: f32 = 4.0 * MELT;

/// The place of a block in the grid.
pub type BlockId = IVec3;

#[derive(Default)]
pub(super) struct Film {
    /// Blocks in which something flies or moves fast, and in which something lies, that moved.
    moving: Queue,
    lying: Queue,
    /// Blocks with something in them.
    filled: HashSet<BlockId>,
    /// New meshes that nobody asked for yet.
    changes: HashMap<BlockId, Surface>,
}

/// Blocks in the order in which it is their turn.
#[derive(Default)]
struct Queue {
    order: VecDeque<BlockId>,
    known: HashSet<BlockId>,
}

impl Queue {
    fn add(&mut self, block: BlockId) {
        if self.known.insert(block) {
            self.order.push_back(block);
        }
    }

    /// Leaves out all blocks but those.
    fn keep(&mut self, stays: impl Fn(&BlockId) -> bool) {
        self.order.retain(&stays);
        self.known.retain(&stays);
    }

    fn take(&mut self, most: usize) -> impl Iterator<Item = BlockId> {
        let count = self.order.len().min(most);
        let Self { order, known } = self;
        order.drain(..count).inspect(|block| {
            known.swap_remove(block);
        })
    }
}

/// The nodes that a drop can change, as the first and the last.
fn nodes_of(drop: &Drop) -> (IVec3, IVec3) {
    let (lo, hi) = match drop.footing {
        Some(footing) => {
            // A flat disc.
            let n = footing.normal;
            let half = (Vec3::ONE - n * n).max(Vec3::ZERO);
            let half = Vec3::new(half.x.sqrt(), half.y.sqrt(), half.z.sqrt()) * REACH;
            let half = half + n.abs() * BAND;
            (drop.at - half, drop.at + half)
        }
        None => {
            let tail = tail_of(drop);
            let reach = RADIUS + MELT_REACH;
            (drop.at.min(tail) - reach, drop.at.max(tail) + reach)
        }
    };
    let node = |p: Vec3| p / CELL - 0.5;
    (node(lo).ceil().as_ivec3(), node(hi).floor().as_ivec3())
}

fn tail_of(drop: &Drop) -> Vec3 {
    drop.at - drop.velocity * STREAK
}

/// The blocks that need to know about a drop. They look one node past their own on each side.
fn blocks_of(drop: &Drop) -> impl Iterator<Item = BlockId> + use<> {
    let (lo, hi) = nodes_of(drop);
    let side = IVec3::splat(CHUNK as i32);
    let (lo, hi) = ((lo - RIM).div_euclid(side), (hi + RIM).div_euclid(side));
    let all = (lo.x..=hi.x).flat_map(move |x| (lo.y..=hi.y).map(move |y| (x, y)));
    all.flat_map(move |(x, y)| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z)))
}

impl Film {
    /// Has the surface around a drop worked out again.
    pub fn note(&mut self, drop: &Drop) {
        let is_flying = drop.footing.is_none();
        self.add(drop, is_flying);
    }

    /// The same for a drop that lies on something, but moves too fast to wait for its turn among the puddles.
    pub fn note_moving(&mut self, drop: &Drop) {
        self.add(drop, true);
    }

    fn add(&mut self, drop: &Drop, is_moving: bool) {
        let queue = if is_moving {
            &mut self.moving
        } else {
            &mut self.lying
        };
        for block in blocks_of(drop) {
            queue.add(block);
        }
    }

    /// Whether nothing waits to be worked out.
    #[cfg(test)]
    pub fn is_done(&self) -> bool {
        self.moving.order.is_empty() && self.lying.order.is_empty()
    }

    pub fn take_changes(&mut self) -> Vec<(BlockId, Surface)> {
        self.changes.drain(..).collect()
    }

    /// Works out the blocks whose turn it is, and clears those with nothing left in them.
    pub fn rebuild(&mut self, drops: &[Drop]) {
        let waiting = self.moving.order.iter().chain(&self.lying.order);
        let mut inside: HashMap<BlockId, Vec<u32>> =
            waiting.map(|&block| (block, Vec::new())).collect();
        if inside.is_empty() {
            return;
        }
        for (i, drop) in drops.iter().enumerate() {
            for block in blocks_of(drop) {
                if let Some(inside) = inside.get_mut(&block) {
                    inside.push(i as u32);
                }
            }
        }
        // That takes no time, so all of them get their turn at once. Whatever runs leaves a long trail of them.
        for block in inside.iter().filter(|(_, drops)| drops.is_empty()) {
            self.show(*block.0, Surface::default());
        }
        inside.retain(|_, drops| !drops.is_empty());
        self.moving.keep(|block| inside.contains_key(block));
        self.lying.keep(|block| inside.contains_key(block));

        let hurried = (self.moving.order.len() / HURRY).clamp(MOST_MOVING, MOST_HURRIED);
        let turn = self.moving.take(hurried);
        let turn: HashSet<BlockId> = turn.chain(self.lying.take(MOST_LYING)).collect();
        for block in turn {
            let inside = inside[&block].iter().map(|&i| &drops[i as usize]);
            let first = block.as_vec3() * BLOCK + (0.5 - RIM as f32) * CELL;
            self.show(
                block,
                water_surface::build(samples(block, inside), first, CELL),
            );
        }
    }

    /// Replaces the mesh of a block.
    fn show(&mut self, block: BlockId, surface: Surface) {
        let was_filled = if surface.positions.is_empty() {
            self.filled.swap_remove(&block)
        } else {
            self.filled.insert(block);
            true
        };
        if was_filled {
            self.changes.insert(block, surface);
        }
    }
}

/// The blood that lies on surfaces which face about the same way.
struct Layer {
    /// For each node, how deep the blood is, and the sum of the heights above the surface, weighted with the depths
    /// that each drop adds.
    nodes: Vec<(f32, f32)>,
}

/// The nodes of a block, as `water_surface.rs` wants them.
fn samples<'a>(block: BlockId, drops: impl Iterator<Item = &'a Drop>) -> Vec<Sample> {
    let first = block * CHUNK as i32 - RIM;
    let last = first + SIDE as i32 - 1;
    // Floors and walls next to each other would confuse each other, so they are apart: up, down and so on.
    let mut layers: [Option<Layer>; 6] = Default::default();
    // The sum that a smooth minimum is made from.
    let mut flying: Option<Vec<f32>> = None;
    for drop in drops {
        let (lo, hi) = nodes_of(drop);
        let (lo, hi) = (lo.max(first), hi.min(last));
        let visit = |visit: &mut dyn FnMut(usize, Vec3)| {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let n = IVec3::new(lo.x, y, z) - first;
                    let start = n.x + SIDE as i32 * (n.z + SIDE as i32 * n.y);
                    for x in lo.x..=hi.x {
                        let p = (IVec3::new(x, y, z).as_vec3() + 0.5) * CELL;
                        visit((start + x - lo.x) as usize, p);
                    }
                }
            }
        };
        if let Some(footing) = drop.footing {
            let axis = footing.normal.abs().max_position();
            let side = axis * 2 + usize::from(footing.normal[axis] < 0.0);
            let layer = layers[side].get_or_insert_with(|| Layer {
                nodes: vec![(0.0, 0.0); SIDE.pow(3)],
            });
            visit(&mut |i, p| {
                let from = p - drop.at;
                let height = from.dot(footing.normal);
                let square = from.length_squared() - height * height;
                if height.abs() <= BAND && square < REACH * REACH {
                    let depth = drop.volume * spread_squared(square);
                    layer.nodes[i].0 += depth;
                    layer.nodes[i].1 += depth * height;
                }
            });
        } else {
            let tail = tail_of(drop);
            let way = drop.at - tail;
            let square = way.length_squared().max(1e-12);
            let flying = flying.get_or_insert_with(|| vec![0.0; SIDE.pow(3)]);
            visit(&mut |i, p| {
                let share = ((p - tail).dot(way) / square).clamp(0.0, 1.0);
                let distance = p.distance(tail + way * share) - RADIUS;
                if distance < MELT_REACH {
                    flying[i] += maths::exp(-distance / MELT);
                }
            });
        }
    }

    let distance = |i: usize| {
        let mut nearest = flying.as_ref().map_or(BAND, |sum| {
            if sum[i] > 0.0 {
                -MELT * maths::ln(sum[i])
            } else {
                BAND
            }
        });
        for layer in layers.iter().flatten() {
            let (depth, sum) = layer.nodes[i];
            if depth > 1e-6 {
                let shown = ((depth - THINNEST) / (FULL - THINNEST)).clamp(0.0, 1.0);
                let shown = depth * shown * (2.0 - shown) - THINNEST * (1.0 - shown);
                nearest = smooth_min(nearest, sum / depth + HOVER - shown);
            }
        }
        nearest
    };
    (0..SIDE.pow(3))
        .map(|i| {
            let distance = distance(i).clamp(-BAND, BAND);
            Sample {
                density: 0.5 - distance / (2.0 * BAND),
                // Nobody sees the underside of a puddle.
                wall: distance < -1.3 * CELL,
                ..Sample::default()
            }
        })
        .collect()
}

/// The smaller of two distances, with a round transition from one to the other.
fn smooth_min(a: f32, b: f32) -> f32 {
    let close = (1.0 - (a - b).abs() / CELL).max(0.0);
    a.min(b) - 0.25 * close * close * CELL
}
