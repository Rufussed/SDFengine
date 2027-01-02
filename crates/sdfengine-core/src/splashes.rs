//! Balls of water: how the waterStrike's shots fly, and what becomes of them where they hit something.
//!
//! In flight, a ball is only a point that moves straight on: nothing pulls it down until it bursts. Just
//! before it touches something it slows down, so that it doesn't come apart into hundreds of drops. Then it turns into real water in a small simulation of its own, see `flip/pool.rs`. So it works
//! in any scene, with or without water. Water that gets out of that flies on as drops, until those hit something.
//! What falls into the water of the scene is handed over to that.
//!
//! What it does to fires is in `fire.rs`, which asks [`Splashes::use_up`].

use crate::{
    flip::{Pool, RATE},
    maths,
    physics::World,
    random::Random,
    scoops::fall,
    water_jets::Drop,
};
use glam::Vec3;

/// The size of the cells of a pool, as a share of the radius of the ball, and its limits in metres. In any
/// size, a ball is about as much work. Smaller cells make more and finer drops.
const CELL: f32 = 0.5;
const CELLS: std::ops::RangeInclusive<f32> = 0.1..=0.6;
/// Pools at once, at most. The one that has the least water left makes room.
const MOST_POOLS: usize = 3;
/// Drops in the air, at most.
const MOST_DROPS: usize = 500;
/// How much of their speed drops lose to the air per second.
const DRAG: f32 = 1.0;
/// A ball slows down over this distance before it hits something, as a multiple of its radius, and looks ahead in
/// steps of this share of its radius.
const BRAKES: f32 = 3.0;
const LOOKS: f32 = 0.25;
/// Balls are checked this often along their way, in metres.
const STRIDE: f32 = 0.15;
/// Whatever fell into nothing is gone below this height.
const ABYSS: f32 = -300.0;
/// How far from the middle of a ball things get soaked when it bursts, compared to its radius, and for how
/// long, in seconds. Water that hits something that hard is hardly there long enough to be noticed.
const SOAKS: f32 = 2.5;
const SOAKED_FOR: f32 = 0.25;
/// Drops that fly up where a ball falls into water, and how fast they are, as a share of its speed.
const CROWN: usize = 70;
const CROWN_SPEED: f32 = 0.3;
/// A ball that has met nothing after this long is gone, in seconds, as it never comes down.
const FLIES_FOR: f32 = 15.0;

/// The numbers of a ball of water, in metres, metres per second and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterBall {
    pub radius: f32,
    pub speed: f32,
    /// How fast it is at most when it hits something. The slower, the quieter the splash.
    pub lands: f32,
    /// How long its water stays before it dries up.
    pub lasts: f32,
}

impl Default for WaterBall {
    fn default() -> Self {
        Self {
            radius: 0.75,
            speed: 15.0,
            lands: 5.0,
            lasts: 8.0,
        }
    }
}

/// A ball in flight.
pub struct Flight {
    pub ball: WaterBall,
    pub position: Vec3,
    pub velocity: Vec3,
    /// Seconds since it was launched.
    age: f32,
    finished: bool,
}

impl Flight {
    pub fn launch(ball: WaterBall, position: Vec3, dir: Vec3) -> Self {
        Self {
            ball,
            position,
            velocity: dir * ball.speed,
            age: 0.0,
            finished: false,
        }
    }

    /// Sets its speed by how far it is from what it is about to hit.
    fn brake(&mut self, is_hit: impl Fn(Vec3) -> bool) {
        let dir = self.velocity.normalize_or_zero();
        let (full, radius) = (self.ball.speed, self.ball.radius);
        let mut looks = (0..=(BRAKES / LOOKS) as u32).map(|n| n as f32 * LOOKS);
        let clear = looks.find(|far| is_hit(self.position + dir * far * radius));
        let share = clear.map_or(1.0, |far| far / BRAKES);
        let lands = self.ball.lands.min(full);
        self.velocity = dir * (lands + (full - lands) * share);
    }

    /// Whether it has burst, or is gone.
    pub fn finished(&self) -> bool {
        self.finished
    }
}

/// Some water that falls into that of the scene: where, how fast, and how many cubic metres.
pub type Spill = (Vec3, Vec3, f32);

/// All the water in a scene that isn't part of it.
#[derive(Default)]
pub struct Splashes {
    pub pools: Vec<(u32, Pool)>,
    pub drops: Vec<Drop>,
    /// Where balls have just burst: how far that reaches, and for how many more seconds.
    soaked: Vec<(Vec3, f32, f32)>,
    /// The number of the last pool.
    last: u32,
    random: Random,
}

impl Splashes {
    pub fn is_empty(&self) -> bool {
        self.pools.is_empty() && self.drops.is_empty() && self.soaked.is_empty()
    }

    /// Moves a ball through the air until it bursts. `is_water` says where the water of the scene is. Returns what
    /// falls into that.
    pub fn advance(
        &mut self,
        world: &World,
        flight: &mut Flight,
        dt: f32,
        is_water: impl Fn(Vec3) -> bool,
    ) -> Option<Spill> {
        let radius = flight.ball.radius;
        flight.age += dt;
        let touches = |at: Vec3| {
            let mut bodies = world.bodies.iter();
            world.touches_fixed(at, radius)
                || bodies.any(|b| !b.piece.touches_ball(b.to_local(at), radius).is_empty())
        };
        flight.brake(|at| is_water(at) || touches(at));
        let strides = (flight.velocity.length() * dt / STRIDE).ceil().max(1.0);
        for _ in 0..strides as u32 {
            if flight.finished {
                return None;
            }
            let before = flight.position;
            flight.position += flight.velocity * dt / strides;
            let at = flight.position;
            if is_water(at) {
                flight.finished = true;
                self.throw_crown(at, radius, flight.velocity.length());
                let volume = std::f32::consts::PI * 4.0 / 3.0 * maths::powi(radius, 3);
                return Some((at, flight.velocity, volume));
            }
            if touches(at) {
                flight.finished = true;
                self.burst(world, &flight.ball, before, flight.velocity);
            }
            flight.finished |= at.y < ABYSS || flight.age > FLIES_FOR;
        }
        None
    }

    /// Turns a ball into real water.
    pub fn burst(&mut self, world: &World, ball: &WaterBall, at: Vec3, velocity: Vec3) {
        let radius = ball.radius;
        self.soaked.push((at, radius * SOAKS, SOAKED_FOR));
        let roomy = |pool: &Pool| pool.has_room(at, radius);
        let known = self.pools.iter().position(|(_, pool)| roomy(pool));
        let known = known.unwrap_or_else(|| {
            if self.pools.len() >= MOST_POOLS {
                let count = |n: &usize| self.pools[*n].1.flip.positions.len();
                let least = (0..self.pools.len()).min_by_key(count);
                self.pools.remove(least.unwrap_or(0));
            }
            let cell = (radius * CELL).clamp(*CELLS.start(), *CELLS.end());
            self.last += 1;
            self.pools.push((self.last, Pool::new(at, cell, world)));
            self.pools.len() - 1
        });
        let pool = &mut self.pools[known].1;
        pool.add_ball(world, (at, radius), velocity, ball.lasts);
    }

    /// Drops that fly up in a ring where a ball falls into water. They are only for show.
    fn throw_crown(&mut self, at: Vec3, radius: f32, speed: f32) {
        for _ in 0..CROWN {
            let out = self.random.in_ball();
            let flat = out.with_y(0.0).normalize_or(Vec3::X);
            let up = self.random.range(0.5, 1.2);
            self.drops.push(Drop {
                position: at + flat * radius + Vec3::Y * radius,
                velocity: (flat * self.random.range(0.2, 0.7) + Vec3::Y * up) * CROWN_SPEED * speed,
                volume: maths::powi(radius * 0.12, 3),
                age: 0.3,
            });
        }
        self.limit_drops();
    }

    fn limit_drops(&mut self) {
        let extra = self.drops.len().saturating_sub(MOST_DROPS);
        self.drops.drain(..extra);
    }

    /// Moves all of it by one step of the water, of which there are [`RATE`] per second. `changed` is where
    /// something was cut since the last one. Returns what falls into the water of the scene.
    pub fn step(
        &mut self,
        world: &mut World,
        changed: &[(Vec3, Vec3)],
        is_water: impl Fn(Vec3) -> bool,
    ) -> Vec<Spill> {
        let mut spilt = Vec::new();
        for soaked in &mut self.soaked {
            soaked.2 -= 1.0 / RATE;
        }
        self.soaked.retain(|soaked| soaked.2 > 0.0);
        self.fly(world, &is_water, &mut spilt);
        self.pools.retain_mut(|(_, pool)| {
            let is_wet = pool.step(world, changed);
            let volume = pool.particle();
            let fallen = pool.take_where(&is_water).into_iter();
            spilt.extend(fallen.map(|(at, velocity)| (at, velocity, volume)));
            let left = pool.take_left().into_iter();
            self.drops.extend(left.map(|(position, velocity)| Drop {
                position,
                velocity,
                volume,
                age: 0.3,
            }));
            is_wet
        });
        self.limit_drops();
        spilt
    }

    /// Moves the drops, and takes away those that hit something.
    fn fly(&mut self, world: &World, is_water: &impl Fn(Vec3) -> bool, spilt: &mut Vec<Spill>) {
        let dt = 1.0 / RATE;
        let ways = self.drops.iter().flat_map(|drop| {
            let end = drop.position + drop.velocity * dt;
            [drop.position, end]
        });
        let around = ways.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p), hi.max(p))
        });
        let near = world.bodies.iter().filter(|body| {
            let (lo, hi) = body.bounds();
            lo.cmple(around.1).all() && hi.cmpge(around.0).all()
        });
        let near: Vec<_> = near.map(|body| (body, body.bounds())).collect();
        self.drops.retain_mut(|drop| {
            drop.velocity *= 1.0 - DRAG * dt;
            // Two looks on the way, as fast ones could jump over something thin.
            for _ in 0..2 {
                fall(&mut drop.position, &mut drop.velocity, dt * 0.5);
                let at = drop.position;
                if is_water(at) {
                    spilt.push((at, drop.velocity, drop.volume));
                    return false;
                }
                let inside = near.iter().any(|(body, (lo, hi))| {
                    at.cmpge(*lo).all()
                        && at.cmple(*hi).all()
                        && body.piece.distance(body.to_local(at)) < 0.0
                });
                if inside || world.touches_fixed(at, 0.0) || at.y < ABYSS {
                    return false;
                }
            }
            true
        });
    }

    /// Takes away a little of the water next to a place on the surface of something, `out` of which it lies at
    /// least this `far`. Returns whether there was any.
    pub fn use_up(&mut self, at: Vec3, out: Vec3, far: f32) -> bool {
        const HITS: f32 = 0.4;
        if let Some(n) = (self.drops.iter()).position(|drop| drop.position.distance(at) < HITS) {
            self.drops.swap_remove(n);
            return true;
        }
        let is_wet = self.pools.iter_mut().any(|(_, pool)| {
            let cell = pool.flip.cell;
            let mut looks = [0.3, 0.9, 1.4].iter();
            looks.any(|cells| pool.flip.use_up(at + out * (far + cells * cell)))
        });
        is_wet || (self.soaked.iter()).any(|(centre, radius, _)| centre.distance(at) < *radius)
    }

    /// Whether a point in the world is under water.
    pub fn covers(&self, p: Vec3) -> bool {
        self.pools.iter().any(|(_, pool)| pool.flip.covers(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{piece::Piece, props::Cube};
    use glam::Quat;
    use std::time::Instant;

    const DT: f32 = 1.0 / RATE;

    fn dry(_: Vec3) -> bool {
        false
    }

    /// Shoots a ball at something, and runs the water for some seconds.
    fn shoot(world: &mut World, from: Vec3, dir: Vec3, seconds: f32) -> Splashes {
        let mut splashes = Splashes::default();
        let ball = WaterBall::default();
        let mut flight = Flight::launch(ball, from, dir);
        while !flight.finished() {
            splashes.advance(world, &mut flight, DT, dry);
        }
        run(world, &mut splashes, seconds);
        splashes
    }

    fn run(world: &mut World, splashes: &mut Splashes, seconds: f32) {
        let mut longest = 0.0f32;
        let steps = (seconds * RATE) as u32;
        let start = Instant::now();
        for _ in 0..steps {
            world.step(DT * 0.5);
            world.step(DT * 0.5);
            let changed = std::mem::take(&mut world.changed);
            let start = Instant::now();
            splashes.step(world, &changed, dry);
            longest = longest.max(start.elapsed().as_secs_f32() * 1e3);
        }
        let average = start.elapsed().as_secs_f32() * 1e3 / steps.max(1) as f32;
        println!("{average:.1} ms per step with the physics, longest {longest:.1} ms of water");
    }

    fn water(splashes: &Splashes) -> f32 {
        let pools = splashes.pools.iter();
        pools
            .map(|(_, pool)| pool.flip.positions.len() as f32 * pool.particle())
            .sum()
    }

    #[test]
    fn a_ball_bursts_on_the_ground_and_dries_up() {
        let mut world = World::default();
        let start = Instant::now();
        let mut splashes = shoot(&mut world, Vec3::Y * 10.0, Vec3::NEG_Y, 0.0);
        println!("{:.1} ms to burst", start.elapsed().as_secs_f32() * 1e3);
        // As much water as in the ball, which is 1.77 cubic metres.
        let all = water(&splashes);
        assert!((1.5..1.9).contains(&all), "{all}");
        run(&mut world, &mut splashes, 1.0);
        let pool = &splashes.pools[0].1.flip;
        let positions = pool.positions.iter().map(|&p| pool.origin + p * pool.cell);
        let far = positions
            .map(|p| p.with_y(0.0).length())
            .fold(0.0, f32::max);
        println!(
            "{far:.1} m far, {:.2} left, {} drops",
            water(&splashes),
            splashes.drops.len()
        );
        assert!(far > 1.5, "{far}");
        run(&mut world, &mut splashes, 13.0);
        assert!(splashes.is_empty(), "{}", water(&splashes));
    }

    #[test]
    fn balls_on_the_same_spot_share_a_pool_and_far_ones_are_limited() {
        let world = World::default();
        let mut splashes = Splashes::default();
        let ball = WaterBall::default();
        for _ in 0..3 {
            splashes.burst(&world, &ball, Vec3::Y, Vec3::ZERO);
        }
        assert_eq!(splashes.pools.len(), 1);
        for n in 1..8 {
            let at = Vec3::new(n as f32 * 50.0, 1.0, 0.0);
            splashes.burst(&world, &ball, at, Vec3::ZERO);
        }
        assert_eq!(splashes.pools.len(), MOST_POOLS);
    }

    #[test]
    fn it_soaks_a_wall_and_runs_down() {
        let mut world = World::default();
        world.add_tower(0.0, -6.0, Vec3::new(12.0, 20.0, 12.0), 0.0);
        let mut splashes = shoot(&mut world, Vec3::new(0.0, 8.0, 20.0), Vec3::NEG_Z, 0.0);
        // The wall is at 0, and wet where the ball hit it.
        assert!(splashes.use_up(Vec3::new(0.0, 7.0, 0.0), Vec3::Z, 0.1));
        run(&mut world, &mut splashes, 1.5);
        let pool = &splashes.pools[0].1.flip;
        let behind = |p: &&Vec3| pool.origin.z + p.z * pool.cell < -0.2;
        assert_eq!(pool.positions.iter().filter(behind).count(), 0);
    }

    #[test]
    fn it_shoves_a_crate_but_not_faster_than_it_flew() {
        let mut world = World::default();
        let id = world.add_cube(
            Vec3::new(0.0, 0.75, 0.0),
            Quat::IDENTITY,
            Cube {
                side: 1.5,
                ..Cube::default()
            },
            Vec3::ZERO,
        );
        let velocity = |world: &World| {
            let body = world.bodies.iter().find(|b| b.id == id).unwrap();
            (body.velocity, body.position)
        };
        shoot(&mut world, Vec3::new(0.0, 1.2, 6.0), Vec3::NEG_Z, 0.1);
        let (speed, _) = velocity(&world);
        println!("{speed}");
        assert!(
            speed.z < -1.0 && speed.length() < WaterBall::default().speed,
            "{speed}"
        );
    }

    #[test]
    fn it_puts_out_a_fire() {
        let mut world = World::default();
        let mut piece = Piece::with_cell(Vec3::new(3.0, 3.0, 0.5), 0.1);
        piece.set_density(0.3);
        let i = world.place(piece, Vec3::Y * 1.5, Quat::IDENTITY, false);
        world.bodies[i].flammable = 1.0;
        world.bodies[i].anchored = true;
        world.ignite(Vec3::new(0.0, 1.5, 0.25), 0.5);
        run(&mut world, &mut Splashes::default(), 3.0);
        assert!(world.is_on_fire());
        let before = world.burning_area();
        let ball = WaterBall::default();
        let mut splashes = Splashes::default();
        let velocity = Vec3::NEG_Z * ball.speed;
        splashes.burst(&world, &ball, Vec3::new(0.0, 1.5, 1.1), velocity);
        for _ in 0..10 {
            run(&mut world, &mut splashes, 0.1);
            world.douse(|at, out, cell| splashes.use_up(at, out, 0.5 * cell));
        }
        println!("{before} m² burnt, {} m² are left", world.burning_area());
        assert!(world.burning_area() < 0.1 * before);
    }

    #[test]
    fn a_ball_flies_straight_on_and_is_gone_if_it_meets_nothing() {
        let world = World::default();
        let mut splashes = Splashes::default();
        let mut flight = Flight::launch(WaterBall::default(), Vec3::Y * 2.0, Vec3::X);
        for _ in 0..(3.0 * RATE) as u32 {
            splashes.advance(&world, &mut flight, DT, dry);
        }
        let there = Vec3::new(3.0 * WaterBall::default().speed, 2.0, 0.0);
        assert!(!flight.finished() && flight.position.distance(there) < 0.1);
        for _ in 0..(FLIES_FOR * RATE) as u32 {
            splashes.advance(&world, &mut flight, DT, dry);
        }
        assert!(flight.finished() && splashes.is_empty());
    }

    #[test]
    fn it_slows_down_before_a_wall_and_makes_few_drops() {
        let mut world = World::default();
        world.add_tower(0.0, -6.0, Vec3::new(12.0, 20.0, 12.0), 0.0);
        let mut splashes = Splashes::default();
        let ball = WaterBall::default();
        let mut flight = Flight::launch(ball, Vec3::new(0.0, 5.0, 12.0), Vec3::NEG_Z);
        splashes.advance(&world, &mut flight, DT, dry);
        assert_eq!(flight.velocity.length(), ball.speed);
        while !flight.finished() {
            splashes.advance(&world, &mut flight, DT, dry);
        }
        assert!(flight.velocity.length() < 1.3 * ball.lands);
        let mut most = 0;
        for _ in 0..(2.0 * RATE) as u32 {
            splashes.step(&mut world, &[], dry);
            let pools = splashes.pools.iter();
            let loose: usize = pools.map(|(_, pool)| pool.flip.loose().count()).sum();
            most = most.max(loose + splashes.drops.len());
        }
        println!("{most} drops at most");
        assert!(most < 150, "{most}");
    }

    #[test]
    fn it_falls_into_other_water() {
        let world = World::default();
        let mut splashes = Splashes::default();
        let mut flight = Flight::launch(WaterBall::default(), Vec3::Y * 9.0, Vec3::NEG_Y);
        let is_water = |p: Vec3| p.y < 4.0;
        let spill = (0..100).find_map(|_| splashes.advance(&world, &mut flight, DT, is_water));
        let (at, _, volume) = spill.unwrap();
        assert!(at.y > 3.5 && (1.7..1.8).contains(&volume));
        assert!(splashes.pools.is_empty() && !splashes.drops.is_empty());
    }
}
