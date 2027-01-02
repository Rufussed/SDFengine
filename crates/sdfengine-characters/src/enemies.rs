//! Ragdolls that come to life. A moment after one hit the ground it gets up, runs away from the player until it
//! is far enough off, and stands there. Whatever is in its way stops it, so it can be cornered, and then it jumps
//! or dashes off to somewhere else. While it runs it looks back over its shoulder now and then.
//!
//! Its limbs stay ordinary bodies all the time, so it can be cut, shot and pushed like before. While it is up, an
//! invisible torso moves about on its feet like the one of the player, see `strides.rs`, `pose.rs` says how the limbs are held around that,
//! and each limb is pulled to its place with a limited strength. A blow that is too much for that knocks it over,
//! and then it starts again from the ground.
//!
//! It carries on without its arms. Without a leg it lies there and dies a little later. A cut in the head or the
//! chest brings it to its knees, where it sways for a while before it drops dead. The dead fade in the end.
//!
//! The numbers that a game may want to change are in [`EnemyRules`], and those of our game are in its own
//! `enemies.rs`. All lengths here are for a ragdoll of the usual size, and grow with it.

#[cfg(test)]
mod tests;

use crate::{
    arms, lab,
    pose::{Gait, Pose},
    ragdoll::{HEAD, HIPS, KIND, LEGS, LIMBS, Ragdolls, SPINE2, UP_LEGS},
    strides::{self, Strides},
};
use glam::{Quat, Vec3};
use sdfengine_core::rapier::rapier3d::{parry::query::ShapeCastOptions, prelude::*};
use sdfengine_core::{
    collections::{HashMap, HashSet},
    links::Member,
    maths,
    physics::{Body, GRAVITY, World},
    random::Random,
    rapier::{BODY, Engine, push, rapier3d::prelude::Pose as Place},
};

/// What a game can decide about them. Lengths and speeds are for a ragdoll that is 2 m tall. Bigger ones run faster
/// and jump higher in proportion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnemyRules {
    /// They run until they are this far from the player, in metres. It is the same for all sizes.
    pub flee_distance: f32,
    /// How fast, as a multiple of the player's walking speed, and what that is, in metres a second.
    pub run_factor: f32,
    pub walk_speed: f32,
    /// How long they lie on the ground before they get up, in seconds.
    pub lie_for: f32,
    /// While running away, or trying to, they look back once in this many seconds, and are fully turned for that
    /// long. Turning there and back comes on top of that.
    pub look_every: f32,
    pub look_for: f32,
    /// After this many seconds in which something kept them from running away, they try something else.
    pub cornered_for: f32,
    /// How often that is a jump, from 0 for never to 1 for always. Otherwise they dash off in a random direction.
    pub jump_chance: f32,
    /// How high they jump, in metres.
    pub jump: f32,
    /// How long they dash, in seconds.
    pub dash_for: f32,
    /// How long somebody who was cut in the head or chest stays on their knees, in seconds, and how far they sway
    /// there, in radians. That is at most 0.25.
    pub kneel_for: f32,
    pub sway: f32,
    /// How long somebody lives who lost a leg, in seconds.
    pub lame_for: f32,
    /// So many seconds after a death, all that is left of the body and its blood starts to fade.
    pub dead_for: f32,
}

/// How deep a limb has to be in something for its muscles to give way, in metres.
const IN_IT: f32 = 0.005;
/// The room that it needs to get up: a capsule as tall as the ragdoll, in metres. Like every length, speed and
/// acceleration below, this is for the usual size.
const RADIUS: f32 = 0.3;
const HALF_HEIGHT: f32 = 0.7;
const MIDDLE: f32 = RADIUS + HALF_HEIGHT;
/// How long it takes to get up, in seconds.
const RISES_FOR: f32 = 0.8;
/// The same for falling to one's knees, and how long it takes to turn the head.
const KNEELS_IN: f32 = 0.5;
const TURNS_HEAD_IN: f32 = 0.35;
/// How quickly somebody on their knees sways to the side, and to the front, in radians per second.
const SWAYS: [f32; 2] = [2.3, 1.45];
/// Whoever runs slower than this share of their full speed is stuck.
const SLOW: f32 = 0.2;
/// A dash starts where there is this much room, in metres, if one of so many tries finds that.
const DASH_ROOM: f32 = 2.0;
const DASH_TRIES: usize = 8;
/// How long it waits if there was no room for that.
const TRIES_AGAIN: f32 = 0.5;
/// One that is in the air for this long hits the ground anew after that. In seconds.
const FLIES: f32 = 0.5;
/// How quickly it gets faster, in metres per second squared, and turns around, in radians per second.
const HURRY: f32 = 25.0;
const TURNS: f32 = 9.0;
/// Once it stopped, the player has to come this much closer before it runs again, in metres.
const CALM: f32 = 2.0;
/// The speed from which the arms swing all the way, in metres a second.
const BRISK: f32 = 8.0;
/// One that falls faster than this loses its footing, in metres a second. That is after about 2 m.
const TUMBLES: f32 = 6.5;
/// But a jump on level ground never makes it fall. It can come down this many times faster than it went up.
const LANDS: f32 = 1.15;
/// They keep this far from each other, in metres, and move apart this fast, in metres a second.
const ELBOW_ROOM: f32 = 0.9;
const MAKES_ROOM: f32 = 3.0;
/// For each metre that its body lags behind, its feet go back this fast, in metres a second.
const WAITS: f32 = 10.0;
/// One whose chest or belly is this far from where it should be was knocked over, in metres. While it gets up,
/// it may still be stuck somewhere.
const OFF_BALANCE: f32 = 0.3;
const STUCK: f32 = 0.9;
/// How quickly a limb goes back to its place: this much of the way in a second.
const EAGER: f32 = 20.0;
/// The most that the muscles can change in a second, for the speed and the spin of the torso, and of the rest.
const TORSO: (f32, f32) = (90.0, 300.0);
const REST: (f32, f32) = (300.0, 2000.0);
/// It takes this long to stand still, in seconds. Its limbs sleep after that, until something happens.
const STANDS_STILL: f32 = 1.0;
/// A limb that is this far from its place was pushed, in metres.
const MOVED: f32 = 0.05;
/// It needs its lower half to stand, and at least this share of each part.
const NEEDS: [usize; 5] = [HIPS, UP_LEGS[0], UP_LEGS[1], LEGS[0], LEGS[1]];
const LEAST: f32 = 0.5;
/// Only something as level as this is ground, as the height of its normal.
const LEVEL: f32 = 0.5;

/// All ragdolls, and what each of them is up to.
#[derive(Default)]
pub struct Enemies {
    /// In the order of their numbers, see [`Member`].
    known: Vec<Enemy>,
    random: Random,
}

struct Enemy {
    doll: u32,
    state: State,
    /// Whether they die whatever their limbs are like.
    is_doomed: bool,
}

enum State {
    /// The seconds since it hit the ground, if it did, and since it touched it last.
    Limp {
        lay_for: Option<f32>,
        in_air: f32,
    },
    Up(Box<Runner>),
    /// Lost a leg, this many seconds ago.
    Lame(f32),
    /// For so many seconds, and whether it was told to fade.
    Dead {
        since: f32,
        buried: bool,
    },
}

impl State {
    const LIMP: Self = Self::Limp {
        lay_for: None,
        in_air: 0.0,
    };
    const DEAD: Self = Self::Dead {
        since: 0.0,
        buried: false,
    };
}

/// One that is on its feet or its knees, or gets there.
struct Runner {
    /// How many times bigger than usual it is.
    size: f32,
    /// Its body and its steps.
    strides: Strides,
    velocity: Vec3,
    flees: bool,
    yaw: f32,
    gait: Gait,
    /// How it holds itself, and what it changes from, for how many seconds it has done so, and how many it takes.
    pose: Pose,
    changes: Option<(Pose, f32, f32)>,
    /// Where its limbs should be by now.
    places: [(Vec3, Quat); LIMBS.len()],
    still_for: f32,
    /// For how many seconds it has been running since it last looked back, and over which shoulder it does that.
    ran_for: f32,
    shoulder: f32,
    /// For how many seconds it has been trying to run away and couldn't.
    stuck_for: f32,
    /// Where it dashes instead, and for how many more seconds.
    dash: Option<(Vec3, f32)>,
    /// Since when it has been on its knees, in seconds.
    kneels: Option<f32>,
}

/// The one of them that is closest to somewhere.
pub(crate) fn closest(all: &[Vec3], to: Vec3) -> Option<Vec3> {
    let far = |p: &Vec3| p.distance_squared(to);
    (all.iter().copied()).min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// What a runner has to know about the world around it.
struct Around<'a> {
    engine: &'a Engine,
    threats: &'a [Vec3],
    /// Where all who are up are, which ragdolls those are, and their sizes.
    others: &'a [(u32, Vec3, f32)],
    rules: &'a EnemyRules,
}

/// A bit of a limb that is still joined to the belly: its place in the list of bodies, and what it is.
pub(crate) type Held = (usize, Member);

/// What the state of its limbs means for a ragdoll.
pub(crate) struct Health {
    /// All that still hangs together with its belly.
    pub held: Vec<Held>,
    /// Whether its head or chest was cut, or is gone.
    pub is_dying: bool,
    /// Whether it lost a leg, or most of its belly.
    pub is_lame: bool,
}

/// Somebody else who ends like one of these: a player.
pub struct Dying {
    /// The number of the ragdoll that they are from now on.
    pub(crate) doll: u32,
    pub(crate) end: End,
}

/// How that goes on.
pub(crate) enum End {
    /// They were on their feet, moved like this and faced this way, and fall to their knees.
    Kneels(Box<(Strides, Vec3, f32)>),
    /// They lie there without a leg.
    Lame,
    /// They don't get up again.
    Dead,
}

/// How many there are of each kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Count {
    pub lying: usize,
    pub up: usize,
    pub kneeling: usize,
    pub lame: usize,
    pub dead: usize,
}

impl Enemies {
    pub fn count(&self) -> Count {
        let mut count = Count::default();
        for enemy in &self.known {
            *match &enemy.state {
                State::Limp { .. } => &mut count.lying,
                State::Up(runner) if runner.kneels.is_some() => &mut count.kneeling,
                State::Up(_) => &mut count.up,
                State::Lame(_) => &mut count.lame,
                State::Dead { .. } => &mut count.dead,
            } += 1;
        }
        count
    }

    /// Takes in somebody who was something else until now. Call it before the next [`Self::step`].
    pub fn take_in(&mut self, world: &World, dying: Dying) {
        let Dying { doll, end } = dying;
        let is_doomed = !matches!(end, End::Lame);
        let state = match end {
            End::Lame => State::Lame(0.0),
            End::Dead => State::DEAD,
            End::Kneels(stood) => {
                let index: HashMap<u32, usize> =
                    (world.bodies.iter().enumerate().map(|(i, b)| (b.id, i))).collect();
                let belly = bellies(world, &index).get(&doll).copied();
                let held = belly.map(|belly| look_over(world, &index, belly).held);
                let lay = held.and_then(|held| Pose::turns_of(&world.bodies, &held));
                let (strides, velocity, yaw) = *stood;
                lay.map_or(State::DEAD, |(belly, turns)| {
                    let lay = Pose::of(belly, strides.size, turns);
                    let mut runner = Runner::new(strides, yaw, lay);
                    runner.velocity = velocity;
                    runner.kneel();
                    State::Up(Box::new(runner))
                })
            }
        };
        let enemy = Enemy {
            doll,
            state,
            is_doomed,
        };
        match self.known.binary_search_by_key(&doll, |e| e.doll) {
            Ok(at) => self.known[at] = enemy,
            Err(at) => self.known.insert(at, enemy),
        }
    }

    /// Whether the one with this number is dead, or gone altogether.
    pub fn is_dead(&self, doll: u32) -> bool {
        let known = self.known.binary_search_by_key(&doll, |e| e.doll);
        known.map_or(true, |at| {
            matches!(self.known[at].state, State::Dead { .. })
        })
    }

    /// Moves them all by one step, before the physics. They run away from the closest of `threats`. Only with Rapier.
    pub fn step(&mut self, world: &mut World, threats: &[Vec3], rules: &EnemyRules, dt: f32) {
        if world.members.is_empty() && self.known.is_empty() {
            return;
        }
        let Some(engine) = world.engine.take() else {
            return;
        };
        let parts = world.members.values().filter(|part| part.kind == KIND);
        let dolls: HashSet<u32> = parts.map(|part| part.whole).collect();
        self.known.retain(|enemy| dolls.contains(&enemy.doll));
        for &doll in &dolls {
            if let Err(at) = self.known.binary_search_by_key(&doll, |e| e.doll) {
                let state = State::LIMP;
                let enemy = Enemy {
                    doll,
                    state,
                    is_doomed: false,
                };
                self.known.insert(at, enemy);
            }
        }
        let index: HashMap<u32, usize> =
            (world.bodies.iter().enumerate().map(|(i, b)| (b.id, i))).collect();
        let bellies = bellies(world, &index);
        let others: Vec<(u32, Vec3, f32)> = (self.known.iter())
            .filter_map(|enemy| match &enemy.state {
                State::Up(runner) => Some((enemy.doll, runner.at(), runner.size)),
                _ => None,
            })
            .collect();
        let around = Around {
            engine: &engine,
            threats,
            others: &others,
            rules,
        };
        for enemy in &mut self.known {
            if let State::Dead { since, buried } = &mut enemy.state {
                *since += dt;
                if *since >= rules.dead_for && !*buried {
                    *buried = true;
                    world.bury(enemy.doll);
                }
                continue;
            }
            let belly = bellies.get(&enemy.doll).copied();
            let Some(health) = belly.map(|belly| look_over(world, &index, belly)) else {
                enemy.state = State::DEAD;
                continue;
            };
            let held = health.held;
            if health.is_dying || enemy.is_doomed {
                match &mut enemy.state {
                    State::Up(runner) if !health.is_lame => runner.kneel(),
                    state => {
                        *state = State::DEAD;
                        continue;
                    }
                }
            } else if health.is_lame && !matches!(enemy.state, State::Lame(_)) {
                enemy.state = State::Lame(0.0);
            }
            let next = match &mut enemy.state {
                State::Limp { lay_for, in_air } => {
                    let sleeps = held.iter().all(|&(i, _)| world.bodies[i].asleep);
                    if sleeps && lay_for.is_none() {
                        // It was put there like this.
                        continue;
                    }
                    if sleeps || rests(&engine, world, &held) {
                        *in_air = 0.0;
                    } else {
                        *in_air += dt;
                    }
                    if *in_air == 0.0 || lay_for.is_some() {
                        *lay_for = Some(lay_for.unwrap_or(0.0) + dt);
                    }
                    if *in_air > FLIES {
                        *lay_for = None;
                    }
                    if lay_for.is_none_or(|time| time < rules.lie_for) || *in_air > 0.0 {
                        continue;
                    }
                    let runner = Runner::from(&engine, world, &held);
                    if runner.is_none() {
                        *lay_for = Some(rules.lie_for - TRIES_AGAIN);
                    }
                    runner.map(|runner| State::Up(Box::new(runner)))
                }
                State::Up(runner) => {
                    let stays =
                        runner.step(&around, world, enemy.doll, &held, &mut self.random, dt);
                    match runner.kneels {
                        Some(time) => (!stays || time >= rules.kneel_for).then_some(State::DEAD),
                        None => (!stays).then_some(State::LIMP),
                    }
                }
                State::Lame(time) => {
                    *time += dt;
                    (*time >= rules.lame_for).then_some(State::DEAD)
                }
                State::Dead { .. } => None,
            };
            if let Some(next) = next {
                enemy.state = next;
            }
        }
        world.engine = Some(engine);
        let on_feet = |enemy: &&Enemy| match &enemy.state {
            State::Up(runner) => runner.changes.is_none() && runner.kneels.is_none(),
            _ => false,
        };
        world.treading = self.known.iter().filter(on_feet).map(|e| e.doll).collect();
    }
}

/// The biggest part of the belly of each ragdoll.
fn bellies(world: &World, index: &HashMap<u32, usize>) -> HashMap<u32, u32> {
    let mut bellies: HashMap<u32, (f32, u32)> = HashMap::default();
    let is_belly = |part: &Member| part.kind == KIND && part.part == HIPS;
    for (&id, part) in world.members.iter().filter(|(_, part)| is_belly(part)) {
        let Some(&i) = index.get(&id) else { continue };
        let mass = world.bodies[i].piece.mass;
        let known = bellies.entry(part.whole).or_insert((mass, id));
        if (mass, id) > *known {
            *known = (mass, id);
        }
    }
    let ids = bellies.into_iter().map(|(doll, (_, id))| (doll, id));
    ids.collect()
}

/// Finds everything that is still joined to a belly, and what that means.
pub(crate) fn look_over(world: &World, index: &HashMap<u32, usize>, belly: u32) -> Health {
    let mut ids = vec![belly];
    let mut next = 0;
    while let Some(&id) = ids.get(next) {
        for other in world.linked_to(id) {
            if !ids.contains(&other) {
                ids.push(other);
            }
        }
        next += 1;
    }
    let held: Vec<Held> = (ids.iter())
        .filter_map(|id| Some((*index.get(id)?, *world.members.get(id)?)))
        .collect();
    let mut left = [0.0; LIMBS.len()];
    for &(i, part) in &held {
        let limb = &LIMBS[part.part];
        let volume = limb.volume() * maths::powi(part.size, 3);
        left[part.part] += world.bodies[i].piece.mass / (volume * world.bodies[i].piece.density);
    }
    let is_cut =
        |&(i, part): &Held| matches!(part.part, HEAD | SPINE2) && world.bodies[i].version > 0;
    Health {
        is_dying: [HEAD, SPINE2].iter().any(|&n| left[n] == 0.0) || held.iter().any(is_cut),
        is_lame: NEEDS.iter().any(|&n| left[n] <= LEAST),
        held,
    }
}

/// Whether it lies on something.
pub(crate) fn rests(engine: &Engine, world: &World, held: &[Held]) -> bool {
    let own: Vec<u32> = held.iter().map(|&(i, _)| world.bodies[i].id).collect();
    let narrow = &engine.rapier.narrow_phase;
    held.iter().any(|&(i, _)| {
        let body = &world.bodies[i];
        engine.collider_of(body).is_some_and(|collider| {
            narrow.contact_pairs_with(collider).any(|pair| {
                let is_first = pair.collider1 == collider;
                let other = if is_first {
                    pair.collider2
                } else {
                    pair.collider1
                };
                let other = engine
                    .rapier
                    .colliders
                    .get(other)
                    .map_or(0, |c| c.user_data);
                let is_own = other & !0xFFFF_FFFF == BODY && own.contains(&(other as u32));
                // The player isn't ground either.
                if other == 0 || is_own {
                    return false;
                }
                let sign = if is_first { -1.0 } else { 1.0 };
                (pair.manifolds().iter())
                    .any(|m| !m.points.is_empty() && m.data.normal.y * sign > LEVEL)
            })
        })
    })
}

/// The ids of what is too light to stop somebody. They kick it aside.
fn kicked(bodies: &[Body]) -> HashSet<u32> {
    let light = |b: &&Body| {
        // Ragdolls can be made heavier than that.
        let loose = !b.anchored && b.cluster == b.id;
        b.is_limb() || loose && b.piece.mass < push::LIGHT
    };
    bodies.iter().filter(light).map(|b| b.id).collect()
}

/// Asks what is in the way of a capsule. That isn't what is light, nor the player's arms.
pub(crate) fn with_obstacles<T>(
    engine: &Engine,
    bodies: &[Body],
    ask: impl FnOnce(&QueryPipeline) -> T,
) -> T {
    let kicked = kicked(bodies);
    let stops = |_, collider: &Collider| {
        let data = collider.user_data;
        data & !0xFFFF_FFFF != BODY || !kicked.contains(&(data as u32))
    };
    let not_arms = InteractionGroups::new(Group::ALL, !arms::ARMS, InteractionTestMode::And);
    let filter = QueryFilter::new().groups(not_arms).predicate(&stops);
    ask(&engine.rapier.query_pipeline_with_filter(filter))
}

fn capsule(size: f32) -> Capsule {
    Capsule::new_y(HALF_HEIGHT * size, RADIUS * size)
}

/// How fast somebody leaves the ground who jumps this high.
fn jump_speed(height: f32) -> f32 {
    (-2.0 * GRAVITY.y * height).max(0.0).sqrt()
}

/// Slower at both ends.
pub(crate) fn ease(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// Where the feet of somebody can be who gets up from `belly`: above it, or a little to the side if a wall is
/// too close.
pub(crate) fn find_room(queries: &QueryPipeline, belly: Vec3, size: f32) -> Option<Vec3> {
    const LIFTS: [f32; 2] = [MIDDLE, MIDDLE + 0.4];
    const ASIDE: [f32; 3] = [0.0, 0.25, 0.5];
    const WAYS: usize = 8;
    let shape = capsule(size);
    for (aside, lift) in ASIDE.iter().flat_map(|a| LIFTS.map(|lift| (*a, lift))) {
        for way in 0..if aside == 0.0 { 1 } else { WAYS } {
            let angle = way as f32 / WAYS as f32 * std::f32::consts::TAU;
            let step = Vec3::new(maths::sin(angle) * aside, lift, maths::cos(angle) * aside) * size;
            let at = belly + step;
            // Not on the other side of something.
            let free = queries
                .cast_ray(&Ray::new(belly, step), 1.0, true)
                .is_none();
            let place = Place::from_translation(at);
            if free && queries.intersect_shape(place, &shape).next().is_none() {
                let down = lab::ground_below(queries, &shape, at, size)?;
                return Some(at - Vec3::Y * (down + MIDDLE * size));
            }
        }
    }
    None
}

/// Where somebody faces who gets up, as an angle about y from +z: where their head or their feet point, depending on which
/// side they lie on.
pub(crate) fn gets_up_to(chest: Quat) -> f32 {
    let (front, up) = (chest * Vec3::Z, chest * Vec3::Y);
    let faces = if front.y > 0.5 { -up } else { front + up };
    maths::atan2(faces.x, faces.z)
}

impl Runner {
    /// One that starts to get up from how it lies, unless there is no room.
    fn from(engine: &Engine, world: &World, held: &[Held]) -> Option<Self> {
        let size = held.first()?.1.size;
        let (belly, rotations) = Pose::turns_of(&world.bodies, held)?;
        let at = with_obstacles(engine, &world.bodies, |q| find_room(q, belly, size))?;
        let lay = Pose::of(belly, size, rotations);
        let yaw = gets_up_to(rotations[SPINE2]);
        let mut strides = Strides::new(at, size, yaw);
        strides.in_air = 0.0;
        Some(Self::new(strides, yaw, lay))
    }

    /// One that gets up from this pose, to stand like that.
    fn new(strides: Strides, yaw: f32, lay: Pose) -> Self {
        Self {
            size: strides.size,
            strides,
            velocity: Vec3::ZERO,
            flees: false,
            yaw,
            gait: Gait::default(),
            pose: lay,
            changes: Some((lay, 0.0, RISES_FOR)),
            places: lay.places(),
            still_for: 0.0,
            ran_for: 0.0,
            shoulder: 1.0,
            stuck_for: 0.0,
            dash: None,
            kneels: None,
        }
    }

    /// Where its middle is.
    fn at(&self) -> Vec3 {
        self.strides.at + Vec3::Y * (MIDDLE * self.size)
    }

    /// Whether it is still getting up from the ground.
    fn rises(&self) -> bool {
        self.changes.is_some() && self.kneels.is_none()
    }

    /// Falls to its knees, unless it did already.
    fn kneel(&mut self) {
        if self.kneels.is_none() {
            self.kneels = Some(0.0);
            self.changes = Some((self.pose, 0.0, KNEELS_IN));
        }
    }

    /// Returns whether it still holds itself up after that.
    fn step(
        &mut self,
        around: &Around,
        world: &mut World,
        doll: u32,
        held: &[Held],
        random: &mut Random,
        dt: f32,
    ) -> bool {
        let Around { threats, rules, .. } = *around;
        let threat = closest(threats, self.at());
        let size = self.size;
        let allowed = if self.changes.is_some() {
            STUCK
        } else {
            OFF_BALANCE
        } * size;
        let off = |&(i, part): &Held| {
            let body = &world.bodies[i];
            let middle = body.position - body.rotation * part.at;
            middle.distance(self.places[part.part].0)
        };
        let is_off = |held: &Held| matches!(held.1.part, SPINE2 | HIPS) && off(held) > allowed;
        if held.iter().any(|held| off(held) > MOVED * size) {
            // Something pushed it while it stood still.
            self.still_for = 0.0;
        }
        let tumbles = (TUMBLES * size.sqrt()).max(jump_speed(rules.jump * size) * LANDS);
        if held.iter().any(is_off) || self.strides.fall < -tumbles {
            return false;
        }
        // Something may hold back its body, and its feet can't go on without that.
        let lags = held.iter().find(|(_, part)| part.part == HIPS);
        let lag = lags.map_or(Vec3::ZERO, |&(i, part)| {
            let body = &world.bodies[i];
            body.position - body.rotation * part.at - self.places[HIPS].0
        });
        let lag = lag.with_y(0.0);
        let at = self.at();
        let distance = threat.map_or(f32::INFINITY, |threat| threat.distance(at));
        // It slows down in time.
        let brakes = self.velocity.length_squared() / (2.0 * HURRY * size);
        let early = if self.flees { brakes } else { CALM };
        self.flees = self.kneels.is_none() && distance < rules.flee_distance - early;

        let sleeps = held.iter().all(|&(i, _)| world.bodies[i].asleep);
        if sleeps && !self.flees && self.kneels.is_none() && self.still_for >= STANDS_STILL {
            return true;
        }
        if !self.rises() {
            let ahead = Vec3::new(maths::sin(self.yaw), 0.0, maths::cos(self.yaw));
            let away = threat.map_or(Vec3::ZERO, |threat| (at - threat).with_y(0.0));
            let fastest = rules.run_factor * rules.walk_speed * size;
            self.try_something_else(around, &world.bodies, fastest, random, dt);
            let wish = match self.dash {
                Some((way, _)) => way * fastest,
                None if self.flees => away.normalize_or(ahead) * fastest,
                None => Vec3::ZERO,
            };
            self.velocity += (wish - self.velocity).clamp_length_max(HURRY * size * dt);
            let mut aside = lag * WAITS;
            for &(_, other, its) in around.others.iter().filter(|(other, ..)| *other != doll) {
                let gap = (at - other).with_y(0.0);
                let (out, gap) = (gap.normalize_or(ahead), gap.length());
                let both = 0.5 * (size + its);
                let room = ELBOW_ROOM * both;
                if gap < room && (at - other).y.abs() < 2.0 * MIDDLE * both {
                    aside += out * (1.0 - gap / room) * MAKES_ROOM * both;
                    // It doesn't run into them either.
                    self.velocity -= out * self.velocity.dot(out).min(0.0);
                }
            }
            with_obstacles(around.engine, &world.bodies, |queries| {
                self.glide(queries, aside, dt);
            });
        }
        // What follows sees them as if they had the usual size.
        let speed = self.strides.way().length() / size;
        if speed > 0.5 {
            let to = maths::atan2(self.velocity.x, self.velocity.z) - self.yaw;
            let to = maths::atan2(maths::sin(to), maths::cos(to));
            self.yaw += to.clamp(-TURNS * dt, TURNS * dt);
        }
        // The right leg is furthest ahead when it comes down, which is a quarter through its swing.
        self.gait.phase = (self.strides.turns()[0] + 0.25).fract();
        let share = if self.strides.is_held() {
            (speed / BRISK).min(1.0)
        } else {
            0.6
        };
        self.gait.share += (share - self.gait.share).clamp(-5.0 * dt, 5.0 * dt);
        self.look_back(threat, rules, random, dt);

        self.hold_pose(rules, dt);
        let still = speed < 0.05
            && self.gait.share < 0.01
            && self.gait.looks == 0.0
            && self.strides.stands()
            && self.changes.is_none()
            && self.kneels.is_none();
        self.still_for = if still { self.still_for + dt } else { 0.0 };
        let places = self.pose.places();
        for &(i, part) in held {
            let (from, to) = (self.places[part.part], places[part.part]);
            let body = &mut world.bodies[i];
            if self.still_for >= STANDS_STILL {
                (body.velocity, body.spin, body.asleep) = (Vec3::ZERO, Vec3::ZERO, true);
            } else {
                pull(body, part, from, to, dt);
                hold_back(around.engine, body);
            }
        }
        self.places = places;
        true
    }

    /// Works out how it holds itself now.
    fn hold_pose(&mut self, rules: &EnemyRules, dt: f32) {
        let feet = self.strides.at;
        self.pose = if let Some(time) = &mut self.kneels {
            *time += dt;
            let sway = SWAYS.map(|speed| rules.sway.min(0.25) * maths::sin(speed * *time));
            Pose::kneeling(feet, self.size, self.yaw, sway)
        } else {
            Pose::running(&self.strides, self.yaw, self.gait)
        };
        if let Some((from, time, lasts)) = &mut self.changes {
            *time += dt;
            self.pose = from.towards(&self.pose, ease(*time / *lasts));
            if *time >= *lasts {
                self.changes = None;
            }
        }
    }

    /// Turns its head and chest towards the pursuer now and then while it runs or is stuck.
    fn look_back(
        &mut self,
        threat: Option<Vec3>,
        rules: &EnemyRules,
        random: &mut Random,
        dt: f32,
    ) {
        // Also while something is in its way.
        let runs = self.flees && self.strides.is_held();
        let lasts = rules.look_for + 2.0 * TURNS_HEAD_IN;
        let starts = (rules.look_every - lasts).max(0.0);
        let looks = self.ran_for >= starts;
        if runs || looks {
            self.ran_for += dt;
        }
        if self.ran_for >= starts && !looks {
            let left = Vec3::new(maths::cos(self.yaw), 0.0, -maths::sin(self.yaw));
            let side = threat.map_or(0.0, |threat| {
                (threat - self.strides.at)
                    .with_y(0.0)
                    .normalize_or_zero()
                    .dot(left)
            });
            // If the pursuer is right behind it, either shoulder will do.
            let side = side + random.range(-0.1, 0.1);
            self.shoulder = side.signum();
        }
        let time = self.ran_for - starts;
        let left = lasts - time;
        self.gait.looks = self.shoulder * ease(time.min(left) / TURNS_HEAD_IN);
        if left <= 0.0 {
            self.ran_for = 0.0;
        }
    }

    /// Jumps or dashes off if it hasn't got away from the pursuer for a while.
    fn try_something_else(
        &mut self,
        around: &Around,
        bodies: &[Body],
        fastest: f32,
        random: &mut Random,
        dt: f32,
    ) {
        if let Some((_, left)) = &mut self.dash {
            *left -= dt;
            if *left <= 0.0 || self.kneels.is_some() {
                self.dash = None;
            }
            return;
        }
        let is_stuck =
            self.flees && self.strides.is_held() && self.velocity.length() < SLOW * fastest;
        self.stuck_for = if is_stuck {
            self.stuck_for + dt
        } else {
            // It doesn't get far when others push it about.
            (self.stuck_for - 2.0 * dt).max(0.0)
        };
        if self.stuck_for < around.rules.cornered_for {
            return;
        }
        self.stuck_for = 0.0;
        if random.range(0.0, 1.0) < around.rules.jump_chance {
            (self.strides).jump(jump_speed(around.rules.jump * self.size));
            return;
        }
        let (shape, middle) = strides::torso(self.size);
        let place = Place::from_translation(self.strides.at + Vec3::Y * middle);
        let way = with_obstacles(around.engine, bodies, |queries| {
            let mut way = Vec3::ZERO;
            for _ in 0..DASH_TRIES {
                let angle = random.range(0.0, std::f32::consts::TAU);
                way = Vec3::new(maths::sin(angle), 0.0, maths::cos(angle));
                let options = ShapeCastOptions::with_max_time_of_impact(DASH_ROOM * self.size);
                if queries.cast_shape(&place, way, &shape, options).is_none() {
                    break;
                }
            }
            way
        });
        self.dash = Some((way, around.rules.dash_for));
    }

    /// Moves it by one step, along whatever is in its way.
    fn glide(&mut self, queries: &QueryPipeline, aside: Vec3, dt: f32) {
        (self.strides).go(queries, self.velocity, aside, self.yaw, dt, &mut Vec::new());
        // What a wall took from its speed is gone.
        let left = self.velocity.length() * self.strides.kept();
        self.velocity = self.strides.way().normalize_or_zero() * left;
    }
}

/// Takes away the part of the speed of a limb with which its muscles press it into something that it is in already.
/// It may still press against its surface.
pub(crate) fn hold_back(engine: &Engine, body: &mut Body) {
    let Some(collider) = engine.collider_of(body) else {
        return;
    };
    for pair in engine.rapier.narrow_phase.contact_pairs_with(collider) {
        let Some((manifold, contact)) = pair.find_deepest_contact() else {
            continue;
        };
        if contact.dist > -IN_IT {
            continue;
        }
        let is_first = pair.collider1 == collider;
        let out = manifold.data.normal * if is_first { -1.0 } else { 1.0 };
        let into = body.velocity.dot(out).min(0.0);
        body.velocity -= out * into;
    }
}

/// How something turns from one to the other, as an axis times an angle.
pub(crate) fn turn_between(from: Quat, to: Quat) -> Vec3 {
    let way = to * from.inverse();
    let way = if way.w < 0.0 { -way } else { way };
    way.to_scaled_axis()
}

/// Pulls a part of a limb along with the place where the whole limb should be, as hard as muscles can.
pub(crate) fn pull(body: &mut Body, part: Member, from: (Vec3, Quat), to: (Vec3, Quat), dt: f32) {
    let middle = |(at, turn): (Vec3, Quat)| at + turn * part.at;
    let turn = turn_between;
    let velocity = (middle(to) - middle(from)) / dt + (middle(from) - body.position) * EAGER;
    let spin = turn(from.1, to.1) / dt + turn(body.rotation, from.1) * EAGER;
    let hurry = part.size * dt;
    let is_torso = matches!(part.part, SPINE2 | HIPS | HEAD);
    let (hard, twist) = if is_torso { TORSO } else { REST };
    body.wake();
    body.velocity += (velocity - body.velocity).clamp_length_max(hard * hurry);
    body.spin += (spin - body.spin).clamp_length_max(twist * dt);
    // It carries its own weight. The step adds this right away.
    body.velocity -= GRAVITY * dt;
}
