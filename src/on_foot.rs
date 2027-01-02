//! What one player does on their feet: whether they walk or fly, how their controls move the body, and how the camera
//! follows that. The body itself is `lab.rs` of the characters, and `figure.rs` draws it.

use crate::{
    camera::{self, Pov},
    chase::{Chase, Followed, View},
    input::PlayerInput,
    players::Player,
    ripples::SEA,
    settings::Settings,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;
use sdfengine_characters::{
    arms::Arm,
    lab::{Lab, Stance, life::LifeRules},
};
use sdfengine_core::{physics::World as Physics, timing};
use std::f32::consts::{PI, TAU};

/// How far above the walker's middle the camera looks, in metres. How far behind them it is, is in the settings.
const ABOVE: f32 = 1.6;
/// Whoever falls off the level is watched from this far above the sea on, in metres.
const STAYS_ABOVE_SEA: f32 = 50.0;
/// Whoever moves this far in one step, in metres, was put there.
const JUMPED: f32 = 2.0;

pub struct OnFootPlugin;

impl Plugin for OnFootPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, follow_walker.before(camera::fly));
    }
}

/// The body of a player, and whether they walk with it or fly.
#[derive(Component, Default)]
pub struct OnFoot {
    pub lab: Lab,
    /// How the walker stood one step ago.
    was: Option<Stance>,
    walks: bool,
    /// Whether the walker crouches.
    crouches: bool,
    /// Where the camera flew before it went behind the walker.
    flew_at: Option<Pov>,
    /// How it looked at them at first.
    looked: Option<Pov>,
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
            heaves: was.heaves + (stance.heaves - was.heaves) * share,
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

    /// Gives them a new body, where the old one started. `pov` and `chase` are their camera, which looks at that again as it
    /// did then.
    pub fn respawn(&mut self, physics: &mut Physics, pov: &mut Pov, chase: &mut Chase) {
        self.lab.respawn(physics);
        (self.was, self.crouches) = (None, false);
        *chase = Chase::default();
        if let Some(looked) = self.looked.clone().filter(|_| self.is_walking()) {
            *pov = looked;
        }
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

/// Goes from walking to flying and back, in any scene. The first time, somebody drops from where the camera is, or from
/// the edge of the level if it is past that.
pub fn swap_view(
    mut players: Query<(&Player, &PlayerInput, &mut OnFoot, &mut Pov)>,
    mut simulation: ResMut<Simulation>,
) {
    for (_, input, mut body, mut pov) in players.iter_mut().sort::<&Player>() {
        if body.is_walking() {
            body.crouches = input.crouches.unwrap_or(body.crouches ^ input.ducks);
        }
        if !input.swaps_view {
            continue;
        }
        body.walks = !body.walks;
        if body.walks && body.lab.walker.is_none() {
            let at = input.pov.transform().translation;
            let feet = Lab::above_floor(&simulation.0, at - Vec3::Y);
            body.lab.add_walker(&mut simulation.0, feet);
        }
        if let Some(before) = body.flew_at.take() {
            *pov = before;
        }
    }
}

/// Moves the walkers where the players want to go, as seen by their cameras.
pub fn walk(
    mut players: Query<(&Player, &PlayerInput, &mut OnFoot)>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    let _time = timing::span("walking");
    for (_, input, mut body) in players.iter_mut().sort::<&Player>() {
        let mut go = Vec2::ZERO;
        if body.is_walking() {
            let held = input.go;
            let ahead = input.pov.ahead();
            let ahead = Vec2::new(ahead.x, ahead.z).normalize_or(Vec2::NEG_Y);
            go = (ahead * held.y - ahead.perp() * -held.x).clamp_length_max(1.0);
            if input.runs {
                go *= settings.player.running;
            }
        }
        body.was = body.stance();
        body.lab.abilities = settings.player;
        body.lab.life_rules = LifeRules {
            // Bodies of jelly are put back where they started.
            sea: body.lab.soft_body.is_none().then_some(SEA),
            ..settings.life
        };
        let crouches = body.crouches;
        body.lab.crouch(crouches);
        let grasps = input.grasps && body.is_walking();
        // The right hand goes on holding the lightsaber, which would cut what it touches.
        body.lab
            .grasp([grasps, grasps && input.weapon != Weapon::Lightsaber]);
        (body.lab).walk(&mut simulation.0, go, input.jumps, time.delta_secs());
    }
}

/// Keeps the camera behind the walker. How is in `chase.rs`.
fn follow_walker(
    mut players: Query<(&mut OnFoot, &mut Pov, &mut Chase, &Projection)>,
    simulation: Res<Simulation>,
    steps: Res<Time<Fixed>>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    for (mut body, mut pov, mut chase, projection) in &mut players {
        let Some(engine) = simulation.0.engine.as_ref().filter(|_| body.is_walking()) else {
            *chase = Chase::default();
            continue;
        };
        let Some(stance) = body.seen(steps.overstep_fraction()) else {
            continue;
        };
        body.looked.get_or_insert_with(|| pov.clone());
        if stance.at.y < SEA + STAYS_ABOVE_SEA {
            // It stays up here, and looks after them.
            let eye = pov.transform().translation;
            let ahead = (stance.at - eye).normalize_or(Vec3::NEG_Y);
            *pov = Pov::looking(eye, ahead);
            continue;
        }
        let view = View {
            ahead: pov.ahead(),
            distance: settings.camera_distance,
            aspect: match projection {
                Projection::Perspective(view) => view.aspect_ratio,
                _ => 1.0,
            },
        };
        let walker = Followed {
            at: stance.at,
            above: ABOVE,
            on_feet: stance.grounded && stance.upright,
            ducks: stance.ducked > 0.0,
        };
        let dt = time.delta_secs();
        let seen = chase.step(engine, &settings.leash, &view, &walker, dt);
        body.flew_at.get_or_insert_with(|| pov.clone());
        pov.follow(seen.pivot, seen.distance, seen.player);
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
