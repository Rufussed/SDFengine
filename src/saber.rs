//! The lightsaber: I swings it from below to above, K from above to below, L from the left to the right and J
//! back, each through half a turn in front of the player. A tap swings it as well, another way each time. What
//! it cuts is up to the engine's `saber.rs`, and `figure.rs` draws it.

use crate::{
    camera::{Pov, Tap},
    city::{self, Simulation},
    lab::LabState,
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_core::saber::Slash;
use std::f32::consts::{FRAC_PI_4, PI};

/// How long it takes to get to where a swing starts, to swing, and to come back, in seconds.
const RAISE: f32 = 0.12;
const SWING: f32 = 0.3;
const LOWER: f32 = 0.3;
/// A swing is cut in this many parts, because each one takes a while in a big grid.
const PARTS: u32 = 6;
/// Where the hand is while nothing happens: in front of the right hip. All of this is as seen by the player,
/// from between their feet, with -z ahead.
const REST: Vec3 = Vec3::new(0.32, 1.05, -0.35);
/// The point that the blade turns around in a swing, and how far the hand is from that.
const PIVOT: Vec3 = Vec3::new(0.12, 1.3, -0.05);
const REACH: f32 = 0.55;

pub struct SaberPlugin;

impl Plugin for SaberPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Saber>()
            .add_systems(Update, start.after(weapons::swap))
            .add_systems(FixedUpdate, swing.before(city::step));
    }
}

/// The four ways to swing it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Up,
    Down,
    Right,
    Left,
}

impl Way {
    const ALL: [Self; 4] = [Self::Right, Self::Left, Self::Up, Self::Down];

    /// Where the blade points, from 0 at the start to 1 at the end. `pitch` is how far up the player
    /// looks, and tilts the swings to the side.
    fn dir(self, share: f32, pitch: f32) -> Vec3 {
        let angle = (share - 0.5) * PI;
        match self {
            Self::Up => Vec3::new(0.0, angle.sin(), -angle.cos()),
            Self::Down => Vec3::new(0.0, -angle.sin(), -angle.cos()),
            Self::Right | Self::Left => {
                let side = if self == Self::Right { 1.0 } else { -1.0 };
                Quat::from_rotation_x(pitch) * Vec3::new(side * angle.sin(), 0.0, -angle.cos())
            }
        }
    }
}

#[derive(Resource, Default)]
pub struct Saber {
    /// The swing that is going on, the seconds since it started, and how many parts are cut.
    swing: Option<(Way, f32, u32)>,
    /// Counts taps.
    taps: usize,
}

/// Where the hand is, and where the blade points.
#[derive(Clone, Copy)]
pub struct Grip {
    pub hand: Vec3,
    pub dir: Vec3,
}

impl Grip {
    fn at_rest() -> Self {
        Self {
            hand: REST,
            dir: Quat::from_rotation_x(FRAC_PI_4) * Vec3::NEG_Z,
        }
    }

    fn swung(way: Way, share: f32, pitch: f32) -> Self {
        let dir = way.dir(share, pitch);
        Self {
            hand: PIVOT + dir * REACH,
            dir,
        }
    }

    /// From one to the other, slower at both ends.
    fn towards(self, to: Self, share: f32) -> Self {
        let share = share.clamp(0.0, 1.0);
        let share = share * share * (3.0 - 2.0 * share);
        let turn = Quat::IDENTITY.slerp(Quat::from_rotation_arc(self.dir, to.dir), share);
        Self {
            hand: self.hand.lerp(to.hand, share),
            dir: turn * self.dir,
        }
    }
}

impl Saber {
    /// How it is held right now, as seen by the player.
    pub fn grip(&self, pitch: f32) -> Grip {
        let rest = Grip::at_rest();
        let Some((way, time, _)) = self.swing else {
            return rest;
        };
        if time < RAISE {
            rest.towards(Grip::swung(way, 0.0, pitch), time / RAISE)
        } else if time < RAISE + SWING {
            Grip::swung(way, (time - RAISE) / SWING, pitch)
        } else {
            let back = (time - RAISE - SWING) / LOWER;
            Grip::swung(way, 1.0, pitch).towards(rest, back)
        }
    }
}

/// Starts a swing, unless one is still cutting.
fn start(
    keys: Res<ButtonInput<KeyCode>>,
    mut taps: MessageReader<Tap>,
    weapon: Res<Weapon>,
    lab: Res<LabState>,
    mut saber: ResMut<Saber>,
) {
    let tapped = taps.read().count() > 0;
    if *weapon != Weapon::Lightsaber || lab.stance().is_none_or(|stance| !stance.upright) {
        saber.swing = None;
        return;
    }
    let ways = [
        (KeyCode::KeyI, Way::Up),
        (KeyCode::KeyK, Way::Down),
        (KeyCode::KeyL, Way::Right),
        (KeyCode::KeyJ, Way::Left),
    ];
    let pressed = ways.iter().find(|(key, _)| keys.just_pressed(*key));
    let mut way = pressed.map(|&(_, way)| way);
    if way.is_none() && tapped {
        way = Some(Way::ALL[saber.taps % Way::ALL.len()]);
        saber.taps += 1;
    }
    let busy = (saber.swing).is_some_and(|(_, time, _)| time < RAISE + SWING);
    if let Some(way) = way.filter(|_| !busy) {
        saber.swing = Some((way, 0.0, 0));
    }
}

/// Moves the blade on, and cuts what it went through.
fn swing(
    mut saber: ResMut<Saber>,
    mut simulation: ResMut<Simulation>,
    lab: Res<LabState>,
    pov: Single<&Pov>,
    time: Res<Time>,
) {
    let (Some((way, since, cut)), Some(stance)) = (&mut saber.swing, lab.stance()) else {
        return;
    };
    *since += time.delta_secs();
    let share = ((*since - RAISE) / SWING).clamp(0.0, 1.0);
    let ahead = pov.ahead();
    let turn = Quat::from_rotation_y((-ahead.x).atan2(-ahead.z));
    // Rounding shouldn't leave out the last one.
    let due = (share * PARTS as f32 + 1e-3) as u32;
    while *cut < due {
        let dir = |n: u32| turn * way.dir(n as f32 / PARTS as f32, ahead.y.asin());
        simulation.0.slash(&Slash {
            pivot: stance.at + turn * (PIVOT - Vec3::Y),
            from: dir(*cut),
            to: dir(*cut + 1),
            hilt: REACH,
        });
        *cut += 1;
    }
    if *since > RAISE + SWING + LOWER {
        saber.swing = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn each_way_goes_where_its_key_says() {
        let ends = |way: Way| (way.dir(0.0, 0.0), way.dir(1.0, 0.0));
        let close = |(a, b): (Vec3, Vec3), from: Vec3, to: Vec3| {
            assert!(a.distance(from) < 1e-5 && b.distance(to) < 1e-5, "{a} {b}");
        };
        close(ends(Way::Up), Vec3::NEG_Y, Vec3::Y);
        close(ends(Way::Down), Vec3::Y, Vec3::NEG_Y);
        close(ends(Way::Right), Vec3::NEG_X, Vec3::X);
        close(ends(Way::Left), Vec3::X, Vec3::NEG_X);
        for way in Way::ALL {
            assert!(way.dir(0.5, 0.0).distance(Vec3::NEG_Z) < 1e-5);
        }
        let half_up = Vec3::new(0.0, FRAC_PI_4.sin(), -FRAC_PI_4.cos());
        assert!(Saber::default().grip(0.0).dir.distance(half_up) < 1e-5);
        assert!(Way::Right.dir(0.5, FRAC_PI_2).distance(Vec3::Y) < 1e-5);
    }
}
