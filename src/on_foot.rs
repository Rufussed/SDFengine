//! What one player does on their feet: whether they walk or fly, how their controls move the body, and how the camera
//! follows that. The body itself is `lab.rs` of the characters, and `figure.rs` draws it.

use crate::{
    camera::{self, Pov},
    controls,
    gamepad::Pad,
    players::{HasKeys, Player},
    settings::Settings,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{self, Simulation};
use sdfengine_characters::{
    arms::Arm,
    lab::{Lab, Stance},
};
use sdfengine_core::{
    physics::World as Physics,
    rapier::rapier3d::prelude::{QueryFilter, Ray},
};
use std::f32::consts::{PI, TAU};

/// How far above the walker's middle the camera looks, in metres. How far behind them it is, is in the settings.
const ABOVE: f32 = 1.6;
/// The space between that place and a ceiling above somebody who crouches, in metres.
const BELOW_CEILING: f32 = 0.25;
/// Whoever moves this far in one step, in metres, was put there.
const JUMPED: f32 = 2.0;
/// How quickly the camera makes up for a step that the walker went up or down: this much of the way in a second.
const FOLLOWS: f32 = 7.0;

pub struct OnFootPlugin;

impl Plugin for OnFootPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, walk.before(simulation::step))
            .add_systems(
                Update,
                (choose_view, follow_walker).chain().before(camera::fly),
            );
    }
}

/// The body of a player, and whether they walk with it or fly.
#[derive(Component, Default)]
pub struct OnFoot {
    pub lab: Lab,
    /// How the walker stood one step ago.
    was: Option<Stance>,
    /// How far the camera lags behind the ups and downs of their steps, in metres, and how high they were last.
    bump: f32,
    was_seen_at: f32,
    walks: bool,
    jumps: bool,
    /// Whether the walker crouches.
    crouches: bool,
    /// How much lower the camera looks as something is above the walker, in metres.
    under: f32,
    /// Where the camera flew before it went behind the walker.
    flew_at: Option<Pov>,
}

impl OnFoot {
    /// Forgets the body, as its world is gone. Returns what it takes to go on as before in a new version of that.
    pub fn leave_world(&mut self) -> Before {
        let seat = self.lab.seat;
        let old = std::mem::take(self);
        self.lab.seat = seat;
        Before {
            feet: old.stance().map(|stance| stance.at - Vec3::Y),
            old,
        }
    }

    /// Goes on in the new world as `before`.
    pub fn go_on(&mut self, physics: &mut Physics, before: Before) {
        let Some(feet) = before.feet else { return };
        // A little higher, as the floor may be a little higher now.
        self.lab.add_walker(physics, feet + Vec3::Y * 0.1);
        let old = before.old;
        (self.walks, self.crouches, self.flew_at) = (old.walks, old.crouches, old.flew_at);
    }

    /// Walks from now on if there is a body, or else flies.
    pub fn begin(&mut self) {
        self.walks = self.lab.walker.is_some();
    }

    /// Gets a body, if there is none yet, and walks with that.
    pub fn stand_at(&mut self, physics: &mut Physics, feet: Vec3) {
        self.lab.add_walker(physics, feet);
        self.begin();
    }

    /// The one who walks, if there is anybody.
    pub fn stance(&self) -> Option<Stance> {
        self.lab.stance()
    }

    /// The same for drawing. The physics takes 60 steps a second, and many screens show more pictures than that,
    /// so this is between the last two steps. `share` is how far, from 0 to 1.
    pub fn seen(&self, share: f32) -> Option<Stance> {
        let stance = self.lab.stance()?;
        let Some(was) = self.was.filter(|was| was.at.distance(stance.at) < JUMPED) else {
            return Some(stance);
        };
        let legs = [0, 1].map(|n| was.legs[n].towards(&stance.legs[n], share));
        let at = was.at.lerp(stance.at, share);
        let turn = (stance.hips - was.hips + PI).rem_euclid(TAU) - PI;
        Some(Stance {
            at,
            legs,
            hips: was.hips + turn * share,
            lean: was.lean.slerp(stance.lean, share),
            bend: was.bend + (stance.bend - was.bend) * share,
            ducked: was.ducked + (stance.ducked - was.ducked) * share,
            coiled: was.coiled + (stance.coiled - was.coiled) * share,
            released: was.released + (stance.released - was.released) * share,
            ..stance
        })
    }

    /// The head of the ragdoll that the player is while they are knocked over.
    pub fn fallen_head(&self) -> Option<u32> {
        self.lab.fallen_head()
    }

    /// See [`Lab::hold`].
    pub fn hold(
        &mut self,
        physics: &mut Physics,
        facing: Quat,
        hands: [Vec3; 2],
    ) -> Option<[Arm; 2]> {
        self.lab.hold(physics, facing, hands)
    }

    pub fn is_walking(&self) -> bool {
        self.walks && self.lab.walker.is_some()
    }
}

/// How somebody was before the world changed.
pub struct Before {
    feet: Option<Vec3>,
    old: OnFoot,
}

/// P or V goes from walking to flying and back, in any scene. The first time, somebody drops from where the camera is, or from
/// the edge of the level if it is past that.
/// On a controller, Y does that. X crouches and stands up again, as the d-pad does down and up. Space or A jumps.
fn choose_view(
    keys: Res<ButtonInput<KeyCode>>,
    mut players: Query<(&Player, &mut OnFoot, &mut Pov, &Pad, Has<HasKeys>)>,
    mut simulation: ResMut<Simulation>,
) {
    for (_, mut body, mut pov, pad, has_keys) in players.iter_mut().sort::<&Player>() {
        let pressed = |key: KeyCode| has_keys && keys.just_pressed(key);
        let asked = pad.swapped_view || (has_keys && controls::take_walk_button());
        if asked || pressed(KeyCode::KeyP) || pressed(KeyCode::KeyV) {
            body.walks = !body.walks;
            if body.walks && body.lab.walker.is_none() {
                let at = pov.transform().translation;
                let feet = Lab::above_floor(&simulation.0, at - Vec3::Y);
                body.lab.add_walker(&mut simulation.0, feet);
            }
            if let Some(before) = body.flew_at.take() {
                *pov = before;
            }
        }
        if body.is_walking() {
            if pressed(KeyCode::KeyX) {
                body.crouches = !body.crouches;
            }
            body.crouches = pad.crouches.unwrap_or(body.crouches);
        }
        let on_page = has_keys && controls::take_jump_button();
        body.jumps |= pressed(KeyCode::Space) || on_page || pad.jumped;
    }
}

/// Moves the walker where the keys, the buttons or the controller's stick point, as seen by the camera. They run while Shift is held.
pub fn walk(
    keys: Res<ButtonInput<KeyCode>>,
    mut players: Query<(&Player, &mut OnFoot, &Pov, &Pad, Has<HasKeys>)>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    for (_, mut body, pov, pad, has_keys) in players.iter_mut().sort::<&Player>() {
        let jumps = std::mem::take(&mut body.jumps);
        let mut go = Vec2::ZERO;
        if body.is_walking() {
            let mut held = pad.go;
            if has_keys {
                let keys = camera::key_direction(&keys);
                held += Vec2::new(keys.x, keys.z) + controls::direction();
            }
            let ahead = pov.ahead();
            let ahead = Vec2::new(ahead.x, ahead.z).normalize_or(Vec2::NEG_Y);
            go = (ahead * held.y - ahead.perp() * -held.x).clamp_length_max(1.0);
            if has_keys && keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
                go *= settings.player.running;
            }
        }
        body.was = body.stance();
        body.lab.abilities = settings.player;
        let crouches = body.crouches;
        body.lab.crouch(crouches);
        (body.lab).walk(&mut simulation.0, go, jumps, time.delta_secs());
    }
}

/// Keeps the camera behind the walker, and out of walls.
fn follow_walker(
    mut players: Query<(&mut OnFoot, &mut Pov)>,
    simulation: Res<Simulation>,
    steps: Res<Time<Fixed>>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    let Some(engine) = simulation.0.engine.as_ref() else {
        return;
    };
    for (mut body, mut pov) in &mut players {
        if !body.is_walking() {
            continue;
        }
        let Some(stance) = body.seen(steps.overstep_fraction()) else {
            continue;
        };
        // On stairs, the body goes up step by step, and the camera glides.
        let rose = stance.at.y - body.was_seen_at;
        body.was_seen_at = stance.at.y;
        if stance.grounded && stance.upright && rose.abs() < 0.5 {
            body.bump += rose;
        }
        body.bump *= (-FOLLOWS * time.delta_secs()).exp();
        // Only walls that stand get in its way, and it sees past threads.
        let is_wall = |handle, _: &_| !engine.is_thread(handle);
        let fixed = QueryFilter::only_fixed().predicate(&is_wall);
        let queries = engine.rapier.query_pipeline_with_filter(fixed);
        // Whoever crouches can be where there is no room for it above them.
        let mut under = 0.0;
        if stance.ducked > 0.0 {
            let up = Ray::new(stance.at, Vec3::Y);
            let room = queries.cast_ray(&up, ABOVE + BELOW_CEILING, true);
            under = room.map_or(0.0, |(_, room)| ABOVE + BELOW_CEILING - room);
        }
        body.under += (under - body.under) * (1.0 - (-FOLLOWS * time.delta_secs()).exp());
        let pivot = stance.at + Vec3::Y * (ABOVE - body.bump - body.under);
        let back = Ray::new(pivot, -pov.ahead());
        let wanted = settings.camera_distance;
        let free = queries.cast_ray(&back, wanted, true);
        let distance = free.map_or(wanted, |(_, distance)| (distance - 0.3).max(0.5));
        body.flew_at.get_or_insert_with(|| pov.clone());
        pov.follow(pivot, distance);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_walker_is_drawn_between_two_steps_but_not_on_the_way_of_a_jump_in_place() {
        let mut physics = Physics::default();
        let mut state = OnFoot::default();
        state.lab.add_walker(&mut physics, Vec3::ZERO);
        state.was = state.stance();
        let before = state.was.unwrap().at;
        state.lab.add_walker(&mut physics, Vec3::X * 0.1);
        let seen = state.seen(0.5).unwrap();
        assert!(seen.at.distance(before + Vec3::X * 0.05) < 1e-5);
        assert!(
            seen.legs[0]
                .hip
                .distance(state.was.unwrap().legs[0].hip + Vec3::X * 0.05)
                < 1e-5
        );
        state.lab.add_walker(&mut physics, Vec3::X * 9.0);
        assert_eq!(state.seen(0.5).unwrap().at, before + Vec3::X * 9.0);
    }
}
