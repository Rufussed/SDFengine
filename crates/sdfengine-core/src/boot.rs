//! The boots that ragdolls and the player stand in, as a distance to their surface. That one shape is what their
//! feet are made of, what the player's figure is drawn with, and what `snow.rs` presses into the snow.
//!
//! Both boots are the same. All of this is in metres for somebody who is 2 m tall, and seen from the point on the
//! ground right below the ankle, with the toes towards +z and the sole at height zero.

use crate::{
    nets::{self, Net},
    props::LIMBS,
};
use glam::{Quat, Vec2, Vec3};

/// Where the shin turns.
pub const ANKLE: Vec3 = Vec3::new(0.0, 0.10, 0.0);
/// The centre of mass, and the volume in cubic metres.
pub(crate) const MIDDLE: Vec3 = Vec3::new(0.0, 0.0540, 0.0336);
pub(crate) const VOLUME: f32 = 0.002_87;
/// Two corners of the box around it.
pub const LOW: Vec3 = Vec3::new(-0.058, 0.0, -0.10);
pub const HIGH: Vec3 = Vec3::new(0.058, 0.165, 0.205);

/// The outline of the sole: a circle for the heel and a wider one for the ball of the foot, each as its place along the
/// foot and its radius, and what lies between.
const HEEL: (f32, f32) = (-0.055, 0.045);
const BALL: (f32, f32) = (0.147, 0.058);
/// How thick the sole and the front of the boot are, and how round their edges.
const FRONT: f32 = 0.062;
const EDGE: f32 = 0.012;
/// The shaft leans on the heel and reaches up around the ankle: its two ends and its radius.
const SHAFT: [Vec3; 2] = [Vec3::new(0.0, 0.05, -0.012), Vec3::new(0.0, 0.11, 0.0)];
const SHAFT_RADIUS: f32 = 0.055;
/// How softly the shaft goes over into the front.
const BLEND: f32 = 0.05;

/// The distance to the outline of the sole, seen from above.
fn outline(p: Vec2) -> f32 {
    // Two circles and the lines that touch both.
    let ((back, narrow), (front, wide)) = (HEEL, BALL);
    let (x, y) = (p.x.abs(), p.y - back);
    let length = front - back;
    let lean = (narrow - wide) / length;
    let straight = (1.0 - lean * lean).sqrt();
    let along = -lean * x + straight * y;
    if along < 0.0 {
        Vec2::new(x, y).length() - narrow
    } else if along > straight * length {
        Vec2::new(x, y - length).length() - wide
    } else {
        x * straight + y * lean - narrow
    }
}

/// The distance to the surface of a boot, negative inside.
pub fn distance(p: Vec3) -> f32 {
    let half = 0.5 * FRONT;
    let out = Vec2::new(
        outline(Vec2::new(p.x, p.z)) + EDGE,
        (p.y - half).abs() - half + EDGE,
    );
    let front = out.max(Vec2::ZERO).length() + out.max_element().min(0.0) - EDGE;
    let [low, high] = SHAFT;
    let along = high - low;
    let share = ((p - low).dot(along) / along.length_squared()).clamp(0.0, 1.0);
    let shaft = (p - low - along * share).length() - SHAFT_RADIUS;
    // Smoothly the smaller of the two.
    let near = (BLEND - (front - shaft).abs()).max(0.0) / BLEND;
    let soft = front.min(shaft) - near * near * BLEND * 0.25;
    // But the sole stays flat.
    soft.max(-p.y)
}

/// The mesh of a boot, seen from the ankle.
pub fn mesh() -> Net {
    const CELL: f32 = 0.0075;
    let first = LOW - 2.0 * CELL;
    let dims = ((HIGH - LOW) / CELL).ceil().as_uvec3() + 5;
    let at = |n: glam::UVec3| distance(first + n.as_vec3() * CELL);
    nets::build(dims, first - ANKLE, CELL, at)
}

/// Where a boot is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boot {
    pub ankle: Vec3,
    /// From a boot whose toes point to +z.
    pub turn: Quat,
    /// How many times bigger than for somebody of 2 m.
    pub size: f32,
}

impl Boot {
    /// The boot that is this limb of a ragdoll, from the middle of the limb and how that is turned.
    pub(crate) fn of_limb(limb: usize, at: Vec3, turn: Quat, size: f32) -> Self {
        let to_ankle = ANKLE.with_x(LIMBS[limb].at.x) - LIMBS[limb].at;
        Self {
            ankle: at + turn * to_ankle * size,
            turn,
            size,
        }
    }

    /// The distance from a point to it.
    pub fn distance(&self, p: Vec3) -> f32 {
        distance(self.turn.inverse() * (p - self.ankle) / self.size + ANKLE) * self.size
    }

    /// The corners of the box around it.
    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|n| {
            let pick = |axis: usize| if n >> axis & 1 == 0 { LOW } else { HIGH }[axis];
            let corner = Vec3::new(pick(0), pick(1), pick(2));
            self.ankle + self.turn * (corner - ANKLE) * self.size
        })
    }

    /// Its lowest point: that of the heel or the toes.
    pub fn lowest(&self) -> Vec3 {
        let ends = [HEEL, BALL].map(|(along, radius)| {
            // Over the edge, as it can lean to all sides.
            let end = Vec3::new(0.0, 0.0, along + radius.copysign(along) * 0.8);
            self.ankle + self.turn * (end - ANKLE) * self.size
        });
        if ends[0].y < ends[1].y {
            ends[0]
        } else {
            ends[1]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_boot_is_as_big_and_heavy_as_it_says() {
        const STEP: f32 = 0.004;
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        let (mut count, mut sum) = (0.0, Vec3::ZERO);
        for x in -20..=20 {
            for y in 0..60 {
                for z in -35..=65 {
                    let p = (Vec3::new(x as f32, y as f32 + 0.5, z as f32)) * STEP;
                    if distance(p) < 0.0 {
                        (low, high) = (low.min(p), high.max(p));
                        (count, sum) = (count + 1.0, sum + p);
                    }
                }
            }
        }
        assert!((low - LOW).abs().max_element() < 2.0 * STEP, "{low}");
        assert!((high - HIGH).abs().max_element() < 2.0 * STEP, "{high}");
        let middle = sum / count;
        assert!(middle.distance(MIDDLE) < 0.001, "{middle}");
        let volume = count * STEP.powi(3);
        assert!((volume / VOLUME - 1.0).abs() < 0.02, "{volume}");
    }

    #[test]
    fn it_stands_on_a_flat_sole() {
        for z in [-0.07, 0.0, 0.05, 0.15] {
            assert!(distance(Vec3::new(0.0, 0.0, z)).abs() < 1e-4);
            assert!(distance(Vec3::new(0.0, -0.05, z)) > 0.049);
        }
        let boot = |tilt: f32| Boot {
            ankle: Vec3::Y,
            turn: Quat::from_rotation_x(tilt),
            size: 2.0,
        };
        assert!((boot(0.0).lowest().y - 0.8).abs() < 1e-4);
        // On its toes, and on its heel.
        assert!(boot(0.5).lowest().z > 0.2 && boot(-0.5).lowest().z < -0.05);
    }
}
