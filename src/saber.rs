//! The lightsaber: I swings it from below to above, K from above to below, L from the left to the right and J
//! back, each through half a turn in front of the player. A tap swings it as well, another way each time. H holds
//! it straight ahead at the height of the shoulders, and lowers it again. It cuts whatever it touches, all the
//! time: see the engine's `saber.rs`. `arms.rs` moves the arm that holds it, and `figure.rs` draws it.

use crate::{
    arms::{self, Arms},
    camera::{Pov, Tap},
    on_foot::{self, OnFoot},
    players::{HasKeys, Player},
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{self, Simulation};
use sdfengine_core::saber::{Blade, Slash};
use std::f32::consts::{FRAC_PI_4, PI};

/// How long it takes to get to where a swing starts, to swing, and to come back, in seconds.
const RAISE: f32 = 0.12;
const SWING: f32 = 0.3;
const LOWER: f32 = 0.3;
/// How long it takes to hold it straight ahead, in seconds.
const LEVEL: f32 = 0.25;
/// It cuts once it moved this far, in metres. One that is held still cuts what moves into it, every so many steps.
const CUTS_EVERY: f32 = 0.04;
const STILL: u32 = 10;
/// If it is this far from where it was, somebody was moved there, and nothing is cut on the way.
const JUMPED: f32 = 3.0;
/// It gives off sparks once in so many steps.
const SPARKS_EVERY: u32 = 2;
/// Where the hand is while nothing happens: in front of the right hip. All of this is as seen by the player,
/// from between their feet, with -z ahead.
const REST: Vec3 = Vec3::new(0.32, 1.05, -0.35);
/// Where it is while the blade is held straight ahead.
const AHEAD: Vec3 = Vec3::new(0.24, 1.55, -0.55);
/// The point that the blade turns around in a swing, and how far the hand is from that.
const PIVOT: Vec3 = Vec3::new(0.12, 1.3, -0.05);
const REACH: f32 = 0.55;

pub struct SaberPlugin;

impl Plugin for SaberPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaberSize>()
            .add_systems(Update, start.after(weapons::swap))
            .add_systems(
                FixedUpdate,
                (move_on, arms::hold, cut)
                    .chain()
                    .after(on_foot::walk)
                    .before(simulation::step),
            );
    }
}

/// How long and how thick the blade is, in metres. Can be changed at any time.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SaberSize {
    pub length: f32,
    pub thickness: f32,
    /// How wide it cuts enemies, in metres. The rest is cut as wide as it is thick.
    pub in_limbs: f32,
}

impl Default for SaberSize {
    fn default() -> Self {
        Self {
            length: 2.0,
            thickness: 0.1,
            in_limbs: 0.05,
        }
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

#[derive(Component, Default)]
pub struct Saber {
    /// The swing that is going on, and the seconds since it started.
    swing: Option<(Way, f32)>,
    /// Whether it is to be held straight ahead, and how far it is on its way there, from 0 to 1.
    is_level: bool,
    level: f32,
    /// Where it cut last, and how many steps ago.
    last: Option<Blade>,
    steps: u32,
    /// Steps since it gave off sparks.
    dark: u32,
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

    fn level() -> Self {
        Self {
            hand: AHEAD,
            dir: Vec3::NEG_Z,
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
    /// How it is to be held right now, as seen by the player. Something may be in the way of the hand.
    pub fn grip(&self, pitch: f32) -> Grip {
        let rest = Grip::at_rest().towards(Grip::level(), self.level);
        let Some((way, time)) = self.swing else {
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

/// Starts a swing, unless one is still going on, or holds it straight ahead.
fn start(
    keys: Res<ButtonInput<KeyCode>>,
    mut taps: MessageReader<Tap>,
    mut players: Query<(Entity, &mut Saber, &Weapon, &OnFoot, Has<HasKeys>)>,
) {
    let fired: Vec<Entity> = taps.read().map(|tap| tap.by).collect();
    for (player, mut saber, weapon, body, has_keys) in &mut players {
        if *weapon != Weapon::Lightsaber || body.stance().is_none_or(|stance| !stance.upright) {
            saber.swing = None;
            continue;
        }
        let pressed = |key: KeyCode| has_keys && keys.just_pressed(key);
        if pressed(KeyCode::KeyH) {
            saber.is_level = !saber.is_level;
        }
        let ways = [
            (KeyCode::KeyI, Way::Up),
            (KeyCode::KeyK, Way::Down),
            (KeyCode::KeyL, Way::Right),
            (KeyCode::KeyJ, Way::Left),
        ];
        let mut way = (ways.into_iter()).find_map(|(key, way)| pressed(key).then_some(way));
        if way.is_none() && fired.contains(&player) {
            way = Some(Way::ALL[saber.taps % Way::ALL.len()]);
            saber.taps += 1;
        }
        let busy = (saber.swing).is_some_and(|(_, time)| time < RAISE + SWING);
        if let Some(way) = way.filter(|_| !busy) {
            saber.swing = Some((way, 0.0));
        }
    }
}

/// Moves the swing on.
fn move_on(mut sabers: Query<&mut Saber>, time: Res<Time>) {
    let dt = time.delta_secs();
    for mut saber in &mut sabers {
        let towards = if saber.is_level { dt } else { -dt };
        saber.level = (saber.level + towards / LEVEL).clamp(0.0, 1.0);
        if let Some((_, since)) = &mut saber.swing {
            *since += dt;
            if *since > RAISE + SWING + LOWER {
                saber.swing = None;
            }
        }
    }
}

/// Cuts what the blade went through since the last time. It starts from where the hand really is.
fn cut(
    mut players: Query<(&Player, &mut Saber, &Weapon, &OnFoot, &Arms, &Pov)>,
    mut simulation: ResMut<Simulation>,
    size: Res<SaberSize>,
) {
    for (_, mut saber, weapon, body, arms, pov) in players.iter_mut().sort::<&Player>() {
        let holds = *weapon == Weapon::Lightsaber;
        let (Some((feet, turn)), Some([_, arm]), true) = (arms::stand(body, pov), arms.now, holds)
        else {
            saber.last = None;
            continue;
        };
        let blade = Blade {
            hilt: feet + turn * arm.palm,
            dir: turn * saber.grip(pov.ahead().y.asin()).dir,
            length: size.length,
            thickness: size.thickness,
            in_limbs: size.in_limbs,
        };
        saber.steps += 1;
        saber.dark += 1;
        if saber.dark >= SPARKS_EVERY {
            saber.dark = 0;
            simulation.0.spark(&blade);
        }
        let last = saber.last.unwrap_or(blade);
        let moved = blade.moved(&last);
        if moved > CUTS_EVERY || saber.steps >= STILL {
            if moved < JUMPED {
                let (from, to) = (last, blade);
                simulation.0.slash(&Slash { from, to });
            }
            (saber.last, saber.steps) = (Some(blade), 0);
        }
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
        let level = Saber {
            level: 1.0,
            ..default()
        };
        assert!(level.grip(0.5).dir.distance(Vec3::NEG_Z) < 1e-5);
        assert!(Way::Right.dir(0.5, FRAC_PI_2).distance(Vec3::Y) < 1e-5);
    }
}
