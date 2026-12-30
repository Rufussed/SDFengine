//! Ragdolls that come to life. A moment after one hit the ground it gets up, runs away from the player until it
//! is far enough off, and stands there. Whatever is in its way stops it, so it can be cornered.
//!
//! Its limbs stay ordinary bodies all the time, so it can be cut, shot and pushed like before. While it is up, an
//! invisible capsule moves about like the one of the player, `pose.rs` says how the limbs are held around that,
//! and each limb is pulled to its place with a limited strength. A blow that is too much for that knocks it over,
//! and then it starts again from the ground. One that lost its head, a leg or its lower half stays down.

use super::{BODY, Engine, Pose as Place, arms, lab, pose::Pose, push};
use crate::{
    collections::{HashMap, HashSet},
    physics::{Body, GRAVITY, World},
    props::{BELLY, CHEST, HEAD, LIMBS, LimbPart, SHINS, THIGHS},
};
use glam::{Quat, Vec3};
use rapier3d::prelude::*;

/// What can be changed about them during play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnemyRules {
    /// They run until they are this far from the player, in metres.
    pub flee_distance: f32,
    /// How fast, as a multiple of the player's walking speed, and what that is, in metres a second.
    pub run_factor: f32,
    pub walk_speed: f32,
    /// How long they lie on the ground, in seconds.
    pub lie_for: f32,
}

impl Default for EnemyRules {
    fn default() -> Self {
        Self {
            flee_distance: 30.0,
            run_factor: 1.5,
            walk_speed: lab::WALK_SPEED,
            lie_for: 3.0,
        }
    }
}

/// The capsule that moves about, in metres. Its height is that of the ragdoll.
const RADIUS: f32 = 0.3;
const HALF_HEIGHT: f32 = 0.7;
const MIDDLE: f32 = RADIUS + HALF_HEIGHT;
/// How long it takes to get up, in seconds.
const RISES_FOR: f32 = 0.8;
/// How long it waits if there was no room for that.
const TRIES_AGAIN: f32 = 0.5;
/// One that is in the air for this long hits the ground anew after that. In seconds.
const FLIES: f32 = 0.5;
/// How quickly it gets faster, in metres per second squared, and turns around, in radians per second.
const HURRY: f32 = 25.0;
const TURNS: f32 = 9.0;
/// Once it stopped, the player has to come this much closer before it runs again, in metres.
const CALM: f32 = 2.0;
/// How many metres two steps cover, and the speed from which the limbs swing all the way, in metres a second.
const STRIDE: f32 = 4.4;
const BRISK: f32 = 8.0;
/// One that falls faster than this loses its footing, in metres a second. That is after about 2 m.
const TUMBLES: f32 = 6.5;
/// They keep this far from each other, in metres, and move apart this fast, in metres a second.
const ELBOW_ROOM: f32 = 0.9;
const MAKES_ROOM: f32 = 3.0;
/// For each metre that its body lags behind, the capsule goes back this fast, in metres a second.
const WAITS: f32 = 10.0;
/// One whose chest or belly is this far from where it should be was knocked over, in metres. While it gets up,
/// it may still be stuck somewhere.
const OFF_BALANCE: f32 = 0.35;
const STUCK: f32 = 0.9;
/// How quickly a limb goes back to its place: this much of the way in a second.
const EAGER: f32 = 20.0;
/// The most that the muscles can change in a second, for the speed and the spin of the torso, and of the rest.
const TORSO: (f32, f32) = (90.0, 300.0);
const REST: (f32, f32) = (300.0, 2000.0);
/// It takes this long to stand still, in seconds. Its limbs sleep after that, until something happens.
const STANDS_STILL: f32 = 1.0;
/// It needs its head, torso and legs, and at least this share of each.
const NEEDS: [usize; 7] = [CHEST, BELLY, HEAD, THIGHS[0], THIGHS[1], SHINS[0], SHINS[1]];
const LEAST: f32 = 0.5;
/// Only something as level as this is ground, as the height of its normal.
const LEVEL: f32 = 0.5;

/// All ragdolls, and what each of them is up to.
#[derive(Default)]
pub struct Enemies {
    /// In the order of their numbers, see [`LimbPart`].
    known: Vec<Enemy>,
}

struct Enemy {
    doll: u32,
    state: State,
}

enum State {
    /// The seconds since it hit the ground, if it did, and since it touched it last.
    Limp {
        lay_for: Option<f32>,
        in_air: f32,
    },
    Up(Box<Runner>),
    Dead,
}

impl State {
    const LIMP: Self = Self::Limp {
        lay_for: None,
        in_air: 0.0,
    };
}

/// One that is on its feet, or gets there.
struct Runner {
    /// The middle of its capsule.
    at: Vec3,
    velocity: Vec3,
    fall: f32,
    grounded: bool,
    flees: bool,
    yaw: f32,
    phase: f32,
    share: f32,
    /// How it lay, and for how many seconds it has been getting up.
    rises: Option<(Pose, f32)>,
    /// Where its limbs should be by now.
    places: [(Vec3, Quat); LIMBS.len()],
    still_for: f32,
}

/// A bit of a limb that is still joined to the belly: its place in the list of bodies, and what it is.
type Held = (usize, LimbPart);

/// How many there are of each kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Count {
    pub lying: usize,
    pub up: usize,
    pub dead: usize,
}

impl Enemies {
    pub fn count(&self) -> Count {
        let mut count = Count::default();
        for enemy in &self.known {
            *match enemy.state {
                State::Limp { .. } => &mut count.lying,
                State::Up(_) => &mut count.up,
                State::Dead => &mut count.dead,
            } += 1;
        }
        count
    }

    /// Moves them all by one step, before the physics. They run away from `threat`. Only with Rapier.
    pub fn step(&mut self, world: &mut World, threat: Option<Vec3>, rules: &EnemyRules, dt: f32) {
        if world.limbs.is_empty() && self.known.is_empty() {
            return;
        }
        let Some(engine) = world.engine.take() else {
            return;
        };
        let dolls: HashSet<u32> = world.limbs.values().map(|part| part.doll).collect();
        self.known.retain(|enemy| dolls.contains(&enemy.doll));
        for &doll in &dolls {
            if let Err(at) = self.known.binary_search_by_key(&doll, |e| e.doll) {
                let state = State::LIMP;
                self.known.insert(at, Enemy { doll, state });
            }
        }
        let index: HashMap<u32, usize> =
            (world.bodies.iter().enumerate().map(|(i, b)| (b.id, i))).collect();
        let bellies = bellies(world, &index);
        let others: Vec<(u32, Vec3)> = (self.known.iter())
            .filter_map(|enemy| match &enemy.state {
                State::Up(runner) => Some((enemy.doll, runner.at)),
                _ => None,
            })
            .collect();
        for enemy in &mut self.known {
            if matches!(enemy.state, State::Dead) {
                continue;
            }
            let belly = bellies.get(&enemy.doll).copied();
            let Some(held) = belly.and_then(|belly| whole(world, &index, belly)) else {
                enemy.state = State::Dead;
                continue;
            };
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
                    let near = others.iter().filter(|(doll, _)| *doll != enemy.doll);
                    let near = near.map(|&(_, at)| at);
                    let stays = runner.step(&engine, world, &held, threat, near, rules, dt);
                    (!stays).then_some(State::LIMP)
                }
                State::Dead => None,
            };
            if let Some(next) = next {
                enemy.state = next;
            }
        }
        world.engine = Some(engine);
    }
}

/// The biggest part of the belly of each ragdoll.
fn bellies(world: &World, index: &HashMap<u32, usize>) -> HashMap<u32, u32> {
    let mut bellies: HashMap<u32, (f32, u32)> = HashMap::default();
    for (&id, part) in world.limbs.iter().filter(|(_, part)| part.limb == BELLY) {
        let Some(&i) = index.get(&id) else { continue };
        let mass = world.bodies[i].piece.mass;
        let known = bellies.entry(part.doll).or_insert((mass, id));
        if (mass, id) > *known {
            *known = (mass, id);
        }
    }
    let ids = bellies.into_iter().map(|(doll, (_, id))| (doll, id));
    ids.collect()
}

/// Everything that is still joined to a belly, unless too much is missing to get up.
fn whole(world: &World, index: &HashMap<u32, usize>, belly: u32) -> Option<Vec<Held>> {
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
        .filter_map(|id| Some((*index.get(id)?, *world.limbs.get(id)?)))
        .collect();
    let mut left = [0.0; LIMBS.len()];
    for &(i, part) in &held {
        let limb = &LIMBS[part.limb];
        let area = std::f32::consts::PI * limb.radius * limb.radius;
        let volume = area * (2.0 * limb.half + limb.radius * 4.0 / 3.0);
        left[part.limb] += world.bodies[i].piece.mass / (volume * world.bodies[i].piece.density);
    }
    NEEDS.iter().all(|&n| left[n] > LEAST).then_some(held)
}

/// Whether it lies on something.
fn rests(engine: &Engine, world: &World, held: &[Held]) -> bool {
    let own: Vec<u32> = held.iter().map(|&(i, _)| world.bodies[i].id).collect();
    let narrow = &engine.rapier.narrow_phase;
    held.iter().any(|&(i, _)| {
        let body = &world.bodies[i];
        let group = engine.groups.get(&body.cluster);
        let member = group.and_then(|g| g.members.iter().find(|m| m.id == body.id));
        member.is_some_and(|member| {
            narrow.contact_pairs_with(member.collider).any(|pair| {
                let is_first = pair.collider1 == member.collider;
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
fn with_obstacles<T>(engine: &Engine, bodies: &[Body], ask: impl FnOnce(&QueryPipeline) -> T) -> T {
    let kicked = kicked(bodies);
    let stops = |_, collider: &Collider| {
        let data = collider.user_data;
        data & !0xFFFF_FFFF != BODY || !kicked.contains(&(data as u32))
    };
    let not_arms = InteractionGroups::new(Group::ALL, !arms::ARMS, InteractionTestMode::And);
    let filter = QueryFilter::new().groups(not_arms).predicate(&stops);
    ask(&engine.rapier.query_pipeline_with_filter(filter))
}

/// Where the middle of somebody can be who gets up from `belly`: above it, or a little to the side if a wall is
/// too close.
fn find_room(queries: &QueryPipeline, belly: Vec3) -> Option<Vec3> {
    const LIFTS: [f32; 2] = [MIDDLE, MIDDLE + 0.4];
    const ASIDE: [f32; 3] = [0.0, 0.25, 0.5];
    const WAYS: usize = 8;
    let shape = Capsule::new_y(HALF_HEIGHT, RADIUS);
    for (aside, lift) in ASIDE.iter().flat_map(|a| LIFTS.map(|lift| (*a, lift))) {
        for way in 0..if aside == 0.0 { 1 } else { WAYS } {
            let angle = way as f32 / WAYS as f32 * std::f32::consts::TAU;
            let step = Vec3::new(angle.sin() * aside, lift, angle.cos() * aside);
            let at = belly + step;
            // Not on the other side of something.
            let free = queries
                .cast_ray(&Ray::new(belly, step), 1.0, true)
                .is_none();
            let place = Place::from_translation(at);
            if free && queries.intersect_shape(place, &shape).next().is_none() {
                let down = lab::ground_below(queries, &shape, at, 1.0)?;
                return Some(at - Vec3::Y * (down - lab::GAP).max(0.0));
            }
        }
    }
    None
}

impl Runner {
    /// One that starts to get up from how it lies, unless there is no room.
    fn from(engine: &Engine, world: &World, held: &[Held]) -> Option<Self> {
        let mut rotations = [None; LIMBS.len()];
        let mut belly = Vec3::ZERO;
        for &(i, part) in held {
            let body = &world.bodies[i];
            rotations[part.limb] = Some(body.rotation);
            if part.limb == BELLY {
                belly = body.position - body.rotation * part.shift;
            }
        }
        let at = with_obstacles(engine, &world.bodies, |q| find_room(q, belly))?;
        // Limbs that are gone don't matter, but need some direction.
        let chest = rotations[CHEST]?;
        let lay = Pose::of(belly, rotations.map(|r| r.unwrap_or(chest)));
        // It gets up facing where its head or its feet point, depending on which side it lies on.
        let front = chest * Vec3::Z;
        let up = chest * Vec3::Y;
        let faces = if front.y > 0.5 { -up } else { front + up };
        Some(Self {
            at,
            velocity: Vec3::ZERO,
            fall: 0.0,
            grounded: true,
            flees: false,
            yaw: faces.x.atan2(faces.z),
            phase: 0.0,
            share: 0.0,
            places: lay.places(),
            rises: Some((lay, 0.0)),
            still_for: 0.0,
        })
    }

    /// Returns whether it is still on its feet after that.
    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        engine: &Engine,
        world: &mut World,
        held: &[Held],
        threat: Option<Vec3>,
        others: impl Iterator<Item = Vec3>,
        rules: &EnemyRules,
        dt: f32,
    ) -> bool {
        let allowed = if self.rises.is_some() {
            STUCK
        } else {
            OFF_BALANCE
        };
        let is_off = |&(i, part): &Held| {
            let body = &world.bodies[i];
            let middle = body.position - body.rotation * part.shift;
            matches!(part.limb, CHEST | BELLY)
                && middle.distance(self.places[part.limb].0) > allowed
        };
        if held.iter().any(is_off) || self.fall < -TUMBLES {
            return false;
        }
        // Something may hold back its body, and the capsule can't go on without that.
        let lags = held.iter().find(|(_, part)| part.limb == BELLY);
        let lag = lags.map_or(Vec3::ZERO, |&(i, part)| {
            let body = &world.bodies[i];
            body.position - body.rotation * part.shift - self.places[BELLY].0
        });
        let lag = lag.with_y(0.0);
        let distance = threat.map_or(f32::INFINITY, |threat| threat.distance(self.at));
        // It slows down in time.
        let brakes = self.velocity.length_squared() / (2.0 * HURRY);
        let early = if self.flees { brakes } else { CALM };
        self.flees = distance < rules.flee_distance - early;

        let sleeps = held.iter().all(|&(i, _)| world.bodies[i].asleep);
        if sleeps && !self.flees && self.still_for >= STANDS_STILL {
            return true;
        }
        if let Some((_, time)) = &mut self.rises {
            *time += dt;
        } else {
            let away = threat.map_or(Vec3::ZERO, |threat| (self.at - threat).with_y(0.0));
            let ahead = Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos());
            let wish = if self.flees {
                away.normalize_or(ahead) * rules.run_factor * rules.walk_speed
            } else {
                Vec3::ZERO
            };
            self.velocity += (wish - self.velocity).clamp_length_max(HURRY * dt);
            let mut aside = lag * WAITS;
            for other in others {
                let gap = (self.at - other).with_y(0.0);
                let (out, gap) = (gap.normalize_or(ahead), gap.length());
                if gap < ELBOW_ROOM && (self.at - other).y.abs() < 2.0 * MIDDLE {
                    aside += out * (1.0 - gap / ELBOW_ROOM) * MAKES_ROOM;
                    // It doesn't run into them either.
                    self.velocity -= out * self.velocity.dot(out).min(0.0);
                }
            }
            with_obstacles(engine, &world.bodies, |queries| {
                self.glide(queries, aside, dt);
            });
        }
        let speed = self.velocity.length();
        if speed > 0.5 {
            let to = self.velocity.x.atan2(self.velocity.z) - self.yaw;
            let to = to.sin().atan2(to.cos());
            self.yaw += to.clamp(-TURNS * dt, TURNS * dt);
        }
        self.phase = (self.phase + speed * dt / STRIDE).fract();
        let share = if self.grounded {
            (speed / BRISK).min(1.0)
        } else {
            0.6
        };
        self.share += (share - self.share).clamp(-5.0 * dt, 5.0 * dt);

        let feet = self.at - Vec3::Y * (MIDDLE + lab::GAP);
        let mut pose = Pose::running(feet, self.yaw, self.phase, self.share);
        if let Some((lay, time)) = &self.rises {
            let share = (time / RISES_FOR).min(1.0);
            pose = lay.towards(&pose, share * share * (3.0 - 2.0 * share));
            if share == 1.0 {
                self.rises = None;
            }
        }
        let still = speed < 0.05 && self.share < 0.01 && self.grounded && self.rises.is_none();
        self.still_for = if still { self.still_for + dt } else { 0.0 };
        let places = pose.places();
        for &(i, part) in held {
            let (from, to) = (self.places[part.limb], places[part.limb]);
            let body = &mut world.bodies[i];
            if self.still_for >= STANDS_STILL {
                (body.velocity, body.spin, body.asleep) = (Vec3::ZERO, Vec3::ZERO, true);
            } else {
                pull(body, part, from, to, dt);
            }
        }
        self.places = places;
        true
    }

    /// Moves the capsule by one step, along whatever is in its way.
    fn glide(&mut self, queries: &QueryPipeline, aside: Vec3, dt: f32) {
        self.fall = if self.grounded {
            -0.5
        } else {
            self.fall + GRAVITY.y * dt
        };
        let shape = Capsule::new_y(HALF_HEIGHT, RADIUS);
        let place = Place::from_translation(self.at);
        let wish = (self.velocity + aside + Vec3::Y * self.fall) * dt;
        let moved = lab::controller().move_shape(dt, queries, &shape, &place, wish, |_| {});
        let mut to = self.at + moved.translation;
        let reach = if self.grounded {
            lab::STEP_DOWN
        } else {
            2.0 * lab::GAP
        };
        let below = lab::ground_below(queries, &shape, to, reach);
        if let Some(gap) = below {
            to.y -= (gap - lab::GAP).max(0.0);
        }
        self.grounded = below.is_some();
        // What a wall took from its speed is gone.
        let gone = ((to - self.at) / dt).with_y(0.0) - aside;
        self.velocity = gone.clamp_length_max(self.velocity.length());
        self.at = to;
    }
}

/// Pulls a part of a limb along with the place where the whole limb should be, as hard as muscles can.
fn pull(body: &mut Body, part: LimbPart, from: (Vec3, Quat), to: (Vec3, Quat), dt: f32) {
    let middle = |(at, turn): (Vec3, Quat)| at + turn * part.shift;
    let turn = |from: Quat, to: Quat| {
        let way = to * from.inverse();
        let way = if way.w < 0.0 { -way } else { way };
        way.to_scaled_axis()
    };
    let velocity = (middle(to) - middle(from)) / dt + (middle(from) - body.position) * EAGER;
    let spin = turn(from.1, to.1) / dt + turn(body.rotation, from.1) * EAGER;
    let is_torso = matches!(part.limb, CHEST | BELLY | HEAD);
    let (hard, twist) = if is_torso { TORSO } else { REST };
    body.wake();
    body.velocity += (velocity - body.velocity).clamp_length_max(hard * dt);
    body.spin += (spin - body.spin).clamp_length_max(twist * dt);
    // It carries its own weight. The step adds this right away.
    body.velocity -= GRAVITY * dt;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        piece::Piece,
        props::DOLL,
        saber::{Blade, Slash},
    };

    const DT: f32 = 1.0 / 60.0;
    const PLAYER: Option<Vec3> = Some(Vec3::new(0.0, 1.0, 10.0));

    struct Scene {
        world: World,
        enemies: Enemies,
        rules: EnemyRules,
    }

    impl Scene {
        /// A ragdoll that is thrown into the middle, 10 m in front of the player.
        fn new(turn: Quat) -> Self {
            let mut world = World::default();
            world.use_rapier();
            world.add_doll(Vec3::Y * 1.5, turn, DOLL, Vec3::new(1.0, 0.0, -2.0));
            let (enemies, rules) = (Enemies::default(), EnemyRules::default());
            Self {
                world,
                enemies,
                rules,
            }
        }

        fn wall(&mut self, at: Vec3, size: Vec3) {
            (self.world).place(Piece::cuboid(size), at, Quat::IDENTITY, true);
        }

        fn run(&mut self, threat: Option<Vec3>, seconds: f32) {
            for _ in 0..(seconds / DT).round() as usize {
                (self.enemies).step(&mut self.world, threat, &self.rules, DT);
                self.world.step(DT);
            }
        }

        fn up(&self) -> usize {
            self.enemies.count().up
        }

        fn limb(&self, limb: usize) -> &Body {
            let is_it = |b: &&Body| self.world.limbs.get(&b.id).is_some_and(|p| p.limb == limb);
            self.world.bodies.iter().find(is_it).unwrap()
        }

        /// Whether the head is above the belly and that above the ground, as in somebody who stands.
        fn stands(&self) -> bool {
            let (head, belly) = (self.limb(HEAD).position, self.limb(BELLY).position);
            head.y - belly.y > 0.6 && (0.85..1.3).contains(&belly.y)
        }
    }

    #[test]
    fn it_gets_up_and_runs_until_it_is_far_enough_away() {
        for turn in [
            Quat::IDENTITY,
            Quat::from_rotation_x(1.4),
            Quat::from_rotation_x(-1.4),
            Quat::from_rotation_z(1.5),
        ] {
            let mut scene = Scene::new(turn);
            // It needs about half a second to fall.
            scene.run(PLAYER, 3.0);
            assert_eq!(scene.up(), 0);
            scene.run(PLAYER, 1.8);
            assert_eq!(scene.up(), 1, "gets up");
            assert!(scene.stands(), "{:?}", scene.limb(HEAD).position);
            let from = scene.limb(CHEST).position;
            let mut fastest = 0.0_f32;
            for _ in 0..180 {
                scene.run(PLAYER, DT);
                assert_eq!(scene.up(), 1, "stays up");
                let (head, belly) = (scene.limb(HEAD).position, scene.limb(BELLY).position);
                assert!(scene.stands(), "{head} {belly}");
                fastest = fastest.max(scene.limb(BELLY).velocity.with_y(0.0).length());
            }
            let wanted = 1.5 * lab::WALK_SPEED;
            assert!((fastest - wanted).abs() < 1.0, "{fastest} m/s");
            scene.run(PLAYER, 2.0);
            let at = scene.limb(CHEST).position;
            let distance = at.distance(PLAYER.unwrap());
            assert!((29.0..31.0).contains(&distance), "{distance} m away");
            // Straight away from the player.
            let way = (from - PLAYER.unwrap()).with_y(0.0).normalize();
            assert!(way.dot((at - from).with_y(0.0).normalize()) > 0.99);
            assert!(scene.stands());
            assert!(scene.world.bodies.iter().all(|b| b.asleep), "stands still");
            // Until the player follows.
            scene.run(Some(at + Vec3::Z * 15.0), 3.0);
            assert!(scene.limb(CHEST).position.distance(at) > 10.0);
        }
    }

    #[test]
    fn it_can_be_cornered() {
        let mut scene = Scene::new(Quat::IDENTITY);
        // A room that is open towards the player.
        scene.wall(Vec3::new(0.0, 2.0, -8.0), Vec3::new(16.0, 4.0, 2.0));
        scene.wall(Vec3::new(-7.0, 2.0, 0.0), Vec3::new(2.0, 4.0, 14.0));
        scene.wall(Vec3::new(7.0, 2.0, 0.0), Vec3::new(2.0, 4.0, 14.0));
        for _ in 0..600 {
            scene.run(PLAYER, DT);
            for body in scene.world.bodies.iter().filter(|b| b.is_limb()) {
                let at = body.position;
                assert!(at.x.abs() < 6.0 && at.z > -7.0, "in a wall at {at}");
            }
        }
        assert_eq!(scene.up(), 1);
        assert!(scene.stands());
        assert!(scene.limb(BELLY).position.z < -6.0);
    }

    #[test]
    fn it_runs_without_an_arm_but_not_without_a_leg_or_its_head() {
        for (limb, dies) in [
            (crate::props::LOWER_ARMS[0], false),
            (SHINS[0], true),
            (HEAD, true),
            (BELLY, true),
        ] {
            let mut scene = Scene::new(Quat::IDENTITY);
            scene.run(None, 5.5);
            assert!(scene.up() == 1 && scene.stands());
            // Through the middle of that limb, at a right angle to it.
            let body = scene.limb(limb);
            let (at, along) = (body.position, body.rotation * Vec3::Y);
            // Away from the middle, so that nothing else is cut with an arm.
            let out = at - scene.limb(CHEST).position;
            let out = out.with_y(0.0).reject_from(along);
            let is_arm = limb == crate::props::LOWER_ARMS[0];
            let (side, from) = if is_arm {
                (out.normalize(), 0.1)
            } else {
                (along.any_orthonormal_vector(), 1.0)
            };
            let way = along.cross(side);
            let blade = |n: f32| Blade {
                hilt: at + way * n * 0.02 - side * from,
                dir: side,
                length: 2.0,
                thickness: 0.1,
                in_limbs: 0.05,
            };
            for n in -20..20 {
                let (from, to) = (blade(n as f32), blade(n as f32 + 1.0));
                scene.world.slash(&Slash { from, to });
            }
            scene.run(PLAYER, 6.0);
            assert_eq!(scene.enemies.count().dead, usize::from(dies), "limb {limb}");
            if !dies {
                assert!(scene.stands());
                assert!(scene.limb(CHEST).position.distance(PLAYER.unwrap()) > 25.0);
            }
        }
    }

    #[test]
    fn a_heavy_blow_knocks_it_over_and_it_gets_up_again() {
        let mut scene = Scene::new(Quat::IDENTITY);
        scene.run(None, 5.5);
        assert!(scene.up() == 1 && scene.stands());
        let at = scene.limb(CHEST).position;
        let from = at + Vec3::new(0.0, 0.3, 4.0);
        (scene.world).add_crate(from, Quat::IDENTITY, Vec3::ONE, Vec3::NEG_Z * 30.0);
        scene.run(None, 1.0);
        assert_eq!(scene.up(), 0);
        scene.run(None, 9.0);
        assert!(scene.up() == 1 && scene.stands());
    }

    #[test]
    fn it_stays_down_under_something_heavy_and_falls_off_an_edge() {
        let mut scene = Scene::new(Quat::IDENTITY);
        scene.run(None, 2.0);
        let at = scene.limb(BELLY).position.with_y(0.0);
        // A low roof on two walls.
        scene.wall(at + Vec3::new(-3.0, 0.5, 0.0), Vec3::new(1.0, 1.0, 8.0));
        scene.wall(at + Vec3::new(3.0, 0.5, 0.0), Vec3::new(1.0, 1.0, 8.0));
        scene.wall(at + Vec3::new(0.0, 1.5, 0.0), Vec3::new(8.0, 1.0, 8.0));
        scene.run(PLAYER, 5.0);
        assert_eq!(scene.up(), 0);

        let mut scene = Scene::new(Quat::IDENTITY);
        scene.wall(Vec3::new(0.0, 5.0, 0.0), Vec3::new(8.0, 10.0, 8.0));
        for body in scene.world.bodies.iter_mut().filter(|b| b.is_limb()) {
            body.position.y += 10.0;
        }
        scene.run(PLAYER.map(|at| at + Vec3::Y * 10.0), 5.5);
        let fell = |scene: &Scene| scene.limb(BELLY).position.y < 9.0 && scene.up() == 0;
        let mut waited = 0;
        while !fell(&scene) {
            scene.run(PLAYER.map(|at| at + Vec3::Y * 10.0), DT);
            waited += 1;
            assert!(waited < 180, "falls off and tumbles");
        }
        scene.run(PLAYER, 7.0);
        assert!(scene.up() == 1 && scene.stands());
    }

    #[test]
    fn a_crowd_in_a_corner_stays_on_its_feet() {
        let mut scene = Scene::new(Quat::IDENTITY);
        for n in 1..6 {
            let at = Vec3::new(n as f32 * 1.8 - 5.0, 0.5, 0.5 * n as f32);
            (scene.world).add_doll(at, Quat::from_rotation_y(n as f32), DOLL, Vec3::ZERO);
        }
        scene.wall(Vec3::new(0.0, 2.0, -8.0), Vec3::new(16.0, 4.0, 2.0));
        scene.wall(Vec3::new(-7.0, 2.0, 0.0), Vec3::new(2.0, 4.0, 14.0));
        let player = Some(Vec3::new(8.0, 1.0, 8.0));
        scene.run(player, 9.0);
        let mut fallen = 0;
        for _ in 0..300 {
            scene.run(player, DT);
            fallen += 6 - scene.up();
        }
        assert!(fallen < 300, "{fallen} of 1800");
    }
}
