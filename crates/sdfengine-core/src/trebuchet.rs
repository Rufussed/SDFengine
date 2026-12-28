//! Trebuchet stones: heavy balls that fly in an arc and hand their momentum to what they hit.
//!
//! While it flies, a stone is only a point with a speed. When it touches something it becomes a body like
//! any other, which can roll, pile up and be shot at. What it does to a wall of blocks is in `masonry.rs`.
//! Drawing and firing them is up to the game.

use crate::{
    masonry::Strike,
    physics::{Body, World},
    piece::Piece,
    scoops,
    substance::Substance,
};
use glam::{Quat, Vec3};
use std::sync::OnceLock;

pub const RADIUS: f32 = 1.0;
/// As heavy as concrete and the blocks of a wall, for its size.
const DENSITY: f32 = 1.0;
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

/// The body that every stone turns into. They all share its grid until they are cut.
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
                .map(|b| (b, b.piece.distance(b.to_local(at))))
                .filter(|(_, distance)| *distance < RADIUS)
                .min_by(|(_, a), (_, b)| a.total_cmp(b));
            if let Some((body, distance)) = hit {
                let is_laid = body.is_laid();
                let away = body.rotation * body.piece.clearance(body.to_local(at)).1;
                let point = at - away * distance;
                stone.finished = true;
                self.land(before, stone.velocity, is_laid.then_some(point));
            } else if self.touches_fixed(at, RADIUS) {
                stone.finished = true;
                self.land(before, stone.velocity, None);
            }
            stone.finished |= stone.position.y < ABYSS;
        }
    }

    /// Turns a stone into a body, after hitting a wall of blocks if there is one at `wall`.
    fn land(&mut self, position: Vec3, mut velocity: Vec3, wall: Option<Vec3>) {
        if let Some(point) = wall {
            let (dir, speed) = (velocity.normalize_or(Vec3::NEG_Y), velocity.length());
            let mass = template().mass;
            let passed = self.strike(&Strike {
                point,
                dir,
                mass,
                speed,
                radius: RADIUS,
                cracks: true,
            });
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
