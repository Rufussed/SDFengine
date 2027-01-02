//! What a body does to push or pull something with its hands: the torso leans into it or away from it, the hips go along and
//! the knees bend. Like `crouch.rs`, this only says how much of everything there is, and knows no keys. What the hands hold
//! and how strong they are is in `grasp.rs`. All lengths are for somebody who is 2 m tall.

use crate::strides::ease;

/// How long it takes to lean all the way, in seconds.
const LEANS_IN: f32 = 0.25;
/// How far the torso leans forward to push and back to pull, in radians.
const PUSHES: f32 = 0.5;
const PULLS: f32 = 0.4;
/// How far the hips go ahead of the feet to push, and how much lower the body gets for either, in metres. To pull, the feet
/// are already as close as they can be.
const HIPS: f32 = 0.12;
const LOWER: f32 = 0.1;
/// To reach something low they stoop: so much lower, with the hips so far back, in metres, and bent forward this far, in
/// radians. Hips that go back keep the knees out of it.
pub(crate) const STOOPS: f32 = 0.3;
const SITS_BACK: f32 = 0.15;
const BOWS: f32 = 0.35;
/// How much of that somebody does who pushes, and who pulls.
const PUSHES_LOW: f32 = 0.55;
const PULLS_LOW: f32 = 0.35;
/// The longest steps of somebody who pulls, in metres, or their feet would stay behind in what follows them.
const SHORT: f32 = 0.3;

#[derive(Clone, Copy, Debug, Default)]
pub struct Heave {
    /// 1 to push, -1 to pull, and 0 for neither.
    pub wants: f32,
    /// How far to stoop, from 0 to 1.
    pub low: f32,
    /// How far they are on their way to both.
    share: f32,
    stoops: f32,
}

impl Heave {
    /// Gets a little closer to that.
    pub(crate) fn go(&mut self, dt: f32) {
        let most = dt / LEANS_IN;
        self.share += (self.wants - self.share).clamp(-most, most);
        self.stoops += (self.low - self.stoops).clamp(-most, most);
    }

    /// How far they lean: 1 all the way forward to push, and -1 all the way back to pull.
    pub fn share(&self) -> f32 {
        ease(self.share.abs()) * self.share.signum()
    }

    /// How far they stoop, from 0 to 1.
    pub(crate) fn stoops(&self) -> f32 {
        let share = self.share();
        let most = if share > 0.0 { PUSHES_LOW } else { PULLS_LOW };
        ease(self.stoops) * (1.0 - (1.0 - most) * share.abs())
    }

    /// How far the torso bends forward, in radians.
    pub(crate) fn bows(&self) -> f32 {
        let share = self.share();
        let stoops = BOWS * self.stoops() * (1.0 - share.abs());
        stoops + share * if share > 0.0 { PUSHES } else { PULLS }
    }

    /// How long their steps are at most, in metres.
    pub(crate) fn longest_step(&self) -> f32 {
        if self.wants < 0.0 { SHORT } else { f32::MAX }
    }

    /// How far the hips go forward, in metres.
    pub(crate) fn shifts(&self) -> f32 {
        let pushes = self.share().max(0.0);
        HIPS * pushes - SITS_BACK * self.stoops() * (1.0 - pushes)
    }

    /// How much lower the body is, in metres.
    pub(crate) fn lower(&self) -> f32 {
        LOWER * self.share().abs() + STOOPS * self.stoops()
    }
}
