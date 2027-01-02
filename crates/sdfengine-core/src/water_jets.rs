//! The mesh of the water that flies through the air. Each drop is a round streak along its path, so
//! close to the hole they merge into one jet, and further on that breaks up.

use crate::{flip::RATE, maths, water_surface::Surface};
use glam::Vec3;

/// Corners around a streak.
const AROUND: usize = 6;
/// Its cross-sections: how far along from the middle, and how wide, as shares of the whole.
const RINGS: [(f32, f32); 4] = [(-1.0, 0.0), (-0.45, 0.85), (0.45, 0.85), (1.0, 0.0)];
/// Corners of the triangles of one streak: two rows of points and one of squares.
const CORNERS: usize = AROUND * 4 * 3;
/// A streak is as long as the drop flies in this many steps of the water, if that is more than it is
/// wide.
const TRAIL: f32 = 4.0;

/// Water flying through the air.
pub struct Drop {
    pub position: Vec3,
    pub velocity: Vec3,
    /// In cubic metres.
    pub volume: f32,
    /// Decides how much it foams, in seconds.
    pub age: f32,
}

/// Builds the streaks, where the drops will be `ahead` seconds from their last step.
pub fn build(drops: &[Drop], ahead: f32) -> Surface {
    let circle = std::array::from_fn(|k| {
        let angle = k as f32 / AROUND as f32 * std::f32::consts::TAU;
        (maths::cos(angle), maths::sin(angle))
    });
    let count = drops.len() * CORNERS;
    let mut surface = Surface {
        positions: Vec::with_capacity(count),
        normals: Vec::with_capacity(count),
        uvs: Vec::with_capacity(count),
    };
    for drop in drops {
        add_streak(&mut surface, drop, ahead, &circle);
    }
    surface
}

fn add_streak(surface: &mut Surface, drop: &Drop, ahead: f32, circle: &[(f32, f32); AROUND]) {
    let speed = drop.velocity.length();
    let dir = drop.velocity.normalize_or(Vec3::Y);
    let (across, up) = dir.any_orthonormal_pair();
    let middle = drop.position + drop.velocity * ahead;
    // The same amount of water as a ball, stretched.
    let ball = maths::cbrt(drop.volume * 0.24);
    let half = (speed * TRAIL / RATE * 0.5).max(ball);
    let width = (ball * (ball / half).sqrt()).max(0.06);
    let foam = (0.5 + drop.age * 0.3).min(0.95);

    // Each corner belongs to several triangles.
    let corners = RINGS.map(|(along, wide)| {
        let along = dir * along;
        circle.map(|(cos, sin)| {
            let out = (across * cos + up * sin) * wide;
            let at = middle + along * half + out * width;
            (at.to_array(), (out + along * 0.6).normalize().to_array())
        })
    });
    for ring in 0..RINGS.len() - 1 {
        for k in 0..AROUND {
            let next = (k + 1) % AROUND;
            let quad = [
                corners[ring][k],
                corners[ring][next],
                corners[ring + 1][next],
                corners[ring + 1][k],
            ];
            // The tips are points, where half of the quad would be empty.
            let triangles = [([0, 1, 2], ring > 0), ([0, 2, 3], ring + 2 < RINGS.len())];
            for (triangle, _) in triangles.iter().filter(|(_, shows)| *shows) {
                for &c in triangle {
                    let (at, normal) = quad[c];
                    surface.positions.push(at);
                    surface.normals.push(normal);
                    surface.uvs.push([foam, 1.0]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaks_are_closed_and_face_outwards() {
        let drop = Drop {
            position: Vec3::new(3.0, 5.0, 1.0),
            velocity: Vec3::new(8.0, -2.0, 1.0),
            volume: 0.2,
            age: 0.5,
        };
        let surface = build(&[drop], 0.0);
        assert_eq!(surface.positions.len(), AROUND * 4 * 3);
        let mut volume = 0.0;
        for corners in surface.positions.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(corners[k]) - Vec3::new(3.0, 5.0, 1.0));
            assert!((b - a).cross(c - a).dot(a + b + c) > 0.0);
            volume += a.dot(b.cross(c)) / 6.0;
        }
        assert!((0.1..0.3).contains(&volume), "{volume}");
    }
}
