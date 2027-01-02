//! Blood. Every surface that a cut lays open in a ragdoll gives off a litre and a half, over 15 seconds. It drips down,
//! runs along whatever it lands on, and spreads into puddles a few millimetres deep.
//!
//! The simulated water has cells of half a metre, so a litre would be lost in it. This is a simulation of its own:
//! drops of 2 ml that fly on their own, and push each other apart where they lie too thick. What gets drawn is a
//! fine grid of distances to their common surface, see `blood/film.rs`. `blood/wounds.rs` finds out what bleeds.

mod film;
mod wounds;

use crate::ragdoll::KIND;
use film::Film;
use glam::{IVec3, Quat, Vec3};
use sdfengine_core::{
    collections::{HashMap, HashSet},
    maths,
    physics::{Body, GRAVITY, World},
    solid::Solid,
    substance,
};
use std::f32::consts::PI;
use wounds::Wounds;

pub use film::BlockId;

/// What a drop holds, in cubic metres.
const DROP: f32 = 2e-6;
/// At most so many drops at once, which is 12 litres. The oldest dry up to make room.
const MAX_DROPS: usize = 6000;
/// How long that takes, in seconds.
const DRYING: f32 = 1.5;
/// How deep puddles get, in metres, and by which share that varies from place to place, for an uneven outline.
const DEPTH: f32 = 0.004;
const UNEVEN: f32 = 0.45;
const PATCHES: f32 = 0.11;
/// A drop on a surface spreads its volume over a disc of this radius.
const REACH: f32 = 0.045;
/// How fast it flows from where it is too deep, in metres a second for a slope of 1, and at most.
const SPREADING: f32 = 0.8;
const MAX_SPREADING: f32 = 0.3;
/// How fast it runs down a wall, as seconds of free fall, and the slope that it clings to, in m/s².
const RUNNING: f32 = 0.04;
const CLINGS: f32 = 1.2;
/// How quickly drops on a surface take on the speed of the flow, per second.
const DRAG: f32 = 12.0;
/// What a drop keeps of its speed along a surface when it lands, and how much of the rest scatters it.
const KEEPS: f32 = 0.2;
const SCATTER: f32 = 0.08;
/// Drops lie this far above the surface, and those that lie on it are drawn to it from this far away, in metres.
const HOVER: f32 = 0.001;
const HOLD: f32 = 0.012;
/// Drops let go of surfaces that face down more than this.
const OVERHANG: f32 = -0.4;
/// Drops slower than this for that long are left alone, until something moves them faster than `WAKE`.
const SLOW: f32 = 0.004;
const PATIENCE: f32 = 0.4;
const WAKE: f32 = 0.012;
/// Bodies that moved less than this, in metres, keep the drops on them where they are until it adds up to more.
const STILL: f32 = 2e-4;
/// What lies on something and moves faster than this, in metres a second, is drawn anew as soon as what flies.
const RUSHES: f32 = 0.1;
/// Drops that flew for longer than this, in seconds, fell off the level.
const LOST: f32 = 15.0;
/// Bodies are looked up in boxes of this size, in metres.
const REGION: f32 = 0.5;

/// How much blood there is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BloodRule {
    /// What each cut surface gives off, in litres, and over how many seconds.
    pub litres: f32,
    pub seconds: f32,
}

impl Default for BloodRule {
    fn default() -> Self {
        Self {
            litres: 1.5,
            seconds: 15.0,
        }
    }
}

/// What a drop lies on.
#[derive(Clone, Copy)]
struct Footing {
    /// `None` for the ground and for solids.
    body: Option<u32>,
    normal: Vec3,
}

#[derive(Clone)]
struct Drop {
    /// The ragdoll that it is from. The player's own has no number.
    doll: Option<u32>,
    at: Vec3,
    velocity: Vec3,
    volume: f32,
    /// `None` while it flies.
    footing: Option<Footing>,
    /// How deep the blood is here, in metres.
    depth: f32,
    /// Seconds for which it has hardly moved, or for which it has been in the air.
    waited: f32,
    asleep: bool,
}

/// Where a body was when the drops on it last moved along.
#[derive(Clone, Copy, PartialEq)]
struct Pose {
    position: Vec3,
    rotation: Quat,
    /// It gets smaller when it fades.
    scale: f32,
    version: u32,
}

impl Pose {
    fn of(body: &Body) -> Self {
        Self {
            position: body.position,
            rotation: body.rotation,
            scale: body.scale,
            version: body.version,
        }
    }

    /// Whether the body is still as good as there. If not, any part of it may have moved.
    fn is_still(&self, body: &Body) -> bool {
        let new = Self::of(body);
        let (lo, hi) = body.bounds();
        let turned = 2.0 * (new.rotation * self.rotation.inverse()).xyz().length();
        let grown = (new.scale / self.scale - 1.0).abs();
        let moved = new.position.distance(self.position) + (turned + grown) * (hi - lo).length();
        new.version == self.version && moved < STILL
    }
}

/// All blood in a scene.
#[derive(Default)]
pub struct Blood {
    pub rule: BloodRule,
    /// From the oldest to the newest.
    drops: Vec<Drop>,
    wounds: Wounds,
    /// Ragdolls that fade, whose blood dries up.
    buried: HashSet<u32>,
    film: Film,
    poses: HashMap<u32, Pose>,
    random: Random,
    /// Whether the last step left out what every other step does.
    skipped: bool,
}

struct Random(u32);

impl Default for Random {
    fn default() -> Self {
        Self(0x9E37_79B9)
    }
}

impl Random {
    /// From 0 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    /// Somewhere in a box from -1 to 1.
    fn in_box(&mut self) -> Vec3 {
        Vec3::new(self.next(), self.next(), self.next()) * 2.0 - 1.0
    }
}

/// The share of a drop that lies `far` from its middle along the surface, per square metre.
fn spread(far: f32) -> f32 {
    spread_squared(far * far)
}

/// The same for the square of that.
fn spread_squared(square: f32) -> f32 {
    let rest = (1.0 - square / (REACH * REACH)).max(0.0);
    3.0 / (PI * REACH * REACH) * rest * rest
}

/// How strongly two drops push each other apart. Not quite the slope of [`spread`], which is level in the middle:
/// drops in the same place would stay there.
fn repulsion(far: f32) -> f32 {
    12.0 / (PI * maths::powi(REACH, 3)) * (1.0 - far / REACH).max(0.0)
}

/// How deep blood gets here before it spreads.
fn depth_at(p: Vec3) -> f32 {
    DEPTH * (1.0 + UNEVEN * 1.4 * substance::noise(p / PATCHES))
}

impl Blood {
    /// The litres that are around.
    pub fn litres(&self) -> f32 {
        self.drops.iter().map(|drop| drop.volume).sum::<f32>() * 1000.0
    }

    /// How many drops there are, and how many of them move.
    pub fn count(&self) -> (usize, usize) {
        let awake = self.drops.iter().filter(|drop| !drop.asleep).count();
        (self.drops.len(), awake)
    }

    /// Lets wounds bleed, and moves the blood. Doesn't change anything in the world that shows.
    pub fn step(&mut self, world: &mut World, dt: f32) {
        let limbs = world.members.values().filter(|part| part.kind == KIND);
        let buried = limbs.filter(|part| part.fades).map(|part| part.whole);
        self.buried.extend(buried);
        self.wounds.look_at(world);
        self.wounds
            .bleed(world, &self.rule, dt, &mut self.random, &mut self.drops);
        if self.drops.is_empty() {
            world.snow.changed.clear();
            return;
        }
        self.ride_along(world);
        let changed = std::mem::take(&mut world.snow.changed);
        for drop in &mut self.drops {
            // Somebody may have trodden on the snow that it lies on.
            let is_in =
                |(lo, hi): &(Vec3, Vec3)| drop.at.cmpge(*lo).all() && drop.at.cmple(*hi).all();
            if drop.asleep && changed.iter().any(is_in) {
                (drop.asleep, drop.waited) = (false, 0.0);
            }
        }
        self.dry_up(dt, world.fade_rule.seconds);
        if self.drops.iter().any(|drop| !drop.asleep) {
            // It hardly changes from one step to the next.
            self.skipped = !self.skipped;
            if !self.skipped {
                self.flow(2.0 * dt);
            }
            self.fly(world, dt);
        }
        let film = &mut self.film;
        self.drops.retain(|drop| {
            let stays = drop.volume > 0.0 && (drop.footing.is_some() || drop.waited < LOST);
            if !stays {
                film.note(drop);
            }
            stays
        });
        self.film.rebuild(&self.drops);
    }

    /// The blocks of the surface that changed since this was last asked, each with its new mesh. That is empty
    /// where there is no more blood.
    pub fn take_changes(&mut self) -> Vec<(BlockId, sdfengine_core::water_surface::Surface)> {
        self.film.take_changes()
    }

    /// Carries drops along with the bodies that they lie on, and wakes those whose body was cut or is gone.
    fn ride_along(&mut self, world: &World) {
        let bodies: HashMap<u32, &Body> = world.bodies.iter().map(|b| (b.id, b)).collect();
        let mut held = HashMap::default();
        for drop in &mut self.drops {
            let Some(id) = drop.footing.and_then(|footing| footing.body) else {
                continue;
            };
            let Some(body) = bodies.get(&id) else {
                self.film.note_moving(drop);
                (drop.footing, drop.asleep, drop.waited) = (None, false, 0.0);
                continue;
            };
            let old = self.poses.get(&id);
            let new = *held.entry(id).or_insert_with(|| match old {
                // Slow movements have to add up, or the body would creep away from under its drops.
                Some(old) if old.is_still(body) => *old,
                _ => Pose::of(body),
            });
            let Some(old) = old.filter(|old| **old != new) else {
                continue;
            };
            drop.asleep = false;
            if old.version != new.version {
                // Its middle is elsewhere now, but it hardly moved.
                continue;
            }
            self.film.note_moving(drop);
            let turn = new.rotation * old.rotation.inverse();
            let from_middle = (drop.at - old.position) * (new.scale / old.scale);
            drop.at = new.position + turn * from_middle;
            if let Some(footing) = &mut drop.footing {
                footing.normal = turn * footing.normal;
            }
            self.film.note_moving(drop);
        }
        self.poses = held;
    }

    /// Makes the oldest drops smaller if there are too many, and those of a buried ragdoll, which takes as long
    /// as its limbs fade.
    fn dry_up(&mut self, dt: f32, seconds: f32) {
        // Some room, so that they are gone before there are more than that.
        let most = MAX_DROPS * 9 / 10;
        let spare = self.drops.len().saturating_sub(most);
        for drop in &mut self.drops[..spare] {
            drop.volume -= DROP * dt / DRYING;
            self.film.note(drop);
        }
        if self.buried.is_empty() {
            return;
        }
        let buried = &self.buried;
        let is_buried = |drop: &&mut Drop| drop.doll.is_some_and(|doll| buried.contains(&doll));
        for drop in self.drops.iter_mut().filter(is_buried) {
            drop.volume -= DROP * dt / seconds;
            self.film.note(drop);
        }
    }

    /// Works out how deep the blood is, and which way it flows. `dt` is the time since this was last done.
    fn flow(&mut self, dt: f32) {
        let crowd = Crowd::new(&self.drops);
        let drops = &self.drops;
        let mut depths: Vec<f32> = drops.iter().map(|drop| drop.depth).collect();
        crowd.for_each(|i, near| {
            depths[i] = near.map(|(j, _, far)| drops[j].volume * spread(far)).sum();
        });
        let too_deep: Vec<f32> = (drops.iter().zip(&depths))
            .map(|(drop, depth)| (depth - depth_at(drop.at)).max(0.0))
            .collect();
        let mut flows = vec![Vec3::ZERO; drops.len()];
        crowd.for_each(|i, near| {
            let push = near.filter(|&(j, ..)| j != i).map(|(j, along, far)| {
                let share = drops[j].volume / depths[j].max(DEPTH);
                let slope = (too_deep[i] + too_deep[j]) * repulsion(far);
                along * (-share * slope / far.max(1e-5))
            });
            flows[i] = (push.sum::<Vec3>() * SPREADING).clamp_length_max(MAX_SPREADING);
        });
        for ((drop, depth), flow) in self.drops.iter_mut().zip(depths).zip(flows) {
            drop.depth = depth;
            let Some(Footing { normal, .. }) = drop.footing else {
                continue;
            };
            if drop.asleep && flow.length() < WAKE {
                continue;
            }
            drop.asleep = false;
            let down = GRAVITY - normal * GRAVITY.dot(normal);
            let down = if down.length() < CLINGS {
                Vec3::ZERO
            } else {
                down * RUNNING
            };
            let share = 1.0 - maths::exp(-DRAG * dt);
            drop.velocity = drop.velocity.lerp(flow + down, share);
        }
    }

    /// Moves the drops, and finds what they land on.
    fn fly(&mut self, world: &World, dt: f32) {
        let surroundings = Surroundings::new(world);
        let mut regions: HashMap<IVec3, Near> = HashMap::default();
        for drop in self.drops.iter_mut().filter(|drop| !drop.asleep) {
            let before = drop.clone();
            if drop.footing.is_none() {
                drop.velocity += GRAVITY * dt;
            }
            drop.at += drop.velocity * dt;
            let key = (drop.at / REGION).floor().as_ivec3();
            let near = (regions.entry(key)).or_insert_with(|| surroundings.near(key));
            let holds = drop.footing.is_some();
            let mut footing = None;
            // Twice, for corners.
            for _ in 0..2 {
                let Some((distance, normal, body)) = near.surface(world, drop.at) else {
                    break;
                };
                if distance > if holds { HOLD } else { HOVER } {
                    break;
                }
                drop.at += normal * (HOVER - distance);
                footing = Some(Footing { body, normal });
            }
            if let Some(Footing { normal, .. }) = footing {
                if normal.y < OVERHANG {
                    // It drips off.
                    footing = None;
                    drop.at += normal * 4.0 * HOVER;
                    drop.velocity = Vec3::ZERO;
                } else if !holds {
                    let speed = drop.velocity.length();
                    let along = drop.velocity - normal * drop.velocity.dot(normal);
                    let scatter = self.random.in_box() * speed * SCATTER;
                    let scatter = scatter - normal * scatter.dot(normal);
                    drop.velocity = along * KEEPS + scatter;
                }
            }
            if footing.is_some() != holds {
                drop.waited = 0.0;
            }
            drop.footing = footing;
            let is_slow = drop.velocity.length() < SLOW;
            drop.waited = if footing.is_none() || is_slow {
                drop.waited + dt
            } else {
                0.0
            };
            drop.asleep = footing.is_some() && drop.waited > PATIENCE;
            let moved = before.at.distance(drop.at);
            if holds && (footing.is_none() || moved > RUSHES * dt) {
                // Nothing of it may be left where it was.
                self.film.note_moving(&before);
                self.film.note_moving(drop);
            } else if moved > 1e-4 || holds != footing.is_some() {
                self.film.note(&before);
                self.film.note(drop);
            }
        }
    }
}

/// A box in a grid and the 26 around it.
fn around(key: IVec3) -> impl Iterator<Item = IVec3> {
    (0..27).map(move |n| key + IVec3::new(n % 3, n / 3 % 3, n / 9) - 1)
}

/// The drops that lie on something, sorted into boxes that are [`REACH`] wide.
struct Crowd {
    /// The place and the normal of each drop, and its number.
    members: Vec<(Vec3, Vec3, usize)>,
    /// Which part of that list is in each box.
    boxes: HashMap<IVec3, (usize, usize)>,
    /// The boxes with moving drops in them or next to them. In others, nothing changes.
    busy: Vec<IVec3>,
}

impl Crowd {
    fn new(drops: &[Drop]) -> Self {
        let mut sorted: Vec<(IVec3, usize)> = (drops.iter().enumerate())
            .filter(|(_, drop)| drop.footing.is_some())
            .map(|(i, drop)| ((drop.at / REACH).floor().as_ivec3(), i))
            .collect();
        sorted.sort_unstable_by_key(|(key, i)| (key.to_array(), *i));
        let mut boxes = HashMap::default();
        let mut start = 0;
        let mut moving = Vec::new();
        for inside in sorted.chunk_by(|a, b| a.0 == b.0) {
            boxes.insert(inside[0].0, (start, start + inside.len()));
            start += inside.len();
            if inside.iter().any(|&(_, i)| !drops[i].asleep) {
                moving.push(inside[0].0);
            }
        }
        let member = |&(_, i): &(IVec3, usize)| {
            let normal = drops[i].footing.map_or(Vec3::Y, |footing| footing.normal);
            (drops[i].at, normal, i)
        };
        let mut busy: Vec<IVec3> = moving.into_iter().flat_map(around).collect();
        busy.sort_unstable_by_key(|key| key.to_array());
        busy.dedup();
        busy.retain(|key| boxes.contains_key(key));
        Self {
            members: sorted.iter().map(member).collect(),
            boxes,
            busy,
        }
    }

    /// Calls `visit` with each drop that can change, and with those that lie near it on the same side of the same
    /// thing, itself included: their numbers, which way they are along the surface, and how far.
    fn for_each(&self, mut visit: impl FnMut(usize, &mut dyn Iterator<Item = (usize, Vec3, f32)>)) {
        let mut close: Vec<(Vec3, Vec3, usize)> = Vec::new();
        for key in &self.busy {
            close.clear();
            for &(start, end) in around(*key).filter_map(|key| self.boxes.get(&key)) {
                close.extend_from_slice(&self.members[start..end]);
            }
            let (start, end) = self.boxes[key];
            for &(at, normal, i) in &self.members[start..end] {
                let mut near = close.iter().filter_map(|&(other, faces, j)| {
                    let gap = other - at;
                    if gap.length_squared() >= REACH * REACH || faces.dot(normal) < 0.5 {
                        return None;
                    }
                    let along = gap - normal * gap.dot(normal);
                    Some((j, along, along.length()))
                });
                visit(i, &mut near);
            }
        }
    }
}

/// Everything that drops can land on, with its bounds.
struct Surroundings {
    ground: bool,
    bodies: Vec<(Vec3, Vec3)>,
    solids: Vec<(Vec3, Vec3)>,
}

/// What of that is near one place, as numbers in the lists of the world.
struct Near {
    ground: bool,
    bodies: Vec<usize>,
    solids: Vec<usize>,
}

impl Surroundings {
    fn new(world: &World) -> Self {
        Self {
            ground: world.ground,
            bodies: world.bodies.iter().map(|b| b.bounds()).collect(),
            solids: world.solids.iter().map(|s| (s.min, s.max)).collect(),
        }
    }

    fn near(&self, key: IVec3) -> Near {
        let lo = key.as_vec3() * REGION - HOLD;
        let hi = lo + REGION + 2.0 * HOLD;
        let near = |bounds: &[(Vec3, Vec3)]| {
            let is_near =
                |&(_, (a, b)): &(usize, &(Vec3, Vec3))| a.cmple(hi).all() && b.cmpge(lo).all();
            let near = bounds.iter().enumerate().filter(is_near);
            near.map(|(i, _)| i).collect()
        };
        Near {
            ground: self.ground && lo.y < 0.0,
            bodies: near(&self.bodies),
            solids: near(&self.solids),
        }
    }
}

impl Near {
    /// How far the nearest surface is, the way out of it, and the body that it belongs to.
    fn surface(&self, world: &World, p: Vec3) -> Option<(f32, Vec3, Option<u32>)> {
        let bodies = self.bodies.iter().map(|&i| {
            let body = &world.bodies[i];
            let (distance, normal) = body.piece.clearance(body.to_local(p));
            (distance, body.rotation * normal, Some(body.id))
        });
        let solids = self.solids.iter().map(|&i| {
            let (distance, normal) = Solid::surface(&world.solids[i], p);
            (distance, normal, None)
        });
        let ground = self.ground.then_some((p.y, Vec3::Y, None));
        let snow = world.snow.surface(p, HOLD);
        let snow = snow.map(|(distance, normal)| (distance, normal, None));
        let all = bodies.chain(solids).chain(ground).chain(snow);
        all.min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

#[cfg(test)]
mod tests;
