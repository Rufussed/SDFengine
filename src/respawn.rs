//! How players get hurt, die and come back. What hurts them and how they fall is in `lab/life.rs` of the characters. This
//! says when weapons can find them, hands the dying over to the enemies, who do the rest of that in the same way, and
//! gives the dead a new body: after some seconds, or sooner if they jump.

use crate::{
    camera::Pov,
    cast::Launched,
    chase::Chase,
    input::PlayerInput,
    lab::LabState,
    on_foot::OnFoot,
    players::Player,
    ripples::{Ripples, SEA},
    settings::Settings,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;

/// Nobody comes back sooner than this, in seconds, or the jump that they died in would already count.
const SOONEST: f32 = 0.5;
/// Whoever fell into the sea is back after this, in seconds. The ripples have spread a little by then.
const AFTER_SPLASH: f32 = 2.0;
/// Whoever is dead and no higher than this above the sea fell into it, in metres.
const IN_SEA: f32 = 3.0;

/// How long somebody has been dead, in seconds.
#[derive(Component, Default)]
pub struct Dead(f32);

/// Limbs that were cut are only in the world to be seen, and to bleed.
pub fn hide_wounds(mut players: Query<(&Player, &mut OnFoot)>, mut simulation: ResMut<Simulation>) {
    for (_, mut body) in players.iter_mut().sort::<&Player>() {
        body.lab.hide_wounds(&mut simulation.0);
    }
}

pub fn show_wounds(mut players: Query<(&Player, &mut OnFoot)>, mut simulation: ResMut<Simulation>) {
    for (_, mut body) in players.iter_mut().sort::<&Player>() {
        body.lab.show_wounds(&mut simulation.0);
    }
}

/// Lets weapons find the players, if there is anything that could hit them: shots, or somebody else with a blade.
pub fn expose(
    mut players: Query<(&Player, &mut OnFoot)>,
    shots: Query<(), With<Launched>>,
    mut simulation: ResMut<Simulation>,
) {
    if shots.is_empty() && players.iter().len() < 2 {
        return;
    }
    for (_, mut body) in players.iter_mut().sort::<&Player>() {
        body.lab.expose(&mut simulation.0);
    }
}

/// Finds out what those did to them.
pub fn conceal(
    mut players: Query<(&Player, &mut OnFoot)>,
    mut simulation: ResMut<Simulation>,
    time: Res<Time>,
) {
    for (_, mut body) in players.iter_mut().sort::<&Player>() {
        body.lab.conceal(&mut simulation.0, time.delta_secs());
    }
}

/// Lets those die who have to, and the dead come back.
#[allow(clippy::type_complexity)]
pub fn end_and_begin(
    mut players: Query<(
        &Player,
        &PlayerInput,
        &mut OnFoot,
        &mut Dead,
        &mut Pov,
        &mut Chase,
    )>,
    mut state: ResMut<LabState>,
    mut ripples: ResMut<Ripples>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    let enemies = state.enemies();
    for (_, input, mut body, mut dead, mut pov, mut chase) in players.iter_mut().sort::<&Player>() {
        if let Some(dying) = body.lab.take_dying() {
            enemies.take_in(&simulation.0, dying);
        }
        if let Some(at) = body.lab.take_splash() {
            ripples.start(at.xz(), 1.0);
        }
        if !body.lab.is_dead(enemies) {
            dead.0 = 0.0;
            continue;
        }
        dead.0 += time.delta_secs();
        let is_in_sea = (body.stance()).is_some_and(|stance| stance.at.y < SEA + IN_SEA);
        let waits = if is_in_sea {
            AFTER_SPLASH.min(settings.respawns_after)
        } else {
            settings.respawns_after
        };
        if dead.0 >= waits || (input.jumps && dead.0 >= SOONEST) {
            body.respawn(&mut simulation.0, &mut pov, &mut chase);
        }
    }
}
