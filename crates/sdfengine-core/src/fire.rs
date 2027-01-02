//! Fire that eats its way through whatever is flammable, one grid node at a time.
//!
//! Every node of a burning body has a stage, which goes up as time passes:
//!
//! | stage | |
//! |---|---|
//! | 0 | not burning |
//! | 1 | black, gives off a little smoke |
//! | 2 | smoulders: starts to glow, more smoke |
//! | 3 | burns, and sets fire to what is next to it on the surface |
//! | 4 | burns with bigger flames |
//! | 5 | like 3 |
//! | 6 | like 2, as the flames die down |
//! | 7 | grey ash |
//! | 8 | wastes away, and is gone at 9. What was below it is next |
//!
//! So a fire goes across the surface first and then inwards, until nothing is left. Water puts a node back to
//! stage 0, but it stays black. How fast all this goes depends on [`Body::flammable`].
//!
//! The nodes that waste away are carved off like anything else that is cut from a body. Beams that burn through
//! break, and what they held up comes down.

use crate::{
    collections::HashSet,
    maths,
    physics::{Body, Effect, World},
    piece::Piece,
    random::Random,
    timing,
};
use glam::{IVec3, UVec3, Vec3};

/// The stages at which something happens.
pub const BLACK: f32 = 1.0;
pub const SMOULDERS: f32 = 2.0;
pub const BURNS: f32 = 3.0;
pub const DIES_DOWN: f32 = 6.0;
pub const ASH: f32 = 7.0;
pub const WASTES: f32 = 8.0;
pub const GONE: f32 = 9.0;

/// Fires go on in steps of this many seconds.
pub(crate) const TICK: f32 = 0.1;
/// What wastes away is carved off once in so many of those, because that costs the most.
const CARVE_EVERY: u32 = 5;
/// How many seconds a stage lasts for a node of this size, in metres, if it is as flammable as wood. Bigger nodes
/// take longer, but not by as much as they are bigger.
const STAGE_SECONDS: f32 = 1.4;
const STAGE_CELL: f32 = 0.1;
/// The least and the most of that, whatever the size.
const SECONDS: std::ops::RangeInclusive<f32> = 0.6..=3.0;
/// Some nodes burn faster than others by up to this factor, or fires would be square.
const UNEVEN: f32 = 0.35;
/// How many balls of heat a body gives off in one step at most, for others to catch fire from.
const MOST_HEATS: usize = 40;
/// Leaves and the like burn down as if they were made of nodes this big, in metres.
pub(crate) const LEAF_CELL: f32 = 0.15;

/// How flammable something is that has this word in the name of its material.
const NAMES: [(&str, f32); 5] = [
    ("bark", 1.0),
    ("foliage", 0.5),
    ("leaf", 0.5),
    ("leaves", 0.5),
    ("needles", 0.5),
];

/// How flammable a material is, if its name says so. Whatever it says about wood is up to its substance.
pub fn named(material: &str) -> Option<f32> {
    let name = material.to_lowercase();
    let found = NAMES.iter().find(|(word, _)| name.contains(word));
    found.map(|(_, flammable)| *flammable)
}

/// Whether a material is that of leaves, by its name.
pub fn is_leafy(material: &str) -> bool {
    named(material).is_some_and(|flammable| flammable < 1.0)
}

/// How many stages something gets through in a second.
pub(crate) fn pace(flammable: f32, cell: f32) -> f32 {
    let seconds = STAGE_SECONDS * (cell / STAGE_CELL).sqrt();
    flammable / seconds.clamp(*SECONDS.start(), *SECONDS.end())
}

/// The pace of leaves and other meshes that burn as a whole.
pub(crate) fn leaf_pace(flammable: f32) -> f32 {
    pace(flammable, LEAF_CELL)
}

/// The fire on a body, and what it left behind. Has the same nodes as the body's grid.
#[derive(Clone)]
pub struct Burn {
    pub dims: UVec3,
    /// Where it starts in the tower, as for [`Piece::tower_corner`], and the distance between its nodes at the body's
    /// full size.
    corner: Vec3,
    cell: f32,
    stages: Vec<f32>,
    /// How black each node is. Those that have been on fire are as black as can be, and stay that way.
    black: Vec<u8>,
    /// The nodes that are on fire now.
    active: Vec<u32>,
    /// Goes up whenever it looks different.
    pub version: u32,
}

/// A place that sets fire to whatever flammable is this close to it.
#[derive(Clone, Copy, Debug)]
pub struct Heat {
    pub at: Vec3,
    pub radius: f32,
}

/// What there is to know about all fires in a world together.
pub struct Fires {
    /// How many times as fast as usual they burn.
    pub speed: f32,
    /// What will set things on fire in the next step.
    pub lit: Vec<Heat>,
    /// What did so in the last one. Things outside of the world, like leaves, look here. See `attached.rs`.
    pub heats: Vec<Heat>,
    /// The number of steps so far.
    pub ticks: u32,
    clock: f32,
    /// Whether there was one in the last step of the world.
    is_due: bool,
}

impl Default for Fires {
    fn default() -> Self {
        Self {
            speed: 1.0,
            lit: Vec::new(),
            heats: Vec::new(),
            ticks: 0,
            clock: 0.0,
            is_due: false,
        }
    }
}

/// A bit of a fire, for whoever makes the smoke and the flames.
#[derive(Clone, Copy, Debug)]
pub struct Ember {
    pub at: Vec3,
    /// The way out of the material.
    pub out: Vec3,
    pub stage: f32,
    /// How wide the bit is, in metres.
    pub size: f32,
}

/// The same number from 0 to 1 every time for a node.
pub(crate) fn chance(n: Vec3) -> f32 {
    let n = n.round().as_ivec3();
    let mut h = (n.x as u32).wrapping_mul(0x8DA6_B343)
        ^ (n.y as u32).wrapping_mul(0xD816_3841)
        ^ (n.z as u32).wrapping_mul(0xCB1A_B31F);
    h = (h ^ (h >> 13)).wrapping_mul(0x5BD1_E995);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
}

fn node_at(dims: UVec3, i: u32) -> UVec3 {
    let across = dims.x * dims.y;
    UVec3::new(i % dims.x, i % across / dims.x, i / across)
}

fn index(dims: UVec3, n: UVec3) -> usize {
    (n.x + dims.x * (n.y + dims.y * n.z)) as usize
}

/// The nodes around one that are in the grid, including those that only share an edge or a corner.
fn around(dims: UVec3, n: UVec3) -> impl Iterator<Item = UVec3> {
    let lo = n.saturating_sub(UVec3::ONE);
    let hi = (n + 1).min(dims - 1);
    let rows = (lo.z..=hi.z).flat_map(move |z| (lo.y..=hi.y).map(move |y| (y, z)));
    rows.flat_map(move |(y, z)| (lo.x..=hi.x).map(move |x| UVec3::new(x, y, z)))
        .filter(move |m| *m != n)
}

const SIDES: [IVec3; 6] = [
    IVec3::X,
    IVec3::NEG_X,
    IVec3::Y,
    IVec3::NEG_Y,
    IVec3::Z,
    IVec3::NEG_Z,
];

/// The sum of the directions in which there is nothing next to a node. Zero if it is inside.
fn openings(piece: &Piece, n: UVec3) -> (bool, Vec3) {
    let mut open = (false, Vec3::ZERO);
    for side in SIDES {
        let m = n.as_ivec3() + side;
        let is_in = m.cmpge(IVec3::ZERO).all() && m.cmplt(piece.dims.as_ivec3()).all();
        if !is_in || piece.grid[piece.index(m.as_uvec3())] > 0.0 {
            open.0 = true;
            open.1 += side.as_vec3();
        }
    }
    open
}

fn is_on_surface(piece: &Piece, n: UVec3) -> bool {
    piece.grid[piece.index(n)] <= 0.0 && openings(piece, n).0
}

/// The nodes on the surface of a piece that are this close to a point, in the piece's own space, with how far they are.
fn surface_near(piece: &Piece, at: Vec3, radius: f32) -> impl Iterator<Item = (UVec3, f32)> {
    let at = (at - piece.min) / piece.cell;
    let reach = radius / piece.cell;
    let last = (piece.dims - 1).as_vec3();
    let (lo, hi) = ((at - reach).ceil(), (at + reach).floor());
    let is_near = lo.cmple(last).all() && hi.cmpge(Vec3::ZERO).all();
    let lo = lo.max(Vec3::ZERO).as_uvec3();
    let hi = hi.max(Vec3::ZERO).min(last).as_uvec3();
    let layers = (lo.z..=hi.z).filter(move |_| is_near);
    let rows = layers.flat_map(move |z| (lo.y..=hi.y).map(move |y| (y, z)));
    rows.flat_map(move |(y, z)| (lo.x..=hi.x).map(move |x| UVec3::new(x, y, z)))
        .map(move |n| (n, n.as_vec3().distance(at) * piece.cell))
        .filter(move |&(n, far)| far <= radius && is_on_surface(piece, n))
}

impl Burn {
    /// For a body that isn't on fire yet, at its full size.
    fn new(piece: &Piece) -> Self {
        let nodes = piece.grid.len();
        Self {
            dims: piece.dims,
            corner: piece.tower_corner,
            cell: piece.cell,
            stages: vec![0.0; nodes],
            black: vec![0; nodes],
            active: Vec::new(),
            version: 0,
        }
    }

    fn fits(&self, piece: &Piece, cell: f32) -> bool {
        self.dims == piece.dims
            && (self.corner - piece.tower_corner).abs().max_element() < 0.01 * cell
            && (self.cell - cell).abs() < 0.01 * cell
    }

    /// What of it is on a piece that was cut from the body, or whose grid was made finer. The piece has to be at its
    /// full size.
    pub(crate) fn passed_on(&self, piece: &Piece) -> Self {
        let mut own = Self {
            version: self.version + 1,
            ..Self::new(piece)
        };
        for i in 0..own.stages.len() {
            let n = node_at(own.dims, i as u32).as_vec3() * own.cell + own.corner;
            let from = ((n - self.corner) / self.cell).round();
            if from.cmplt(Vec3::ZERO).any() || from.cmpge(self.dims.as_vec3()).any() {
                continue;
            }
            let from = index(self.dims, from.as_uvec3());
            own.stages[i] = self.stages[from];
            own.black[i] = self.black[from];
            if own.stages[i] > 0.0 && piece.grid[i] <= 0.0 {
                own.active.push(i as u32);
            }
        }
        own
    }

    pub fn is_out(&self) -> bool {
        self.active.is_empty()
    }

    /// The stage of a node, by its number in the grid.
    pub fn stage(&self, i: usize) -> f32 {
        self.stages[i]
    }

    /// Whether a node was ever on fire.
    pub fn is_black(&self, i: usize) -> bool {
        self.black[i] == u8::MAX
    }

    fn light(&mut self, i: usize) -> bool {
        if self.stages[i] > 0.0 {
            return false;
        }
        self.stages[i] = BLACK;
        self.black[i] = u8::MAX;
        self.active.push(i as u32);
        true
    }

    /// Lets the fire go on for some time. `pace` is that of an average node. Returns the nodes that are hot enough to
    /// set fire to other bodies.
    fn advance(&mut self, piece: &Piece, pace: f32, dt: f32) -> Vec<UVec3> {
        let mut hot = Vec::new();
        let mut active = std::mem::take(&mut self.active);
        active.retain(|&i| {
            let i = i as usize;
            if piece.grid[i] > 0.0 {
                // Something else took it away.
                self.stages[i] = 0.0;
                return false;
            }
            let n = node_at(self.dims, i as u32);
            let luck = chance(n.as_vec3() + self.corner / self.cell);
            let before = self.stages[i];
            let now = before + pace * dt * (1.0 + UNEVEN * (2.0 * luck - 1.0));
            self.stages[i] = now.min(GONE);
            // It goes on being hot while it burns, for what is laid open in the meantime.
            if now < DIES_DOWN && now >= BURNS && now.floor() > before.floor() {
                hot.push(n);
            }
            true
        });
        self.active = active;
        for &n in &hot {
            for m in around(self.dims, n) {
                if is_on_surface(piece, m) {
                    self.light(piece.index(m));
                }
            }
        }
        self.version += 1;
        hot
    }

    /// Black in the second and the stage in the first of two bytes for each node, for the renderer. Nodes that are
    /// just outside of the material get those of what is next to them, so that it can look between nodes.
    pub fn texels(&self, piece: &Piece) -> Vec<u8> {
        let mut texels = vec![0; self.stages.len() * 2];
        for (i, &black) in self
            .black
            .iter()
            .enumerate()
            .filter(|(_, black)| **black > 0)
        {
            if piece.grid[i] > 0.0 {
                continue;
            }
            let stage = (self.stages[i] / GONE * 255.0).round() as u8;
            texels[2 * i] = stage;
            texels[2 * i + 1] = black;
            for m in around(self.dims, node_at(self.dims, i as u32)) {
                let m = piece.index(m);
                if piece.grid[m] > 0.0 {
                    texels[2 * m] = texels[2 * m].max(stage);
                    texels[2 * m + 1] = texels[2 * m + 1].max(black);
                }
            }
        }
        texels
    }
}

impl Piece {
    /// Carves off the nodes that have wasted away and thins those that are about to. Returns whether any went, and
    /// adds them to `gone`.
    fn waste(&mut self, burn: &Burn, gone: &mut Vec<UVec3>) -> bool {
        let mut changed = Vec::new();
        let mut grid = self.grid.as_ref().clone();
        for &i in &burn.active {
            let stage = burn.stages[i as usize];
            // Halfway between this node and the next there is nothing left at the end.
            let left = (stage - 0.5 * (WASTES + GONE)) * self.cell;
            if stage < WASTES || left <= grid[i as usize] {
                continue;
            }
            let n = node_at(self.dims, i);
            if left > 0.0 && grid[i as usize] <= 0.0 {
                gone.push(n);
            }
            grid[i as usize] = left;
            changed.push(n);
        }
        if changed.is_empty() {
            return false;
        }
        // What is far from anything can say so.
        for &n in &changed {
            for m in around(self.dims, n).chain([n]) {
                let i = self.index(m);
                let alone =
                    grid[i] > 0.0 && around(self.dims, m).all(|m| grid[self.index(m)] > 0.0);
                if alone {
                    grid[i] = grid[i].max(self.cell);
                }
            }
        }
        *std::sync::Arc::make_mut(&mut self.grid) = grid;
        self.repair_distances(changed);
        true
    }
}

impl Body {
    pub fn is_burning(&self) -> bool {
        self.burn.as_ref().is_some_and(|burn| !burn.is_out()) || self.is_burning_leaf()
    }

    /// Ends its fire at once. What is black stays black.
    pub(crate) fn put_out(&mut self) {
        if let Some(burn) = self.burn.as_mut().filter(|burn| !burn.is_out()) {
            for i in std::mem::take(&mut burn.active) {
                burn.stages[i as usize] = 0.0;
            }
            burn.version += 1;
        }
        if let Some(leaf) = &mut self.foliage {
            leaf.stage = 0.0;
        }
    }

    pub fn can_burn(&self) -> bool {
        self.flammable > 0.0 && !self.unbreakable && !self.is_fading() && !self.is_stone()
    }

    /// Sets fire to the surface around a point in the world. Returns whether any of it caught fire.
    fn catch_fire(&mut self, heat: &Heat) -> bool {
        if !self.can_burn() {
            return false;
        }
        let piece = &self.piece;
        let mut caught = false;
        for (n, _) in surface_near(piece, self.to_local(heat.at), heat.radius) {
            let burn = self.burn.get_or_insert_with(|| Box::new(Burn::new(piece)));
            caught |= burn.light(piece.index(n));
        }
        caught
    }

    /// Leaves soot around a point in the world, on something that can't burn. Nothing else happens to it.
    fn scorch(&mut self, at: Vec3, radius: f32) {
        if self.is_fading() || self.is_stone() {
            return;
        }
        let is_near = self.piece.distance(self.to_local(at)) < 0.5 * radius;
        if let Some(leaf) = &mut self.foliage {
            leaf.is_black |= is_near;
            return;
        }
        let piece = &self.piece;
        // It thins out towards the edge, which also hides how coarse the grid is.
        let faint = radius.max(piece.cell);
        for (n, far) in surface_near(piece, self.to_local(at), faint) {
            let soot = (1.6 * (1.0 - far / faint)).min(1.0);
            let burn = self.burn.get_or_insert_with(|| Box::new(Burn::new(piece)));
            let black = &mut burn.black[piece.index(n)];
            // Never quite as black as what was on fire.
            *black = (*black).max((soot * 254.0) as u8);
        }
        if let Some(burn) = &mut self.burn {
            burn.version += 1;
        }
    }

    /// Where a node is in the world, and the way out of the material there.
    fn ember(&self, n: UVec3) -> (Vec3, Vec3) {
        let out = openings(&self.piece, n).1.normalize_or(Vec3::Y);
        let p = self.piece.min + n.as_vec3() * self.piece.cell;
        (self.to_world(p), self.rotation * out)
    }
}

impl World {
    /// Sets fire to everything flammable around a point.
    pub fn ignite(&mut self, at: Vec3, radius: f32) {
        self.fires.lit.push(Heat { at, radius });
    }

    /// Blackens everything around a point that a fireball hit, as far as it doesn't catch fire. `out` is the way out of
    /// what it hit.
    pub fn scorch(&mut self, at: Vec3, out: Vec3, radius: f32) {
        for body in self.bodies.iter_mut().filter(|body| !body.can_burn()) {
            let (lo, hi) = body.bounds();
            if (at - radius).cmple(hi).all() && (at + radius).cmpge(lo).all() {
                body.scorch(at, radius);
            }
        }
        self.soot.add(at, out, radius, &self.solids, self.ground);
    }

    /// Lets everything burn on for a while.
    pub(crate) fn step_fires(&mut self, dt: f32) {
        let _time = timing::span("fire: spreading");
        self.fires.is_due = false;
        // Whatever is left over from a slow frame can wait.
        self.fires.clock = (self.fires.clock + dt).min(2.0 * TICK);
        if self.fires.clock < TICK {
            return;
        }
        self.fires.clock -= TICK;
        self.fires.ticks = self.fires.ticks.wrapping_add(1);
        let heats = std::mem::take(&mut self.fires.lit);
        self.catch_fire(&heats);
        self.fires.heats = heats;
        self.fires.is_due = true;
        let burnt_up = self.burn_on(|_| true);
        if !burnt_up.is_empty() {
            self.drop_leaves(&burnt_up);
        }
    }

    /// Lets those bodies burn that weren't in the world during its last step, and catch fire from what burns. For what
    /// somebody only puts there in between. Call it after every step.
    pub fn burn_late(&mut self, ids: &HashSet<u32>) {
        if !self.fires.is_due {
            return;
        }
        let heats = std::mem::take(&mut self.fires.heats);
        for body in &mut self.bodies {
            if ids.contains(&body.id) {
                heats.iter().for_each(|heat| {
                    body.catch_fire(heat);
                });
            }
        }
        self.fires.heats = heats;
        self.burn_on(|body| ids.contains(&body.id));
    }

    /// Lets some of the bodies burn on for a [`TICK`]. Returns the leaves that are gone.
    fn burn_on(&mut self, is_meant: impl Fn(&Body) -> bool) -> HashSet<u32> {
        let (ticks, speed) = (self.fires.ticks, self.fires.speed);
        let mut wasting = Vec::new();
        // Leaves go all at once, now and then.
        let mut burnt_up = HashSet::default();
        for body in self.bodies.iter_mut().filter(|body| is_meant(body)) {
            if !body.burn_as_leaf(speed, &mut self.fires.lit) && ticks % CARVE_EVERY == 0 {
                burnt_up.insert(body.id);
            }
            let Some(mut burn) = body.burn.take() else {
                continue;
            };
            let cell = body.piece.cell / body.scale;
            if !burn.fits(&body.piece, cell) {
                *burn = burn.passed_on(&body.full_size());
            }
            if !burn.is_out() {
                let pace = pace(body.flammable, cell) * speed;
                let hot = burn.advance(&body.piece, pace, TICK);
                let few = hot.len().div_ceil(MOST_HEATS).max(1);
                // Spread out over all of them, and not the same ones each time.
                for &n in hot.iter().skip(ticks as usize % few).step_by(few) {
                    self.fires.lit.push(Heat {
                        at: body.ember(n).0,
                        // Reaches what touches it, whose nodes can be a cell below its surface.
                        radius: 1.8 * body.piece.cell,
                    });
                }
                // Not all in the same step.
                let is_due = (ticks + body.id) % CARVE_EVERY == 0;
                if is_due
                    && burn
                        .active
                        .iter()
                        .any(|&i| burn.stages[i as usize] >= WASTES)
                {
                    wasting.push(body.id);
                }
            }
            body.burn = Some(burn);
        }
        for id in wasting {
            self.waste_away(id);
        }
        burnt_up
    }

    fn catch_fire(&mut self, heats: &[Heat]) {
        let bounds = |heat: &Heat| (heat.at - heat.radius, heat.at + heat.radius);
        let all = heats.iter().map(bounds);
        let Some((lo, hi)) = all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else {
            return;
        };
        for body in self.bodies.iter_mut().filter(|body| body.can_burn()) {
            let (own_lo, own_hi) = body.bounds();
            let near = |lo: Vec3, hi: Vec3| lo.cmple(own_hi).all() && hi.cmpge(own_lo).all();
            if !near(lo, hi) {
                continue;
            }
            if body.foliage.is_some() {
                body.catch_fire_as_leaf(heats);
                continue;
            }
            for heat in heats {
                let (lo, hi) = bounds(heat);
                if near(lo, hi) {
                    body.catch_fire(heat);
                }
            }
        }
    }

    /// Carves off what has burnt up of a body, and lets the fire go on to what was below that.
    /// [`World::step`] finds out what came loose, once for all that burns.
    fn waste_away(&mut self, id: u32) {
        let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
            return;
        };
        let body = &self.bodies[i];
        if !body.can_burn() {
            return;
        }
        let bounds = body.bounds();
        self.carve(i, bounds, &mut Vec::new(), |body| {
            let Some(mut burn) = body.burn.take() else {
                return false;
            };
            let mut gone = Vec::new();
            let changed = body.piece.waste(&burn, &mut gone);
            for n in gone {
                for side in SIDES {
                    let m = n.as_ivec3() + side;
                    let is_in = m.cmpge(IVec3::ZERO).all() && m.cmplt(burn.dims.as_ivec3()).all();
                    if is_in && body.piece.grid[index(burn.dims, m.as_uvec3())] <= 0.0 {
                        burn.light(index(burn.dims, m.as_uvec3()));
                    }
                }
            }
            body.burn = Some(burn);
            changed
        });
    }

    /// Puts out the fire wherever `is_wet` finds water, given a point on the surface, the way out of the material
    /// there and how wide the burning bit is. It should also use up that water. Only looks once in each step of
    /// the fire, so call it after every [`World::step`].
    pub fn douse(&mut self, mut is_wet: impl FnMut(Vec3, Vec3, f32) -> bool) {
        let _time = timing::span("fire: putting it out");
        let mut steam = Vec::new();
        self.douse_leaves(&mut is_wet, &mut steam);
        for body in &mut self.bodies {
            let Some(mut burn) = body.burn.take() else {
                continue;
            };
            let mut active = std::mem::take(&mut burn.active);
            let before = active.len();
            // What a carve has changed since is put right in the next step.
            if burn.dims == body.piece.dims {
                active.retain(|&i| {
                    let (at, out) = body.ember(node_at(burn.dims, i));
                    let wet = is_wet(at, out, body.piece.cell);
                    if wet {
                        burn.stages[i as usize] = 0.0;
                        steam.push((at, out));
                    }
                    !wet
                });
            }
            if active.len() < before {
                burn.version += 1;
            }
            burn.active = active;
            body.burn = Some(burn);
        }
        // Nor does what was just put out set fire to anything.
        self.fires.lit.retain(|heat| {
            let near =
                |(at, _): &(Vec3, Vec3)| at.distance_squared(heat.at) < maths::powi(heat.radius, 2);
            !steam.iter().any(near)
        });
        self.let_off_steam(steam);
    }

    /// Whether anything is on fire.
    pub fn is_on_fire(&self) -> bool {
        self.bodies.iter().any(Body::is_burning)
    }

    /// The area in square metres of everything that is on fire.
    pub fn burning_area(&self) -> f32 {
        self.bodies.iter().map(Body::burning_area).sum()
    }

    /// A random bit of what is on fire, where all of it is this big in square metres.
    pub(crate) fn ember(&self, area: f32, random: &mut Random) -> Option<Ember> {
        let mut at = random.range(0.0, area);
        let body = self.bodies.iter().find(|body| {
            at -= body.burning_area();
            at < 0.0
        })?;
        if body.foliage.is_some() {
            return body.leaf_ember(random);
        }
        let burn = body.burn.as_ref()?;
        let i = random.range(0.0, burn.active.len() as f32) as usize;
        let i = *burn.active.get(i)?;
        if burn.dims != body.piece.dims {
            return None;
        }
        let (at, out) = body.ember(node_at(burn.dims, i));
        Some(Ember {
            at,
            out,
            stage: burn.stages[i as usize],
            size: body.piece.cell,
        })
    }
}

impl Body {
    fn burning_area(&self) -> f32 {
        let nodes = self.burn.as_ref().map_or(0, |burn| burn.active.len());
        nodes as f32 * self.piece.cell * self.piece.cell + self.burning_leaf_area()
    }
}

/// The fireball: flies straight ahead and sets fire to what it hits. It cuts nothing.
pub struct Fireball {
    pub position: Vec3,
    pub dir: Vec3,
    pub radius: f32,
    /// In metres per second.
    pub speed: f32,
    /// How far it still gets, in metres.
    pub range: f32,
}

/// How far from where it hits a fireball sets things on fire, as a multiple of its radius.
const SPLASH: f32 = 1.7;
/// The same for how far it leaves soot on what doesn't burn.
const SOOT: f32 = 2.8;

impl World {
    /// Moves a fireball. Returns false once it has hit something or gone out.
    pub fn advance_fireball(&mut self, ball: &mut Fireball, dt: f32) -> bool {
        let far = (ball.speed * dt).min(ball.range);
        let bodies = self.bodies.iter().filter_map(|body| {
            // The box around it settles that for most.
            body.path_overlap(ball.position, ball.dir, ball.radius)
                .filter(|(enter, _)| *enter <= far)?;
            body.stops_ball(ball.position, ball.dir, ball.radius, far)
        });
        let solid = self.first_solid(ball.position, ball.dir, ball.radius, far);
        let down = -ball.dir.y;
        let ground = (self.ground && down > 0.0)
            .then(|| ((ball.position.y - ball.radius).max(0.0) / down, Vec3::Y))
            .filter(|(gone, _)| *gone <= far);
        let hits = bodies.chain(solid).chain(ground);
        let hit = hits.min_by(|a, b| a.0.total_cmp(&b.0));
        let gone = hit.map_or(far, |(gone, _)| gone);
        ball.position += ball.dir * gone;
        ball.range -= gone;
        if let Some((_, normal)) = hit {
            let point = ball.position - normal * ball.radius;
            self.ignite(point, ball.radius * SPLASH);
            self.scorch(point, normal, ball.radius * SOOT);
            self.effects.push(Effect::Blaze {
                point,
                out: normal,
                radius: ball.radius,
            });
            return false;
        }
        ball.range > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::tests::run;
    use glam::Quat;

    /// A wooden box on the ground with its middle above this place.
    fn add(world: &mut World, x: f32, size: Vec3, cell: f32, flammable: f32) -> u32 {
        let mut piece = Piece::with_cell(size, cell);
        piece.set_density(0.3);
        let i = world.place(
            piece,
            Vec3::new(x, size.y / 2.0, 0.0),
            Quat::IDENTITY,
            false,
        );
        world.bodies[i].flammable = flammable;
        world.bodies[i].id
    }

    fn world_with(size: Vec3, flammable: f32) -> World {
        let mut world = World::default();
        add(&mut world, 0.0, size, 0.1, flammable);
        world
    }

    /// The highest stage, and how many nodes are on fire.
    fn state(world: &World) -> (f32, usize) {
        let burns = world.bodies.iter().filter_map(|b| b.burn.as_ref());
        burns.fold((0.0, 0), |(stage, count), burn| {
            let most = burn.stages.iter().copied().fold(stage, f32::max);
            (most, count + burn.active.len())
        })
    }

    #[test]
    fn it_spreads_over_the_surface_and_then_inwards_until_all_is_gone() {
        let mut world = world_with(Vec3::splat(1.0), 1.0);
        world.fires.speed = 4.0;
        world.ignite(Vec3::new(0.5, 0.5, 0.0), 0.15);
        run(&mut world, 0.3);
        let (stage, few) = state(&world);
        assert!(
            (1.0..3.0).contains(&stage) && (1..12).contains(&few),
            "{stage} {few}"
        );
        // Everything is still there, but the fire has got around it.
        let volume = |world: &World| world.bodies.iter().map(|b| b.piece.mass / 0.3).sum::<f32>();
        assert!((volume(&world) - 1.0).abs() < 0.01);
        run(&mut world, 1.2);
        assert!(state(&world).1 > 2 * few);
        let burn = world.bodies[0].burn.as_ref().unwrap();
        let inside = index(burn.dims, UVec3::splat(5));
        assert_eq!(burn.stages[inside], 0.0, "the inside comes last");
        let mut left = 1.0;
        for _ in 0..40 {
            run(&mut world, 1.0);
            let now = volume(&world);
            assert!(now <= left + 1e-3, "it grew from {left} to {now}");
            left = now;
        }
        assert!(world.bodies.is_empty(), "{left} left");
    }

    #[test]
    fn what_is_more_flammable_burns_faster_and_stone_does_not() {
        let after = |flammable: f32| {
            let mut world = world_with(Vec3::splat(1.0), flammable);
            world.ignite(Vec3::new(0.5, 0.5, 0.0), 0.2);
            run(&mut world, 6.0);
            state(&world)
        };
        let [none, slow, usual, fast] = [0.0, 0.5, 1.0, 2.0].map(after);
        assert_eq!(none, (0.0, 0));
        assert!(
            slow.0 < usual.0 && usual.0 < fast.0,
            "{slow:?} {usual:?} {fast:?}"
        );
        assert!(
            slow.1 < usual.1 && usual.1 < fast.1,
            "{slow:?} {usual:?} {fast:?}"
        );
    }

    #[test]
    fn it_leaps_to_what_touches_it() {
        let mut world = world_with(Vec3::splat(1.0), 1.0);
        let near = add(&mut world, 1.05, Vec3::splat(1.0), 0.1, 1.0);
        let far = add(&mut world, 4.0, Vec3::splat(1.0), 0.1, 1.0);
        let stone = add(&mut world, -1.05, Vec3::splat(1.0), 0.1, 0.0);
        world.fires.speed = 3.0;
        world.ignite(Vec3::new(0.0, 1.0, 0.0), 0.2);
        run(&mut world, 9.0);
        let was_on_fire = |id| world.bodies.iter().any(|b| b.id == id && b.burn.is_some());
        assert!(was_on_fire(near) && !was_on_fire(far) && !was_on_fire(stone));
    }

    #[test]
    fn water_puts_it_out_but_leaves_it_black() {
        let mut world = world_with(Vec3::splat(1.0), 1.0);
        world.ignite(Vec3::new(0.0, 1.0, 0.0), 0.2);
        run(&mut world, 4.0);
        let burning = state(&world).1;
        assert!(burning > 4);
        let mut used = 0;
        world.douse(|at, out, _| {
            assert!(out.y > 0.5 && (at.y - 1.0).abs() < 0.05);
            used += 1;
            true
        });
        assert_eq!((used, state(&world)), (burning, (0.0, 0)));
        assert!(!world.is_on_fire());
        let steam = |e: &&Effect| matches!(e, Effect::Steam { .. });
        assert!(world.effects.iter().filter(steam).count() > 0);
        let is_black = |world: &World| {
            let burn = world.bodies[0].burn.as_ref().unwrap();
            burn.black.iter().filter(|black| **black == u8::MAX).count()
        };
        assert!(is_black(&world) >= burning);
        let black = is_black(&world);
        run(&mut world, 3.0);
        assert_eq!((state(&world).1, is_black(&world)), (0, black));
        // It can still be lit again.
        world.ignite(Vec3::new(0.0, 1.0, 0.0), 0.2);
        run(&mut world, 0.2);
        assert!(world.is_on_fire());
    }

    #[test]
    fn a_post_that_burns_through_falls() {
        // A board that stands on a thin post, both in one piece.
        let mut world = World::default();
        let mut piece = Piece::with_cell(Vec3::new(1.6, 2.4, 0.6), 0.1);
        // Only the board, the post and a foot stay.
        piece.carve_shape(crate::piece::EVERYWHERE, |p| {
            let post = 0.16 - p.x.abs().max(p.z.abs());
            let board = p.y - 0.8;
            let foot = -1.0 - p.y;
            post.max(board).max(foot)
        });
        let at = piece.recentre();
        let i = world.place(piece, at + Vec3::Y * 1.2, Quat::IDENTITY, false);
        world.bodies[i].flammable = 1.0;
        world.fires.speed = 3.0;
        run(&mut world, 1.0);
        let top = |world: &World| {
            world
                .bodies
                .iter()
                .map(|b| b.bounds().1.y)
                .fold(0.0, f32::max)
        };
        assert!((top(&world) - 2.4).abs() < 0.1);
        world.ignite(Vec3::new(0.15, 1.0, 0.0), 0.2);
        run(&mut world, 9.0);
        assert!(top(&world) < 1.9, "it stands {} m tall", top(&world));
    }

    #[test]
    fn both_halves_go_on_burning() {
        let mut world = world_with(Vec3::new(1.0, 3.0, 1.0), 1.0);
        world.ignite(Vec3::new(0.0, 1.5, 0.5), 0.9);
        run(&mut world, 2.0);
        let mut shot = world.launch(Vec3::new(-9.0, 1.5, 0.0), Vec3::X, 0.8, 20.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 4.0);
        }
        let burning = world.bodies.iter().filter(|b| b.is_burning()).count();
        assert_eq!((world.bodies.len(), burning), (2, 2));
        for body in &world.bodies {
            let burn = body.burn.as_ref().unwrap();
            assert!(burn.fits(&body.piece, body.piece.cell));
            for &i in &burn.active {
                // Only around the middle, where it was lit.
                let (at, _) = body.ember(node_at(burn.dims, i));
                assert!((at.y - 1.5).abs() < 1.1, "{at}");
            }
        }
    }

    #[test]
    fn a_fireball_lights_what_it_hits() {
        let mut world = world_with(Vec3::splat(1.0), 1.0);
        let mut ball = Fireball {
            position: Vec3::new(0.0, 0.6, 12.0),
            dir: Vec3::NEG_Z,
            radius: 0.3,
            speed: 25.0,
            range: 100.0,
        };
        let mut steps = 0;
        while world.advance_fireball(&mut ball, 1.0 / 60.0) {
            steps += 1;
        }
        assert!((20..40).contains(&steps), "{steps}");
        assert!((ball.position.z - 0.8).abs() < 0.05, "{}", ball.position);
        assert!((world.bodies[0].piece.mass / 0.3 - 1.0).abs() < 1e-3);
        run(&mut world, 0.2);
        assert!(world.is_on_fire());
    }

    #[test]
    fn a_name_says_what_burns() {
        assert_eq!(named("Bark collars"), Some(1.0));
        assert_eq!(named("Leaves.003"), Some(0.5));
        assert_eq!(named("concrete"), None);
        assert!(is_leafy("Quiver foliage") && !is_leafy("Quiver bark") && !is_leafy("stone"));
    }

    #[test]
    fn a_fireball_only_blackens_what_does_not_burn() {
        // Once it has hit a box: how many nodes are as black as on fire, how many a little, and how many burn.
        let after = |flammable: f32, cell: f32| {
            let mut world = World::default();
            world.ground = true;
            add(&mut world, 0.0, Vec3::splat(4.0), cell, flammable);
            let grid = world.bodies[0].piece.grid.clone();
            let mut ball = Fireball {
                position: Vec3::new(0.0, 2.0, 10.0),
                dir: Vec3::NEG_Z,
                radius: 0.4,
                speed: 35.0,
                range: 100.0,
            };
            while world.advance_fireball(&mut ball, 1.0 / 60.0) {}
            run(&mut world, 0.5);
            let body = &world.bodies[0];
            assert!(std::sync::Arc::ptr_eq(&grid, &body.piece.grid));
            let burn = body.burn.as_ref().unwrap();
            let black = burn.black.iter().filter(|b| **b == 255).count();
            let sooty = burn.black.iter().filter(|b| (1..255).contains(*b)).count();
            (black, sooty, burn.active.len())
        };
        let (black, sooty, burning) = after(0.0, 0.25);
        assert!(black == 0 && sooty > 20 && burning == 0);
        assert!(after(0.0, 1.0).1 > 0, "in a coarse grid too");
        let (black, sooty, burning) = after(1.0, 0.25);
        assert!(black > 0 && sooty == 0 && burning > 0);
    }
}
