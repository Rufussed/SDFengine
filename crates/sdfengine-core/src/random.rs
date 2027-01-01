//! Random numbers for things that only have to look good. Nothing in the physics uses them.

use glam::Vec3;
use std::f32::consts::TAU;

#[derive(Clone, Debug)]
pub struct Random(u32);

impl Default for Random {
    fn default() -> Self {
        Self(0x9E37_79B9)
    }
}

impl Random {
    /// A random number between `lo` and `hi`.
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        lo + (hi - lo) * (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    /// A random point in a ball of radius 1.
    pub fn in_ball(&mut self) -> Vec3 {
        let angle = self.range(0.0, TAU);
        let y = self.range(-1.0, 1.0);
        let flat = (1.0 - y * y).sqrt();
        let radius = self.range(0.0, 1.0).cbrt();
        Vec3::new(flat * angle.cos(), y, flat * angle.sin()) * radius
    }
}
