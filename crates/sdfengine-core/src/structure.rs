//! Buildings: carvable boxes that touch, and so hold each other up.
//!
//! Where two boxes touch, points on the contact are remembered as a weld. Everything that is welded
//! together, glass included, is one unit until carving takes away the material at every point of a
//! weld. Whatever is no longer joined to the part that stands on the ground falls, moving as one
//! until it hits something. `frame.rs` decides whether what is left standing can carry its load.

use crate::collections::{HashMap, HashSet};
use crate::{
    bonds::{Bonds, are_bonded},
    chunks,
    elastic::{Elastic, Elasticity},
    fade::FadeRule,
    foliage::Foliage,
    glazing,
    hinges::Hanging,
    level::{BoxShape, Carvable, Cut, Level},
    maths,
    overlaps::Overlap,
    physics::{Body, CRACK_PAUSE, Contact, Effect, World},
    piece::{Burden, Piece},
    rubble::{LUMP, is_lump},
    substance::Substance,
    surface_style::SurfaceStyles,
    timing,
};
use glam::{Mat3, Quat, UVec3, Vec2, Vec3};
use std::sync::Arc;

/// Boxes with more grid cells than this along a side are built from several segments, because a
/// browser can only draw grids of up to 256 nodes...
const MAX_SIDE: u32 = 254;
/// ...no longer than this, in cells. Shorter ones are quicker to carve, but there are more to draw.
const SEGMENT: u32 = 120;
/// Glass at least this thick is a solid tower, and carries things as concrete does. In metres.
const SOLID_GLASS: f32 = 4.0;
/// Columns with more grid nodes than this are stacked from several segments, so that a hole in one
/// doesn't mean going through all of them.
const MAX_COLUMN_NODES: f32 = 600_000.0;
/// When a column gives way, this height of it is lost on the side under the most stress, up to this
/// far past the middle, and out to this distance.
const BUCKLE_HEIGHT: f32 = 6.0;
/// Solid glass is so wide that it would only sit down in a gap that low. There the height is this
/// share of the width.
const GLASS_BUCKLE: f32 = 0.5;
const BUCKLE_PAST: f32 = 6.0;
/// In thin columns, neither is more than this share of the width.
const THIN_BUCKLE: f32 = 0.35;
const BUCKLE_REACH: f32 = 60.0;
/// When solid glass comes to rest on its stump, this much breaks away under the side it leans to.
const UNDERMINE_DEPTH: f32 = 8.0;
/// A contact that is thinner than this is flat. Otherwise one body goes through the other.
const FLAT: f32 = 0.2;
/// Distance between the points of a weld.
const WELD_SPACING: f32 = 2.0;
/// A weld around something like a window has no more points than about this.
const MAX_INSET_POINTS: usize = 150;
/// Building parts that hit something with their edge are ground to dust there, if they are faster
/// than this. Glass goes first and barely resists.
const COLUMN_CRUSH_SPEED: f32 = 5.0;
const GLASS_CRUSH_SPEED: f32 = 1.0;
/// A floor comes off when a building at least this many times heavier lands on it, or the other way
/// round, faster than this.
const SHEAR_SPEED: f32 = 1.5;
const SHEAR_WEIGHT: f32 = 2.0;
/// Glass, floors and rubble can't hold up something this many times heavier, however gently it
/// comes down. Rubble is broken up, and glass turns to dust once it is small.
const HOPELESS_WEIGHT: f32 = 20.0;
/// Glass under a building or that lands hard breaks into quarters, until it is down to this many cubic
/// metres. For concrete that is [`LUMP`].
const PANE_RUBBLE: f32 = 12.0;
/// Panes of this many square metres are ground to dust under a building, and bits of solid glass of
/// this many cubic metres as well.
const PANE_DUST: f32 = 2.0;
const DUST: f32 = 4.0;
/// How much of a column, or of a sheet of glass, goes at a time, in metres.
const COLUMN_CRUSH_DEPTH: f32 = 6.0;
const GLASS_CRUSH_DEPTH: f32 = 3.0;
/// A falling building comes apart wherever it is brought to a stop from more than this speed.
const SHOCK_SPEED: f32 = 22.0;
/// A cluster of at least this many bodies is part of a building, and not just rubble.
const TOP_HEAVY: usize = 8;
/// So is one with fewer bodies if it has at least this mass, such as a tower of solid glass.
const MASSIVE: f32 = 5_000.0;
/// They are crushed this far to either side of the hit. Less than the whole width of a column, so
/// that a building sinks in on one side and starts to lean.
const CRUSH_REACH: f32 = 10.0;
/// The end of a column is only crushed under something at least this many times heavier than what that
/// grinds away.
const CRUSH_WEIGHT: f32 = 2.0;
/// Speed that a falling building keeps when a column is crushed.
const CRUSH_KEEPS: f32 = 0.85;
/// Each one costs time, and what is left out is still there in the next step.
const MAX_CRUSHES_PER_STEP: usize = 6;
/// The same for what props up the cut-off top of a building. That happens only about once a second.
const MAX_UNDERMINED: usize = 24;
/// What a body does in a building.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Column,
    Slab,
    Cladding,
    /// Ice cream, which sticks to anything and holds up nothing. See `scoops.rs`. So do indestructible things that
    /// are attached to something.
    Scoop,
}

/// A carvable box, cylinder or mesh to build with.
#[derive(Clone)]
pub struct Block {
    /// For a mesh, the box around it.
    pub shape: BoxShape,
    /// The solid mesh, with the middle of that box as its origin.
    pub mesh: Option<Arc<Piece>>,
    /// Whether its pieces should remember where the outside was. See [`crate::piece::Skin`].
    pub keep_skin: bool,
    /// Whether nothing can be seen through it.
    pub opaque: bool,
    /// What it is made of. Concrete can carry things. Glass only hangs on them, unless it is very thick.
    pub substance: Substance,
    /// Mass of a cubic metre, if that isn't up to its substance.
    pub density: Option<f32>,
    /// Whether its surface is smooth or faceted.
    pub style: SurfaceStyles,
    /// Distance between the nodes of its carving grid, in metres.
    pub cell: f32,
    /// What it can carry and how it breaks, if that isn't up to its substance.
    pub strength: Option<f32>,
    pub crumble: Option<f32>,
    /// How fast it burns, where wood has 1. See `fire.rs`.
    pub flammable: f32,
    /// Whether it is made of leaves. Thin ones burn as a whole, see `foliage.rs`.
    pub is_leafy: bool,
    /// How much it resists sliding, if it is laid on others and not fused to them. See `masonry.rs`.
    pub friction: Option<f32>,
    /// How much its surface resists that, if it isn't as usual.
    pub surface_friction: Option<f32>,
    /// How well it takes prints, if that isn't up to its substance.
    pub imprint: Option<f32>,
    /// Which of its sides are fused to what they touch.
    pub bonds: Bonds,
    /// Whether it is set into what it overlaps, like a window into a wall.
    pub inset: bool,
    /// How it hangs, if it is a door.
    pub hinge: Option<Hanging>,
    /// Whether nothing can cut or break it.
    pub unbreakable: bool,
    /// The number of the block that this one is attached to. Then it is joined to that and to nothing else.
    pub attached_to: Option<usize>,
    /// How it stretches, if it does. Then it is no body, and takes up no space in others.
    pub elastic: Option<Elasticity>,
}

/// Two bodies that hold on to each other.
#[derive(Clone)]
pub struct Weld {
    pub ids: [u32; 2],
    /// Points on the contact, relative to the centre of mass of each of the two.
    pub points: Vec<[Vec3; 2]>,
    /// The part of the contact that each point stands for, in square metres.
    pub share: f32,
    /// The way across a flat contact, from the first body to the second, as the first one sees it.
    /// Zero if one goes through the other, like a pillar through a floor.
    pub normal: Vec3,
}

impl Weld {
    /// Joins two bodies at these points, each given relative to both centres of mass.
    pub fn new(ids: [u32; 2], points: Vec<[Vec3; 2]>) -> Self {
        Self {
            ids,
            points,
            share: 0.0,
            normal: Vec3::ZERO,
        }
    }

    /// The number of points that hold.
    pub fn strength(&self) -> usize {
        self.points.len()
    }
}

/// Something that takes up space in others.
struct Filling<'a> {
    /// What it is the space of, with its number, unless it is a cut.
    block: Option<(u32, &'a Block)>,
    /// Its box, and what it is if not just that.
    shape: BoxShape,
    mesh: Option<&'a Piece>,
    /// Whether it leaves a hole that can be looked into: a cut, or something set into the others, which
    /// may be glass.
    opens: bool,
}

impl Block {
    /// Whether the two hold on to each other where they touch.
    pub(crate) fn is_fused_to(&self, other: &Self) -> bool {
        are_bonded((&self.shape, &self.bonds), (&other.shape, &other.bonds))
    }

    /// Its shape as one piece, with the middle of its box as the origin.
    fn whole_piece(&self) -> Piece {
        if let Some(mesh) = &self.mesh {
            return (**mesh).clone();
        }
        let mut piece = Piece::with_cell(self.shape.size, self.cell);
        if self.shape.round {
            piece.make_round(Vec3::ZERO, self.shape.size.x * 0.5);
        }
        piece
    }

    /// The space that it takes up in others, as block number `tower`.
    fn filling(&self, tower: usize) -> Filling<'_> {
        let mut shape = self.shape;
        if self.inset && self.mesh.is_none() {
            // Its grid has whole cells only. The hole for it has to be just as big, or it hangs loose.
            let snapped = (shape.size / self.cell).round().max(Vec3::ONE) * self.cell;
            shape.size = if shape.round {
                shape.size.with_y(snapped.y)
            } else {
                snapped
            };
        }
        Filling {
            block: Some((tower as u32, self)),
            shape,
            mesh: self.mesh.as_deref(),
            opens: self.inset,
        }
    }
}

impl World {
    /// Builds what is in a level, except for its water. Carvable shape number i becomes tower i. The
    /// solids move into the world, and the rest of the level stays, for drawing it.
    pub fn from_level(level: &mut Level) -> Self {
        let mut world = Self::default();
        world.ground = false;
        world.solids = std::mem::take(&mut level.solids);
        world.fade_rule = level.fade.change(FadeRule::USUAL);
        world.patch_limits = level.patch_limits;
        for plan in &level.snow {
            world.snow.add_layer(plan);
        }
        level.refine_imprintable();
        let block = |carvable: &Carvable| Block {
            shape: carvable.shape,
            substance: carvable.substance(),
            density: carvable.density,
            mesh: carvable.mesh.clone(),
            keep_skin: carvable.mesh.is_some()
                || carvable.inside.is_some()
                || (carvable.shape.round && carvable.style.differ()),
            opaque: carvable.surface.opacity >= 1.0,
            style: carvable.style,
            cell: carvable.cell,
            strength: carvable.strength,
            crumble: carvable.crumble,
            flammable: carvable.flammable,
            is_leafy: carvable.surface.is_leafy,
            friction: carvable.friction,
            surface_friction: carvable.surface_friction,
            imprint: carvable.imprint,
            bonds: carvable.bonds,
            inset: carvable.inset,
            hinge: carvable.hinge,
            unbreakable: carvable.unbreakable,
            attached_to: carvable.attached_to,
            elastic: carvable.elastic,
        };
        let blocks: Vec<Block> = level.carvables.iter().map(block).collect();
        world.build(&blocks, &level.cuts);
        // Once everything is there that they can hang from.
        for (n, (plan, _)) in level.strings.iter().enumerate() {
            world.add_strings(plan, n as u32);
        }
        world
    }

    /// Adds boxes, and joins those that touch. Where two overlap, the bigger one takes up the
    /// space, but upright ones go before flat ones. `cuts` are left empty in all of them, and
    /// after that come those that are set into others. Number i of `blocks` becomes tower i.
    pub fn build(&mut self, blocks: &[Block], cuts: &[Cut]) {
        let blocks = &join_walls(blocks)[..];
        // Which blocks are pushed into which others, by their numbers.
        let mut overlaps = Vec::new();
        let volume = |i: usize| blocks[i].shape.size.element_product();
        for (i, block) in blocks.iter().enumerate() {
            if let Some(elasticity) = block.elastic {
                let shape = &block.shape;
                let piece = block.whole_piece();
                let elastic = Elastic::new(
                    &piece,
                    shape.centre,
                    shape.rotation,
                    elasticity,
                    block.density,
                );
                self.add_elastic(elastic, i as u32);
                continue;
            }
            // Pillars go through floors, however big those are.
            let rank = |i: usize| {
                let size = blocks[i].shape.size;
                // A mesh makes way for simple shapes, so that a rock can be sunk into the floor.
                let simple = blocks[i].mesh.is_none();
                if blocks[i].inset {
                    // Nothing goes before these but smaller ones, like the glass in a window frame.
                    return (true, false, false, -volume(i));
                }
                (false, simple, size.y >= size.x.min(size.z), volume(i))
            };
            let bigger = (0..blocks.len())
                .filter(|&j| blocks[j].elastic.is_none())
                .filter(|&j| rank(j) > rank(i) || (rank(j) == rank(i) && j < i))
                .map(|j| blocks[j].filling(j));
            // What is set into a hole is there to stay.
            let cuts = cuts.iter().filter(|_| !block.inset).map(|cut| Filling {
                block: None,
                shape: cut.shape,
                mesh: cut.mesh.as_deref(),
                opens: true,
            });
            let fillings: Vec<Filling> = bigger.chain(cuts).collect();
            let inside = self.add_block(i as u32, block, &fillings);
            overlaps.extend(inside.into_iter().map(|j| (i as u32, j)));
        }
        self.note_overlaps(&overlaps);

        let bounds: Vec<_> = self.bodies.iter().map(Body::bounds).collect();
        let towers: Vec<usize> = self.bodies.iter().map(|b| b.tower as usize).collect();
        let fused = |a: usize, b: usize| {
            let [a, b] = [a, b].map(|i| &blocks[towers[i]]);
            // The segments of a big object always are.
            std::ptr::eq(a, b) || a.is_fused_to(b)
        };
        let is_attached = |i: usize| blocks[towers[i]].attached_to.is_some();
        for a in 0..self.bodies.len() {
            for b in a + 1..self.bodies.len() {
                if is_attached(a) || is_attached(b) {
                    continue;
                }
                let apart = (bounds[a].0 - 0.1).cmpgt(bounds[b].1).any()
                    || (bounds[b].0 - 0.1).cmpgt(bounds[a].1).any();
                let laid = self.bodies[a].is_laid() || self.bodies[b].is_laid();
                let hangs = [a, b].iter().any(|&i| blocks[towers[i]].hinge.is_some());
                if !apart && !laid && !hangs && fused(a, b) {
                    let insets = [a, b].into_iter().filter(|&i| blocks[towers[i]].inset);
                    // The smaller one is set into the bigger one, if both are.
                    let inset =
                        insets.min_by(|&a, &b| volume(towers[a]).total_cmp(&volume(towers[b])));
                    let [one, other] = [a, b].map(|i| &self.bodies[i]);
                    let weld = match inset {
                        Some(i) if i == a => weld_inset(one, other),
                        Some(_) => weld_inset(other, one),
                        None => weld(one, other),
                    };
                    self.welds.extend(weld);
                }
            }
        }
        // A box that touches no other is an ordinary body, unless it is planted in the ground.
        for i in 0..self.bodies.len() {
            let id = self.bodies[i].id;
            let body = &self.bodies[i];
            // It can be switched off, like the bond with anything else.
            let holds = blocks[body.tower as usize].bonds.hold_below(body.rotation);
            let planted = holds && !body.is_laid() && self.is_sunk(body);
            if planted || self.welds.iter().any(|weld| weld.ids.contains(&id)) {
                let grounded = holds && self.is_grounded(body);
                let body = &mut self.bodies[i];
                // A segment does what the whole box does, whatever its own proportions.
                let size = blocks[body.tower as usize].shape.size;
                let part = if !body.is_concrete() && size.min_element() < SOLID_GLASS {
                    Part::Cladding
                } else if size.y >= size.x.min(size.z) {
                    Part::Column
                } else {
                    Part::Slab
                };
                body.part = Some(part);
                body.founded = planted || (grounded && part != Part::Cladding);
            }
        }
        self.attach(blocks);
        self.regroup();
        // Whatever isn't fused to something that stands may lie on it.
        for body in self.bodies.iter_mut().filter(|b| !b.anchored) {
            body.unmoved = true;
        }
        // Nothing is damaged yet. Looking at everything once now saves time at the first shot.
        self.unchecked.clear();
        self.measure_blocks();
        self.lay_blocks();
        self.hang_doors(blocks);
    }

    /// Remembers which bodies overlap, given the numbers of their blocks: the one that gives way, and the other.
    fn note_overlaps(&mut self, blocks: &[(u32, u32)]) {
        let mut ids: HashMap<u32, Vec<u32>> = HashMap::default();
        for body in &self.bodies {
            ids.entry(body.tower).or_default().push(body.id);
        }
        // Big blocks have several segments, and it doesn't matter if some of those don't overlap.
        for (one, other) in blocks {
            let [one, other] = [one, other].map(|tower| ids.get(tower).into_iter().flatten());
            let pairs = one.flat_map(|&a| other.clone().map(move |&b| (a, b)));
            let pairs = pairs.map(|(gives_way, to)| Overlap { gives_way, to });
            self.overlaps.extend(pairs);
        }
    }

    /// Joins what is attached to something to that, even if the two don't quite touch. It sticks to it as ice cream
    /// does, and like that it holds up nothing. So a block or a crate stays what it is.
    fn attach(&mut self, blocks: &[Block]) {
        for (tower, block) in blocks.iter().enumerate() {
            let Some(to) = block.attached_to else {
                continue;
            };
            let of = |tower: usize| {
                self.bodies
                    .iter()
                    .filter(move |b| b.tower as usize == tower)
            };
            let mut welds = Vec::new();
            for one in of(tower) {
                let touching = of(to).filter_map(|other| weld_inset(one, other));
                let before = welds.len();
                welds.extend(touching);
                if welds.len() > before {
                    continue;
                }
                let gap = |body: &Body, p: Vec3| body.piece.distance(body.to_local(p)).abs();
                let points = of(to).flat_map(|other| {
                    let shell = other.piece.shell.iter();
                    shell.map(move |&q| (other, q, gap(one, other.to_world(q))))
                });
                if let Some((other, q, _)) = points.min_by(|a, b| a.2.total_cmp(&b.2)) {
                    let p = one.to_local(other.to_world(q));
                    let area = maths::powi(one.piece.cell, 2);
                    welds.push(Weld {
                        share: area,
                        ..Weld::new([one.id, other.id], vec![[p, q]])
                    });
                }
            }
            self.welds.extend(welds);
            for body in self.bodies.iter_mut().filter(|b| b.tower as usize == tower) {
                body.part = Some(Part::Scoop);
                body.founded = false;
            }
        }
    }

    /// Hangs up what has a `hinge`. What finds nothing to hang on is an ordinary body.
    fn hang_doors(&mut self, blocks: &[Block]) {
        let doors: Vec<(u32, Hanging)> = (self.bodies.iter())
            .filter_map(|b| Some((b.id, blocks[b.tower as usize].hinge?)))
            .collect();
        for (door, hanging) in doors {
            self.hang_door(door, hanging);
        }
    }

    /// Adds what is left of a block. `fillings` take up some of its space. Returns the numbers of the blocks that
    /// do so only once they come apart, see `overlaps.rs`.
    fn add_block(&mut self, tower: u32, block: &Block, fillings: &[Filling]) -> Vec<u32> {
        let mut inside = Vec::new();
        let shape = block.shape;
        let cell = block.cell;
        let cells = (shape.size / cell).round().as_uvec3().max(UVec3::ONE);
        let mut segments = cells.map(|cells| {
            if cells > MAX_SIDE {
                cells.div_ceil(SEGMENT)
            } else {
                1
            }
        });
        if cells.y >= cells.x.min(cells.z) {
            let nodes = cells.as_vec3().element_product() / (segments.x * segments.z) as f32;
            segments.y = segments.y.max((nodes / MAX_COLUMN_NODES).ceil() as u32);
        }
        let corner = cells.as_vec3() * -0.5 * cell;
        for z in 0..segments.z {
            for y in 0..segments.y {
                for x in 0..segments.x {
                    let n = UVec3::new(x, y, z);
                    let (lo, hi) = (cells * n / segments, cells * (n + 1) / segments);
                    let mut piece = match &block.mesh {
                        // All of it, so it can share the grid until something cuts it.
                        Some(mesh) if segments == UVec3::ONE => (**mesh).clone(),
                        Some(mesh) => mesh.section(lo, hi),
                        None => Piece::with_cell((hi - lo).as_vec3() * cell, cell),
                    };
                    piece.tower_corner = lo.as_vec3() * cell;
                    piece.substance = block.substance;
                    piece.style = block.style;
                    piece.set_density(block.density.unwrap_or(block.substance.density()));
                    let middle = corner + (lo + hi).as_vec3() * 0.5 * cell;
                    let mut position = shape.centre + shape.rotation * middle;

                    let back = shape.rotation.inverse();
                    let mut cut = block.mesh.is_some();
                    if shape.round {
                        let radius = shape.size.x * 0.5;
                        cut = piece.make_round(back * (shape.centre - position), radius);
                    }
                    let mut has_opening = shape.round || block.mesh.is_some();
                    // Whether something may have cut it in two.
                    let mut opened = false;
                    let mut carve = |piece: &mut Piece, filling: &Filling| {
                        let hole = &filling.shape;
                        let centre = back * (hole.centre - position);
                        let (turn, half) = (back * hole.rotation, hole.size * 0.5);
                        let removed = if let Some(mesh) = filling.mesh {
                            piece.carve_piece(centre, turn, mesh)
                        } else if hole.round {
                            piece.carve_round(centre, turn, half)
                        } else {
                            piece.carve_box(centre, turn, half)
                        };
                        cut |= removed;
                        opened |= removed && filling.opens;
                    };
                    // Those that can wait, because nobody sees them in there.
                    let mut hidden = Vec::new();
                    for filling in fillings {
                        let can_wait = piece.model().is_some()
                            && filling
                                .block
                                .zip(filling.mesh)
                                .is_some_and(|((_, other), mesh)| {
                                    let centre = back * (filling.shape.centre - position);
                                    let turn = back * filling.shape.rotation;
                                    block.may_overlap_with(other)
                                        && piece.overlaps(centre, turn, mesh)
                                        && piece.hides(centre, turn, mesh)
                                });
                        if can_wait {
                            hidden.push(filling);
                        } else {
                            carve(&mut piece, filling);
                        }
                    }
                    if block.mesh.is_some() && piece.model().is_none() {
                        // It has a grid of its own now anyway, so there is nothing to wait for.
                        (hidden.drain(..)).for_each(|filling| carve(&mut piece, filling));
                    }
                    inside.extend(hidden.iter().filter_map(|f| Some(f.block?.0)));
                    has_opening |= opened;
                    if cut {
                        // Buildings repeat themselves, and copies share their memory.
                        let same = self.bodies.iter().find(|b| {
                            b.piece.tower_corner == piece.tower_corner
                                && b.piece.cell == piece.cell
                                && b.piece.substance == piece.substance
                                && b.piece.density == piece.density
                                && b.piece.style == piece.style
                                && b.piece.looks_like(&piece)
                        });
                        let before = piece.min;
                        if let Some(same) = same {
                            piece = same.piece.clone();
                        } else {
                            piece.recentre();
                        }
                        position += shape.rotation * (before - piece.min);
                        let is_known =
                            |skin: &Arc<crate::piece::Skin>| Arc::ptr_eq(&skin.grid, &piece.grid);
                        if block.keep_skin && !piece.skin.as_ref().is_some_and(is_known) {
                            piece.keep_skin();
                        }
                        if piece.mass <= 0.0 {
                            continue;
                        }
                    }
                    if !cut {
                        // Boxes of the same size share their memory as well, until something cuts them.
                        let same = self.bodies.iter().find(|b| {
                            b.piece.dims == piece.dims
                                && b.piece.cell == piece.cell
                                && b.piece.is_whole()
                        });
                        if let Some(same) = same {
                            piece.grid = same.piece.grid.clone();
                        }
                    }
                    // A hole can go all the way through, and what is left over isn't one piece then. If it
                    // ends right at the side of the block, it leaves a film there that has to go.
                    let mut parts = Vec::new();
                    let mut is_clean = true;
                    if opened {
                        parts = piece.clone().split(piece.least_volume()).chunks;
                        let left: f32 = parts.iter().map(|(part, _)| part.mass).sum();
                        is_clean = parts.len() == 1 && left > 0.999 * piece.mass;
                    }
                    if is_clean {
                        // This one may share its memory.
                        parts = vec![(piece, Vec3::ZERO)];
                    }
                    for (piece, shift) in parts {
                        let position = position + shape.rotation * shift;
                        let i = self.place(piece, position, shape.rotation, false);
                        let body = &mut self.bodies[i];
                        body.tower = tower;
                        body.strength = block.strength;
                        body.crumble = block.crumble;
                        body.flammable = block.flammable;
                        body.foliage = (block.is_leafy.then(|| Foliage::of(&body.piece))).flatten();
                        body.unbreakable = block.unbreakable;
                        body.has_opening = has_opening;
                        body.surface_friction = block.surface_friction;
                        body.imprint = block.imprint;
                        if block.friction.is_some() {
                            body.friction = block.friction;
                            body.anchored = true;
                            body.asleep = true;
                        }
                    }
                }
            }
        }
        inside
    }

    /// Hands the welds of a body that broke up to its chunks, which are already in the world. Each
    /// comes with its position relative to the old centre of mass. Also needed when it only lost
    /// some material and is its own single chunk.
    pub fn pass_on_welds(&mut self, old: u32, chunks: &[(u32, Vec3)]) {
        let chunk = |&(id, shift): &(u32, Vec3)| {
            let body = self.bodies.iter().find(|b| b.id == id);
            body.map(|body| (body, shift))
        };
        let found: Vec<(&Body, Vec3)> = chunks.iter().filter_map(chunk).collect();
        // From the last to the first, so that the places of the others stay the same. The rest isn't touched, as
        // there can be many thousands.
        for n in (0..self.welds.len()).rev() {
            let weld = &self.welds[n];
            let Some(side) = weld.ids.iter().position(|&id| id == old) else {
                continue;
            };
            let mut kept = Vec::with_capacity(1);
            for &(chunk, shift) in &found {
                let points: Vec<_> = weld
                    .points
                    .iter()
                    .filter_map(|&pair| {
                        let mut pair = pair;
                        pair[side] -= shift;
                        chunk.piece.holds_at(pair[side]).then_some(pair)
                    })
                    .collect();
                if !points.is_empty() {
                    let mut ids = weld.ids;
                    ids[side] = chunk.id;
                    kept.push(Weld {
                        ids,
                        points,
                        ..*weld
                    });
                }
            }
            if side == 0 && self.members.contains_key(&weld.ids[1]) {
                // A part of a creature hangs on one thing only: the chunk that it touches most.
                kept.sort_by_key(Weld::strength);
                kept.drain(..kept.len().saturating_sub(1));
            }
            if kept.len() < 2 {
                // Nearly always. Those without points go below, all at once.
                match kept.pop() {
                    Some(weld) => self.welds[n] = weld,
                    None => self.welds[n].points.clear(),
                }
            } else {
                self.welds.splice(n..=n, kept);
            }
        }
        self.welds.retain(|weld| !weld.points.is_empty());
        // Something changed even if there are no chunks left.
        self.disturbed.push(old);
        self.disturbed.extend(chunks.iter().map(|&(id, _)| id));
    }

    /// Breaks a body loose from everything it was joined to.
    pub fn knock_loose(&mut self, id: u32) {
        self.welds.retain(|weld| !weld.ids.contains(&id));
        self.disturbed.push(id);
    }

    /// Whether the building has changed since [`Self::regroup`] was last called.
    pub fn needs_regrouping(&self) -> bool {
        !self.disturbed.is_empty()
    }

    /// Works out which bodies still hang together, and lets go of the ones nothing holds up.
    pub fn regroup(&mut self) {
        let _time = timing::span("breaking: what still holds together");
        let mut changed = std::mem::take(&mut self.disturbed);
        let mut touched: HashSet<u32> = changed.iter().copied().collect();
        let mut sizes: HashMap<u32, usize> = HashMap::default();
        for body in &self.bodies {
            *sizes.entry(body.cluster).or_default() += 1;
        }
        let before: HashMap<u32, u32> = self.bodies.iter().map(|b| (b.id, b.cluster)).collect();
        self.renew_grips();
        // Every round breaks something, so this ends. The limit only bounds the time it can take.
        for _ in 0..12 {
            let mut owners = self.hang();
            self.hang_scoops(&mut owners);
            for (body, owner) in self.bodies.iter_mut().zip(&owners) {
                if body.part.is_some() {
                    body.cluster = *owner;
                }
            }
            let damage = std::mem::take(&mut self.damaged);
            let anchored = self.anchored_clusters();
            self.unchecked.extend(&changed);
            // Both, whatever the first one finds.
            if !(self.check_frames(&anchored, &damage) | self.snap_columns(&changed)) {
                break;
            }
            changed = std::mem::take(&mut self.disturbed);
            touched.extend(&changed);
        }
        self.disturbed.clear();
        self.damaged.clear();

        // Only what this changed has to wake up, or rubble would never come to rest while anything
        // else still breaks.
        let mut groups: HashMap<u32, Vec<&Body>> = HashMap::default();
        for body in &self.bodies {
            groups.entry(body.cluster).or_default().push(body);
        }
        let is_same = |group: &[&Body]| {
            let old = before.get(&group[0].id);
            old.is_some_and(|old| sizes[old] == group.len())
                && group.iter().all(|b| before.get(&b.id) == old)
                && !group.iter().any(|b| touched.contains(&b.id))
                && group.iter().all(|b| b.asleep == group[0].asleep)
        };
        let same = groups.iter().filter(|(_, group)| is_same(group));
        let same: HashSet<u32> = same.map(|(&cluster, _)| cluster).collect();
        drop(groups);

        let anchored = self.anchored_clusters();
        let mut let_go = Vec::new();
        for body in self.bodies.iter_mut().filter(|b| b.part.is_some()) {
            let stands = anchored.contains(&body.cluster);
            if body.anchored && !stands {
                body.anchored = false;
                body.wake();
                let_go.push(body.bounds());
            } else if stands {
                body.anchored = true;
                body.asleep = true;
                body.velocity = Vec3::ZERO;
                body.spin = Vec3::ZERO;
            } else if !body.anchored && !same.contains(&body.cluster) {
                body.wake();
            }
        }
        // What lies on it falls as well, instead of sleeping on in the air.
        for (lo, hi) in let_go {
            self.wake_near(lo, hi);
        }
        self.rest_scoops();
        // Parts that let go of each other don't get stuck together again.
        let clusters: HashMap<u32, u32> = self.bodies.iter().map(|b| (b.id, b.cluster)).collect();
        self.welds.retain(|weld| {
            let [a, b] = weld.ids.map(|id| clusters.get(&id));
            match (a, b) {
                (Some(a), Some(b)) => a == b || (anchored.contains(a) && anchored.contains(b)),
                _ => false,
            }
        });
        // What came apart must not be stuck in each other. Each overlap is only looked at once, so this ends.
        if self.part_overlaps() {
            self.regroup();
        }
    }

    /// The clusters that contain something standing on the ground that can hold them up.
    fn anchored_clusters(&self) -> Vec<u32> {
        // Scoops only keep themselves on the ground, and not what they are stuck to.
        let founded = self
            .bodies
            .iter()
            .filter(|b| b.founded && (!b.is_scoop() || b.cluster == b.id));
        let mut clusters: Vec<u32> = founded.map(|b| b.cluster).collect();
        clusters.sort_unstable();
        clusters.dedup();
        clusters
    }

    /// Finds which bodies are joined, directly or through others. Returns the cluster of each, named
    /// after one of its members. Leaves scoops of ice cream out, because those hold nothing up.
    fn hang(&self) -> Vec<u32> {
        let bodies = &self.bodies;
        let index: HashMap<u32, usize> =
            bodies.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        let mut links: Vec<Vec<usize>> = vec![Vec::new(); bodies.len()];
        for weld in &self.welds {
            if let [Some(&a), Some(&b)] = weld.ids.map(|id| index.get(&id))
                && !bodies[a].is_scoop()
                && !bodies[b].is_scoop()
            {
                links[a].push(b);
                links[b].push(a);
            }
        }
        let mut owners: Vec<u32> = bodies.iter().map(|b| b.cluster).collect();
        let mut seen = vec![false; bodies.len()];
        // Named after a column if there is one, as those last longest.
        let mut starts: Vec<usize> = (0..bodies.len())
            .filter(|&i| bodies[i].part.is_some() && !bodies[i].is_scoop())
            .collect();
        starts.sort_by_key(|&i| (bodies[i].part, i));
        for start in starts {
            if seen[start] {
                continue;
            }
            seen[start] = true;
            let mut pending = vec![start];
            while let Some(i) = pending.pop() {
                owners[i] = bodies[start].id;
                for &j in &links[i] {
                    if !seen[j] {
                        seen[j] = true;
                        pending.push(j);
                    }
                }
            }
        }
        owners
    }

    /// Grinds away the ends of columns that are being driven into something, bursts the edges of glass,
    /// and shears off floors that can't take what lands on them. Returns whether it did any of it.
    pub fn crush(&mut self, contacts: &[Contact]) -> bool {
        let _time = timing::span("breaking: crushing and shocks");
        // The body, the contact point, the direction into the body in its own space, and where the middle
        // of what it hit is.
        let mut hits: Vec<(u32, Vec3, Vec3, Vec3)> = Vec::new();
        let mut sheared: Vec<u32> = Vec::new();
        let mut ground_up: Vec<u32> = Vec::new();
        let mut weights: HashMap<u32, f32> = HashMap::default();
        let mut counts: HashMap<u32, usize> = HashMap::default();
        if !self.welds.is_empty() {
            // What still stands doesn't press on anything.
            for body in self.bodies.iter().filter(|b| !b.anchored) {
                *weights.entry(body.cluster).or_default() += body.piece.mass;
                *counts.entry(body.cluster).or_default() += 1;
            }
        }
        for contact in contacts {
            // What was built to lie on something doesn't crush it by settling.
            let sides = [Some(contact.a), contact.b].into_iter().flatten();
            let mut loose = sides.map(|i| &self.bodies[i]).filter(|b| !b.anchored);
            if loose.all(|b| b.unmoved) {
                continue;
            }
            let speed = self.closing_speed(contact);
            let heaviest = [Some(contact.a), contact.b]
                .into_iter()
                .flatten()
                .filter_map(|i| weights.get(&self.bodies[i].cluster))
                .fold(0.0, |a: f32, b| a.max(*b));
            // Loose panes are too light to break the glass of a building. If they did, the ones that burst
            // out of it would go on breaking it for as long as it lies on them.
            let is_pane = |i: Option<usize>| {
                i.map(|i| &self.bodies[i]).is_some_and(|b| {
                    b.part == Some(Part::Cladding)
                        && !b.anchored
                        && glazing::withstands(weights.get(&b.cluster).copied().unwrap_or(0.0))
                })
            };
            let sides = [
                (Some(contact.a), contact.b, contact.normal),
                (contact.b, Some(contact.a), -contact.normal),
            ];
            for (index, other, inwards) in sides {
                let Some(body) = index.map(|i| &self.bodies[i]) else {
                    continue;
                };
                // Rubble this small stays as it is, whatever lands on it.
                if is_lump(body) {
                    continue;
                }
                let weight = weights.get(&body.cluster).copied().unwrap_or(0.0);
                let hopeless = body.piece.mass * HOPELESS_WEIGHT < heaviest && speed > 0.0;
                if body.part.is_some() && !body.anchored && weight * HOPELESS_WEIGHT < heaviest {
                    if speed > 0.0 && !ground_up.contains(&body.id) {
                        ground_up.push(body.id);
                    }
                    continue;
                }
                if body.part == Some(Part::Slab) {
                    let square_on = (body.rotation * Vec3::Y).dot(contact.normal).abs() > 0.7;
                    if (speed > SHEAR_SPEED || hopeless)
                        && square_on
                        && heaviest > SHEAR_WEIGHT * body.piece.mass
                        && !sheared.contains(&body.id)
                    {
                        sheared.push(body.id);
                    }
                    continue;
                }
                let Some((least, edge_on)) = (match body.part {
                    // Solid all through, so it tips over its broken edge instead of sinking in.
                    Some(Part::Column) if !body.is_concrete() => None,
                    Some(Part::Column) => Some((COLUMN_CRUSH_SPEED, true)),
                    Some(Part::Cladding) if glazing::withstands(heaviest) || is_pane(other) => None,
                    Some(Part::Cladding) if hopeless => Some((0.0, false)),
                    Some(Part::Cladding) => Some((GLASS_CRUSH_SPEED, false)),
                    _ => None,
                }) else {
                    continue;
                };
                if body.part == Some(Part::Column) {
                    // Only a building that comes down can grind the end of a column away, if it is a lot
                    // heavier than what that takes. Nothing else may make so much vanish, such as a stone
                    // that falls on the edge of a hole.
                    let sides = [Some(contact.a), contact.b].into_iter().flatten();
                    let clusters = sides.map(|i| self.bodies[i].cluster);
                    let is_building = |cluster: u32| {
                        let weight = weights.get(&cluster).copied().unwrap_or(0.0);
                        let count = counts.get(&cluster).copied().unwrap_or(0);
                        (count >= TOP_HEAVY || weight >= MASSIVE)
                            && weight >= CRUSH_WEIGHT * crushed_mass(&body.piece)
                    };
                    if !clusters.into_iter().any(is_building) {
                        continue;
                    }
                }
                let point = body.to_local(contact.point);
                let known = hits
                    .iter()
                    .any(|(id, p, ..)| *id == body.id && p.distance(point) < CRUSH_REACH);
                // Small debris can wait until there is time for it.
                let sides = [Some(contact.a), contact.b].into_iter().flatten();
                let urgent = sides
                    .filter_map(|i| counts.get(&self.bodies[i].cluster))
                    .any(|count| *count >= TOP_HEAVY);
                if !urgent && self.crack_cost > 0.0 {
                    continue;
                }
                if speed < least || known || hits.len() >= MAX_CRUSHES_PER_STEP {
                    continue;
                }
                let inwards = body.rotation.inverse() * inwards;
                let size = body.piece.size();
                let axis = inwards.abs().max_position();
                // Columns are crushed along their length, and glass from any of its edges.
                let fits = if edge_on {
                    axis == 1 && inwards[axis].abs() > 0.8
                } else {
                    axis != size.min_position()
                };
                if fits {
                    let mut along = Vec3::ZERO;
                    along[axis] = inwards[axis].signum();
                    let hitter = other.map_or(contact.point, |i| self.bodies[i].position);
                    hits.push((body.id, contact.point, along, hitter));
                }
            }
        }

        let mut crushed = false;
        for id in ground_up {
            let least = |b: &Body| match b.part {
                Some(Part::Cladding) => PANE_DUST * glazing::per_area(&b.piece),
                _ => DUST,
            };
            let small = |b: &Body| b.id == id && !b.is_concrete() && b.piece.mass <= least(b);
            if self.bodies.iter().any(small) {
                self.grind(id);
                crushed = true;
            } else {
                crushed |= self.break_up(id);
            }
        }
        for id in sheared {
            if self.welds.iter().any(|weld| weld.ids.contains(&id)) {
                self.knock_loose(id);
                crushed = true;
            }
        }
        for (id, point, along, hitter) in hits {
            let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            // Losing some of it moves its centre of mass, so this has to wait until now.
            let body = &self.bodies[i];
            let point = body.to_local(point);
            let column = body.part == Some(Part::Column);
            let depth = if column {
                COLUMN_CRUSH_DEPTH
            } else {
                GLASS_CRUSH_DEPTH
            };
            let half = Vec3::splat(CRUSH_REACH).min(body.piece.size());
            let half = Vec3::select(along.cmpeq(Vec3::ZERO), half, Vec3::splat(depth));
            if body.part == Some(Part::Cladding) {
                self.crack_cost += body.piece.grid.len() as f32;
                crushed |= self.burst(id, &[(point, half)], hitter);
                continue;
            }
            self.effects.push(Effect::Slam {
                tower: body.tower,
                point: body.to_world(point),
                normal: -(body.rotation * along),
                speed: 20.0,
                chunks: chunks::MOST,
            });
            let cluster = body.cluster;
            self.crack_cost += body.piece.grid.len() as f32;
            self.crumble_away(id, &[(point, half)]);
            crushed |= self.needs_regrouping();
            if column {
                for body in self.bodies.iter_mut().filter(|b| b.cluster == cluster) {
                    body.velocity *= CRUSH_KEEPS;
                }
            }
        }
        crushed
    }

    /// Shakes falling buildings apart when they slam into something. The part that was moving fastest
    /// comes off, and glass that takes the blow shatters. Returns whether anything did.
    pub fn shock(&mut self, contacts: &[Contact]) -> bool {
        let _time = timing::span("breaking: crushing and shocks");
        // The hardest hit on each cluster, as the speed and the direction into it.
        let mut hits: HashMap<u32, (f32, Vec3)> = HashMap::default();
        let mut shattered = Vec::new();
        for contact in contacts {
            let speed = self.closing_speed(contact);
            if speed < SHOCK_SPEED {
                continue;
            }
            let sides = [
                (Some(contact.a), contact.normal),
                (contact.b, -contact.normal),
            ];
            for (index, inwards) in sides {
                let Some(body) = index.map(|i| &self.bodies[i]) else {
                    continue;
                };
                // Parts of creatures are no buildings, and hold together in a fall.
                let is_member = self.members.contains_key(&body.id);
                if body.part.is_none() || body.anchored || is_member {
                    continue;
                }
                let hit = hits.entry(body.cluster).or_insert((speed, inwards));
                if speed > hit.0 {
                    *hit = (speed, inwards);
                }
                if body.part == Some(Part::Cladding) && !shattered.contains(&body.id) {
                    shattered.push(body.id);
                }
            }
        }
        if hits.is_empty() {
            return false;
        }

        let bodies: HashMap<u32, &Body> = self.bodies.iter().map(|b| (b.id, b)).collect();
        let mut broken = Vec::new();
        self.welds.retain(|weld| {
            let Some(body) = bodies.get(&weld.ids[0]) else {
                return false;
            };
            let Some((_, inwards)) = hits.get(&body.cluster) else {
                return true;
            };
            let stopped_from = -body
                .velocity_at(body.to_world(weld.points[0][0]))
                .dot(*inwards);
            if stopped_from > SHOCK_SPEED {
                broken.extend(weld.ids);
            }
            stopped_from <= SHOCK_SPEED
        });
        drop(bodies);
        self.disturbed.extend(broken);
        for id in shattered {
            self.break_up(id);
        }
        true
    }

    /// Keeps the cut-off top of a building from coming to rest on its stump. Crushes what props it
    /// up on the side that it hangs over. `centre` is the centre of mass of the cluster. Returns
    /// whether it broke anything.
    pub fn unsettle(&mut self, cluster: u32, centre: Vec3, contacts: &[Contact]) -> bool {
        let members = self.bodies.iter().filter(|b| b.cluster == cluster);
        // A creature that leans on a pillar is no top of a building, however many parts it has.
        if members.clone().any(|b| self.members.contains_key(&b.id)) {
            return false;
        }
        let columns = members.clone().filter(|b| b.part == Some(Part::Column));
        let upright = columns
            .clone()
            .any(|b| (b.rotation * Vec3::Y).y > 0.7 && !b.anchored);
        let mass: f32 = members.clone().map(|b| b.piece.mass).sum();
        if (members.count() < TOP_HEAVY && mass < MASSIVE) || !upright {
            return false;
        }
        // Points that carry it, and the bodies on both sides of each.
        let props: Vec<(Vec3, [Option<u32>; 2])> = contacts
            .iter()
            .filter_map(|c| {
                let a = &self.bodies[c.a];
                let b = c.b.map(|b| &self.bodies[b]);
                let up = if a.cluster == cluster {
                    c.normal.y
                } else if b.is_some_and(|b| b.cluster == cluster) {
                    -c.normal.y
                } else {
                    return None;
                };
                (up > -0.3).then_some((c.point, [Some(a.id), b.map(|b| b.id)]))
            })
            .collect();
        if props.is_empty() {
            return false;
        }
        let middle = props.iter().map(|(point, _)| point).sum::<Vec3>() / props.len() as f32;
        let glass = columns.clone().all(|b| !b.is_concrete());
        let lean = columns.clone().map(|b| b.rotation * Vec3::Y).sum::<Vec3>();
        let lean = (lean / columns.count().max(1) as f32).with_y(0.0);
        // Keeps to the side that it leans to already, or it would be straightened up again.
        let towards = if lean.length() > 0.03 {
            lean.normalize()
        } else {
            (centre - middle).with_y(0.0).normalize_or(Vec3::X)
        };
        for body in self.bodies.iter_mut().filter(|b| b.cluster == cluster) {
            body.stalled_for = 0.0;
        }
        if glass {
            let props = props.iter().flat_map(|(_, ids)| ids.iter().flatten());
            return self.undermine(cluster, props.copied().collect(), middle, towards);
        }
        // Where each body is crushed. Together, because every cut means going through all of a body.
        let mut crushed: Vec<(u32, Vec<Vec3>)> = Vec::new();
        let mut crushes = 0;
        // The ones furthest out first, because those keep it up the most.
        let mut props = props;
        let out = |point: Vec3| (point - middle).dot(towards);
        props.sort_by(|(a, _), (b, _)| out(*b).total_cmp(&out(*a)));
        let is_behind = |point: Vec3| (point - centre).dot(towards) < -BUCKLE_PAST;
        // If all of it is, then it would have fallen by now, unless its rough end is hooked into the stump.
        let is_hooked = props.iter().all(|(point, _)| is_behind(*point));
        for (point, ids) in props {
            // Only what is well behind its centre of mass may go on carrying it, so it tips over that.
            if is_behind(point) && !is_hooked {
                continue;
            }
            for id in ids.into_iter().flatten() {
                if crushes == MAX_UNDERMINED {
                    break;
                }
                crushes += 1;
                match crushed.iter_mut().find(|(other, _)| *other == id) {
                    Some((_, points)) => points.push(point),
                    None => crushed.push((id, vec![point])),
                }
            }
        }
        let mut broke = false;
        for (id, points) in crushed {
            let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            let half = Vec3::new(CRUSH_REACH, COLUMN_CRUSH_DEPTH, CRUSH_REACH);
            let body = &self.bodies[i];
            if is_lump(body) {
                // Losing what stands on it is enough.
                continue;
            }
            let boxes: Vec<_> = points.iter().map(|&p| (body.to_local(p), half)).collect();
            broke |= if body.part == Some(Part::Cladding) {
                self.burst(id, &boxes, centre)
            } else {
                self.crumble_away(id, &boxes)
            };
        }
        broke
    }

    /// Breaks a wedge out from under a tower of solid glass, on the side that it leans to. It is too
    /// wide to fall over otherwise. `middle` is the middle of what carries it.
    fn undermine(&mut self, cluster: u32, props: Vec<u32>, middle: Vec3, towards: Vec3) -> bool {
        let half = Vec3::new(BUCKLE_REACH, UNDERMINE_DEPTH, BUCKLE_REACH);
        let centre = middle + towards * BUCKLE_REACH;
        let turn = Quat::from_rotation_arc(Vec3::X, towards);
        let mut broke = false;
        for id in props {
            let found = self.bodies.iter().position(|b| b.id == id);
            let Some(i) = found.filter(|&i| self.bodies[i].cluster != cluster) else {
                continue;
            };
            let area = self.bodies[i].bounds();
            broke |= self.carve(i, area, &mut Vec::new(), |body| {
                let turn = body.rotation.inverse() * turn;
                body.piece.carve_box(body.to_local(centre), turn, half)
            });
        }
        if broke {
            self.effects.push(Effect::Slam {
                tower: self.bodies[0].tower,
                point: middle + towards * BUCKLE_PAST,
                normal: Vec3::Y,
                speed: 25.0,
                chunks: chunks::MOST,
            });
        }
        broke
    }

    /// Breaks rubble or glass into about four pieces. Leaves it whole if it is small, or if there is
    /// too much going on already. Nothing big may vanish. Returns whether it changed anything.
    fn break_up(&mut self, id: u32) -> bool {
        let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
            return false;
        };
        let body = &self.bodies[i];
        let busy = self.crack_cost > 0.0 || body.crack_pause > 0.0 || self.too_much_rubble();
        let least = if body.is_concrete() {
            LUMP
        } else {
            PANE_RUBBLE
        };
        if body.piece.mass <= least || busy || body.unbreakable {
            return false;
        }
        let mut old = self.bodies.swap_remove(i);
        old.crack_pause = CRACK_PAUSE;
        self.crack_cost += old.piece.grid.len() as f32;
        let size = old.piece.size();
        let thin = size.min_position();
        let long = size.max_position();
        let mut chunks = vec![(old.piece.clone(), Vec3::ZERO)];
        for axis in (0..3).filter(|&axis| axis != thin) {
            // A strip is only broken across.
            if size[axis] < size[long] * 0.3 {
                continue;
            }
            let mut normal = Vec3::ZERO;
            normal[axis] = 1.0;
            // Never quite in the middle, and different for every piece.
            let off = ((id as f32 * 0.618 + axis as f32 * 0.37).fract() - 0.5) * 0.3;
            chunks = chunks
                .into_iter()
                .flat_map(|(piece, com)| {
                    let point = piece.box_centre() + normal * off * piece.size()[axis];
                    let halves = piece.crack(point, normal).into_iter();
                    halves.map(move |(half, shift)| (half, com + shift))
                })
                .collect();
        }
        self.effects.push(Effect::Crack {
            tower: old.tower,
            point: old.to_world(old.piece.box_centre()),
            normal: old.rotation * Vec3::Y,
            reach: size[long] * 0.25,
            chunks: chunks::count_for(4.0 * size[long] * size[thin]),
        });
        self.replace(old, chunks, &mut Vec::new());
        true
    }

    /// Turns a whole body into dust.
    fn grind(&mut self, id: u32) {
        let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
            return;
        };
        let body = self.bodies.swap_remove(i);
        let (lo, hi) = body.bounds();
        self.wake_near(lo, hi);
        self.pass_on_welds(id, &[]);
        let (tower, point) = (body.tower, body.to_world(body.piece.box_centre()));
        self.effects.push(if body.is_concrete() {
            Effect::Slam {
                tower,
                point,
                normal: Vec3::Y,
                speed: 25.0,
                chunks: chunks::count_for(body.piece.mass / body.piece.density),
            }
        } else {
            glazing::dust(tower, point, Vec3::Y, body.piece.mass)
        });
    }

    /// Checks whether the standing columns that were just damaged can still carry what is above
    /// them, and breaks those that can't. Returns whether any did.
    fn snap_columns(&mut self, changed: &[u32]) -> bool {
        let anchored = self.anchored_clusters();
        let mut snapped = false;
        for &id in changed {
            let Some(i) = self.bodies.iter().position(|b| {
                b.id == id && b.part == Some(Part::Column) && anchored.contains(&b.cluster)
            }) else {
                continue;
            };
            let column = &self.bodies[i];
            if self.is_framed(column.cluster) {
                continue;
            }
            let load: Vec<Burden> = self
                .bodies
                .iter()
                .filter(|b| b.cluster == column.cluster && b.id != id)
                .map(|b| {
                    let (lo, hi) = b.bounds();
                    let centre = column.to_local(b.position);
                    Burden {
                        bottom: lo.y - column.position.y,
                        top: hi.y - column.position.y,
                        mass: b.piece.mass + b.water_load,
                        centre: Vec2::new(centre.x, centre.z),
                    }
                })
                .collect();
            let mut piece = column.piece.clone();
            let strength = column.strength();
            let Some(snap) = piece.snap_weak_layer(&load, strength) else {
                continue;
            };
            // The side under the most stress gives way, and the building leans over it.
            let (point, towards) = (snap.point, Vec3::new(snap.towards.x, 0.0, snap.towards.y));
            let size = piece.size();
            let width = size.x.min(size.z);
            let height = if column.is_concrete() {
                BUCKLE_HEIGHT.min(width * THIN_BUCKLE)
            } else {
                width * GLASS_BUCKLE
            };
            let past = BUCKLE_PAST.min(width * THIN_BUCKLE);
            let half = Vec3::new(BUCKLE_REACH, height * 0.5, BUCKLE_REACH);
            let turn = Quat::from_rotation_arc(Vec3::X, towards);
            // Weight beside what is left tips over the edge of that by itself.
            if !snap.overhangs {
                piece.carve_box(point + towards * (BUCKLE_REACH - past), turn, half);
            }
            let old = self.bodies.swap_remove(i);
            self.effects.push(Effect::Crack {
                tower: old.tower,
                point: old.to_world(point),
                normal: old.rotation * Vec3::Y,
                reach: old.piece.size().x.min(old.piece.size().z) * 0.5,
                chunks: chunks::count_for(2.0 * old.piece.size().x * old.piece.size().z),
            });
            let least = piece.least_volume();
            self.replace(old, piece.split(least).chunks, &mut Vec::new());
            snapped = true;
        }
        snapped
    }
}

/// About how much of a column is ground away when its end is crushed.
fn crushed_mass(piece: &Piece) -> f32 {
    let size = piece.size();
    let lost = size.min(Vec3::new(
        2.0 * CRUSH_REACH,
        COLUMN_CRUSH_DEPTH,
        2.0 * CRUSH_REACH,
    ));
    piece.mass * lost.element_product() / size.element_product()
}

/// Joins two bodies if they touch.
/// What is set into a wall of loose blocks becomes one of them, because there is nothing to fuse it to.
fn join_walls(blocks: &[Block]) -> Vec<Block> {
    let mut joined = blocks.to_vec();
    for block in joined
        .iter_mut()
        .filter(|b| b.inset && b.friction.is_none() && b.hinge.is_none() && b.attached_to.is_none())
    {
        let reach = |shape: &BoxShape| Mat3::from_quat(shape.rotation).abs() * (shape.size * 0.5);
        let around = blocks.iter().filter(|other| {
            let apart = (other.shape.centre - block.shape.centre).abs();
            let room = reach(&other.shape) + reach(&block.shape);
            !other.inset && apart.cmplt(room).all()
        });
        // Only if all of it is like that. Otherwise the rest can hold it.
        let mut frictions = around.map(|other| other.friction);
        block.friction = frictions
            .next()
            .flatten()
            .filter(|_| frictions.all(|f| f.is_some()));
    }
    joined
}

/// Whether two bodies both hold on to a point of a weld, which is `p` for the one and `q` for the other. The two
/// have to be so close to each other that no slot of a blade fits in between.
pub fn is_firm(a: &Body, b: &Body, &[p, q]: &[Vec3; 2]) -> bool {
    // The slot takes half a cell to each side, and nothing holds in the first fifth of a cell beside it.
    const CLOSEST: f32 = 0.7;
    let apart = a.to_world(p).distance(b.to_world(q));
    apart <= CLOSEST * (a.piece.cell + b.piece.cell) && a.piece.holds_at(p) && b.piece.holds_at(q)
}

/// Joins two bodies where they touch.
fn weld(a: &Body, b: &Body) -> Option<Weld> {
    // The part of a's box that b's box reaches, in a's own space.
    let turn: Quat = a.rotation.inverse() * b.rotation;
    let half = Mat3::from_quat(turn).abs() * (b.piece.size() * 0.5);
    let middle = a.to_local(b.to_world(b.piece.box_centre()));
    let lo = (middle - half).max(a.piece.min);
    let hi = (middle + half).min(a.piece.min + a.piece.size());
    let span = (hi - lo).max(Vec3::ZERO);
    // Meshes can be small, or touch with only a part of their box.
    let is_mesh = a.piece.skin.is_some() || b.piece.skin.is_some();
    let spacing = if is_mesh {
        (span.max_element() / 8.0).clamp(0.05, WELD_SPACING)
    } else {
        WELD_SPACING
    };
    let steps = (span / spacing).ceil().as_uvec3();
    let flat = span.min_element() < FLAT;
    let mut points = Vec::new();
    for z in 0..=steps.z {
        for y in 0..=steps.y {
            for x in 0..=steps.x {
                let n = UVec3::new(x, y, z).as_vec3();
                let n = if flat {
                    // In the middle of the part that each stands for.
                    (n + 0.5) / (steps + 1).as_vec3()
                } else {
                    n / steps.max(UVec3::ONE).as_vec3()
                };
                let p = lo + span * n;
                if a.piece.distance(p) >= 0.1 {
                    continue;
                }
                let q = b.to_local(a.to_world(p));
                if b.piece.distance(q) < 0.1 {
                    points.push([a.piece.grip_point(p), b.piece.grip_point(q)]);
                }
            }
        }
    }
    if is_mesh {
        // Those that could hold after a hit are the ones that count, if there are any.
        let firm = |ends: &[Vec3; 2]| is_firm(a, b, ends);
        if points.iter().any(firm) {
            points.retain(firm);
        }
    }
    let (share, normal) = measure_contact(lo, hi, steps, middle);
    (!points.is_empty()).then_some(Weld {
        ids: [a.id, b.id],
        points,
        share,
        normal,
    })
}

/// Joins something that is set into something else, like a window, to the sides of the hole for it. Its
/// own surface tells where those are, whatever its shape.
pub(crate) fn weld_inset(inset: &Body, around: &Body) -> Option<Weld> {
    let piece = &inset.piece;
    // Points on a cut can be this far off.
    let near = (0.6 * piece.cell.max(around.piece.cell)).clamp(0.1, 0.3);
    // A thin pane only has its rim to hold on to, so look halfway between its two sides as well.
    let thin = piece.size().min_position();
    let halfway = |p: Vec3| {
        let mut p = p;
        p[thin] = piece.box_centre()[thin];
        p
    };
    let is_pane = piece.size()[thin] < SOLID_GLASS;
    let middles = piece.shell.iter().filter(|_| is_pane);
    let points = piece
        .shell
        .iter()
        .copied()
        .chain(middles.map(|&p| halfway(p)));
    let mut points: Vec<[Vec3; 2]> = points
        .map(|p| [p, around.to_local(inset.to_world(p))])
        .filter(|&[p, q]| piece.clearance(p).0 < near && around.piece.clearance(q).0.abs() < near)
        .map(|[p, q]| [piece.grip_point(p), around.piece.grip_point(q)])
        .collect();
    // Those that could hold after a hit are the ones that count, if there are any.
    let firm = |ends: &[Vec3; 2]| is_firm(inset, around, ends);
    if points.iter().any(firm) {
        points.retain(firm);
    }
    // More would only take longer.
    let step = points.len().div_ceil(MAX_INSET_POINTS).max(1);
    let points: Vec<_> = points.into_iter().step_by(step).collect();
    (!points.is_empty()).then(|| Weld {
        share: 0.5 * maths::powi(piece.shell_spacing(), 2) * step as f32,
        ..Weld::new([inset.id, around.id], points)
    })
}

/// How much of a contact between `lo` and `hi` each of its points stands for, and the way across it to
/// the other body, which is around `middle`.
fn measure_contact(lo: Vec3, hi: Vec3, steps: UVec3, middle: Vec3) -> (f32, Vec3) {
    let span = (hi - lo).max(Vec3::ZERO);
    let thin = span.min_position();
    let per_point = span.max(Vec3::splat(FLAT)) / (steps + 1).as_vec3();
    let mut normal = Vec3::ZERO;
    if span[thin] < FLAT {
        normal[thin] = (middle - (lo + hi) * 0.5)[thin].signum();
        return (per_point.element_product() / per_point[thin], normal);
    }
    // The points are on the sides, half of which face each way.
    let up = span.max_element() / span[thin] > 2.0;
    let side = (per_point.element_product() / per_point[thin]).sqrt();
    let share = if up {
        per_point[thin] * side
    } else {
        side * side
    };
    (share, normal)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::physics::Shot;
    use crate::solid::Solid;
    use crate::trebuchet;

    use glam::Vec3Swizzles;

    const DT: f32 = 1.0 / 60.0;

    /// A tower of 100 x 100 x 351 m. Not the one in the game, whose sizes are free to change.
    pub fn skyscraper() -> World {
        from_glb(include_bytes!("../tests/data/tower.glb")).0
    }

    /// Reads a scene and builds what is in it.
    pub fn from_glb(file: &[u8]) -> (World, Level) {
        let mut level = Level::from_glb(file).unwrap();
        assert_eq!(level.problems, Vec::<String>::new());
        let world = World::from_level(&mut level);
        (world, level)
    }

    pub fn shoot(world: &mut World, origin: Vec3, dir: Vec3) {
        let mut shot: Shot = world.launch(origin, dir, 3.0, 1000.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
    }

    /// Cuts through the whole core at this height.
    fn sever(world: &mut World, y: f32) {
        for x in [-15.0, -10.0, -5.0, 0.0, 5.0, 10.0, 15.0] {
            shoot(world, Vec3::new(x, y, 200.0), Vec3::NEG_Z);
        }
    }

    pub fn run(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            world.step(DT);
        }
    }

    fn standing(world: &World) -> usize {
        world.bodies.iter().filter(|b| b.anchored).count()
    }

    fn top(world: &World) -> f32 {
        let tops = world.bodies.iter().map(|b| b.bounds().1.y);
        tops.fold(0.0, f32::max)
    }

    #[test]
    fn a_break_elsewhere_lets_rubble_sleep() {
        let mut world = World::default();
        for x in [0.0, 50.0] {
            let i = world.place(
                Piece::cuboid(Vec3::new(8.0, 1.0, 8.0)),
                Vec3::new(x, 0.5, 0.0),
                Quat::IDENTITY,
                true,
            );
            world.bodies[i].part = Some(Part::Slab);
        }
        world.knock_loose(world.bodies[0].id);
        world.regroup();
        assert!(!world.bodies[0].asleep);
        assert!(world.bodies[1].asleep);
    }

    /// Whatever has no opening to look into is drawn as a plain box, so this decides whether the
    /// inside of a tank can be seen.
    #[test]
    fn tanks_have_openings_and_floors_around_a_core_do_not() {
        let (world, _) = from_glb(include_bytes!("../tests/data/small-tanks.glb"));
        let open = world.bodies.iter().filter(|b| b.has_opening);
        assert_eq!(open.count(), 5);
        let (world, _) = from_glb(include_bytes!("../tests/data/tanks.glb"));
        let floors = |b: &&Body| b.part == Some(Part::Slab) && b.bounds().1.y < 100.5;
        let mut floors = world.bodies.iter().filter(floors);
        assert!(floors.clone().count() > 20);
        assert!(floors.all(|b| !b.has_opening));
    }

    #[test]
    fn the_skyscraper_is_joined_up_and_stands() {
        let mut world = skyscraper();
        // 6 segments of core, 71 floors and 4 walls of 6 segments.
        assert_eq!(world.bodies.len(), 6 + 71 + 24);
        assert_eq!(standing(&world), world.bodies.len());
        run(&mut world, 1.0);
        assert!((top(&world) - 351.0).abs() < 1e-2);
        // The core is hollow, and no floor crosses it.
        assert!(world.surface_at(Vec3::new(0.0, 100.5, 0.0)).is_none());
        assert!(world.surface_at(Vec3::new(14.0, 100.5, 0.0)).is_some());
        assert!(world.surface_at(Vec3::new(30.0, 100.5, 0.0)).is_some());
        assert!(world.surface_at(Vec3::new(30.0, 103.0, 0.0)).is_none());
        assert!(world.surface_at(Vec3::new(0.0, 349.0, 0.0)).is_some());
    }

    #[test]
    fn the_scene_in_the_game_stands() {
        let mut world = from_glb(include_bytes!("../tests/data/skyscraper.glb")).0;
        let height = top(&world);
        assert_eq!(standing(&world), world.bodies.len());
        run(&mut world, 1.0);
        assert_eq!(standing(&world), world.bodies.len());
        assert_eq!(top(&world), height);
    }

    #[test]
    fn a_single_shot_leaves_it_standing() {
        let mut world = skyscraper();
        shoot(&mut world, Vec3::new(0.0, 60.0, 200.0), Vec3::NEG_Z);
        assert_eq!(standing(&world), world.bodies.len());
    }

    /// Runs the world, checking that nothing breaks down numerically. Prints how it went, which
    /// `cargo test -- --nocapture` shows.
    fn collapse(world: &mut World, seconds: usize) {
        for second in 0..seconds {
            let mut slowest = 0.0f32;
            let started = std::time::Instant::now();
            for _ in 0..60 {
                let step = std::time::Instant::now();
                world.step(DT);
                slowest = slowest.max(step.elapsed().as_secs_f32());
            }
            println!(
                "{second:2} s: top {:3.0} m, {:3} bodies, {:2} loose, {:3} standing, steps {:.1} ms, slowest {:.1} ms",
                top(world),
                world.bodies.len(),
                world.count_loose(),
                standing(world),
                started.elapsed().as_secs_f32() * 1000.0 / 60.0,
                slowest * 1000.0,
            );
            assert!(world.bodies.iter().all(|b| b.position.is_finite()));
        }
    }

    #[test]
    fn glass_alone_cannot_hold_up_the_top() {
        let mut world = skyscraper();
        sever(&mut world, 203.0);
        let up = |b: &&Body| b.bounds().0.y > 215.0;
        assert!(world.bodies.iter().filter(up).all(|b| !b.anchored));
        // The bottom hasn't gone anywhere.
        assert!(standing(&world) > 20);
        // What fell off moves as one.
        let mut clusters: Vec<u32> = world.bodies.iter().filter(up).map(|b| b.cluster).collect();
        clusters.sort_unstable();
        clusters.dedup();
        assert_eq!(clusters.len(), 1);
        // It grinds itself down on the glass, floor by floor, and sometimes topples. Cut anywhere between 200 and
        // 207 m, 30 to 100% of it is gone after a minute.
        let high_up = |world: &World| -> f32 {
            let bodies = world.bodies.iter().filter(|b| b.position.y > 215.0);
            bodies.map(|b| b.piece.mass).sum()
        };
        let whole = high_up(&world);
        collapse(&mut world, 60);
        let left = high_up(&world) / whole;
        assert!(left < 0.75, "{left}");
    }

    #[test]
    fn cutting_one_side_of_the_core_topples_it() {
        let mut world = skyscraper();
        for x in [-15.0, -10.0] {
            // One hole can cut the end off a floor, but the core still stands.
            assert!(standing(&world) > 95);
            shoot(&mut world, Vec3::new(x, 43.0, 200.0), Vec3::NEG_Z);
        }
        assert!(standing(&world) < 30);
        collapse(&mut world, 34);
        assert!(top(&world) < 160.0);
        // It fell over, and not straight down. Which way depends on the floors that got in between.
        let columns = world.bodies.iter().filter(|b| b.part == Some(Part::Column));
        let furthest = columns
            .map(|b| b.position.xz().length())
            .fold(0.0, f32::max);
        assert!(furthest > 60.0, "{furthest}");
    }

    #[test]
    fn copies_share_everything_until_one_is_cut() {
        let (mut world, _) = from_glb(include_bytes!("../tests/data/castle.glb"));
        let model = |b: &Body| b.piece.model().map(Arc::as_ptr);
        let shares = |b: &Body| (Arc::as_ptr(&b.piece.grid), model(b));
        // The shape that most blocks of the castle have.
        let mut copies: HashMap<_, Vec<u32>> = HashMap::default();
        for body in world.bodies.iter().filter(|b| model(b).is_some()) {
            copies.entry(shares(body)).or_default().push(body.id);
        }
        let (master, ids) = copies.into_iter().max_by_key(|(_, ids)| ids.len()).unwrap();
        assert!(ids.len() > 100, "{}", ids.len());

        let find = |world: &World, id: u32| world.bodies.iter().position(|b| b.id == id).unwrap();
        let cut = find(&world, ids[0]);
        let piece = &mut world.bodies[cut].piece;
        assert!(piece.carve_cylinder(Vec3::Z * -5.0, Vec3::Z * 5.0, 0.3));
        assert!(piece.model().is_none() && piece.skin.is_some());
        assert_ne!(Arc::as_ptr(&piece.grid), master.0);
        for &id in &ids[1..] {
            assert_eq!(shares(&world.bodies[find(&world, id)]), master);
        }
    }

    #[test]
    fn odd_shapes_stand_and_break_like_everything_else() {
        let (mut world, level) = from_glb(include_bytes!("../tests/data/odd-shapes.glb"));
        assert_eq!(level.problems, Vec::<String>::new());
        let count = world.bodies.len();
        // The boulder rocks to and fro before it finds its place.
        run(&mut world, 10.0);
        assert_eq!(world.bodies.len(), count);
        assert!(world.bodies.iter().all(|b| b.asleep || b.anchored));

        // The panes of the wall at the back are held by it, also once there is a hole in one.
        let is_pane = |c: &Carvable| c.inset;
        assert_eq!(level.carvables.iter().filter(|c| is_pane(c)).count(), 2);
        let pane = level.carvables.iter().position(is_pane).unwrap();
        let from = level.carvables[pane].shape.centre + Vec3::Z * 10.0;
        let mut shot = world.launch(from, Vec3::NEG_Z, 1.0, 30.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
        run(&mut world, 1.0);
        let panes: Vec<&Body> = (world.bodies.iter())
            .filter(|b| is_pane(&level.carvables[b.tower as usize]))
            .collect();
        assert_eq!(panes.iter().filter(|b| b.version > 0).count(), 1);
        assert!(panes.len() == 2 && panes.iter().all(|b| b.anchored));

        // The ring stands on a plinth. Shoot through both of its sides, and the upper half comes down.
        let of_ring = |c: &Carvable| c.mesh.is_some() && c.shape.size.y < 4.5;
        let ring = level.carvables.iter().position(of_ring).unwrap() as u32;
        let height = |world: &World| {
            let tops = world.bodies.iter().filter(|b| b.tower == ring);
            tops.map(|b| b.bounds().1.y).fold(0.0, f32::max)
        };
        assert!(height(&world) > 22.0);
        let middle = level.carvables[ring as usize].shape;
        for side in [-8.0, 8.0] {
            let target = middle.centre + middle.rotation * Vec3::X * side;
            shoot(&mut world, target + Vec3::Z * 40.0, Vec3::NEG_Z);
        }
        run(&mut world, 6.0);
        // Almost 4 m lower it can land on the ends of the lower half, and may stay there.
        assert!(height(&world) < 19.5, "{}", height(&world));
        let pieces = world.bodies.iter().filter(|b| b.tower == ring);
        assert!(pieces.clone().count() >= 2);
        assert!(
            pieces
                .clone()
                .all(|b| b.piece.skin.is_some() && b.position.is_finite())
        );
    }

    /// A concrete wall of 10 x 8 x 1 m with something in the middle, and something cut out of it.
    fn wall_with(things: &[(Vec3, bool)], hole: Option<Vec3>) -> World {
        let part = |centre: Vec3, size: Vec3, concrete: bool, inset: bool| Block {
            shape: BoxShape {
                centre,
                size,
                rotation: Quat::IDENTITY,
                round: false,
            },
            mesh: None,
            keep_skin: false,
            opaque: true,
            substance: if concrete {
                Substance::Concrete
            } else {
                Substance::Glass
            },
            density: None,
            style: SurfaceStyles::default(),
            hinge: None,
            unbreakable: false,
            attached_to: None,
            elastic: None,
            cell: if inset { 0.1 } else { 0.25 },
            strength: None,
            crumble: None,
            flammable: 0.0,
            is_leafy: false,
            friction: None,
            surface_friction: None,
            imprint: None,
            bonds: Bonds::default(),
            inset,
        };
        let wall = Vec3::new(10.0, 8.0, 1.0);
        let mut blocks = vec![part(Vec3::Y * 4.0, wall, true, false)];
        for &(size, concrete) in things {
            blocks.push(part(Vec3::Y * 4.1, size, concrete, true));
        }
        let hole = hole.map(|size| Cut {
            shape: part(Vec3::Y * 4.1, size, true, false).shape,
            mesh: None,
        });
        let mut world = World::default();
        world.build(&blocks, hole.as_slice());
        world
    }

    #[test]
    fn windows_make_room_for_themselves_and_stay_there() {
        let hole = Vec3::new(3.0, 2.0, 2.0);
        // As thick as the wall, thin in a hole that is there for it, a bit bigger than that hole, and one in
        // a frame of its own.
        let through = hole.with_z(1.0);
        let pane = hole.with_z(0.1);
        for (things, hole) in [
            (vec![(through, false)], None),
            (vec![(pane, false)], Some(hole)),
            (vec![(Vec3::new(3.4, 2.4, 0.1), false)], Some(hole)),
            (
                vec![(through, true), (Vec3::new(2.6, 1.6, 0.2), false)],
                None,
            ),
        ] {
            let mut world = wall_with(&things, hole);
            assert_eq!(world.bodies.len(), 1 + things.len());
            for (body, (size, _)) in world.bodies[1..].iter().zip(&things) {
                let room = size.element_product() - body.piece.mass / body.piece.density;
                assert!(
                    room < 0.1 * size.element_product() || things.len() > 1,
                    "{room}"
                );
            }
            let wall = &world.bodies[0];
            let opening = 80.0 - wall.piece.mass;
            // Counted in whole nodes, which is only roughly right.
            assert!((opening - 5.5).abs() < 2.0, "{opening} m3 cut out");
            run(&mut world, 1.0);
            assert_eq!(standing(&world), 1 + things.len(), "{things:?}");
        }
    }

    #[test]
    fn only_a_falling_building_grinds_things_away() {
        // A stone falls on the edge of a wall with a window in it, too slowly to break anything.
        let hole = Vec3::new(3.0, 2.0, 2.0);
        let mut world = wall_with(&[(hole.with_z(0.1), false)], Some(hole));
        let mass = |world: &World| world.bodies.iter().map(|b| b.piece.mass).sum::<f32>();
        let before = mass(&world);
        let stone = trebuchet::usual().piece();
        let weight = stone.mass;
        let i = world.place(stone, Vec3::new(1.0, 9.1, 0.0), Quat::IDENTITY, false);
        world.bodies[i].tower = trebuchet::TOWER;
        world.bodies[i].radius = trebuchet::RADIUS;
        world.bodies[i].velocity = Vec3::NEG_Y * 8.0;
        run(&mut world, 2.0);
        assert!((mass(&world) - weight - before).abs() < 0.01);
    }

    /// A single post of 1 x 6 x 1 m, sunk this deep into a flat ground plane.
    fn post(sunk: f32, round_foot: bool, bonds: Bonds) -> World {
        let size = Vec3::new(1.0, 6.0, 1.0);
        let mesh = round_foot.then(|| {
            // A ball with a post on it, so only the very bottom goes deep.
            let mut mesh = Piece::with_cell(size.with_x(5.0).with_z(5.0), 0.25);
            let keep = |p: Vec3| {
                let ball = p.distance(Vec3::NEG_Y * 0.5) - 2.5;
                let post = (p.x.abs() - 0.5).max(p.z.abs() - 0.5).max(-0.5 - p.y);
                ball.min(post).clamp(-4.0, 4.0)
            };
            let grid = mesh.node_positions().map(keep).collect();
            mesh = Piece::from_grid(mesh.dims, mesh.cell, grid);
            Arc::new(mesh)
        });
        let size = mesh.as_ref().map_or(size, |mesh| mesh.size());
        let block = Block {
            shape: BoxShape {
                centre: Vec3::Y * (3.0 - sunk),
                size,
                rotation: Quat::from_rotation_y(0.4),
                round: false,
            },
            cell: mesh.as_ref().map_or(0.25, |mesh| mesh.cell),
            keep_skin: mesh.is_some(),
            opaque: true,
            mesh,
            substance: Substance::Concrete,
            density: None,
            style: SurfaceStyles::default(),
            hinge: None,
            unbreakable: false,
            attached_to: None,
            elastic: None,
            strength: None,
            crumble: None,
            flammable: 0.0,
            is_leafy: false,
            friction: None,
            surface_friction: None,
            imprint: None,
            bonds,
            inset: false,
        };
        let corner = |x: f32, z: f32| Vec3::new(x, 0.0, z) * 50.0;
        let [a, b, c, d] = [(-1., -1.), (-1., 1.), (1., 1.), (1., -1.)].map(|(x, z)| corner(x, z));
        let mut world = World::default();
        world.ground = false;
        world.solids = vec![Solid::from_triangles(&[[a, b, c], [a, c, d]]).unwrap()];
        world.build(&[block], &[]);
        world
    }

    #[test]
    fn what_is_sunk_into_the_ground_stays_planted() {
        // Even deeper than the ground plane is thick.
        for (sunk, round_foot) in [(0.7, false), (2.5, false), (5.0, false), (0.7, true)] {
            let mut world = post(sunk, round_foot, Bonds::default());
            assert_eq!(standing(&world), 1, "{sunk} {round_foot}");
            let before = world.bodies[0].position;
            run(&mut world, 3.0);
            assert_eq!(world.bodies[0].position, before);
        }
        // Not if it only stands there, or if that side isn't to be fused.
        assert_eq!(standing(&post(0.0, false, Bonds::default())), 0);
        assert_eq!(standing(&post(0.3, false, Bonds::default())), 0);
        let mut loose = Bonds::default();
        loose.off[2] = true;
        assert_eq!(standing(&post(0.7, false, loose)), 0);
    }

    #[test]
    fn a_planted_post_leaves_its_stump_when_it_is_cut() {
        let mut world = post(1.0, false, Bonds::default());
        let mut shot = world.launch(Vec3::new(0.0, 2.5, 20.0), Vec3::NEG_Z, 1.0, 40.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
        assert_eq!(world.bodies.len(), 2);
        run(&mut world, 4.0);
        let stump = |b: &&Body| b.anchored;
        assert_eq!(world.bodies.iter().filter(stump).count(), 1);
        let (lo, hi) = world.bodies.iter().find(stump).unwrap().bounds();
        assert!(lo.y < -0.9 && hi.y < 2.0, "{lo} {hi}");
        let top = world.bodies.iter().find(|b| !b.anchored).unwrap();
        assert!(top.position.y < 3.0, "{}", top.position);
    }

    #[test]
    fn a_glb_can_switch_sides_off() {
        // A row of four boxes and one behind it. The third has its right side off, and only touches the
        // one behind along an edge. So has the last, but mirrored, so that it faces the second.
        let world = from_glb(include_bytes!("../tests/data/bonds.glb")).0;
        let clusters: Vec<u32> = world.bodies.iter().map(|b| b.cluster).collect();
        let joined: Vec<bool> = clusters.iter().map(|&c| c == clusters[0]).collect();
        assert_eq!(joined, [true, true, false, true, false]);
    }

    /// A lower and an upper building of four pillars and some floors, 12 m square. The pillars of the
    /// upper one stand on the lower one's roof, and are fused to it or not.
    fn two_buildings(fused: bool) -> World {
        let mut blocks = Vec::new();
        let mut add = |centre: Vec3, size: Vec3, bonds: Bonds| {
            blocks.push(Block {
                shape: BoxShape {
                    centre,
                    size,
                    rotation: Quat::IDENTITY,
                    round: false,
                },
                mesh: None,
                keep_skin: false,
                opaque: true,
                substance: Substance::Concrete,
                density: None,
                style: SurfaceStyles::default(),
                hinge: None,
                unbreakable: false,
                attached_to: None,
                elastic: None,
                cell: 0.5,
                strength: None,
                crumble: None,
                flammable: 0.0,
                is_leafy: false,
                friction: None,
                surface_friction: None,
                imprint: None,
                bonds,
                inset: false,
            });
        };
        for (base, height, floors) in [(0.0, 10.0, 1), (11.0, 20.0, 4)] {
            let mut bonds = Bonds::default();
            bonds.off[2] = !fused && base > 0.0;
            for (x, z) in [(-5.0, -5.0), (-5.0, 5.0), (5.0, -5.0), (5.0, 5.0)] {
                let centre = Vec3::new(x, base + height * 0.5, z);
                add(centre, Vec3::new(2.0, height, 2.0), bonds);
            }
            for floor in 1..=floors {
                let y = base + height * floor as f32 / floors as f32 + 0.5;
                let y = if floor == floors { y } else { y - 1.0 };
                add(Vec3::Y * y, Vec3::new(12.0, 1.0, 12.0), Bonds::default());
            }
        }
        let mut world = World::default();
        world.build(&blocks, &[]);
        world
    }

    #[test]
    fn a_side_that_is_not_fused_only_rests_on_what_is_below() {
        let mut world = two_buildings(true);
        assert_eq!(standing(&world), world.bodies.len());

        world = two_buildings(false);
        // The lower four pillars and their roof.
        assert_eq!(standing(&world), 5);
        let clusters: HashSet<u32> = world.bodies.iter().map(|b| b.cluster).collect();
        assert_eq!(clusters.len(), 2);
        let places =
            |world: &World| -> Vec<Vec3> { world.bodies.iter().map(|b| b.position).collect() };
        let before = places(&world);
        run(&mut world, 10.0);
        // It stays where it is, whole, and comes to rest.
        assert_eq!(world.bodies.len(), before.len());
        for (now, before) in places(&world).into_iter().zip(before) {
            assert!(now.distance(before) < 0.1, "{before} went to {now}");
        }
        assert!(world.bodies.iter().all(|b| b.asleep));

        // Without anything below it comes down.
        let height = top(&world);
        for x in [-5.0, 5.0] {
            shoot(&mut world, Vec3::new(x, 4.0, 50.0), Vec3::NEG_Z);
        }
        run(&mut world, 6.0);
        assert!(top(&world) < height - 3.0, "{}", top(&world));
    }

    /// A building of 70 x 70 x 210 m, with pillars that run through its floors.
    fn pillar_tower() -> World {
        from_glb(include_bytes!("../tests/data/pillars.glb")).0
    }

    #[test]
    fn a_building_on_pillars_only_falls_once_enough_of_them_are_gone() {
        let mut world = pillar_tower();
        let height = top(&world);
        let is_up = |b: &&Body| b.part == Some(Part::Column) && b.bounds().0.y > 70.0;
        let holds = |world: &World| world.bodies.iter().filter(is_up).all(|b| b.anchored);
        // The whole core and the pillars in front of it and behind it.
        for x in [-10.0, -5.0, 0.0, 5.0, 10.0] {
            shoot(&mut world, Vec3::new(x, 43.0, 200.0), Vec3::NEG_Z);
        }
        assert!(holds(&world));
        assert_eq!(top(&world), height);
        // And everything to the left of that.
        for x in [-35.0, -30.0, -25.0, -20.0, -15.0] {
            shoot(&mut world, Vec3::new(x, 43.0, 200.0), Vec3::NEG_Z);
        }
        assert!(!holds(&world));
        let mass = |world: &World| world.bodies.iter().map(|b| b.piece.mass).sum::<f32>();
        let before = mass(&world);
        collapse(&mut world, 34);
        assert!(top(&world) < 150.0, "{}", top(&world));
        // It broke up, but most of it didn't disappear.
        assert!(mass(&world) > 0.85 * before);
    }

    #[test]
    fn a_solid_glass_tower_stands_until_one_side_is_cut_and_then_falls_over() {
        let (mut world, _) = from_glb(include_bytes!("../tests/data/roof-tanks.glb"));
        assert_eq!(standing(&world), world.bodies.len());
        // The only building between the other two. Debris can end up anywhere.
        let height = |world: &World| {
            let there = |b: &&Body| b.position.xz().distance(Vec2::new(0.0, -30.0)) < 12.0;
            let tops = world.bodies.iter().filter(there).map(|b| b.bounds().1.y);
            tops.fold(0.0, f32::max)
        };
        let before = height(&world);
        for x in [-7.0] {
            shoot(&mut world, Vec3::new(x, 40.0, 100.0), Vec3::NEG_Z);
        }
        assert_eq!(height(&world), before);
        shoot(&mut world, Vec3::new(-1.0, 40.0, 100.0), Vec3::NEG_Z);
        // It leans over slowly at first.
        run(&mut world, 40.0);
        assert!(height(&world) < 50.0, "{}", height(&world));
    }
}
