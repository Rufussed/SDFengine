//! A camera behind somebody. It rests while they stay near it, so that they can be seen wobbling about, and glides after
//! them once they go further. It knows nothing of who that is, of keys or of menus, so any game can use it.

use bevy::prelude::*;
use sdfengine_core::rapier::{
    Engine,
    rapier3d::prelude::{QueryFilter, Ray},
};

/// The player may get this far from the middle of the view, as a share of how far the camera is behind them.
const MOST: f32 = 0.55;
/// The same for a square view. It is less in a narrower one, such as that of an upright phone, so that they stay in sight.
const MOST_ACROSS: f32 = 0.45;
/// The same for falling, as the camera looks at a point above their head and their legs are near the edge of the view.
const MOST_BELOW: f32 = 0.2;
/// How quickly it makes up for a step that they went up or down: this much of the way in a second.
const CLIMBS: f32 = 7.0;
/// Higher than this at once isn't a step of stairs, in metres.
const STEP: f32 = 0.5;
/// How far it stays away from walls, and how near to what it looks at it can get because of them, in metres.
const OFF_WALLS: f32 = 0.3;
const NEAREST: f32 = 0.5;
/// How far what it looks at stays away from walls, in metres.
const PIVOT_OFF_WALLS: f32 = 0.1;
/// The space between that place and a ceiling above somebody who crouches, in metres.
const BELOW_CEILING: f32 = 0.25;

/// How closely the camera follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leash {
    /// It rests while the player is no further than this from where they were in the middle, in metres.
    pub rests_within: f32,
    /// How long it takes to make up for most of the rest of the way, in seconds.
    pub catches_up_in: f32,
}

impl Default for Leash {
    fn default() -> Self {
        Self {
            rests_within: 1.0,
            catches_up_in: 0.15,
        }
    }
}

impl Leash {
    /// Where the camera looks next, if it looked at `was` and the player is at `player`. The camera is `distance` behind
    /// that, and its view is `aspect` times as wide as it is high.
    pub fn pull(&self, was: Vec3, player: Vec3, distance: f32, aspect: f32, dt: f32) -> Vec3 {
        let most = distance * MOST.min(MOST_ACROSS * aspect);
        let lag = was - player;
        let far = lag.length();
        let rests = self.rests_within.min(most);
        if far <= rests {
            return not_above(was, player, distance);
        }
        // No time at all means that it follows at once.
        let left = if self.catches_up_in > 0.0 {
            (-dt / self.catches_up_in).exp()
        } else {
            0.0
        };
        let now = (rests + (far - rests) * left).min(most);
        not_above(player + lag * (now / far), player, distance)
    }
}

/// What a camera remembers of whom it follows. Each camera has its own.
#[derive(Component, Default)]
pub struct Chase {
    /// What it looked at last, if it follows anybody.
    pivot: Option<Vec3>,
    /// How far it lags behind the ups and downs of their steps, in metres, and how high they were last.
    bump: f32,
    was_at: f32,
    /// How much lower it looks because of a ceiling, in metres.
    under: f32,
}

/// Whom it follows, as they are now.
pub struct Followed {
    /// Their middle, and how far above that the camera looks, in metres.
    pub at: Vec3,
    pub above: f32,
    /// Whether they stand or walk.
    pub on_feet: bool,
    /// Whether they crouch, so that they can be where there is no room above them.
    pub ducks: bool,
}

/// How the camera looks at them.
pub struct View {
    pub ahead: Vec3,
    /// How far behind them it is where no wall is in the way, in metres.
    pub distance: f32,
    /// How many times as wide as high the picture is.
    pub aspect: f32,
}

/// Where the camera is: this far behind the pivot.
pub struct Seen {
    pub pivot: Vec3,
    pub distance: f32,
    /// Where the pivot would be without any lag, apart from that on stairs.
    pub player: Vec3,
}

impl Chase {
    /// Follows for `dt` seconds.
    pub fn step(
        &mut self,
        engine: &Engine,
        leash: &Leash,
        view: &View,
        whom: &Followed,
        dt: f32,
    ) -> Seen {
        // On stairs, the body goes up step by step, and the camera glides.
        let rose = whom.at.y - self.was_at;
        self.was_at = whom.at.y;
        if whom.on_feet && rose.abs() < STEP {
            self.bump += rose;
        }
        let left = (-CLIMBS * dt).exp();
        self.bump *= left;

        // Only walls that stand get in its way, and it sees past threads.
        let is_wall = |handle, _: &_| !engine.is_thread(handle);
        let fixed = QueryFilter::only_fixed().predicate(&is_wall);
        let queries = engine.rapier.query_pipeline_with_filter(fixed);
        let free = |from: Vec3, way: Vec3, wanted: f32, gap: f32, least: f32| {
            let hit = queries.cast_ray(&Ray::new(from, way), wanted, true);
            hit.map_or(wanted, |(_, far)| (far - gap).max(least))
        };
        let room = whom.above + BELOW_CEILING;
        let under = if whom.ducks {
            room - free(whom.at, Vec3::Y, room, 0.0, 0.0)
        } else {
            0.0
        };
        self.under += (under - self.under) * (1.0 - left);
        let player = whom.at + Vec3::Y * (whom.above - self.bump - self.under);
        let was = self.pivot.unwrap_or(player);
        let lag = leash.pull(was, player, view.distance, view.aspect, dt) - player;
        // Never on the other side of a wall than they are.
        let way = lag.normalize_or_zero();
        let pivot = player + way * free(player, way, lag.length(), PIVOT_OFF_WALLS, 0.0);
        self.pivot = Some(pivot);
        Seen {
            pivot,
            distance: free(pivot, -view.ahead, view.distance, OFF_WALLS, NEAREST),
            player,
        }
    }
}

/// Keeps somebody who falls in sight.
fn not_above(at: Vec3, player: Vec3, distance: f32) -> Vec3 {
    at.with_y(at.y.min(player.y + distance * MOST_BELOW))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const DT: f32 = 1.0 / 60.0;
    const WIDE: f32 = 16.0 / 9.0;

    /// Where the camera looks at each step of somebody who moves like this, given the time in seconds.
    fn watch(leash: Leash, aspect: f32, seconds: f32, player: impl Fn(f32) -> Vec3) -> Vec<Vec3> {
        let mut at = player(0.0);
        (1..=(seconds / DT).round() as usize)
            .map(|n| {
                at = leash.pull(at, player(n as f32 * DT), 5.0, aspect, DT);
                at
            })
            .collect()
    }

    #[test]
    fn it_rests_while_the_player_wobbles() {
        let wobble = |t: f32| Vec3::X * 0.8 * (t * TAU * 2.0).sin();
        let seen = watch(Leash::default(), WIDE, 5.0, wobble);
        assert!(seen.iter().all(|at| *at == Vec3::ZERO));
        // Swinging in a web as far as they ever do, it moves much less than they.
        let swing = |t: f32| Vec3::X * 1.4 * (t * TAU / 2.3).sin();
        let seen = watch(Leash::default(), WIDE, 20.0, swing);
        let widest = seen.iter().map(|at| at.x.abs()).fold(0.0, f32::max);
        assert!(widest < 0.45, "{widest}");
    }

    #[test]
    fn it_glides_after_somebody_who_leaves_and_keeps_them_in_sight() {
        let runs = |t: f32| Vec3::X * 12.0 * t;
        for (aspect, most) in [(WIDE, 2.75), (0.46, 1.04)] {
            let seen = watch(Leash::default(), aspect, 3.0, runs);
            for (n, at) in seen.iter().enumerate() {
                let behind = runs((n + 1) as f32 * DT).x - at.x;
                assert!((0.0..most + 0.01).contains(&behind), "{behind}");
            }
        }
        // It sets off gently, and never goes back.
        let walks = |t: f32| Vec3::X * 3.0 * t;
        let seen = watch(Leash::default(), WIDE, 3.0, walks);
        let steps: Vec<f32> = seen.windows(2).map(|two| two[1].x - two[0].x).collect();
        assert!(steps.iter().all(|step| *step >= 0.0));
        let jerk = steps.windows(2).map(|two| (two[1] - two[0]).abs());
        assert!(jerk.fold(0.0, f32::max) < 0.006);
    }

    #[test]
    fn it_falls_with_the_player() {
        let falls = |t: f32| Vec3::NEG_Y * 30.0 * t;
        let seen = watch(Leash::default(), WIDE, 2.0, falls);
        let above = seen.last().unwrap().y - falls(2.0).y;
        assert!((above - 1.0).abs() < 0.01, "{above}");
    }

    #[test]
    fn without_a_leash_it_is_always_on_the_player() {
        let tight = Leash {
            rests_within: 0.0,
            catches_up_in: 0.0,
        };
        let runs = |t: f32| Vec3::new(5.0, 1.0, 0.0) * t;
        let seen = watch(tight, WIDE, 1.0, runs);
        assert!(seen.last().unwrap().distance(runs(1.0)) < 1e-3);
    }
}
