//! Layers of soft snow, or of loose sand. Nothing stands on it: feet and bodies go right through to the ground below, and what they
//! take up is subtracted from the snow.
//!
//! A layer is a box, on a grid of distances to its surface like everything else that is carved. All of that would
//! be a lot of nodes, so it is cut into tiles of about a metre, and only those in which something happened have a grid. The
//! others are flat, and drawn as one mesh of plain squares. Tiles share the nodes along their edges. Those come out the same
//! in both, as whatever changes the snow only looks at where a node is, so there are no seams.
//!
//! Two things change it:
//!
//! - **Boots** leave one print for each step, at the lowest point that they reach. Otherwise they would draw a line
//!   through the snow on their way to the next step. See [`Snow::tread`].
//! - **Bodies** that move press it down all the time. See [`World::press_snow`].
//!
//! Both also take away the snow above them, since they came from there, and leave a thin layer of packed snow at the
//! bottom.
//!
//! How well a layer takes prints is its `imprint`. In snow, which has 1, they stay as they are. In sand they round out, see
//! `slump.rs`. Solid blocks of either are in `imprint.rs`.

use crate::{
    collections::HashMap,
    imprint,
    level::BoxShape,
    maths,
    nets::{self, Net},
    physics::{Body, World},
    substance::{Substance, noise},
    timing,
};
use glam::{IVec3, Quat, UVec2, UVec3, Vec3, Vec3Swizzles, Vec4};
use slump::Slump;
use std::collections::VecDeque;

/// Distance between the nodes, in metres, if a layer doesn't say.
pub const USUAL_CELL: f32 = 0.025;
/// How long a tile is, in cells.
const TILE: u32 = 40;
/// How round the outer edges of a layer are, in metres.
const ROUND: f32 = 0.12;
/// Snow that is packed can't be pressed any flatter than this, in metres, or as a share of the layer if that is less.
const PACKED: f32 = 0.03;
const PACKED_SHARE: f32 = 0.25;
/// The rim that a boot pushes up around a print: how high and wide it is, in metres, and how high it gets at most
/// where there are several. It is that much lower in thin snow, too, as a share of its depth.
const RIM: f32 = 0.028;
const RIM_WIDTH: f32 = 0.10;
const HIGHEST_RIM: f32 = 0.045;
const RIM_SHARE: f32 = 0.2;
/// The rim is uneven, over this distance, in metres.
const CRUMBS: f32 = 0.045;
/// A boot has landed if its sole is this close to what is under the snow, in metres for the usual size.
/// Toes that dip while the heel rolls up are higher than this.
const LANDED: f32 = 0.04;
/// It makes another print once it was lifted this high, moved this far or turned by this angle.
const LIFTED: f32 = 0.05;
const SHUFFLED: f32 = 0.16;
const TURNED: f32 = 0.5;
/// One that moves less than this in a step doesn't slide, in metres.
const RESTS: f32 = 0.01;
/// Something big is only pressed into the snow every other step, or less often: at most so many square metres a step.
const PRESSED_AREA: f32 = 1.5;
/// At most so many tiles get a new mesh each time that somebody asks.
const MOST_MESHES: usize = 8;
/// There can't be more layers than this.
const MOST_LAYERS: usize = 1_000_000;

/// The first of the numbers that stand for layers, where bodies have that of their tower.
const FIRST_TOWER: u32 = u32::MAX / 2;

/// The number that stands for a layer, as if it was a tower.
pub fn tower_of(layer: usize) -> u32 {
    FIRST_TOWER + layer as u32
}

/// The layer that such a number stands for.
pub fn layer_of(tower: u32) -> Option<usize> {
    let layer = tower.checked_sub(FIRST_TOWER)? as usize;
    (layer < MOST_LAYERS).then_some(layer)
}

/// The shape of a boot, or of anything else that leaves prints. All of this is in metres, for the usual size, with the toes
/// towards +z and the sole at height zero.
#[derive(Debug)]
pub struct Sole {
    /// The distance to its surface, negative inside.
    pub distance: fn(Vec3) -> f32,
    /// Where the leg meets it.
    pub ankle: Vec3,
    /// Two corners of the box around it.
    pub low: Vec3,
    pub high: Vec3,
    /// The heel and the ball of the foot: the place of each along the foot, and its radius.
    pub ends: [(f32, f32); 2],
}

/// Where a boot is.
#[derive(Clone, Copy, Debug)]
pub struct Boot {
    pub sole: &'static Sole,
    pub ankle: Vec3,
    /// From a boot whose toes point to +z.
    pub turn: Quat,
    /// How many times bigger than its sole.
    pub size: f32,
}

impl Boot {
    /// The distance from a point to it.
    pub fn distance(&self, p: Vec3) -> f32 {
        (self.sole.distance)(self.turn.inverse() * (p - self.ankle) / self.size + self.sole.ankle)
            * self.size
    }

    /// The corners of the box around it.
    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|n| {
            let pick = |axis: usize| if n >> axis & 1 == 0 { self.sole.low } else { self.sole.high }[axis];
            let corner = Vec3::new(pick(0), pick(1), pick(2));
            self.ankle + self.turn * (corner - self.sole.ankle) * self.size
        })
    }

    /// Its lowest point: that of the heel or the toes.
    pub fn lowest(&self) -> Vec3 {
        let ends = self.sole.ends.map(|(along, radius)| {
            // Over the edge, as it can lean to all sides.
            let end = Vec3::new(0.0, 0.0, along + radius.copysign(along) * 0.8);
            self.ankle + self.turn * (end - self.sole.ankle) * self.size
        });
        if ends[0].y < ends[1].y {
            ends[0]
        } else {
            ends[1]
        }
    }
}

/// Whose boot it is, and which.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Foot {
    /// That of somebody who isn't made of bodies. 0 is the right one.
    Walker(usize),
    /// A body, by its id.
    Body(u32),
}

/// What a boot was doing last.
#[derive(Clone, Copy)]
struct Tread {
    boot: Boot,
    /// Its last print, until it is lifted.
    printed: Option<Boot>,
    /// Whether it leaves another one as soon as it doesn't sink any more.
    falls: bool,
    /// Whether it was moved without being lifted, and still is.
    slides: bool,
}

/// A layer as it is at first.
#[derive(Clone, Debug)]
pub struct Plan {
    /// What layers that are changed together have in common. See `behaviour.rs`.
    pub kind: String,
    pub shape: BoxShape,
    /// Distance between the nodes, in metres.
    pub cell: f32,
    /// Linear red, green and blue.
    pub color: Vec3,
    /// What it is a layer of, which decides how it looks besides the colour.
    pub substance: Substance,
    /// How well it takes prints, from 0 for not at all to 1 for crisp ones that stay as they are.
    pub imprint: f32,
}

impl Plan {
    /// A white one that is as usual for its substance.
    pub fn new(shape: BoxShape, cell: f32, substance: Substance) -> Self {
        Self {
            kind: String::new(),
            shape,
            cell,
            color: Vec3::ONE,
            substance,
            imprint: substance.imprint(),
        }
    }
}

/// Which mesh of the snow it is: the number of the layer, and that of the tile, or `None` for all flat ones.
pub type PatchId = (usize, Option<usize>);

/// All snow in a scene.
#[derive(Default)]
pub struct Snow {
    layers: Vec<Layer>,
    treads: HashMap<Foot, Tread>,
    /// Boxes in which it changed, for whoever takes them out.
    pub changed: Vec<(Vec3, Vec3)>,
    /// Counts the steps.
    steps: u32,
}

struct Layer {
    /// The lower corner of the box, and how it is turned. Everything below is in its own axes, from that corner.
    corner: Vec3,
    turn: Quat,
    size: Vec3,
    cell: f32,
    /// Linear red, green and blue.
    color: Vec3,
    substance: Substance,
    imprint: f32,
    slump: Slump,
    /// How many tiles there are along x and z, and how many nodes a grid has.
    count: UVec2,
    dims: UVec3,
    /// The grids, with y going fastest, then x. `None` for tiles that are still flat.
    tiles: Vec<Option<Vec<f32>>>,
    /// Those whose mesh is out of date, and whether that of the flat ones is.
    waiting: VecDeque<usize>,
    flat_changed: bool,
}

impl Layer {
    fn new(plan: &Plan) -> Self {
        let (shape, cell) = (&plan.shape, plan.cell);
        let size = shape.size;
        let cells = (size / cell).ceil().max(Vec3::ONE).as_uvec3();
        let count = UVec2::new(cells.x, cells.z).map(|n| n.div_ceil(TILE));
        // One more layer of nodes on each side, and room for the rims on top.
        let rim = (HIGHEST_RIM / cell).ceil() as u32 + 2;
        let dims = UVec3::new(TILE + 2, cells.y + rim + 2, TILE + 2);
        let mut layer = Self {
            corner: shape.centre - shape.rotation * (size * 0.5),
            turn: shape.rotation,
            size,
            cell,
            color: plan.color,
            substance: plan.substance,
            imprint: plan.imprint,
            slump: Slump::default(),
            count,
            dims,
            tiles: vec![None; count.element_product() as usize],
            waiting: VecDeque::new(),
            flat_changed: true,
        };
        // The edges are round, so those aren't flat.
        for tile in 0..layer.tiles.len() {
            let (lo, hi) = layer.square(tile);
            let inner = (ROUND + cell, size.xz() - ROUND - cell);
            if lo.min_element() < inner.0 || hi.cmpgt(inner.1).any() {
                layer.tiles[tile] = Some(layer.untouched(tile));
                layer.waiting.push_back(tile);
            }
        }
        layer
    }

    fn to_local(&self, p: Vec3) -> Vec3 {
        self.turn.inverse() * (p - self.corner)
    }

    fn to_world(&self, p: Vec3) -> Vec3 {
        self.corner + self.turn * p
    }

    /// The distance to the snow as it fell. There is no lower side, as nobody sees that.
    fn fallen(&self, p: Vec3) -> f32 {
        let round = ROUND.min(self.size.y);
        let half = self.size.xz() * 0.5;
        // It ends one cell further in than its box, as the first tile has to have both sides of the surface.
        let out = (p.xz() - half).abs() - half + self.cell + round;
        let out = Vec3::new(out.x, p.y - self.size.y + round, out.y);
        out.max(Vec3::ZERO).length() + out.max_element().min(0.0) - round
    }

    fn place_of(&self, tile: usize) -> UVec2 {
        UVec2::new(tile as u32 % self.count.x, tile as u32 / self.count.x)
    }

    /// The square that the mesh of a tile covers.
    fn square(&self, tile: usize) -> (glam::Vec2, glam::Vec2) {
        let side = TILE as f32 * self.cell;
        let lo = self.place_of(tile).as_vec2() * side;
        (lo, lo + side)
    }

    /// Where a node of a tile is. The number is that in the whole layer first, or rounding would make a
    /// difference between two tiles that share it.
    fn node(&self, tile: usize, n: UVec3) -> Vec3 {
        let place = self.place_of(tile) * TILE;
        let n = (n + UVec3::new(place.x, 0, place.y)).as_ivec3() - IVec3::ONE;
        (n.as_vec3() + 0.5) * self.cell
    }

    fn untouched(&self, tile: usize) -> Vec<f32> {
        let mut grid = Vec::with_capacity(self.dims.element_product() as usize);
        for (z, x) in (0..self.dims.z).flat_map(|z| (0..self.dims.x).map(move |x| (z, x))) {
            let nodes = (0..self.dims.y).map(|y| UVec3::new(x, y, z));
            grid.extend(nodes.map(|n| self.fallen(self.node(tile, n))));
        }
        grid
    }

    /// Changes the nodes between two corners. `change` gets each column of them, from the bottom up: where its
    /// lowest node is, and the distances. It returns whether it changed any. Returns whether anything did.
    fn change(
        &mut self,
        (lo, hi): (Vec3, Vec3),
        mut change: impl FnMut(Vec3, &mut [f32]) -> bool,
    ) -> bool {
        let mut any = false;
        for tile in 0..self.tiles.len() {
            let first = self.node(tile, UVec3::ZERO);
            let from = ((lo - first) / self.cell).ceil().max(Vec3::ZERO);
            let to = ((hi - first) / self.cell).floor();
            let to = to.min((self.dims - 1).as_vec3());
            if from.x > to.x || from.z > to.z {
                continue;
            }
            let (from, to) = (from.as_uvec3(), to.as_uvec3());
            let known = self.tiles[tile].take();
            let was_flat = known.is_none();
            let mut grid = known.unwrap_or_else(|| self.untouched(tile));
            let mut changed = false;
            for (z, x) in (from.z..=to.z).flat_map(|z| (from.x..=to.x).map(move |x| (z, x))) {
                let start = (self.dims.y * (x + self.dims.x * z)) as usize;
                let column = &mut grid[start..start + self.dims.y as usize];
                changed |= change(self.node(tile, UVec3::new(x, 0, z)), column);
            }
            if changed && !self.waiting.contains(&tile) {
                self.waiting.push_back(tile);
            }
            self.flat_changed |= changed && was_flat;
            any |= changed;
            if changed || !was_flat {
                self.tiles[tile] = Some(grid);
            }
        }
        any
    }

    /// How high it is where it was pressed down. What takes prints less well is left higher.
    fn packed(&self) -> f32 {
        let least = PACKED.min(PACKED_SHARE * self.size.y);
        self.size.y - (self.size.y - least) * imprint::depth_share(self.imprint)
    }

    /// Subtracts a shape between two corners, and everything above it. `distance` is that to the shape, and `rim` what is
    /// pushed up around it.
    fn press(&mut self, bounds: (Vec3, Vec3), distance: impl Fn(Vec3) -> f32, rim: f32) -> bool {
        if self.imprint < imprint::LEAST {
            return false;
        }
        let (cell, packed, depth) = (self.cell, self.packed(), self.size.y);
        let pressed = self.change(bounds, |foot, column| {
            let mut nearest = f32::INFINITY;
            let mut changed = false;
            for (y, d) in column.iter_mut().enumerate() {
                let p = foot + Vec3::Y * y as f32 * cell;
                // The distance to what the shape swept on its way down.
                nearest = nearest.min(distance(p));
                let mut new = *d;
                if rim > 0.0 && nearest < RIM_WIDTH {
                    // Steep on the side of the print, and running out on the other.
                    let share = (nearest / RIM_WIDTH).max(0.0);
                    let profile = 6.75 * share * (1.0 - share) * (1.0 - share);
                    let uneven = 1.0 + 0.8 * noise(p.with_y(0.0) / CRUMBS);
                    let raised = *d - rim * profile * uneven;
                    let most = p.y - depth - (HIGHEST_RIM / RIM * rim);
                    new = new.min(raised.max(most));
                }
                new = new.max(-nearest.max(packed - p.y));
                if (new - *d).abs() > 1e-5 {
                    // Far away from the surface it makes no difference to the mesh.
                    changed |= new.min(*d) < 2.0 * cell && new.max(*d) > -2.0 * cell;
                    *d = new;
                }
            }
            changed
        });
        if pressed {
            self.unsettle(bounds);
        }
        pressed
    }

    /// Whether a box in the world could touch the snow, as a box in the axes of the layer.
    fn reached(&self, (lo, hi): (Vec3, Vec3)) -> Option<(Vec3, Vec3)> {
        let corner = |n: usize| {
            let pick = |axis: usize| if n >> axis & 1 == 0 { lo } else { hi }[axis];
            self.to_local(Vec3::new(pick(0), pick(1), pick(2)))
        };
        let (lo, hi) = (0..8)
            .map(corner)
            .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let apart = hi.cmplt(Vec3::ZERO).any() || lo.cmpgt(self.size).any();
        (!apart).then_some((lo, hi))
    }

    /// The distance to the snow in its own axes, negative inside. Only right near its surface, and only in and
    /// above its box.
    fn distance(&self, p: Vec3) -> f32 {
        let side = TILE as f32 * self.cell;
        let place = (p.xz() / side).floor();
        if place.min_element() < 0.0 || place.cmpge(self.count.as_vec2()).any() {
            return self.fallen(p);
        }
        let place = place.as_uvec2();
        let tile = (place.x + self.count.x * place.y) as usize;
        let Some(grid) = &self.tiles[tile] else {
            return self.fallen(p);
        };
        let at = (p - self.node(tile, UVec3::ZERO)) / self.cell;
        let last = (self.dims - 2).as_vec3();
        if at.y > last.y + 1.0 {
            return p.y - self.size.y;
        }
        let n = at.floor().clamp(Vec3::ZERO, last);
        let share = (at - n).clamp(Vec3::ZERO, Vec3::ONE);
        let n = n.as_uvec3();
        (0..8)
            .map(|k: u32| {
                let step = UVec3::new(k & 1, k >> 1 & 1, k >> 2 & 1);
                let m = n + step;
                let weight = Vec3::select(step.cmpeq(UVec3::ONE), share, 1.0 - share);
                let index = m.y + self.dims.y * (m.x + self.dims.x * m.z);
                grid[index as usize] * weight.element_product()
            })
            .sum()
    }

    /// The mesh of a tile that isn't flat.
    fn mesh(&self, tile: usize) -> Net {
        let Some(grid) = &self.tiles[tile] else {
            return Net::default();
        };
        let first = self.node(tile, UVec3::ZERO);
        let index = |n: UVec3| (n.y + self.dims.y * (n.x + self.dims.x * n.z)) as usize;
        let net = nets::build(self.dims, first, self.cell, |n| grid[index(n)]);
        self.placed(net)
    }

    /// The mesh of all that are.
    fn flat_mesh(&self) -> Net {
        // A little too big, as pixels would show through where the long side of a square meets many short ones.
        const OVERLAP: f32 = 0.005;
        let mut net = Net::default();
        for tile in (0..self.tiles.len()).filter(|&tile| self.tiles[tile].is_none()) {
            let (lo, hi) = self.square(tile);
            let (lo, hi) = (lo - OVERLAP, hi + OVERLAP);
            let corners = [(lo.x, lo.y), (lo.x, hi.y), (hi.x, hi.y), (hi.x, lo.y)];
            let corners = corners.map(|(x, z)| Vec3::new(x, self.size.y, z));
            net.add_square(corners, Vec3::Y);
        }
        self.placed(net)
    }

    /// Moves a mesh to where the layer is in the world.
    fn placed(&self, mut net: Net) -> Net {
        for p in &mut net.positions {
            *p = self.to_world(Vec3::from(*p)).to_array();
        }
        for n in &mut net.normals {
            *n = (self.turn * Vec3::from(*n)).to_array();
        }
        net
    }
}

impl Snow {
    /// Covers a box with snow, or whatever the plan says.
    pub fn add_layer(&mut self, plan: &Plan) {
        self.layers.push(Layer::new(plan));
    }

    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// Changes how well layers take prints, where `of` says so. It makes no difference to the prints that are there.
    pub(crate) fn change_imprints(&mut self, of: impl Fn(usize) -> Option<f32>) {
        for (n, layer) in self.layers.iter_mut().enumerate() {
            if let Some(imprint) = of(n) {
                layer.imprint = imprint;
            }
        }
    }

    /// How far a line goes before it meets a layer, if that is within `range`, and which that is.
    pub(crate) fn first_hit(&self, origin: Vec3, dir: Vec3, range: f32) -> Option<(f32, usize)> {
        let hits = self.layers.iter().enumerate().filter_map(|(n, layer)| {
            let (from, way) = (layer.to_local(origin), layer.turn.inverse() * dir);
            // Where it is in the box.
            let (a, b) = (-from / way, (layer.size - from) / way);
            let enter = a.min(b).max_element().max(0.0);
            let leave = a.max(b).min_element().min(range);
            let steps = ((leave - enter) / layer.cell).ceil().max(0.0) as usize;
            let mut along = (0..=steps).map(|n| (enter + n as f32 * layer.cell).min(leave));
            let hit = along.find(|far| *far >= enter && layer.distance(from + way * far) < 1e-3);
            hit.filter(|_| enter <= leave).map(|far| (far, n))
        });
        hits.min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// What a layer is made of.
    pub fn substance(&self, layer: usize) -> Substance {
        self.layers[layer].substance
    }

    /// The colour of a layer, in linear red, green and blue, the plane of its surface, as the way up and how far that is
    /// from the origin, and its depth.
    pub fn look(&self, layer: usize) -> (Vec3, Vec4, f32) {
        let layer = &self.layers[layer];
        let up = layer.turn * Vec3::Y;
        let far = layer.to_world(Vec3::Y * layer.size.y).dot(up);
        (layer.color, up.extend(far), layer.size.y)
    }

    /// The meshes that changed since this was last asked, in the world. There is a limit to how many come at once.
    pub fn take_changes(&mut self) -> Vec<(PatchId, Net)> {
        let mut changes = Vec::new();
        for (n, layer) in self.layers.iter_mut().enumerate() {
            // Before the game starts, there is time for all.
            let is_new = layer.flat_changed && layer.waiting.len() > MOST_MESHES;
            let most = if is_new { usize::MAX } else { MOST_MESHES };
            let count = layer.waiting.len().min(most);
            let turn: Vec<usize> = layer.waiting.drain(..count).collect();
            changes.extend(turn.iter().map(|&t| ((n, Some(t)), layer.mesh(t))));
            // Only once nothing is missing where there was a flat one before.
            if layer.flat_changed && layer.waiting.is_empty() {
                layer.flat_changed = false;
                changes.push(((n, None), layer.flat_mesh()));
            }
        }
        changes
    }

    /// The same as [`World::tread`] if there is nothing but snow.
    pub fn tread(&mut self, foot: Foot, boot: Boot) -> bool {
        let print = self.follow(foot, boot, |_| false);
        print.iter().for_each(|print| self.print(print));
        print.is_some()
    }

    /// Tells where a boot of somebody on their feet is now. Returns where it leaves a print, each time that it comes down on
    /// what is under the snow, or on something else that takes prints, which is up to `stands`. See [`World::tread`].
    pub(crate) fn follow(
        &mut self,
        foot: Foot,
        boot: Boot,
        stands: impl Fn(&Boot) -> bool,
    ) -> Option<Boot> {
        let mut prints = None;
        let size = boot.size;
        let old = self.treads.get(&foot).copied();
        // Nobody knows where a new one was before, so it leaves a print where it is.
        let old = old.unwrap_or(Tread {
            boot,
            printed: None,
            falls: true,
            slides: false,
        });
        let mut now = Tread { boot, ..old };
        let sinks = old.boot.lowest().y - boot.lowest().y > 1e-3 * size;
        now.falls |= sinks;
        if boot.lowest().y - old.boot.lowest().y > LIFTED * size * 0.2 {
            // It is on its way up. If it came down until just now, it still leaves its print below: with few steps a
            // second, a fast foot is up again in the very next one.
            now.falls &= !now.slides;
            now.slides = false;
        }
        if let Some(print) = now.printed {
            let lifted = boot.lowest().y - print.lowest().y > LIFTED * size;
            let shuffled = boot.ankle.distance(print.ankle) > SHUFFLED * size;
            let turned = (boot.turn * Vec3::Z).dot(print.turn * Vec3::Z) < maths::cos(TURNED);
            if lifted || shuffled || turned {
                now.printed = None;
                (now.falls, now.slides) = (!lifted, !lifted);
            }
        }
        // Where it was lowest.
        let lowest = if old.boot.lowest().y < boot.lowest().y {
            old.boot
        } else {
            boot
        };
        // One that slides along the ground doesn't leave a row of them, only one where it stops.
        now.slides &= old.boot.ankle.distance(boot.ankle) > RESTS * size;
        if now.printed.is_none() && now.falls && !sinks && !now.slides {
            now.falls = false;
            if self.has_landed(&lowest) || stands(&lowest) {
                prints = Some(lowest);
                now.printed = Some(lowest);
            }
        }
        self.treads.insert(foot, now);
        prints
    }

    /// Whether a boot stands on what is under the snow.
    fn has_landed(&self, boot: &Boot) -> bool {
        self.layers.iter().any(|layer| {
            let at = layer.to_local(boot.lowest());
            let reach = LANDED * boot.size;
            let beside = at.xz().cmplt(glam::Vec2::splat(-reach)).any()
                || at.xz().cmpgt(layer.size.xz() + reach).any();
            // A big boot may stand on snow that isn't even that deep.
            !beside && at.y > -reach && at.y < reach.min(layer.size.y)
        })
    }

    /// Leaves the print of a boot.
    pub fn print(&mut self, boot: &Boot) {
        let around = RIM_WIDTH + USUAL_CELL;
        let corners = boot.corners();
        let lo = corners.iter().copied().fold(Vec3::MAX, Vec3::min) - around;
        let hi = corners.iter().copied().fold(Vec3::MIN, Vec3::max) + around;
        for layer in &mut self.layers {
            let Some(bounds) = layer.reached((lo, hi)) else {
                continue;
            };
            let back = layer.turn.inverse();
            let local = Boot {
                sole: boot.sole,
                ankle: layer.to_local(boot.ankle),
                turn: back * boot.turn,
                size: boot.size,
            };
            let rim = RIM.min(RIM_SHARE * layer.size.y);
            if layer.press(bounds, |p| local.distance(p), rim) {
                self.changed.push((lo, hi));
            }
        }
    }

    /// Presses a body into the snow. Returns whether that changed anything.
    fn press(&mut self, body: &Body) -> bool {
        let (lo, hi) = body.bounds();
        let mut any = false;
        for layer in &mut self.layers {
            // Two cells more, for the slopes around it.
            let around = 2.0 * layer.cell;
            let Some(bounds) = layer.reached((lo - around, hi + around)) else {
                continue;
            };
            let turn = body.rotation.inverse() * layer.turn;
            let shift = body.to_local(layer.corner);
            let distance = |p: Vec3| body.piece.distance(shift + turn * p);
            any |= layer.press(bounds, distance, 0.0);
        }
        if any {
            self.changed.push((lo, hi));
        }
        any
    }

    /// Lets what is too steep slide.
    fn slump(&mut self) {
        for layer in &mut self.layers {
            for (lo, hi) in layer.slump(self.steps) {
                let corners = (0..8).map(|n| {
                    let pick = |axis: usize| if n >> axis & 1 == 0 { lo } else { hi }[axis];
                    layer.to_world(Vec3::new(pick(0), pick(1), pick(2)))
                });
                let bounds =
                    corners.fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
                self.changed.push(bounds);
            }
        }
    }

    /// The distance from a point to the nearest snow, negative inside, and the way out of it, if it is within `reach`.
    pub fn surface(&self, p: Vec3, reach: f32) -> Option<(f32, Vec3)> {
        let layers = self.layers.iter().filter_map(|layer| {
            let at = layer.to_local(p);
            let top = layer.size + Vec3::Y * HIGHEST_RIM;
            if (at + reach).min_element() < 0.0 || (at - reach).cmpgt(top).any() {
                return None;
            }
            let distance = layer.distance(at);
            let step = |axis: Vec3| {
                let step = axis * layer.cell * 0.5;
                layer.distance(at + step) - layer.distance(at - step)
            };
            let slope = Vec3::new(step(Vec3::X), step(Vec3::Y), step(Vec3::Z));
            let out = layer.turn * slope.normalize_or(Vec3::Y);
            (distance < reach).then_some((distance, out))
        });
        layers.min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

impl World {
    /// Presses everything that moves into the snow, has the feet of those who walk leave prints, and lets sand slide.
    pub(crate) fn press_snow(&mut self) {
        let _time = timing::span("snow");
        let has_layers = !self.snow.is_empty();
        let mut boots = Vec::new();
        let snow = &mut self.snow;
        snow.steps = snow.steps.wrapping_add(1);
        snow.treads.retain(|foot, _| match foot {
            Foot::Walker(_) => true,
            Foot::Body(id) => self.members.contains_key(id),
        });
        for body in self.bodies.iter().filter(|b| !b.asleep) {
            if let Some(part) = self.members.get(&body.id)
                && self.treading.contains(&part.whole)
            {
                if let Some((sole, to_ankle)) = part.sole {
                    let middle = body.position - body.rotation * part.at;
                    let boot = Boot {
                        sole,
                        ankle: middle + body.rotation * to_ankle * part.size,
                        turn: body.rotation,
                        size: part.size,
                    };
                    boots.push((Foot::Body(body.id), boot));
                }
                continue;
            }
            if !has_layers {
                continue;
            }
            let (lo, hi) = body.bounds();
            let area = (hi.x - lo.x) * (hi.z - lo.z);
            let every = (area / PRESSED_AREA).ceil().max(1.0) as u32;
            // Not all of them in the same step.
            if (snow.steps + body.id).is_multiple_of(every) {
                snow.press(body);
            }
        }
        for (foot, boot) in boots {
            self.tread(foot, boot);
        }
        self.snow.slump();
    }
}

mod slump;
#[cfg(test)]
mod tests;
