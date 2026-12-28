//! Trebuchet stones: heavy balls that fly in an arc and hand their momentum to what they hit.
//!
//! While it flies, a stone is only a point with a speed. When it touches something it becomes a body like
//! any other, except that it is always a perfect ball that nothing can carve. It bounces a little, rolls
//! and piles up. What it does to a wall of blocks is in `masonry.rs`, and to anything else in `impact.rs`.
//! Drawing and firing them is up to the game.

use crate::{
    masonry::Strike,
    physics::{Body, World},
    piece::Piece,
    scoops,
    substance::Substance,
    touch::Touch,
};
use glam::{Quat, Vec3};
use std::sync::OnceLock;

pub const RADIUS: f32 = 1.0;
/// Three times that of concrete and the blocks of a wall. It decides how hard stones hit, but not how
/// they fly.
const DENSITY: f32 = 3.0;
/// Flying stones are checked this often along their way, in metres.
const STRIDE: f32 = 0.15;
/// Distance between the nodes of a stone's grid, and the empty space around it in that.
const CELL: f32 = 0.25;
const MARGIN: f32 = 0.25;
/// When there are more stones than this, the oldest one disappears, to keep phones fast.
const MAX_STONES: usize = 40;
/// Stones that fell into nothing are gone below this height.
const ABYSS: f32 = -300.0;
/// The tower number of all stones, which decides their colour.
pub const TOWER: u32 = scoops::TOWER - 1;

/// A stone in flight.
pub struct Stone {
    pub position: Vec3,
    pub velocity: Vec3,
    finished: bool,
}

impl Stone {
    /// Flies along the same arc as a scoop of the icecreamLobber.
    pub fn lob(position: Vec3, dir: Vec3) -> Self {
        Self {
            position,
            velocity: dir * scoops::lob_speed(),
            finished: false,
        }
    }

    /// Whether it has hit something, or is gone.
    pub fn finished(&self) -> bool {
        self.finished
    }
}

/// The body that every stone turns into. Its grid only serves to work out its mass.
pub fn template() -> &'static Piece {
    static TEMPLATE: OnceLock<Piece> = OnceLock::new();
    TEMPLATE.get_or_init(|| {
        let mut piece = Piece::ball(RADIUS, MARGIN, CELL, DENSITY);
        piece.substance = Substance::Concrete;
        piece
    })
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
        for _ in 0..strides as u32 {
            if stone.finished {
                return;
            }
            let before = stone.position;
            scoops::fall(&mut stone.position, &mut stone.velocity, dt);
            let at = stone.position;
            let hit = (self.bodies.iter())
                .filter_map(|b| {
                    let nearest = b.piece.touches_ball(b.to_local(at), RADIUS);
                    nearest.first().map(|&touch| (b, touch))
                })
                .min_by(|(_, a), (_, b)| a.distance.total_cmp(&b.distance));
            if let Some((body, Touch { distance, normal })) = hit {
                let away = body.rotation * normal;
                stone.finished = true;
                self.land(
                    before,
                    stone.velocity,
                    Some((body.id, at - away * distance, -away)),
                );
            } else if self.touches_fixed(at, RADIUS) {
                stone.finished = true;
                self.land(before, stone.velocity, None);
            }
            stone.finished |= stone.position.y < ABYSS;
        }
    }

    /// Turns a stone into a body, after it has broken what it hit. That comes with its id, where it was
    /// hit, and the way straight into it.
    fn land(&mut self, position: Vec3, mut velocity: Vec3, hit: Option<(u32, Vec3, Vec3)>) {
        if let Some((id, point, inwards)) = hit {
            let (dir, speed) = (velocity.normalize_or(Vec3::NEG_Y), velocity.length());
            let mass = template().mass;
            let strike = Strike {
                point,
                dir,
                mass,
                speed,
                radius: RADIUS,
                cracks: true,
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
        let i = self.place(template().clone(), position, Quat::IDENTITY, false);
        self.bodies[i].tower = TOWER;
        self.bodies[i].velocity = velocity;
        self.changed.push(self.bodies[i].bounds());
    }
}
