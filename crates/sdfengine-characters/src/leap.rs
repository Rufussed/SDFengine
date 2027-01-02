//! What a body does for a jump: it presses itself down for a moment, lets go and stretches, and then pulls up its legs. Like
//! `crouch.rs`, this only says how far, and when it is time to leave the ground. All lengths are for somebody who is 2 m
//! tall.

use crate::strides::ease;

/// The body is pressed down by this much, in metres, and its chest bends forward this far, in radians.
const COILS: f32 = 0.3;
const BOWS: f32 = 0.3;
/// For so long after they let go the legs stay stretched, in seconds.
const STRETCHED_FOR: f32 = 0.2;

#[derive(Clone, Copy, Debug, Default)]
pub struct Leap {
    /// Whether they are about to jump.
    starts: bool,
    /// How far the body is pressed down, from 0 to 1.
    coiled: f32,
    /// For how much longer the legs stay stretched, in seconds.
    stretched: f32,
}

impl Leap {
    /// Begins to press the body down.
    pub(crate) fn start(&mut self) {
        self.starts = true;
    }

    pub(crate) fn has_started(&self) -> bool {
        self.starts
    }

    /// Presses it down further, which takes this many seconds in all. Returns whether it is time to leave the ground.
    pub(crate) fn coil(&mut self, lasts: f32, dt: f32) -> bool {
        if !self.starts {
            return false;
        }
        let more = dt / lasts.max(1e-3);
        self.coiled += more;
        self.coiled >= 1.0 + 0.5 * more || lasts <= 0.0
    }

    /// Lets go, as they leave the ground or jump in the air.
    pub(crate) fn release(&mut self) {
        *self = Self {
            stretched: STRETCHED_FOR,
            ..Self::default()
        };
    }

    /// Time goes by in the air.
    pub(crate) fn fly(&mut self, dt: f32) {
        self.stretched = (self.stretched - dt).max(0.0);
    }

    /// How far the body is pressed down, from 0 to 1.
    pub fn coiled(&self) -> f32 {
        ease(self.coiled)
    }

    /// How far it is stretched after that, from 0 to 1.
    pub fn released(&self) -> f32 {
        ease(self.stretched / STRETCHED_FOR)
    }

    /// How much lower that makes them, in metres.
    pub(crate) fn lower(&self) -> f32 {
        COILS * self.coiled()
    }

    /// How far the torso bends forward, in radians.
    pub(crate) fn bows(&self) -> f32 {
        BOWS * self.coiled()
    }
}
