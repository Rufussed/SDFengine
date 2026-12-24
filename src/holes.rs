//! The shape that an autoRifle round subtracts: a cylinder with a cone on its inner end.
//!
//! It is only a little wider than a cell of a piece's grid, so the holes come out uneven. Below
//! about 0.7 m across, some would fall between the nodes and not show at all.

use bevy::math::Vec3;

/// Radius of the cylinder and of the base of the cone, in metres.
pub const RADIUS: f32 = 0.35;
pub const CYLINDER_LENGTH: f32 = 2.0;
pub const CONE_LENGTH: f32 = 0.2;
/// How deep a round goes after first contact: until the whole shape is inside the target.
pub const DEPTH: f32 = CYLINDER_LENGTH + CONE_LENGTH;
/// The cylinder is made this much longer on the outside, so that a slanting hit leaves no lip.
pub const TAIL: f32 = 1.0;
pub const LENGTH: f32 = DEPTH + TAIL;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    /// The middle of the outer end, `TAIL` outside the surface that was hit.
    pub start: Vec3,
    /// The direction the round flew in.
    pub dir: Vec3,
}

impl Hole {
    /// The hole made by a round whose nose ended up at `tip`.
    pub fn ending_at(tip: Vec3, dir: Vec3) -> Self {
        Self {
            start: tip - dir * LENGTH,
            dir,
        }
    }

    pub fn tip(&self) -> Vec3 {
        self.start + self.dir * LENGTH
    }

    /// Signed distance, negative inside the hole. An underestimate outside, past the edges.
    pub fn distance(&self, p: Vec3) -> f32 {
        let p = p - self.start;
        let along = p.dot(self.dir);
        let radial = (p - self.dir * along).length();
        let slope = RADIUS / CONE_LENGTH;
        let cone = (radial - (LENGTH - along) * slope) / (1.0 + slope * slope).sqrt();
        (radial - RADIUS).max(cone).max(-along)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_is_a_cylinder_with_a_cone_on_its_end() {
        let hole = Hole::ending_at(Vec3::ZERO, Vec3::X);
        let distance = |x, y| hole.distance(Vec3::new(x, y, 0.0));
        // The cylinder is 0.7 m wide and starts at least 2.2 m before the tip.
        assert!(distance(-2.2, 0.34) < 0.0 && distance(-2.2, 0.36) > 0.0);
        assert!(distance(-0.21, 0.34) < 0.0);
        // Halfway along the cone it is half as wide.
        assert!(distance(-0.1, 0.17) < 0.0 && distance(-0.1, 0.18) > 0.0);
        assert!(distance(0.01, 0.0) > 0.0);
    }
}
