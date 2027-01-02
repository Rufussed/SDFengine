//! How hard the weapons throw what flies in an arc: scoops, trebuchet stones, crates and ragdolls. Each has a force
//! instead of a speed, so a heavier thing leaves slower with the same force. What flies straight just has a speed.

use sdfengine_core::{balls::Ball, maths};
use std::f32::consts::PI;

/// The mass of a cubic metre of concrete, which is what the engine measures masses in, in kilograms.
pub const CONCRETE: f32 = 2400.0;
/// Things are pushed over this distance before they leave, in metres, like a stone in the sling of a trebuchet.
pub const PUSHED_OVER: f32 = 10.0;
/// Nothing leaves faster than this, in metres per second, however light it is.
const MOST_SPEED: f32 = 200.0;

/// How fast something of this mass leaves, in kilograms, if it is pushed with this force, in newtons.
pub fn speed(force: f32, mass: f32) -> f32 {
    // What the force does over that distance goes into the motion.
    (2.0 * force * PUSHED_OVER / mass.max(1e-3))
        .sqrt()
        .min(MOST_SPEED)
}

/// The force that it takes to make something of this mass this fast.
pub fn force(speed: f32, mass: f32) -> f32 {
    mass * speed * speed / (2.0 * PUSHED_OVER)
}

/// A ball to throw: a scoop or a stone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lob {
    pub radius: f32,
    /// Where 1 is concrete.
    pub density: f32,
    /// In newtons.
    pub force: f32,
}

impl Lob {
    /// One that flies like this ball.
    pub fn like(ball: Ball) -> Self {
        let mut lob = Self {
            radius: ball.radius,
            density: ball.density,
            force: 0.0,
        };
        lob.force = force(ball.speed, lob.mass());
        lob
    }

    /// In cubic metres.
    pub fn volume(&self) -> f32 {
        PI * 4.0 / 3.0 * maths::powi(self.radius, 3)
    }

    /// In kilograms.
    pub fn mass(&self) -> f32 {
        self.volume() * self.density * CONCRETE
    }

    pub fn ball(&self) -> Ball {
        Ball {
            radius: self.radius,
            density: self.density,
            speed: speed(self.force, self.mass()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::trebuchet;

    #[test]
    fn the_same_force_throws_heavier_things_slower() {
        let usual = Lob::like(trebuchet::usual());
        assert!((usual.ball().speed - trebuchet::usual().speed).abs() < 1e-3);
        let heavy = Lob {
            density: usual.density * 4.0,
            ..usual
        };
        assert!((heavy.ball().speed / usual.ball().speed - 0.5).abs() < 1e-3);
        let light = Lob {
            density: 1e-4,
            ..usual
        };
        assert_eq!(light.ball().speed, MOST_SPEED);
    }
}
