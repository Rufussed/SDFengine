//! The narrow holes that autoRifle rounds leave: a cylinder with a cone on its inner end.
//!
//! They are thinner than a cell of a piece's grid, so each piece also keeps a list of them. The
//! grid decides what the holes do to its weight and strength, and the list how they look.

use bevy::math::Vec3;

/// Radius of the cylinder and of the base of the cone, in metres.
pub const RADIUS: f32 = 0.1;
pub const CYLINDER_LENGTH: f32 = 2.0;
pub const CONE_LENGTH: f32 = 0.2;
/// How deep a round goes after first contact: until the whole shape is inside the target.
pub const DEPTH: f32 = CYLINDER_LENGTH + CONE_LENGTH;
/// The cylinder is made this much longer on the outside, so that a slanting hit leaves no lip.
pub const TAIL: f32 = 0.5;
pub const LENGTH: f32 = DEPTH + TAIL;
/// Each piece shows this many holes. After that the oldest ones close up.
pub const MAX_HOLES: usize = 128;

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

    /// Whether any of it could lie in the box between these corners.
    pub fn touches(&self, min: Vec3, max: Vec3) -> bool {
        let (a, b) = (self.start, self.tip());
        (a.min(b) - RADIUS).cmple(max).all() && (a.max(b) + RADIUS).cmpge(min).all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_is_a_cylinder_with_a_cone_on_its_end() {
        let hole = Hole::ending_at(Vec3::ZERO, Vec3::X);
        let distance = |x, y| hole.distance(Vec3::new(x, y, 0.0));
        // The cylinder is 0.2 m wide and starts 2.2 m before the tip.
        assert!(distance(-2.2, 0.09) < 0.0 && distance(-2.2, 0.11) > 0.0);
        assert!(distance(-0.21, 0.09) < 0.0);
        // Halfway along the cone it is half as wide.
        assert!(distance(-0.1, 0.04) < 0.0 && distance(-0.1, 0.06) > 0.0);
        assert!(distance(0.01, 0.0) > 0.0);
    }
}
