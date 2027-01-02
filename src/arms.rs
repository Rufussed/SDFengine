//! What the player does with their arms: they swing along with the legs, hold the lightsaber, or reach out to
//! fire. This is where the hands want to be. `arms.rs` of the characters says how far they get.

use crate::{
    beam::Beam, camera::Pov, cast::Cast, input::PlayerInput, on_foot::OnFoot, players::Player,
    saber::Saber, weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;
use sdfengine_characters::{
    arms::{Arm, BONE, SHOULDER},
    hanging,
    lab::Stance,
    strides::Strides,
};
use sdfengine_core::{maths, timing};
use std::f32::consts::TAU;

/// How far the arms swing at a normal walk, in radians, and how much they are bent while they hang.
const SWING: f32 = 0.6;
const BEND: f32 = 0.35;
/// How far the upper arms of somebody who crouches reach forward, and how much more their elbows are bent, in radians.
const GUARDS: [f32; 2] = [0.35, 1.1];
/// How far the arms are thrown back before a jump, and forward as it starts, in radians.
const THROWN: [f32; 2] = [0.9, 1.2];
/// Where a hand goes to fire: this far to the side of the middle and below the shoulders, in metres.
const CAST_ASIDE: f32 = 0.12;
const CAST_BELOW: f32 = 0.1;

/// The arms as they are now. All of it is as seen by the player, from between their feet, with -z ahead.
#[derive(Component, Default)]
pub struct Arms {
    /// The left and the right one, unless there is nobody on their feet.
    pub now: Option<[Arm; 2]>,
    /// Where the blade points.
    blade: Vec3,
    /// Both one step ago.
    before: Option<([Arm; 2], Vec3)>,
    /// How far through their two steps the player is, in turns, and how briskly they walk, from 0 to 1.
    pub gait: (f32, f32),
}

impl Arms {
    /// The arms and the way of the blade for drawing, between the last two steps. See `OnFoot::seen`.
    pub fn seen(&self, share: f32) -> Option<([Arm; 2], Vec3)> {
        let now = self.now?;
        let Some((before, blade)) = self.before else {
            return Some((now, self.blade));
        };
        let arms = [0, 1].map(|n| Arm {
            shoulder: before[n].shoulder.lerp(now[n].shoulder, share),
            elbow: before[n].elbow.lerp(now[n].elbow, share),
            hand: before[n].hand.lerp(now[n].hand, share),
            palm: before[n].palm.lerp(now[n].palm, share),
            back: before[n].back.lerp(now[n].back, share),
        });
        let blade = blade.lerp(self.blade, share).normalize_or(self.blade);
        Some((arms, blade))
    }
}

/// The turn from the player to the world, and where they stand.
pub fn stand(body: &OnFoot, pov: &Pov) -> Option<(Vec3, Quat)> {
    let stance = body.stance().filter(|stance| stance.upright)?;
    let ahead = pov.ahead();
    let turn = Quat::from_rotation_y(maths::atan2(-ahead.x, -ahead.z));
    Some((stance.at - Vec3::Y, turn))
}

/// How far somebody is through their two steps, as their arms see it, and how much those swing. They swing all the way
/// from the speed `brisk` on.
pub fn gait(stance: &Stance, brisk: f32) -> (f32, f32) {
    if !stance.grounded {
        return (0.1, 0.8);
    }
    // The left leg is furthest ahead after a quarter of a turn.
    let phase = (stance.turns[1] + 0.25).fract();
    (phase, (stance.speed / brisk).min(1.0))
}

/// Where a hand is that hangs down from this shoulder and swings against the leg on its side. Somebody who crouches
/// holds it in front of them, and a jump throws it back and then forward.
pub fn hanging(side: f32, shoulder: Vec3, (phase, share): (f32, f32), stance: &Stance) -> Vec3 {
    let phase = phase + if side > 0.0 { 0.5 } else { 0.0 };
    let [reaches, bends] = GUARDS.map(|angle| angle * stance.ducked);
    let [back, forward] = THROWN;
    let thrown = forward * stance.released - back * stance.coiled;
    let angle = reaches + thrown - maths::sin(phase * TAU) * SWING * share;
    let down = |angle: f32| Vec3::new(side * 0.06, -maths::cos(angle), -maths::sin(angle)) * BONE;
    shoulder + down(angle) + down(angle + BEND + 0.5 * share + bends)
}

/// Where a hand is that is stretched out to where the player looks.
fn casting(side: f32, pitch: f32) -> Vec3 {
    let from = Vec3::new(side * CAST_ASIDE, SHOULDER.y - CAST_BELOW, 0.0);
    from + Quat::from_rotation_x(pitch) * Vec3::NEG_Z * 2.0 * BONE
}

/// Moves the arms by one step, after the walker.
#[allow(clippy::type_complexity)]
pub fn hold(
    mut players: Query<(
        &Player,
        &mut Arms,
        &mut OnFoot,
        &Saber,
        &Beam,
        &Cast,
        &PlayerInput,
    )>,
    mut simulation: ResMut<Simulation>,
) {
    let _time = timing::span("walking");
    for (_, mut arms, mut body, saber, beam, cast, input) in players.iter_mut().sort::<&Player>() {
        arms.before = arms.now.map(|now| (now, arms.blade));
        let Some((feet, turn)) = stand(&body, &input.pov) else {
            arms.now = None;
            // Takes the colliders away.
            body.hold(&mut simulation.0, Quat::IDENTITY, [Vec3::ZERO; 2]);
            continue;
        };
        let Some(stance) = body.stance() else {
            continue;
        };
        let Stance { lean, bend, .. } = stance;
        // As the player sees it.
        let lean = turn.inverse() * lean * turn;
        let pitch = maths::asin(input.pov.ahead().y);
        arms.blade = saber.grip(pitch).dir;
        let hands = [-1.0, 1.0].map(|side| {
            let shoulder = SHOULDER * Vec3::new(side, 1.0, 1.0);
            let shoulder = Strides::leaned(lean, shoulder);
            // Thrown forward or back if they swing in a web.
            let (way, share) = hanging::arms(bend);
            let thrown = shoulder + (way * 2.0 + Vec3::X * side * 0.3) * BONE;
            let hangs = hanging(side, shoulder, arms.gait, &stance).lerp(thrown, share);
            let hand = match input.weapon {
                Weapon::Lightsaber if side > 0.0 => saber.grip(pitch).hand,
                Weapon::Lightsaber => hangs,
                // Not while the beam comes from the camera.
                Weapon::LaserBeam if side > 0.0 && body.is_walking() => {
                    hangs.lerp(casting(side, pitch), beam.share())
                }
                Weapon::LaserBeam => hangs,
                _ => hangs.lerp(casting(side, pitch), cast.share()),
            };
            feet + turn * hand
        });
        let held = body.hold(&mut simulation.0, turn, hands);
        let back = turn.inverse();
        arms.now = held.map(|both| both.map(|arm| arm.map(|p| back * (p - feet))));
    }
}
