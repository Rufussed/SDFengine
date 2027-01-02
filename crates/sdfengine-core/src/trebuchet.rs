//! Trebuchet stones: heavy balls that fly in an arc and hand their momentum to what they hit.
//!
//! While it flies, a stone is only a point with a speed. When it touches something it becomes a body like
//! any other, except that it is always a perfect ball that nothing can carve. It bounces a little, rolls
//! and piles up. What it does to a wall of blocks is in `masonry.rs`, and to anything else in `impact.rs`.
//! Drawing and firing them is up to the game.

use crate::{
    balls::{Ball, lob_speed},
    masonry::Strike,
    physics::{BOUNCE, Body, FRICTION, World},
    scoops,
    touch::Touch,
};
use glam::{Quat, Vec3};

pub const RADIUS: f32 = 1.0;
/// Twice that of concrete and the blocks of a wall. It decides how hard stones hit, but not how
/// they fly.
const DENSITY: f32 = 2.0;
/// Flying stones are checked this often along their way, in metres.
const STRIDE: f32 = 0.15;
/// When there are more stones than this, the oldest one disappears, to keep phones fast.
const MAX_STONES: usize = 40;
/// Stones that fell into nothing are gone below this height.
const ABYSS: f32 = -300.0;
/// The tower number of all stones, which decides their colour.
pub const TOWER: u32 = scoops::TOWER - 1;

/// The usual stone. It flies along the same arc as a scoop of the icecreamLobber.
pub fn usual() -> Ball {
    Ball {
        radius: RADIUS,
        density: DENSITY,
        speed: lob_speed(),
    }
}

/// What is special about a stone besides its size, weight and speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Make {
    /// How many times as big as usual the cracks are that it makes: to the side, up, and into what it hits.
    pub cracks: Vec3,
    /// The share of its speed with which it bounces back.
    pub bounce: f32,
    /// How well it grips what it rolls on. Most things have 0.6.
    pub friction: f32,
}

impl Default for Make {
    fn default() -> Self {
        Self {
            cracks: Vec3::ONE,
            bounce: BOUNCE,
            friction: FRICTION,
        }
    }
}

/// A stone in flight.
pub struct Stone {
    pub ball: Ball,
    pub make: Make,
    pub position: Vec3,
    pub velocity: Vec3,
    finished: bool,
}

impl Stone {
    /// The usual one.
    pub fn lob(position: Vec3, dir: Vec3) -> Self {
        Self::launch(usual(), Make::default(), position, dir)
    }

    pub fn launch(ball: Ball, make: Make, position: Vec3, dir: Vec3) -> Self {
        Self {
            ball,
            make,
            position,
            velocity: dir * ball.speed,
            finished: false,
        }
    }

    /// Whether it has hit something, or is gone.
    pub fn finished(&self) -> bool {
        self.finished
    }
}

impl Body {
    pub fn is_stone(&self) -> bool {
        self.tower == TOWER
    }
}

impl World {
    /// Moves a stone through the air. Where it hits something, it becomes a body.
    pub fn advance_stone(&mut self, stone: &mut Stone, dt: f32) {
        let strides = (stone.velocity.length() * dt / STRIDE).ceil().max(1.0);
        let dt = dt / strides;
        let radius = stone.ball.radius;
        for _ in 0..strides as u32 {
            if stone.finished {
                return;
            }
            let before = stone.position;
            scoops::fall(&mut stone.position, &mut stone.velocity, dt);
            let at = stone.position;
            let hit = (self.bodies.iter())
                .filter_map(|b| {
                    let nearest = b.piece.touches_ball(b.to_local(at), radius);
                    nearest.first().map(|&touch| (b, touch))
                })
                .min_by(|(_, a), (_, b)| a.distance.total_cmp(&b.distance));
            if let Some((body, Touch { distance, normal })) = hit {
                let away = body.rotation * normal;
                stone.finished = true;
                self.land(
                    (stone.ball, stone.make),
                    before,
                    stone.velocity,
                    Some((body.id, at - away * distance, -away)),
                );
            } else if self.touches_fixed(at, radius)
                || self.touches_elastic(at, radius)
                || self.touches_string(at, radius)
            {
                stone.finished = true;
                self.land((stone.ball, stone.make), before, stone.velocity, None);
            }
            stone.finished |= stone.position.y < ABYSS;
        }
    }

    /// Turns a stone into a body, after it has broken what it hit. That comes with its id, where it was
    /// hit, and the way straight into it.
    fn land(
        &mut self,
        (ball, make): (Ball, Make),
        position: Vec3,
        mut velocity: Vec3,
        hit: Option<(u32, Vec3, Vec3)>,
    ) {
        // Its grid only serves to work out its mass.
        let piece = ball.piece();
        if let Some((id, point, inwards)) = hit {
            let (dir, speed) = (velocity.normalize_or(Vec3::NEG_Y), velocity.length());
            let mass = piece.mass;
            let strike = Strike {
                point,
                dir,
                mass,
                speed,
                radius: ball.radius,
                cracks: Some(make.cracks),
            };
            let is_laid = self.bodies.iter().any(|b| b.id == id && b.is_laid());
            let passed = if is_laid {
                self.strike(&strike)
            } else {
                self.impact(id, &strike, inwards)
            };
            velocity -= dir * passed / mass;
        }
        let stones = || self.bodies.iter().filter(|b| b.is_stone());
        if stones().count() >= MAX_STONES
            && let Some(oldest) = stones().map(|b| b.id).min()
        {
            self.remove(oldest);
        }
        let i = self.place(piece, position, Quat::IDENTITY, false);
        self.bodies[i].tower = TOWER;
        self.bodies[i].radius = ball.radius;
        self.bodies[i].stone = Some(make);
        self.bodies[i].surface_friction = Some(make.friction);
        self.bodies[i].velocity = velocity;
        self.bodies[i].spawned = Some(self.bodies[i].id);
        self.changed.push(self.bodies[i].bounds());
    }
}
