//! Crouching: how low somebody gets, how they hold themselves then, and the small steps in which they shuffle about. This
//! only says how much of everything there is. `strides.rs` moves the feet and the body by that, and whoever owns it
//! decides when to crouch: it knows no keys. All lengths are for somebody who is 2 m tall.

use crate::strides::ease;

/// Somebody who crouches is this much lower, in metres, and it takes them so long to get down or up, in seconds.
pub(crate) const DEEP: f32 = 0.42;
const DUCKS_IN: f32 = 0.25;
/// How far their torso bends forward, in radians, and how far the hips go back to make up for that, in metres. So the
/// knees don't reach further ahead than the capsule around the body either.
const BOWS: f32 = 0.35;
const SITS_BACK: f32 = 0.19;
/// Each of their feet stands so much further out, and the left one this far ahead of the middle and the right one
/// behind it, in metres. They shuffle with small steps, so neither foot ever passes the other.
const SPREAD: f32 = 0.07;
const STAGGER: f32 = 0.15;
/// How fast they shuffle, as a share of how fast they really walk.
pub(crate) const SPEED: f32 = 1.0 / 3.0;
/// How long a step is at so many metres a second, in metres, and how long it takes at least, in seconds.
const SHUFFLE: f32 = 0.3;
const SHUFFLES_AT: f32 = 1.8;
pub(crate) const SHUFFLES_IN: f32 = 0.16;
/// As long as it can be to get to a stair, in metres.
pub(crate) const SHUFFLES_FAR: f32 = 0.36;
/// They lift their feet only this share of how far somebody does who walks.
const SKIMS: f32 = 0.3;

#[derive(Clone, Copy, Debug, Default)]
pub struct Crouch {
    /// Whether they want to be down. Then they shuffle, and don't turn their hips to where they go.
    pub wants: bool,
    /// How far they are on their way down, from 0 to 1.
    share: f32,
}

impl Crouch {
    /// Gets a little further down or up.
    pub(crate) fn go(&mut self, dt: f32) {
        let to = if self.wants { 1.0 } else { 0.0 };
        self.share += (to - self.share).clamp(-dt / DUCKS_IN, dt / DUCKS_IN);
    }

    /// How far down they are: 0 is upright, and 1 all the way.
    pub fn share(&self) -> f32 {
        ease(self.share)
    }

    /// How much lower that makes them, in metres.
    pub fn lower(&self) -> f32 {
        DEEP * self.share()
    }

    /// How far the torso bends forward, in radians.
    pub(crate) fn bows(&self) -> f32 {
        BOWS * self.share()
    }

    /// How far the hips go back, in metres.
    pub(crate) fn sits_back(&self) -> f32 {
        SITS_BACK * self.share()
    }

    /// How much further out and ahead the right (0) or the left (1) foot stands, in metres.
    pub(crate) fn spread(&self, foot: usize) -> [f32; 2] {
        let ahead = if foot == 1 { STAGGER } else { -STAGGER };
        [SPREAD, ahead].map(|far| far * self.share())
    }

    /// How high they lift their feet, as a share of what they do when they walk.
    pub(crate) fn lifts(&self) -> f32 {
        1.0 - (1.0 - SKIMS) * self.share()
    }
}

/// How long a step is on level ground at this speed, in metres.
pub(crate) fn step(speed: f32) -> f32 {
    (SHUFFLE * (speed / SHUFFLES_AT).sqrt()).max(speed * SHUFFLES_IN)
}
