//! Rigid bodies whose colliders are the carved grids themselves.
//!
//! Contacts come from testing each piece's surface points against the ground plane, the indestructible
//! solids and the other pieces' distance grids. A sequential impulse solver then resolves them.

use crate::collections::{HashMap, HashSet};
use crate::{
    blocks::Blocks,
    chunks,
    elastic::{Elastic, Pusher},
    fade::FadeRule,
    fire::{Burn, Fires},
    foliage::Foliage,
    hinges::{Hinge, HingeRow},
    masonry::Masonry,
    movers::{self, Mover},
    overlaps::Overlap,
    patch_gun::{self, PatchLimits},
    piece::{Piece, Snap, points_in_groups, points_within},
    props::{LimbPart, Link},
    rig::{Bones, RigPart},
    snow::Snow,
    solid::{PLANTED, Solid},
    soot::Soot,
    strain::Break,
    structure::{Part, Weld},
    substance::{MAX_ROUGHNESS, Substance},
    touch::Touch,
};
use glam::{Mat3, Quat, Vec3};
use std::{f32::consts::TAU, sync::OnceLock};

pub const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
/// Friction of everything that has none of its own.
const FRICTION: f32 = 0.6;
const ITERATIONS: usize = 16;
/// Overlap that is left alone, so resting contacts persist from step to step.
const SLOP: f32 = 0.02;
/// Fraction of the remaining overlap pushed out each step, and the fastest it may push.
const PUSH_OUT: f32 = 0.15;
const MAX_PUSH_SPEED: f32 = 3.0;
/// Contacts with the ground and with solids are created this far ahead of touching.
const GROUND_MARGIN: f32 = 0.1;
/// Added to the space that is searched for contacts, so that rounding never hides one, in metres.
const ROUNDING: f32 = 0.01;
/// Approach speed that knocks a sleeping body awake.
const WAKE_SPEED: f32 = 1.0;
/// A piece can crack when something hits it faster than this at one spot...
pub(crate) const CRACK_SPEED: f32 = 10.0;
/// ...or faster than this when the hit is spread along more than `SPREAD` of its length.
const FLAT_CRACK_SPEED: f32 = 25.0;
const SPREAD: f32 = 0.4;
/// Objects that are stronger or weaker than their substance usually is crack at speeds that differ by
/// up to this factor.
const HARDNESSES: std::ops::RangeInclusive<f32> = 0.5..=4.0;
/// Cracks never leave a stub shorter than this.
const MIN_STUB: f32 = 4.0;
/// How fast a shot makes the rim of its hole move in something elastic, in metres a second.
const SHOT_DRAGS: f32 = 3.0;
/// Speed kept by the halves. The rest goes into the crack.
const CRACK_KEEPS: f32 = 0.95;
/// Seconds before a freshly broken piece can crack again.
pub const CRACK_PAUSE: f32 = 0.3;
/// Cracking stops at this many moving things, to keep phones fast. Each crack also costs some time, so
/// only the hardest hits in a step count.
const MAX_LOOSE: usize = 60;
const MAX_CRACKS_PER_STEP: usize = 2;
/// Grid nodes that may be cracked per step, on average.
const CRACK_BUDGET: f32 = 20_000.0;
/// How much of its speed a stone keeps when it bounces off something, and how fast it has to be.
pub(crate) const BOUNCE: f32 = 0.2;
const BOUNCE_SPEED: f32 = 1.5;
/// How quickly stones that roll slow down, in radians per second squared.
const ROLLING: f32 = 3.0;
/// Bodies that fall off the edge of the level are removed below this height.
const ABYSS: f32 = -300.0;
/// Hits faster than this raise dust.
const DUST_SPEED: f32 = 4.0;
const SLEEP_SPEED: f32 = 0.12;
const SLEEP_SPIN: f32 = 0.01;
const SLEEP_DELAY: f32 = 1.0;
/// Rubble that rattles without getting anywhere falls asleep as well: if no part of it is further than
/// this from where it was, after this long. In metres and seconds.
const DRIFT: f32 = 0.05;
const DRIFT_DELAY: f32 = 1.5;
/// Anything heavier than this may be about to topple, which starts just as slowly. So it has to have
/// been slow for this long first.
const DRIFT_MASS: f32 = 1_000.0;
const DRIFT_PATIENCE: f32 = 20.0;
/// A big wreck goes on creeping under its own weight. For every this many seconds that something has
/// been slow, it may stray by as much again.
const DRIFT_GROWTH: f32 = 10.0;
/// How long something has to have been still to look once more at whether it bears its own weight.
const RECHECK: f32 = 0.3;
/// The top of a building that was cut off, but moves no faster than this for this long, gets a push.
/// Has to come before it can fall asleep.
const STALL_SPEED: f32 = 1.2;
const STALL_DELAY: f32 = 0.9;

#[derive(Clone)]
pub struct Body {
    pub id: u32,
    /// Bumped whenever the shape changes, so the renderer knows to upload it again.
    pub version: u32,
    /// Which original tower this came from.
    pub tower: u32,
    pub piece: Piece,
    /// The radius of a trebuchet stone or a scoop, which are balls. 0 for anything else.
    pub radius: f32,
    /// World position of the centre of mass.
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub spin: Vec3,
    pub asleep: bool,
    /// What it does in the building it belongs to, if any. See `structure.rs`.
    pub part: Option<Part>,
    /// Bodies with the same number move as one.
    pub cluster: u32,
    /// Stands on the ground and can hold up a building.
    pub founded: bool,
    /// Belongs to what is still standing of a building, which can't be moved, only broken.
    pub anchored: bool,
    /// What it can carry and how it breaks, if that isn't up to its substance. See `substance.rs`.
    pub strength: Option<f32>,
    pub crumble: Option<f32>,
    /// How much it resists sliding, if that isn't as usual. Only blocks for dry-stacked walls have
    /// this. See `masonry.rs`.
    pub friction: Option<f32>,
    /// Whether nothing can cut or break it. It can still be pushed about, like an iron door.
    pub unbreakable: bool,
    /// How fast it burns, where wood has 1. It can't at 0. See `fire.rs`.
    pub flammable: f32,
    /// The fire on it, or what one left behind.
    pub burn: Option<Box<Burn>>,
    /// The same for a leaf, which has this instead.
    pub foliage: Option<Foliage>,
    /// The highest load that it was found to bear in its present shape. See `strain.rs`.
    pub borne: f32,
    /// What `strain.rs` needs to know about its shape, once that has asked for it.
    pub blocks: OnceLock<Blocks>,
    /// Whether it was built with an opening that no other body fills, like a tank.
    pub has_opening: bool,
    /// Mass of the water that weighs on it. Only the simulated kind does.
    pub water_load: f32,
    /// How much of its size is left. Less than 1 once it fades, see `fade.rs`.
    pub scale: f32,
    still_for: f32,
    /// Where it was a while ago, and the seconds since then. See `World::settle`.
    was_at: (Vec3, Quat),
    drifted_for: f32,
    /// Seconds for which it has hardly moved. Matters for the tops of buildings.
    pub stalled_for: f32,
    /// Whether it lies where it was built, without being fused to what stands there. It isn't in the
    /// middle of falling, so it needs no push.
    pub unmoved: bool,
    last_spin: f32,
    pub crack_pause: f32,
}

impl Body {
    pub fn to_local(&self, p: Vec3) -> Vec3 {
        self.rotation.inverse() * (p - self.position)
    }

    pub fn to_world(&self, p: Vec3) -> Vec3 {
        self.position + self.rotation * p
    }

    /// The points of its shell, relative to its centre of mass, except for groups of them that are out
    /// of reach. `may_touch` gets a ball around each group, as its centre in the world and its radius.
    fn shell_near(&self, may_touch: impl Fn(Vec3, f32) -> bool) -> impl Iterator<Item = Vec3> {
        let piece = &self.piece;
        points_in_groups(&piece.shell, &piece.shell_groups, move |(lo, hi)| {
            let radius = (hi - lo).length() * 0.5 + ROUNDING;
            may_touch(self.to_world((lo + hi) * 0.5), radius)
        })
    }

    pub fn velocity_at(&self, p: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(p - self.position)
    }

    /// How far a ball gets before it touches this body, and which way that faces there.
    pub(crate) fn stops_ball(
        &self,
        origin: Vec3,
        dir: Vec3,
        radius: f32,
        range: f32,
    ) -> Option<(f32, Vec3)> {
        /// Counts as touching, in metres.
        const CLOSE: f32 = 0.02;
        let mut gone = 0.0;
        while gone < range {
            let at = self.to_local(origin + dir * gone);
            let gap = self.piece.distance(at) - radius;
            if gap < CLOSE {
                return Some((gone, self.rotation * self.piece.clearance(at).1));
            }
            gone += gap;
        }
        None
    }

    /// Whether it moves enough to push water around.
    pub fn velocity_matters(&self) -> bool {
        self.velocity.length() + self.spin.length() > 0.02
    }

    /// Whether it has been lying still for a moment.
    pub fn is_settled(&self) -> bool {
        self.still_for > RECHECK
    }

    pub fn wake(&mut self) {
        if !self.anchored {
            self.asleep = false;
            self.still_for = 0.0;
            self.drifted_for = 0.0;
        }
    }

    /// World-space bounds.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let centre = self.to_world(self.piece.box_centre());
        let axes = Mat3::from_quat(self.rotation).abs();
        let half = axes * (self.piece.size() * 0.5);
        (centre - half, centre + half)
    }

    /// Decides whether a hit cracks this body, and if so along which plane. Like a stick snapped over
    /// a knee, the crack runs from the hit along the contact normal, as squarely as it can across
    /// the body's long side.
    fn crack_plane(
        &self,
        hits: &[(&Contact, f32)],
        hardest: &Contact,
        speed: f32,
    ) -> Option<(Vec3, Vec3)> {
        let size = self.piece.size();
        let axis = if size.x >= size.max_element() {
            Vec3::X
        } else if size.y >= size.max_element() {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let axis = self.rotation * axis;
        let lean = axis.dot(hardest.normal);
        if lean.abs() > 0.8 {
            // Hit on its end: the crack would have to run down the whole length.
            return None;
        }
        let normal = (axis - hardest.normal * lean).normalize();

        let reach = |points: &mut dyn Iterator<Item = Vec3>| {
            points.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
                let along = p.dot(normal);
                (lo.min(along), hi.max(along))
            })
        };
        let (start, end) = reach(&mut self.piece.shell.iter().map(|&p| self.to_world(p)));
        let (hit_start, hit_end) = reach(&mut hits.iter().map(|(c, _)| c.point));
        let point = if hit_end - hit_start > SPREAD * (end - start) {
            if speed < FLAT_CRACK_SPEED {
                return None;
            }
            // A slam along the whole side breaks it where the slam was hardest on average.
            let total: f32 = hits.iter().map(|(_, speed)| speed).sum();
            hits.iter().map(|(c, speed)| c.point * *speed).sum::<Vec3>() / total
        } else {
            hardest.point
        };
        let at = point.dot(normal);
        (at - start > MIN_STUB && end - at > MIN_STUB).then_some((point, normal))
    }

    /// How far along a line this body's material starts, if that is within `reach`.
    pub fn first_material(&self, origin: Vec3, dir: Vec3, reach: f32) -> Option<f32> {
        let (enter, exit) = self.path_overlap(origin, dir, 0.0)?;
        let (origin, dir) = (self.to_local(origin), self.rotation.inverse() * dir);
        self.piece
            .first_material(origin, dir, enter, exit.min(reach))
    }

    /// Whether it is made of concrete or something else that can carry a building, and not of glass.
    pub fn is_concrete(&self) -> bool {
        matches!(
            self.piece.substance,
            Substance::Concrete | Substance::Wood | Substance::Iron
        )
    }

    /// Its shape as `strain.rs` sees it.
    pub fn measured(&self) -> &Blocks {
        self.blocks.get_or_init(|| Blocks::new(&self.piece))
    }

    /// How much it can carry, as in `substance.rs`.
    pub fn strength(&self) -> f32 {
        self.strength
            .unwrap_or_else(|| self.piece.substance.strength())
    }

    pub fn friction(&self) -> f32 {
        self.friction.unwrap_or(FRICTION)
    }

    /// How it breaks, as in `substance.rs`.
    pub fn crumble(&self) -> f32 {
        self.crumble
            .unwrap_or_else(|| self.piece.substance.crumble())
    }

    /// The glass broken by a shot: where it goes in and out, unless there already is a hole.
    fn broken_glass(&self, shot: &Shot, start: Vec3, remaining: f32) -> Vec<Effect> {
        let Some((near, far)) = self.path_overlap(start, shot.dir, 0.0) else {
            return Vec::new();
        };
        let far = far.min(remaining);
        // The wall of the hole.
        let chunks = chunks::count_for(TAU * shot.radius * (far - near));
        // Less glass sprays back at the shooter than out of the far side.
        [
            (near, 1.0, 14.0, chunks / 3),
            (far, -1.0, 30.0, chunks - chunks / 3),
        ]
        .into_iter()
        .filter_map(|(at, inwards, speed, chunks)| {
            let point = start + shot.dir * at;
            let inside = self.to_local(point + shot.dir * inwards * 0.5);
            self.piece.penetration(inside)?;
            Some(Effect::Glass {
                tower: self.tower,
                point,
                out: -shot.dir * inwards,
                radius: shot.radius,
                speed,
                chunks,
            })
        })
        .collect()
    }

    /// Where a ball of the given radius, flying from `origin` along `dir`, touches this body's box:
    /// the distances along the path at which contact starts and ends.
    pub(crate) fn path_overlap(&self, origin: Vec3, dir: Vec3, radius: f32) -> Option<(f32, f32)> {
        let o = self.to_local(origin) - self.piece.box_centre();
        let d = self.rotation.inverse() * dir;
        let half = self.piece.size() * 0.5 + radius;
        let (mut enter, mut exit) = (f32::NEG_INFINITY, f32::INFINITY);
        for axis in 0..3 {
            if d[axis].abs() < 1e-6 {
                if o[axis].abs() > half[axis] {
                    return None;
                }
                continue;
            }
            let t = [-half[axis], half[axis]].map(|side| (side - o[axis]) / d[axis]);
            enter = enter.max(t[0].min(t[1]));
            exit = exit.min(t[0].max(t[1]));
        }
        (enter < exit && exit > 0.0).then_some((enter.max(0.0), exit))
    }
}

/// A ball in flight. It cuts through whatever it meets and is never slowed down.
pub struct Shot {
    pub origin: Vec3,
    pub dir: Vec3,
    pub radius: f32,
    pub range: f32,
    pub travelled: f32,
    /// Bodies this shot has already cut, so each gets a single cylinder.
    cut: Vec<u32>,
    /// Which way the solid faces that ends this shot's flight, if one is in the way.
    stopped_by: Option<Vec3>,
}

impl Shot {
    pub fn new(origin: Vec3, dir: Vec3, radius: f32, range: f32) -> Self {
        Self {
            origin,
            dir,
            radius,
            range,
            travelled: 0.0,
            cut: Vec::new(),
            stopped_by: None,
        }
    }

    pub fn position(&self) -> Vec3 {
        self.origin + self.dir * self.travelled
    }

    pub fn finished(&self) -> bool {
        self.travelled >= self.range
    }
}

/// Something worth showing. The simulation itself doesn't use these.
pub enum Effect {
    /// The ball broke through a glass wall.
    Glass {
        tower: u32,
        point: Vec3,
        /// Direction the glass flies.
        out: Vec3,
        radius: f32,
        speed: f32,
        /// How many loose chunks fly off. See `chunks.rs`, also for the others.
        chunks: usize,
    },
    /// A piece broke in two.
    Crack {
        tower: u32,
        point: Vec3,
        /// Direction across the crack.
        normal: Vec3,
        /// Distance from the middle of the crack to the outside of the piece.
        reach: f32,
        chunks: usize,
    },
    /// Two things hit each other hard, or something was crushed.
    Slam {
        tower: u32,
        point: Vec3,
        normal: Vec3,
        speed: f32,
        /// None if nothing broke.
        chunks: usize,
    },
    /// The ball shattered against something indestructible.
    Thud { point: Vec3, normal: Vec3 },
    /// Water shoots out of a hole, or splashes up.
    Spray { point: Vec3, velocity: Vec3 },
    /// A rifle round hit something.
    Chip {
        /// `None` if it is indestructible.
        tower: Option<u32>,
        point: Vec3,
        /// Direction the dust flies.
        out: Vec3,
        /// Whether it went through glass, and not into a cut surface.
        glass: bool,
        chunks: usize,
    },
    /// The lightsaber goes into something here.
    Spark {
        /// `None` if it is indestructible.
        tower: Option<u32>,
        point: Vec3,
        /// Direction the sparks fly.
        out: Vec3,
    },
    /// A fireball hit something, and spreads out over it.
    Blaze { point: Vec3, out: Vec3, radius: f32 },
    /// Water put out a fire.
    Steam { point: Vec3, out: Vec3 },
}

impl Effect {
    /// The tower it happened to, if it was one.
    pub fn tower(&self) -> Option<u32> {
        match *self {
            Self::Glass { tower, .. } | Self::Crack { tower, .. } | Self::Slam { tower, .. } => {
                Some(tower)
            }
            Self::Chip { tower, .. } | Self::Spark { tower, .. } => tower,
            Self::Thud { .. } | Self::Spray { .. } | Self::Blaze { .. } | Self::Steam { .. } => {
                None
            }
        }
    }
}

/// Where and how a body is about to crack.
struct Crack {
    body: u32,
    speed: f32,
    point: Vec3,
    normal: Vec3,
}

pub struct Contact {
    pub a: usize,
    /// `None` is something that can't move: the ground, or the solid in `solid`.
    pub b: Option<usize>,
    pub(crate) solid: Option<usize>,
    pub point: Vec3,
    /// Points from b towards a.
    pub normal: Vec3,
    pub depth: f32,
}

/// How much two things resist sliding along each other. Usually set by the more slippery one.
pub fn friction_between(a: &Body, b: &Body) -> f32 {
    a.friction().min(b.friction())
}

/// A contact with everything the solver needs precomputed, along the normal and two tangents.
/// `a` and `b` are movers here, not bodies.
struct Row {
    a: usize,
    b: Option<usize>,
    arm_a: Vec3,
    arm_b: Vec3,
    axes: [Vec3; 3],
    effective_mass: [f32; 3],
    impulse: [f32; 3],
    target_speed: f32,
    friction: f32,
}

impl Row {
    fn new(c: &Contact, bodies: &[Body], movers: &[Mover], mover_of: &[usize], dt: f32) -> Self {
        let (a, b) = (mover_of[c.a], c.b.map(|b| mover_of[b]));
        let arm_a = c.point - movers[a].position;
        let arm_b = b.map_or(Vec3::ZERO, |b| c.point - movers[b].position);
        let (t1, t2) = c.normal.any_orthonormal_pair();
        let axes = [c.normal, t1, t2];
        let effective_mass = axes.map(|axis| {
            let term = |i: usize, arm: Vec3| {
                let lever = arm.cross(axis);
                movers[i].inv_mass + lever.dot(movers[i].inv_inertia * lever)
            };
            let total = term(a, arm_a) + b.map_or(0.0, |b| term(b, arm_b));
            if total > 0.0 { 1.0 / total } else { 0.0 }
        });
        let target_speed = if c.depth < 0.0 {
            // Not touching yet: allow just enough speed to close the gap.
            c.depth / dt
        } else {
            ((c.depth - SLOP).max(0.0) * PUSH_OUT / dt).min(MAX_PUSH_SPEED)
        };
        let velocity = |m: usize, arm| movers[m].velocity_at(arm);
        let apart = velocity(a, arm_a) - b.map_or(Vec3::ZERO, |b| velocity(b, arm_b));
        let closing = -apart.dot(c.normal);
        let is_stone = bodies[c.a].is_stone() || c.b.is_some_and(|b| bodies[b].is_stone());
        let bounces = is_stone && c.depth >= 0.0 && closing > BOUNCE_SPEED;
        let target_speed = if bounces {
            target_speed.max(BOUNCE * closing)
        } else {
            target_speed
        };
        Self {
            a,
            b,
            arm_a,
            arm_b,
            axes,
            effective_mass,
            impulse: [0.0; 3],
            target_speed,
            friction: c.b.map_or_else(
                || bodies[c.a].friction(),
                |b| friction_between(&bodies[c.a], &bodies[b]),
            ),
        }
    }

    /// Corrects the speeds of the two sides, as far as this contact is concerned.
    fn solve(&mut self, movers: &mut [Mover]) {
        for k in 0..3 {
            let axis = self.axes[k];
            let speed = (movers[self.a].velocity_at(self.arm_a)
                - self
                    .b
                    .map_or(Vec3::ZERO, |b| movers[b].velocity_at(self.arm_b)))
            .dot(axis);
            let old = self.impulse[k];
            self.impulse[k] = if k == 0 {
                (old + (self.target_speed - speed) * self.effective_mass[0]).max(0.0)
            } else {
                let limit = self.friction * self.impulse[0];
                (old - speed * self.effective_mass[k]).clamp(-limit, limit)
            };
            let push = axis * (self.impulse[k] - old);
            movers[self.a].push(self.arm_a, push);
            if let Some(b) = self.b {
                movers[b].push(self.arm_b, -push);
            }
        }
    }
}

pub struct World {
    pub bodies: Vec<Body>,
    /// Indestructible things that never move.
    pub solids: Vec<Solid>,
    /// What stretches and wobbles. See `elastic.rs`.
    pub elastics: Vec<Elastic>,
    /// What pushes that in the next step, besides the bodies.
    pub pushers: Vec<Pusher>,
    /// Whether there is endless ground at height zero.
    pub ground: bool,
    /// What happened since this list was last emptied.
    pub effects: Vec<Effect>,
    /// Boxes in which something was cut since this was last emptied, so that water can get through.
    pub changed: Vec<(Vec3, Vec3)>,
    /// What fireballs left on solids. That on bodies is in their `burn`.
    pub soot: Soot,
    /// What joins the bodies of buildings, and which of those bodies were damaged since the last
    /// time that was worked out. See `structure.rs`.
    pub welds: Vec<Weld>,
    /// Which of them are pushed into each other. See `overlaps.rs`.
    pub(crate) overlaps: Vec<Overlap>,
    pub disturbed: Vec<u32>,
    /// Heights between which standing buildings were damaged since then.
    pub damaged: Vec<(f32, f32)>,
    /// Bodies whose building still has to be checked by `strain.rs`, and the seconds until it may.
    pub unchecked: Vec<u32>,
    pub check_pause: f32,
    /// What that found to be too weak, to break in the next step.
    pub(crate) planned: Vec<Break>,
    /// What doors hang on. See `hinges.rs`.
    pub(crate) hinges: Vec<Hinge>,
    /// What holds ragdolls together. See `props.rs`.
    pub(crate) links: Vec<Link>,
    /// Which limb of which ragdoll a body is or was part of, by its id.
    pub(crate) limbs: HashMap<u32, LimbPart>,
    /// The parts of the creatures that the level has, and of which of those each body is one. See `rig.rs`.
    pub(crate) rig_parts: Vec<RigPart>,
    pub(crate) bones: Bones,
    /// Which limbs broke since `blood.rs` last looked, and the new bodies that came of that.
    pub(crate) severed: Vec<(u32, u32)>,
    /// Ragdolls that fade now, for `blood.rs`, which takes them out.
    pub(crate) buried: Vec<u32>,
    /// The ragdolls that are on their feet, for `snow.rs`.
    pub(crate) on_feet: HashSet<u32>,
    /// Soft snow, which everything goes right through.
    pub snow: Snow,
    /// The walls of blocks.
    pub(crate) masonry: Masonry,
    /// The sleeping cluster that `support.rs` looked at last.
    pub(crate) last_looked_at: u32,
    /// Grid nodes that recent cracks had to go through. More cracks have to wait until they are
    /// paid off, so that a phone isn't asked to break a whole building at once.
    pub crack_cost: f32,
    /// Which debris disappears, and how fast.
    pub fade_rule: FadeRule,
    /// How big patches can get. See `patch_gun.rs`.
    pub patch_limits: PatchLimits,
    /// What sets things on fire. See `fire.rs`.
    pub fires: Fires,
    next_id: u32,
    /// Moves the bodies, if we don't do that ourselves. See `rapier.rs`.
    #[cfg(feature = "rapier")]
    pub engine: Option<Box<crate::rapier::Engine>>,
}

impl Default for World {
    fn default() -> Self {
        Self {
            bodies: Vec::new(),
            solids: Vec::new(),
            elastics: Vec::new(),
            pushers: Vec::new(),
            ground: true,
            effects: Vec::new(),
            changed: Vec::new(),
            soot: Soot::default(),
            welds: Vec::new(),
            overlaps: Vec::new(),
            disturbed: Vec::new(),
            damaged: Vec::new(),
            unchecked: Vec::new(),
            check_pause: 0.0,
            planned: Vec::new(),
            hinges: Vec::new(),
            links: Vec::new(),
            limbs: HashMap::default(),
            rig_parts: Vec::new(),
            bones: Bones::default(),
            severed: Vec::new(),
            buried: Vec::new(),
            on_feet: HashSet::default(),
            snow: Snow::default(),
            masonry: Masonry::default(),
            last_looked_at: 0,
            crack_cost: 0.0,
            fade_rule: FadeRule::default(),
            patch_limits: patch_gun::USUAL_LIMITS,
            fires: Fires::default(),
            next_id: 0,
            #[cfg(feature = "rapier")]
            engine: None,
        }
    }
}

impl World {
    /// Stands a solid tower on the ground.
    pub fn add_tower(&mut self, x: f32, z: f32, size: Vec3, turn: f32) {
        let piece = Piece::cuboid(size);
        let position = Vec3::new(x, piece.size().y * 0.5, z);
        self.place(piece, position, Quat::from_rotation_y(turn), true);
    }

    /// Adds a solid box with its middle at `centre`. It falls if nothing holds it up.
    #[cfg(test)]
    pub fn add_cuboid(&mut self, centre: Vec3, rotation: Quat, size: Vec3) {
        self.place(Piece::cuboid(size), centre, rotation, false);
    }

    /// Adds a new body, and returns its index.
    pub fn place(&mut self, piece: Piece, position: Vec3, rotation: Quat, asleep: bool) -> usize {
        self.add(Body {
            id: 0,
            version: 0,
            tower: self.next_id,
            piece,
            radius: 0.0,
            position,
            rotation,
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            asleep,
            part: None,
            cluster: self.next_id,
            founded: false,
            anchored: false,
            strength: None,
            crumble: None,
            friction: None,
            unbreakable: false,
            flammable: 0.0,
            foliage: None,
            burn: None,
            borne: 0.0,
            blocks: OnceLock::new(),
            has_opening: false,
            water_load: 0.0,
            scale: 1.0,
            still_for: 0.0,
            was_at: (position, rotation),
            drifted_for: 0.0,
            stalled_for: 0.0,
            unmoved: false,
            last_spin: 0.0,
            crack_pause: 0.0,
        });
        self.bodies.len() - 1
    }

    fn add(&mut self, mut body: Body) -> u32 {
        body.id = self.next_id();
        self.bodies.push(body);
        self.next_id - 1
    }

    /// An id for a new body.
    pub fn next_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    /// Moves a ball until it no longer overlaps the ground or any body.
    pub fn push_out(&self, mut centre: Vec3, radius: f32) -> Vec3 {
        for _ in 0..4 {
            for body in &self.bodies {
                let (distance, away) = body.piece.clearance(body.to_local(centre));
                if distance < radius {
                    centre += body.rotation * away * (radius - distance);
                }
            }
            for solid in &self.solids {
                let (distance, away) = solid.surface(centre);
                if distance < radius {
                    centre += away * (radius - distance);
                }
            }
            if self.ground {
                centre.y = centre.y.max(radius);
            }
        }
        centre
    }

    /// Prepares a shot. Solids never move, and doors that can't be broken hardly do, so where one stops the
    /// shot is known from the start.
    pub fn launch(&self, origin: Vec3, dir: Vec3, radius: f32, range: f32) -> Shot {
        let mut shot = Shot::new(origin, dir, radius, range);
        if let Some((distance, normal)) = self.first_solid(origin, dir, radius, range) {
            shot.range = distance;
            shot.stopped_by = Some(normal);
        }
        shot
    }

    /// How far along a line the first thing is, whatever it is, if that is within `range`.
    pub fn first_hit(&self, origin: Vec3, dir: Vec3, range: f32) -> Option<f32> {
        let bodies = self.bodies.iter();
        let bodies = bodies.filter_map(|b| b.first_material(origin, dir, range));
        let solids = self
            .first_solid(origin, dir, 0.0, range)
            .map(|(far, _)| far);
        let ground = (self.ground && dir.y < 0.0).then(|| -origin.y / dir.y);
        let elastic = self.first_elastic(origin, dir, range).map(|(far, _)| far);
        let hits = bodies.chain(solids).chain(ground).chain(elastic);
        hits.filter(|far| *far < range).min_by(f32::total_cmp)
    }

    /// How high the first thing above a point is, or infinity if there is nothing within `range`. Leaves don't count,
    /// and neither does what the point is inside of.
    pub fn roof_above(&self, from: Vec3, range: f32) -> f32 {
        let top = from + Vec3::Y * range;
        let bodies = self.bodies.iter().filter(|body| {
            let (lo, hi) = body.bounds();
            body.foliage.is_none() && lo.cmple(top).all() && hi.cmpge(from).all()
        });
        let bodies = bodies
            .filter(|body| body.piece.distance(body.to_local(from)) > 0.0)
            .filter_map(|body| body.first_material(from, Vec3::Y, range));
        let solids = self.solids.iter().filter(|s| s.surface(from).0 > 0.0);
        let solids = solids.filter_map(|s| s.stops_ball(from, Vec3::Y, 0.0));
        let far = bodies
            .chain(solids.map(|(far, _)| far))
            .filter(|far| *far < range);
        from.y + far.fold(f32::INFINITY, f32::min)
    }

    /// The first indestructible thing in the way of a ball: how far off, and which way it faces.
    pub fn first_solid(
        &self,
        origin: Vec3,
        dir: Vec3,
        radius: f32,
        range: f32,
    ) -> Option<(f32, Vec3)> {
        let solids = (self.solids.iter()).filter_map(|s| s.stops_ball(origin, dir, radius));
        let bodies = self.bodies.iter().filter(|b| b.unbreakable);
        solids
            .chain(bodies.filter_map(|b| b.stops_ball(origin, dir, radius, range)))
            .filter(|(distance, _)| *distance < range)
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Moves a shot forward, cutting one cylinder out of each body it reaches.
    pub fn advance_shot(&mut self, shot: &mut Shot, distance: f32) {
        let start = shot.position();
        let distance = distance.min(shot.range - shot.travelled);
        // A ball that is stopped still clears what is between it and the solid.
        let reach = shot.stopped_by.map_or(0.0, |_| shot.radius);
        let remaining = shot.range - shot.travelled + reach;
        let mut i = 0;
        while i < self.bodies.len() {
            let body = &self.bodies[i];
            let overlap = body.path_overlap(start, shot.dir, shot.radius);
            match overlap {
                Some((enter, exit)) if enter <= distance && !shot.cut.contains(&body.id) => {
                    let from = start + shot.dir * enter;
                    let to = start + shot.dir * exit.min(remaining);
                    shot.cut.push(body.id);
                    self.effects
                        .extend(body.broken_glass(shot, start, remaining));
                    let radius = shot.radius;
                    let reach = radius + MAX_ROUGHNESS;
                    let area = (from.min(to) - reach, from.max(to) + reach);
                    let replaced = self.carve(i, area, &mut shot.cut, |body| {
                        let (from, to) = (body.to_local(from), body.to_local(to));
                        body.piece.carve_cylinder(from, to, radius)
                    });
                    if !replaced {
                        i += 1;
                    }
                }
                _ => i += 1,
            }
        }
        let (from, to) = (start, start + shot.dir * (distance + reach));
        let (dir, radius) = (shot.dir, shot.radius);
        let area = (from.min(to) - radius, from.max(to) + radius);
        let tube = |p: Vec3, _| {
            let along = (p - from).dot(dir).clamp(0.0, from.distance(to));
            p.distance(from + dir * along) - radius
        };
        self.carve_elastics(area, tube, |elastic| {
            // It drags the rim of the hole along.
            elastic.shake(to, radius * 1.5 + distance * 0.5, dir * SHOT_DRAGS);
        });
        if self.needs_regrouping() {
            self.regroup();
        }
        shot.travelled += distance;
        if let Some(normal) = shot.stopped_by
            && shot.finished()
        {
            self.effects.push(Effect::Thud {
                point: shot.position() - normal * shot.radius,
                normal,
            });
        }
    }

    /// Whether a body goes deep enough into the ground, or into a solid, to be planted there.
    pub fn is_sunk(&self, body: &Body) -> bool {
        let (lo, hi) = body.bounds();
        if self.ground && lo.y < -PLANTED {
            return true;
        }
        let near = |s: &&Solid| s.min.cmple(hi).all() && s.max.cmpge(lo).all();
        let solids: Vec<&Solid> = self.solids.iter().filter(near).collect();
        // Each node is the middle of a ball that is full of material.
        !solids.is_empty()
            && body.piece.solid_balls().any(|(p, radius)| {
                let p = body.to_world(p);
                solids.iter().any(|solid| {
                    let (distance, _) = solid.surface(p);
                    distance < 0.0 && distance - radius < -PLANTED
                })
            })
    }

    /// Whether the bottom of a body is on the ground or on top of a solid, or some of it is planted.
    pub fn is_grounded(&self, body: &Body) -> bool {
        const NEAR: f32 = 0.5;
        (self.ground && body.bounds().0.y < NEAR)
            || body.piece.shell.iter().any(|&p| {
                let p = body.to_world(p);
                self.solids.iter().any(|solid| {
                    let (distance, normal) = solid.surface(p);
                    distance < NEAR && normal.y > 0.7 || distance < -PLANTED
                })
            })
    }

    /// Cuts something out of one body and breaks it up if that severed it. `cut` does the cutting
    /// and returns whether it removed anything, all of which has to lie in `area`. The ids of the resulting bodies are added to `ids`.
    /// Returns whether the body at `index` was replaced.
    pub fn carve(
        &mut self,
        index: usize,
        area: (Vec3, Vec3),
        ids: &mut Vec<u32>,
        cut: impl FnOnce(&mut Body) -> bool,
    ) -> bool {
        // Stones are plain balls, without a grid to cut.
        let lasts = self.bodies[index].is_stone() || self.bodies[index].unbreakable;
        if lasts || !cut(&mut self.bodies[index]) {
            return false;
        }
        self.changed.push(area);
        let body = &self.bodies[index];
        if body.part.is_some() && body.anchored {
            let (lo, hi) = body.bounds();
            self.damaged.push((area.0.y.max(lo.y), area.1.y.min(hi.y)));
        }

        let mut old = self.bodies.swap_remove(index);
        let upright = (old.rotation * Vec3::Y).y > 0.98 && old.spin.length() < 0.05;
        let grounded = self.is_grounded(&old);
        // What a building can carry depends on all of it, so that is checked in `structure.rs`.
        if old.part.is_none()
            && upright
            && grounded
            && let Some(Snap { point, .. }) = old.piece.snap_weak_layer(&[], old.strength())
        {
            self.effects.push(Effect::Crack {
                tower: old.tower,
                point: old.to_world(point),
                normal: old.rotation * Vec3::Y,
                reach: old.piece.size().x.min(old.piece.size().z) * 0.5,
                chunks: chunks::count_for(2.0 * old.piece.size().x * old.piece.size().z),
            });
        }
        let chunks = self.split_up(&old);
        self.replace(old, chunks, ids);
        true
    }

    /// Puts the chunks of a broken body in its place, moving as they did when they were part of it.
    pub fn replace(&mut self, old: Body, mut chunks: Vec<(Piece, Vec3)>, ids: &mut Vec<u32>) {
        if old.is_fading() {
            // Nothing that is left of it would be worth keeping.
            chunks.clear();
        }
        // Anything leaning on this body may have just lost its support.
        let (lo, hi) = old.bounds();
        self.wake_near(lo, hi);
        if chunks.len() != 1 {
            self.changed.push((lo, hi));
        }
        let is_laid = old.is_laid();
        if is_laid {
            self.masonry.note_change(old.id, old.position);
        }

        chunks.sort_by(|a, b| b.0.mass.total_cmp(&a.0.mass));
        let mut placed = Vec::with_capacity(chunks.len());
        for (n, (piece, com)) in chunks.into_iter().enumerate() {
            let offset = old.rotation * com;
            let burn = old
                .burn
                .as_ref()
                .map(|burn| Box::new(burn.passed_on(&piece)));
            let mut body = Body {
                id: old.id,
                version: old.version + 1,
                tower: old.tower,
                piece,
                radius: old.radius,
                position: old.position + offset,
                rotation: old.rotation,
                velocity: old.velocity + old.spin.cross(offset),
                spin: old.spin,
                asleep: old.anchored,
                part: old.part,
                cluster: old.cluster,
                founded: old.founded,
                anchored: old.anchored,
                strength: old.strength,
                crumble: old.crumble,
                friction: old.friction,
                unbreakable: old.unbreakable,
                flammable: old.flammable,
                foliage: old.foliage,
                burn,
                borne: 0.0,
                blocks: OnceLock::new(),
                has_opening: old.has_opening,
                // Until the water has found out what is left to rest on.
                water_load: if n == 0 { old.water_load } else { 0.0 },
                scale: 1.0,
                still_for: 0.0,
                was_at: (old.position + offset, old.rotation),
                drifted_for: 0.0,
                stalled_for: old.stalled_for,
                unmoved: old.unmoved,
                last_spin: 0.0,
                crack_pause: old.crack_pause,
            };
            body.founded = body.founded
                && if body.is_scoop() {
                    self.sticks_to_fixed(&body)
                } else {
                    self.is_grounded(&body)
                };
            if n == 0 {
                // The biggest chunk carries on as the original body.
                self.bodies.push(body);
                placed.push((old.id, com));
            } else {
                let id = self.add(body);
                if old.part.is_none() {
                    self.bodies.last_mut().unwrap().cluster = id;
                }
                if is_laid {
                    self.masonry.note_change(id, old.position);
                }
                ids.push(id);
                placed.push((id, com));
            }
        }
        if old.is_limb() {
            let new = placed.iter().map(|&(id, _)| (old.id, id));
            self.severed.extend(new.filter(|(old, new)| old != new));
        }
        self.pass_on_overlaps(old.id, &placed);
        self.pass_on_hinges(old.id, &placed);
        self.pass_on_links(old.id, &placed);
        self.pass_on_bones(old.id, &placed);
        if old.part.is_some() || self.welds.iter().any(|w| w.ids.contains(&old.id)) {
            let cut_from = (old.part == Some(Part::Cladding) && old.anchored && placed.len() > 1)
                .then(|| self.away_from_building(&old, Vec3::ZERO))
                .flatten();
            self.pass_on_welds(old.id, &placed);
            if let Some(out) = cut_from {
                // The biggest chunk is the rest of the wall.
                for &(id, _) in &placed[1..] {
                    self.cut_free(id, out);
                }
            }
        }
    }

    /// How fast the two sides of a contact are moving into each other.
    pub fn closing_speed(&self, c: &Contact) -> f32 {
        let other =
            c.b.map_or(Vec3::ZERO, |b| self.bodies[b].velocity_at(c.point));
        (other - self.bodies[c.a].velocity_at(c.point)).dot(c.normal)
    }

    /// If a point is inside something solid: how deep, and the way out. Includes the ground.
    pub fn surface_at(&self, point: Vec3) -> Option<(f32, Vec3)> {
        if self.ground && point.y < 0.0 {
            return Some((-point.y, Vec3::Y));
        }
        for solid in &self.solids {
            let (distance, normal) = solid.surface(point);
            if distance < 0.0 {
                return Some((-distance, normal));
            }
        }
        self.bodies.iter().find_map(|body| {
            let (depth, normal) = body.piece.penetration(body.to_local(point))?;
            Some((depth, body.rotation * normal))
        })
    }

    /// Finds the bodies that are being hit hard enough to crack, hardest hits first.
    fn find_cracks(&self, contacts: &[Contact]) -> Vec<Crack> {
        let mut cracks: Vec<Crack> = Vec::new();
        // Contacts between the same two things are next to each other in the list.
        for hits in contacts.chunk_by(|x, y| (x.a, x.b, x.solid) == (y.a, y.b, y.solid)) {
            let hits: Vec<(&Contact, f32)> = hits
                .iter()
                .map(|c| (c, self.closing_speed(c)))
                .filter(|(_, speed)| *speed > CRACK_SPEED * HARDNESSES.start())
                .collect();
            let Some(&(hardest, speed)) = hits.iter().max_by(|x, y| x.1.total_cmp(&y.1)) else {
                continue;
            };
            for index in [Some(hardest.a), hardest.b].into_iter().flatten() {
                let body = &self.bodies[index];
                // What stones do is in `impact.rs`.
                let sides = [Some(hardest.a), hardest.b].into_iter().flatten();
                if sides.into_iter().any(|i| self.bodies[i].is_stone()) {
                    continue;
                }
                let known = cracks.iter().any(|c| c.body == body.id && c.speed >= speed);
                // The energy of a hit goes up with the square of its speed.
                let hardness = (body.strength() / body.piece.substance.strength()).sqrt();
                let hardness = hardness.clamp(*HARDNESSES.start(), *HARDNESSES.end());
                if body.unbreakable
                    || body.crack_pause > 0.0
                    || known
                    || speed < CRACK_SPEED * hardness
                {
                    continue;
                }
                let plane = body.crack_plane(&hits, hardest, speed / hardness);
                if let Some((point, normal)) = plane {
                    cracks.retain(|c| c.body != body.id);
                    cracks.push(Crack {
                        body: body.id,
                        speed,
                        point,
                        normal,
                    });
                }
            }
        }
        cracks.sort_by(|x, y| y.speed.total_cmp(&x.speed));
        cracks
    }

    pub fn step(&mut self, dt: f32) {
        self.bodies.retain(|body| body.position.y > ABYSS);
        self.fade_debris(dt);
        self.step_fires(dt);
        self.crack_cost = (self.crack_cost - CRACK_BUDGET).max(0.0);
        if self.needs_regrouping() {
            self.regroup();
        }
        self.check_joints(dt);
        if self.needs_regrouping() {
            self.regroup();
        }
        self.step_masonry(dt);
        self.tend_hinges();
        self.wake_hanging();
        self.tend_links();
        self.step_elastics(dt);
        for body in &mut self.bodies {
            // For those that stand still as well, or they could only be broken once.
            body.crack_pause = (body.crack_pause - dt).max(0.0);
            if !body.asleep {
                body.velocity += GRAVITY * dt;
            }
        }

        let mut contacts = self.contacts_now(dt);
        // Scoops of ice cream are meant to build things up, so they don't break anything, and props are
        // too light for that.
        let hard = self.sort_contacts(&mut contacts);
        for c in &contacts[..hard] {
            let speed = self.closing_speed(c);
            if speed > DUST_SPEED {
                self.effects.push(Effect::Slam {
                    tower: self.bodies[c.a].tower,
                    point: c.point,
                    normal: c.normal,
                    speed,
                    chunks: 0,
                });
            }
        }

        // What gets crushed doesn't push back, so this comes before the contacts are resolved.
        let mut hard = hard;
        // Both, whatever the first one finds.
        let broke = self.stones_hit(&contacts);
        if broke {
            contacts = self.contacts_now(dt);
            hard = self.sort_contacts(&mut contacts);
        }
        if self.batter(&contacts[..hard]) {
            contacts = self.contacts_now(dt);
            hard = self.sort_contacts(&mut contacts);
        }
        if self.break_scoops(&contacts[hard..])
            || self.shock(&contacts[..hard])
            || self.crush(&contacts[..hard])
        {
            self.regroup();
            contacts = self.contacts_now(dt);
            hard = self.sort_contacts(&mut contacts);
        }

        let mut cracked = false;
        for (n, crack) in self.find_cracks(&contacts[..hard]).into_iter().enumerate() {
            let busy = self.crack_cost > 0.0;
            if busy || n >= MAX_CRACKS_PER_STEP || self.too_much_rubble() {
                // Too much to break it all, but the parts of a building still come off.
                let loosened = self.bodies.iter().find(|b| b.id == crack.body);
                if loosened.is_some_and(|b| b.part > Some(Part::Column) && !b.anchored) {
                    self.knock_loose(crack.body);
                    cracked = true;
                }
                continue;
            }
            let Some(index) = self.bodies.iter().position(|b| b.id == crack.body) else {
                continue;
            };
            let mut old = self.bodies.swap_remove(index);
            old.velocity *= CRACK_KEEPS;
            old.spin *= CRACK_KEEPS;
            old.crack_pause = CRACK_PAUSE;
            let point = old.to_local(crack.point);
            let normal = old.rotation.inverse() * crack.normal;
            self.crack_cost += old.piece.grid.len() as f32;
            let chunks = old.piece.clone().crack(point, normal);
            // The hit was on the surface. The middle of the crack is level with the piece's own.
            let to_crack = (crack.point - old.position).dot(crack.normal);
            let size = old.piece.size();
            let middle_side = size.element_sum() - size.min_element() - size.max_element();
            let middle = old.position + crack.normal * to_crack;
            self.effects.push(Effect::Crack {
                tower: old.tower,
                point: middle,
                normal: crack.normal,
                reach: middle_side * 0.5,
                chunks: chunks::count_for(2.0 * middle_side * size.min_element()),
            });
            let (crumble, mut pieces) = (old.crumble(), vec![old.id]);
            self.replace(old, chunks, &mut pieces);
            self.crumble(&pieces, middle, crack.normal, middle_side, crumble);
            cracked = true;
        }
        if cracked {
            if self.needs_regrouping() {
                self.regroup();
            }
            contacts = self.contacts_now(dt);
            self.sort_contacts(&mut contacts);
        }
        for c in &contacts {
            let Some(b) = c.b else { continue };
            // Also when what it rests on moves away.
            if self.closing_speed(c).abs() > WAKE_SPEED {
                for cluster in [self.bodies[c.a].cluster, self.bodies[b].cluster] {
                    self.wake_cluster(cluster);
                }
            }
        }
        self.wake_above_fading(&contacts);
        self.solve(&contacts, dt);
        self.press_snow();
    }

    /// Pushes bodies: each entry has an id, the impulse, and its moment about the origin. Bodies that
    /// are joined pass it on to each other. Those at rest only wake up if it is enough to move them
    /// within `dt`, the time that the impulse stands for.
    pub fn push(&mut self, pushes: impl Iterator<Item = (u32, Vec3, Vec3)>, dt: f32) {
        let (mut movers, mover_of) = movers::gather(&self.bodies);
        let index: HashMap<u32, usize> = self
            .bodies
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id, i))
            .collect();
        let mut sums = vec![(Vec3::ZERO, Vec3::ZERO); movers.len()];
        for (id, impulse, moment) in pushes {
            if let Some(&i) = index.get(&id) {
                sums[mover_of[i]].0 += impulse;
                sums[mover_of[i]].1 += moment;
            }
        }
        for (mover, (impulse, moment)) in movers.iter_mut().zip(sums) {
            let body = &self.bodies[mover.members[0]];
            if impulse == Vec3::ZERO || body.anchored {
                continue;
            }
            if mover.inv_mass == 0.0 {
                let mass: f32 = mover
                    .members
                    .iter()
                    .map(|&i| self.bodies[i].piece.mass)
                    .sum();
                let holds = FRICTION * (-GRAVITY.y * dt * mass - impulse.y);
                if impulse.with_y(0.0).length() > holds {
                    self.wake_cluster(body.cluster);
                }
                continue;
            }
            mover.velocity += impulse * mover.inv_mass;
            mover.spin += mover.inv_inertia * (moment - mover.position.cross(impulse));
            mover.carry(&mut self.bodies, 0.0);
        }
    }

    /// Wakes everything that touches a box, together with what it is joined to. A joined body that
    /// woke up alone would stay where it is, held by the others.
    pub fn wake_near(&mut self, lo: Vec3, hi: Vec3) {
        let mut clusters: Vec<u32> = Vec::new();
        for body in self.bodies.iter().filter(|b| b.asleep && !b.anchored) {
            let (other_lo, other_hi) = body.bounds();
            let near = (lo - 0.5).cmple(other_hi).all() && (hi + 0.5).cmpge(other_lo).all();
            if near && !clusters.contains(&body.cluster) {
                clusters.push(body.cluster);
            }
        }
        for cluster in clusters {
            self.wake_cluster(cluster);
        }
    }

    pub(crate) fn wake_cluster(&mut self, cluster: u32) {
        for body in &mut self.bodies {
            if body.cluster == cluster && body.asleep {
                body.wake();
            }
        }
    }

    /// How many things can move separately, not counting buildings that still stand, nor props.
    pub fn count_loose(&self) -> usize {
        let loose = self.bodies.iter().filter(|b| !b.anchored && !b.is_prop());
        // Each cluster is named after one of its members.
        loose.filter(|b| b.id == b.cluster).count()
    }

    /// Puts the contacts that involve scoops or props last, and returns how many come before them.
    fn sort_contacts(&self, contacts: &mut [Contact]) -> usize {
        let soft = |c: &Contact| {
            let sides = [Some(c.a), c.b].into_iter().flatten();
            sides
                .into_iter()
                .any(|i| self.bodies[i].is_scoop() || self.bodies[i].is_prop())
        };
        // This keeps the contacts between the same two things together.
        contacts.sort_by_key(soft);
        let hard = contacts.partition_point(|c| !soft(c));
        for contact in &mut contacts[hard..] {
            let mut sides = [Some(contact.a), contact.b].into_iter().flatten();
            if sides.any(|i| self.bodies[i].is_stone()) {
                continue;
            }
            // Scoops stay as deep in things as they are, instead of being pushed out.
            contact.depth = contact.depth.min(SLOP);
        }
        hard
    }

    /// Whether breaking things up any further would make it too much for a phone.
    pub fn too_much_rubble(&self) -> bool {
        self.room_for_rubble() == 0
    }

    /// How many more loose things there can be.
    pub fn room_for_rubble(&self) -> usize {
        MAX_LOOSE.saturating_sub(self.count_loose())
    }

    /// The contacts from whatever moves the bodies.
    fn contacts_now(&mut self, dt: f32) -> Vec<Contact> {
        #[cfg(feature = "rapier")]
        if self.engine.is_some() {
            return self.rapier_contacts(dt);
        }
        let _ = dt;
        self.find_contacts()
    }

    pub fn find_contacts(&self) -> Vec<Contact> {
        let mut contacts = Vec::new();
        let mut found = Vec::new();
        let bounds: Vec<_> = self.bodies.iter().map(Body::bounds).collect();
        // Two things that sleep can't touch anew, and nearly everything sleeps.
        let all: Vec<usize> = (0..self.bodies.len()).collect();
        let awake: Vec<usize> = (all.iter().copied())
            .filter(|&i| !self.bodies[i].asleep)
            .collect();
        for (a, body) in self.bodies.iter().enumerate() {
            if self.ground && !body.asleep && body.is_stone() {
                let depth = body.radius - body.position.y;
                contacts.extend((depth > -GROUND_MARGIN).then(|| Contact {
                    a,
                    b: None,
                    solid: None,
                    point: body.position.with_y(0.0),
                    normal: Vec3::Y,
                    depth,
                }));
            } else if self.ground && !body.asleep && bounds[a].0.y < GROUND_MARGIN {
                let low = |centre: Vec3, radius| centre.y < GROUND_MARGIN + radius;
                found.extend(body.shell_near(low).filter_map(|p| {
                    let point = body.to_world(p);
                    (point.y < GROUND_MARGIN).then_some(Contact {
                        a,
                        b: None,
                        solid: None,
                        point,
                        normal: Vec3::Y,
                        depth: -point.y,
                    })
                }));
                keep_representative(&mut found, &mut contacts);
            }
            for (s, solid) in self.solids.iter().enumerate() {
                let apart = (bounds[a].0 - GROUND_MARGIN).cmpgt(solid.max).any()
                    || (bounds[a].1 + GROUND_MARGIN).cmplt(solid.min).any();
                if !body.asleep && !apart {
                    self.against_solid(a, s, &mut found);
                    keep_representative(&mut found, &mut contacts);
                }
            }
            let others = if body.asleep { &awake } else { &all };
            for &b in &others[others.partition_point(|&b| b <= a)..] {
                let other = &self.bodies[b];
                let apart =
                    bounds[a].0.cmpgt(bounds[b].1).any() || bounds[b].0.cmpgt(bounds[a].1).any();
                if apart || body.cluster == other.cluster || self.are_hinged(body.id, other.id) {
                    continue;
                }
                self.against_body(a, b, &mut found);
                keep_representative(&mut found, &mut contacts);
            }
        }
        contacts
    }

    /// Finds where two bodies touch.
    pub(crate) fn against_body(&self, a: usize, b: usize, found: &mut Vec<Contact>) {
        if self.bodies[a].is_stone() {
            found.extend(self.ball_against(a, b));
        } else if self.bodies[b].is_stone() {
            found.extend(self.ball_against(b, a));
        } else {
            self.shell_against(a, b, found);
            self.shell_against(b, a, found);
        }
    }

    /// Tests body `a` and solid `s` against each other's surface points.
    pub(crate) fn against_solid(&self, a: usize, s: usize, found: &mut Vec<Contact>) {
        let (body, solid) = (&self.bodies[a], &self.solids[s]);
        if body.is_stone() {
            let (distance, normal) = solid.surface(body.position);
            let depth = body.radius - distance;
            found.extend((depth > -GROUND_MARGIN).then(|| Contact {
                a,
                b: None,
                solid: Some(s),
                point: body.position - normal * distance,
                normal,
                depth,
            }));
            return;
        }
        let contact = |point, normal, depth| Contact {
            a,
            b: None,
            solid: Some(s),
            point,
            normal,
            depth,
        };
        let near = |centre, radius| solid.surface(centre).0 < GROUND_MARGIN + radius;
        found.extend(body.shell_near(near).filter_map(|p| {
            let point = body.to_world(p);
            let (distance, normal) = solid.surface(point);
            (distance < GROUND_MARGIN).then(|| contact(point, normal, -distance))
        }));
        // The ground has thousands of points, nearly all of them far away.
        let bounds = body.bounds();
        let bounds = (bounds.0 - ROUNDING, bounds.1 + ROUNDING);
        let points = points_within(&solid.points, &solid.point_groups, bounds);
        found.extend(points.filter_map(|point| {
            let (depth, out) = body.piece.penetration(body.to_local(point))?;
            // The way out of the body, so the body has to go the other way.
            Some(contact(point, body.rotation * -out, depth))
        }));
    }

    /// Tests a trebuchet stone, which is a perfect ball, against another body.
    fn ball_against(&self, a: usize, b: usize) -> Vec<Contact> {
        let (ball, other) = (&self.bodies[a], &self.bodies[b]);
        let touches = if other.is_stone() {
            let apart = ball.position - other.position;
            let distance = apart.length() - other.radius;
            let normal = apart.normalize_or(Vec3::Y);
            let touch = (distance < ball.radius).then_some(Touch { distance, normal });
            touch.into_iter().collect()
        } else {
            let centre = other.to_local(ball.position);
            let mut touches = other.piece.touches_ball(centre, ball.radius);
            for touch in &mut touches {
                touch.normal = other.rotation * touch.normal;
            }
            touches
        };
        let contact = |Touch { distance, normal }| Contact {
            a,
            b: Some(b),
            solid: None,
            point: ball.position - normal * distance,
            normal,
            depth: ball.radius - distance,
        };
        touches.into_iter().map(contact).collect()
    }

    /// The share of this step for which a fast ball can move before it is well into something. Without
    /// this it could end up inside a sheet of glass, or behind it.
    fn way_ahead(&self, ball: &Body, velocity: Vec3, dt: f32) -> f32 {
        /// How far into things it may get, in metres.
        const INTO: f32 = 0.1;
        let length = velocity.length() * dt;
        if length < 0.3 * ball.radius {
            return 1.0;
        }
        let dir = velocity.normalize();
        let near = |b: &&Body| {
            let reach = b.piece.size().length() * 0.5 + ball.radius + length;
            let middle = b.to_world(b.piece.box_centre());
            b.id != ball.id && !b.is_stone() && middle.distance(ball.position) < reach
        };
        let near: Vec<&Body> = self.bodies.iter().filter(near).collect();
        // Whether something is in the way: it isn't if the ball leaves it, or slides along it.
        let stops = |b: &Body, p: Vec3| {
            let into = b.to_local(ball.position);
            let depth = |t: &Touch| ball.radius - t.distance;
            let touches = |p| b.piece.touches_ball(p, ball.radius);
            let before = touches(into).first().map_or(0.0, depth);
            let way = b.rotation.inverse() * dir;
            let hits = |t: Touch| depth(&t) > INTO.max(before + 0.02) && t.normal.dot(way) < 0.0;
            touches(b.to_local(p)).into_iter().any(hits)
        };
        let mut gone = 0.0;
        while gone < length {
            let p = ball.position + dir * gone;
            let gap = |b: &&Body| b.piece.distance(b.to_local(p));
            let gap = near.iter().map(gap).fold(f32::INFINITY, f32::min) - ball.radius;
            if gap < -INTO && near.iter().any(|b| stops(b, p)) {
                break;
            }
            gone += (gap + INTO).max(0.1);
        }
        (gone / length).min(1.0)
    }

    /// Tests the surface points of `a` against the solid of `b`.
    fn shell_against(&self, a: usize, b: usize, found: &mut Vec<Contact>) {
        let (body, other) = (&self.bodies[a], &self.bodies[b]);
        // Tested for thousands of points, for which a matrix is faster than a quaternion.
        let turn = Mat3::from_quat(other.rotation.inverse() * body.rotation);
        let shift = other.to_local(body.position);
        // The space around the other body, as this one sees it. Most points are outside that.
        let back = turn.transpose();
        let middle = back * (other.piece.box_centre() - shift);
        let half = back.abs() * (other.piece.size() * 0.5) + ROUNDING;
        let piece = &body.piece;
        let near = points_within(
            &piece.shell,
            &piece.shell_groups,
            (middle - half, middle + half),
        );
        found.extend(near.filter_map(|p| {
            let (depth, normal) = other.piece.penetration(shift + turn * p)?;
            Some(Contact {
                a,
                b: Some(b),
                solid: None,
                point: body.to_world(p),
                normal: other.rotation * normal,
                depth,
            })
        }));
    }

    /// Slows down stones that roll, or they would never stop.
    fn brake_stones(&mut self, contacts: &[Contact], dt: f32) {
        for contact in contacts {
            for i in [Some(contact.a), contact.b].into_iter().flatten() {
                let body = &mut self.bodies[i];
                if body.is_stone() && !body.asleep {
                    let spin = body.spin.length();
                    body.spin *= (1.0 - ROLLING * dt / spin.max(1e-6)).max(0.0);
                }
            }
        }
    }

    /// Works out how everything moves this step, and moves it.
    fn solve(&mut self, contacts: &[Contact], dt: f32) {
        self.brake_stones(contacts, dt);
        #[cfg(feature = "rapier")]
        if self.engine.is_some() {
            self.rapier_solve(dt);
            return;
        }
        let (mut movers, mover_of) = movers::gather(&self.bodies);
        let mut rows: Vec<Row> = contacts
            .iter()
            .map(|c| Row::new(c, &self.bodies, &movers, &mover_of, dt))
            .collect();
        let mut hinge_rows: Vec<HingeRow> = self.hinge_rows(&movers, &mover_of, dt);
        let before: Vec<(Vec3, Vec3)> = movers.iter().map(|m| (m.velocity, m.spin)).collect();
        for _ in 0..ITERATIONS {
            for row in &mut rows {
                row.solve(&mut movers);
            }
            for row in &mut hinge_rows {
                row.solve(&mut movers);
            }
        }
        self.tear_hinges(&hinge_rows, dt);
        // Whatever can't bear the pushes breaks. Under a blow, the parts keep their speed instead of being
        // stopped together.
        let impulse = |row: &Row| (0..3).map(|k| row.axes[k] * row.impulse[k]).sum();
        let impulses: Vec<Vec3> = rows.iter().map(impulse).collect();
        let (breaks, stopped) =
            self.find_breaks(&movers, &mover_of, &before, contacts, &impulses, dt);
        for (m, mover) in movers.iter().enumerate() {
            if stopped.contains(&m) {
                continue;
            }
            let first = &self.bodies[mover.members[0]];
            let share = if first.is_stone() && !first.asleep {
                self.way_ahead(first, mover.velocity, dt)
            } else {
                1.0
            };
            self.settle(mover, dt * share);
        }
        self.finish_solve(breaks, &movers, contacts);
    }

    /// Breaks what was found to be too weak, and pushes over what should be falling but isn't.
    pub(crate) fn finish_solve(
        &mut self,
        breaks: Vec<Break>,
        movers: &[Mover],
        contacts: &[Contact],
    ) {
        let broke = !breaks.is_empty();
        for failure in breaks {
            self.break_apart(failure);
        }
        if broke {
            // The contacts are out of date.
            return;
        }
        let stalled: Vec<(u32, Vec3)> = movers
            .iter()
            .map(|mover| (&self.bodies[mover.members[0]], mover.position))
            .filter(|(body, _)| body.stalled_for > STALL_DELAY)
            .map(|(body, position)| (body.cluster, position))
            .collect();
        for (cluster, centre) in stalled {
            // The contacts are out of date once this breaks something. Others can wait a step.
            if self.unsettle(cluster, centre, contacts) {
                break;
            }
        }
    }

    /// Moves a mover's bodies, and puts them to sleep once they have been still for long enough.
    fn settle(&mut self, mover: &Mover, dt: f32) {
        self.settle_after(mover, dt, dt);
    }

    /// The same for bodies that were moved already.
    #[cfg(feature = "rapier")]
    pub(crate) fn settle_in_place(&mut self, mover: &Mover, dt: f32) {
        self.settle_after(mover, dt, 0.0);
    }

    /// Moves a mover's bodies for `moving` seconds, `dt` seconds after the last time.
    fn settle_after(&mut self, mover: &Mover, dt: f32, moving: f32) {
        let first = &self.bodies[mover.members[0]];
        if mover.members.iter().any(|&i| self.bodies[i].asleep) {
            return;
        }
        // A tower balanced at the start of its fall is slow, but its spin keeps growing.
        let spin = mover.spin.length();
        let settling = spin <= first.last_spin + 1e-5 || spin < 3e-3;
        let still = mover.velocity.length() < SLEEP_SPEED && spin < SLEEP_SPIN && settling;
        let stalled = mover.velocity.length() < STALL_SPEED;
        // Rough ends make it rattle, so a moment of moving faster doesn't mean that it is on its way.
        let unmoved = first.unmoved && stalled;
        let stalled_for = if unmoved {
            0.0
        } else if stalled {
            first.stalled_for + dt
        } else {
            (first.stalled_for - 0.5 * dt).max(0.0)
        };
        let still_for = if still { first.still_for + dt } else { 0.0 };

        let first_index = mover.members[0];
        let mass: f32 = mover
            .members
            .iter()
            .map(|&i| self.bodies[i].piece.mass)
            .sum();
        mover.carry(&mut self.bodies, moving);
        let first = &mut self.bodies[first_index];
        first.drifted_for += dt;
        let mut rattles = false;
        if first.drifted_for > DRIFT_DELAY {
            let (position, rotation) = first.was_at;
            let turned = rotation.angle_between(first.rotation) * first.piece.size().length();
            let strayed = position.distance(first.position) + turned;
            rattles = (mass < DRIFT_MASS || stalled_for > DRIFT_PATIENCE)
                && strayed < DRIFT * (1.0 + stalled_for / DRIFT_GROWTH);
            first.was_at = (first.position, first.rotation);
            first.drifted_for = 0.0;
        }
        let still_for = if rattles {
            still_for.max(SLEEP_DELAY)
        } else {
            still_for
        };
        for &i in &mover.members {
            let body = &mut self.bodies[i];
            if body.still_for <= RECHECK && still_for > RECHECK {
                // It may have ended up on other supports than those it landed on.
                body.borne = 0.0;
            }
            body.last_spin = spin;
            body.still_for = still_for;
            body.stalled_for = stalled_for;
            body.unmoved = unmoved;
            if still_for > SLEEP_DELAY || rattles {
                body.asleep = true;
                body.velocity = Vec3::ZERO;
                body.spin = Vec3::ZERO;
            }
        }
    }
}

/// Moves the contacts between one pair of bodies into `kept`, thinned to the ones that matter: the
/// outermost in eight directions, which decide whether it balances, plus the deepest.
fn keep_representative(found: &mut Vec<Contact>, kept: &mut Vec<Contact>) {
    if found.len() > 9 {
        let normal = found.iter().map(|c| c.normal).sum::<Vec3>();
        let (t1, t2) = normal.normalize_or(Vec3::Y).any_orthonormal_pair();
        let outermost = |dir: Vec3| {
            (0..found.len())
                .max_by(|&i, &j| found[i].point.dot(dir).total_cmp(&found[j].point.dot(dir)))
        };
        let mut picks: Vec<usize> = (0..8)
            .filter_map(|k| {
                let angle = k as f32 * std::f32::consts::FRAC_PI_4 + 0.3;
                outermost(t1 * angle.cos() + t2 * angle.sin())
            })
            .chain((0..found.len()).max_by(|&i, &j| found[i].depth.total_cmp(&found[j].depth)))
            .collect();
        picks.sort_unstable();
        picks.dedup();
        for pick in picks.into_iter().rev() {
            kept.push(found.swap_remove(pick));
        }
        found.clear();
    } else {
        kept.append(found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::tests::box_triangles;

    const DT: f32 = 1.0 / 60.0;

    fn world() -> World {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.3);
        world
    }

    fn shoot(world: &mut World, origin: Vec3, dir: Vec3) {
        let mut shot = world.launch(origin, dir, 3.0, 1000.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
    }

    fn run(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            world.step(DT);
        }
    }

    fn top(world: &World) -> f32 {
        world
            .bodies
            .iter()
            .map(|b| b.bounds().1.y)
            .fold(0.0, f32::max)
    }

    #[test]
    fn an_awake_tower_stands_still_and_falls_asleep() {
        let mut world = world();
        world.bodies[0].asleep = false;
        run(&mut world, 5.0);
        assert!(world.bodies[0].asleep);
        assert!((top(&world) - 60.0).abs() < 0.1, "top {}", top(&world));
    }

    #[test]
    fn a_hole_through_the_middle_does_not_topple_it() {
        let mut world = world();
        shoot(&mut world, Vec3::new(0.0, 15.0, 80.0), Vec3::NEG_Z);
        assert!(!world.bodies[0].asleep, "the shot should have hit");
        run(&mut world, 10.0);
        assert_eq!(world.bodies.len(), 1);
        assert!(top(&world) > 59.0, "top {}", top(&world));
    }

    #[test]
    fn cutting_one_side_away_topples_it() {
        let mut world = world();
        for x in [-6.0, -1.5, 2.5] {
            shoot(&mut world, Vec3::new(x, 15.0, 80.0), Vec3::NEG_Z);
        }
        assert_eq!(world.bodies.len(), 2);
        run(&mut world, 20.0);
        assert!(top(&world) < 35.0, "top {}", top(&world));
        for body in &world.bodies {
            let lowest = body.piece.shell.iter().map(|&p| body.to_world(p).y);
            let lowest = lowest.fold(f32::INFINITY, f32::min);
            assert!(lowest > -0.5, "sank to {lowest}");
            assert!(body.asleep, "speed {} spin {}", body.velocity, body.spin);
        }
    }

    #[test]
    fn one_shot_cuts_every_tower_in_its_path() {
        let mut world = world();
        world.add_tower(0.0, -40.0, Vec3::new(12.0, 60.0, 12.0), 0.0);
        world.add_tower(40.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.0);
        let before: Vec<f32> = world.bodies.iter().map(|b| b.piece.mass).collect();
        shoot(&mut world, Vec3::new(0.0, 30.0, 80.0), Vec3::NEG_Z);
        let mass = |id: u32| world.bodies.iter().find(|b| b.id == id).unwrap().piece.mass;
        assert!(mass(0) < before[0] - 200.0);
        assert!(mass(1) < before[1] - 200.0);
        assert_eq!(mass(2), before[2]);
        let glass = |e: &&Effect| matches!(e, Effect::Glass { .. });
        assert_eq!(world.effects.iter().filter(glass).count(), 4);
        // Nothing is left to break the second time.
        shoot(&mut world, Vec3::new(0.0, 30.0, 80.0), Vec3::NEG_Z);
        assert_eq!(world.effects.iter().filter(glass).count(), 4);
    }

    #[test]
    fn walls_block_a_ball_but_holes_let_it_through() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.0);
        let walk = |world: &World| {
            let mut p = Vec3::new(0.0, 30.0, 20.0);
            for _ in 0..200 {
                p = world.push_out(p - Vec3::Z * 0.4, 1.5);
            }
            p
        };
        assert!((walk(&world).z - 7.5).abs() < 0.1, "{}", walk(&world));
        shoot(&mut world, Vec3::new(0.0, 30.0, 80.0), Vec3::NEG_Z);
        assert!(walk(&world).z < -20.0, "{}", walk(&world));
        let landed = world.push_out(Vec3::new(1.0, 59.0, 1.0), 1.5);
        assert!((landed.y - 61.5).abs() < 0.1, "roof {landed}");
        assert_eq!(world.push_out(Vec3::new(30.0, -2.0, 0.0), 1.5).y, 1.5);
    }

    /// Drops a beam, lying along x, from rest at the given height above whatever is below it.
    fn drop_beam(world: &mut World, base: f32, fall: f32) {
        world.add_tower(0.0, 0.0, Vec3::new(40.0, 8.0, 8.0), 0.0);
        let beam = world.bodies.last_mut().unwrap();
        beam.position.y = base + 4.0 + fall;
        beam.asleep = false;
        run(world, 6.0);
    }

    #[test]
    fn a_beam_dropped_on_a_post_snaps_in_two() {
        let mut world = World::default();
        world.add_tower(1.0, 0.0, Vec3::new(4.0, 12.0, 8.0), 0.0);
        drop_beam(&mut world, 12.0, 9.0);
        let beams: Vec<_> = world.bodies.iter().filter(|b| b.tower == 1).collect();
        assert!(beams.len() >= 2, "{} pieces", beams.len());
        assert!(beams.iter().all(|b| b.piece.size().x < 30.0));
        let has = |wanted: fn(&Effect) -> bool| world.effects.iter().any(wanted);
        assert!(has(|e| matches!(e, Effect::Crack { .. })));
        assert!(has(|e| matches!(e, Effect::Slam { .. })));
    }

    #[test]
    fn gentle_and_flat_landings_do_not_crack_a_beam() {
        let mut world = World::default();
        world.add_tower(1.0, 0.0, Vec3::new(4.0, 12.0, 8.0), 0.0);
        drop_beam(&mut world, 12.0, 2.0);
        assert_eq!(world.bodies.iter().filter(|b| b.tower == 1).count(), 1);

        let mut world = World::default();
        drop_beam(&mut world, 0.0, 15.0);
        assert_eq!(world.bodies.len(), 1);
    }

    #[test]
    fn a_shot_stops_at_its_range() {
        let mut world = world();
        let mut shot = Shot::new(Vec3::new(0.0, 30.0, 80.0), Vec3::NEG_Z, 3.0, 80.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
        assert_eq!(shot.position(), Vec3::new(0.0, 30.0, 0.0));
        let body = &world.bodies[0];
        let solid = |z| {
            body.piece
                .penetration(body.to_local(Vec3::new(0.0, 30.0, z)))
                .is_some()
        };
        assert!(!solid(3.0) && solid(-3.0));
    }

    #[test]
    fn a_falling_tower_knocks_over_its_neighbour() {
        let mut world = world();
        world.add_tower(-22.0, 0.0, Vec3::new(8.0, 50.0, 8.0), 0.0);
        for x in [-6.0, -1.5, 2.5] {
            shoot(&mut world, Vec3::new(x, 15.0, 80.0), Vec3::NEG_Z);
        }
        run(&mut world, 25.0);
        let neighbour = world.bodies.iter().find(|b| b.id == 1).unwrap();
        let lean = (neighbour.rotation * Vec3::Y).y;
        assert!(lean < 0.9, "still upright: {lean}");
    }

    /// A level without endless ground, but with a 100 m square floor and a solid block on it.
    fn solid_world() -> World {
        let block = |lo, hi| Solid::from_triangles(&box_triangles(lo, hi)).unwrap();
        World {
            ground: false,
            solids: vec![
                block(Vec3::new(-50.0, -4.0, -50.0), Vec3::new(50.0, 0.0, 50.0)),
                block(Vec3::new(-30.0, 0.0, -8.0), Vec3::new(-14.0, 20.0, 8.0)),
            ],
            ..World::default()
        }
    }

    #[test]
    fn cuboids_fall_onto_solids_and_come_to_rest() {
        let mut world = solid_world();
        world.add_cuboid(
            Vec3::new(20.0, 31.0, 0.0),
            Quat::IDENTITY,
            Vec3::new(12.0, 60.0, 12.0),
        );
        world.add_cuboid(
            Vec3::new(-22.0, 27.0, 0.0),
            Quat::IDENTITY,
            Vec3::splat(12.0),
        );
        world.add_cuboid(Vec3::new(80.0, 5.0, 0.0), Quat::IDENTITY, Vec3::splat(8.0));
        run(&mut world, 12.0);
        assert_eq!(
            world.bodies.len(),
            2,
            "the one beside the floor should be gone"
        );
        let mut bottoms: Vec<f32> = world.bodies.iter().map(|b| b.bounds().0.y).collect();
        bottoms.sort_by(f32::total_cmp);
        assert!(
            bottoms[0].abs() < 0.1 && (bottoms[1] - 20.0).abs() < 0.1,
            "{bottoms:?}"
        );
        assert!(world.bodies.iter().all(|b| b.asleep));
    }

    #[test]
    fn a_tower_cut_on_a_solid_floor_topples_against_the_block() {
        let mut world = solid_world();
        world.add_cuboid(
            Vec3::new(0.0, 30.0, 0.0),
            Quat::IDENTITY,
            Vec3::new(12.0, 60.0, 12.0),
        );
        run(&mut world, 2.0);
        for x in [-6.0, -1.5, 2.5] {
            shoot(&mut world, Vec3::new(x, 15.0, 40.0), Vec3::NEG_Z);
        }
        run(&mut world, 25.0);
        assert!(top(&world) < 45.0, "top {}", top(&world));
        for body in &world.bodies {
            let depth = body.piece.shell.iter().map(|&p| {
                let p = body.to_world(p);
                world
                    .solids
                    .iter()
                    .map(|s| -s.surface(p).0)
                    .fold(f32::MIN, f32::max)
            });
            let depth = depth.fold(f32::MIN, f32::max);
            assert!(depth < 0.5, "sank {depth} m into a solid");
        }
    }

    #[test]
    fn solids_stop_balls_and_the_camera() {
        let mut world = solid_world();
        world.add_cuboid(
            Vec3::new(-40.0, 10.0, 0.0),
            Quat::IDENTITY,
            Vec3::new(8.0, 20.0, 8.0),
        );
        let before = world.bodies[0].piece.mass;
        let mut shot = world.launch(Vec3::new(10.0, 10.0, 0.0), Vec3::NEG_X, 3.0, 1000.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
        assert_eq!(shot.position(), Vec3::new(-11.0, 10.0, 0.0));
        assert_eq!(world.bodies[0].piece.mass, before, "it is behind the block");
        let thuds = world
            .effects
            .iter()
            .filter(|e| matches!(e, Effect::Thud { .. }));
        assert_eq!(thuds.count(), 1);
        let camera = world.push_out(Vec3::new(-13.5, 0.5, 0.0), 1.5);
        assert!(
            camera.distance(Vec3::new(-12.5, 1.5, 0.0)) < 1e-4,
            "{camera}"
        );
    }

    #[test]
    fn joined_bodies_wake_up_together() {
        let mut world = world();
        for (y, asleep) in [(80.0, true), (90.0, true)] {
            let i = world.place(
                Piece::cuboid(Vec3::splat(4.0)),
                Vec3::Y * y,
                Quat::IDENTITY,
                asleep,
            );
            world.bodies[i].cluster = 77;
        }
        // Only near the lower one.
        world.wake_near(Vec3::new(-1.0, 76.0, -1.0), Vec3::new(1.0, 78.0, 1.0));
        world.step(DT);
        let joined = world.bodies.iter().filter(|b| b.cluster == 77);
        assert!(joined.clone().count() == 2 && joined.clone().all(|b| b.velocity.y < 0.0));
    }
}
