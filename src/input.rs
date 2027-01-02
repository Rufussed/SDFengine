//! What a player does, one step of the simulation at a time. Keys, buttons, touches and controllers are read once a frame
//! and gathered here, and everything that decides what happens reads only this. So the same inputs, step by step, play
//! the same game again: see `replay.rs`.

use crate::{
    aim::Sights,
    camera::{self, Held, Pov, Tap},
    controls,
    gamepad::Pad,
    lab::LabState,
    on_foot::OnFoot,
    players::{HasKeys, Player},
    replay::Tape,
    saber::Way,
    weapons::Weapon,
};
use bevy::{
    app::{RunFixedMainLoop, RunFixedMainLoopSystems},
    prelude::*,
};

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            RunFixedMainLoop,
            gather.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop),
        );
    }
}

/// What one player does in one step. It holds nothing about anybody else, and nothing that the simulation can find out
/// by itself.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct PlayerInput {
    /// Where to go: right and ahead as the player sees it, not yet limited to 1.
    pub go: Vec2,
    pub runs: bool,
    pub jumps: bool,
    /// Crouches, or stands up again. The other one says which, whatever they did before.
    pub ducks: bool,
    pub crouches: Option<bool>,
    /// Holds on to what their hands reach, for as long as this is set, to push and pull it.
    pub grasps: bool,
    /// Goes from walking to flying, or back.
    pub swaps_view: bool,
    /// Shoots at the foot of the building.
    pub blasts: bool,
    /// Whether the button to fire is held down, for what lasts as long as that.
    pub holds_fire: bool,
    /// Where taps and clicks were aimed at. See [`Sights::at`].
    pub taps: Vec<Vec3>,
    /// The way to swing the lightsaber, and whether to hold it straight ahead or lower it.
    pub swings: Option<Way>,
    pub levels: bool,
    pub weapon: Weapon,
    /// Where they look from, and where to.
    pub pov: Pov,
}

impl PlayerInput {
    /// Forgets what only counts once.
    fn use_up(&mut self) {
        (self.jumps, self.swaps_view, self.blasts) = (false, false, false);
        (self.ducks, self.crouches) = (false, None);
        (self.swings, self.levels) = (None, false);
        self.taps.clear();
    }
}

/// What was done since the last step. There can be several frames between two steps, or several steps in a frame.
#[derive(Component, Default)]
pub struct Gathered(PlayerInput);

#[allow(clippy::type_complexity)]
fn gather(
    mut players: Query<(
        Entity,
        &mut Gathered,
        &Pad,
        &Held,
        &Weapon,
        &Pov,
        Has<HasKeys>,
    )>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut taps: MessageReader<Tap>,
    sights: Sights,
) {
    let taps: Vec<&Tap> = taps.read().collect();
    for (player, mut gathered, pad, held, weapon, pov, has_keys) in &mut players {
        let input = &mut gathered.0;
        (input.go, input.runs) = (pad.go, false);
        input.jumps |= pad.jumped;
        input.grasps = pad.grasps;
        input.crouches = pad.crouches.or(input.crouches);
        let mut swaps = pad.swapped_view;
        if has_keys {
            let pointed = camera::key_direction(&keys);
            input.go += Vec2::new(pointed.x, pointed.z) + controls::direction();
            input.runs = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
            input.grasps |= buttons.pressed(MouseButton::Middle) && controls::mouse_captured();
            input.jumps |= keys.just_pressed(KeyCode::Space) | controls::take_jump_button();
            input.ducks ^= keys.just_pressed(KeyCode::KeyX);
            swaps |= controls::take_walk_button()
                | keys.any_just_pressed([KeyCode::KeyP, KeyCode::KeyV]);
            input.blasts |= keys.just_pressed(KeyCode::KeyB) | controls::take_blast_button();
            let swung = Way::KEYS.iter().find(|(key, _)| keys.just_pressed(*key));
            input.swings = swung.map(|&(_, way)| way).or(input.swings);
            input.levels ^= keys.just_pressed(KeyCode::KeyH);
        }
        input.swaps_view ^= swaps;
        input.holds_fire = held.is_down();
        let own = taps.iter().filter(|tap| tap.by == player);
        input
            .taps
            .extend(own.filter_map(|tap| sights.at(player, tap.at)));
        input.weapon = *weapon;
        input.pov = pov.clone();
    }
}

/// Starts a step: hands over what the players do in it, or what the tape says.
#[allow(clippy::type_complexity)]
pub fn take(
    mut players: Query<(
        &Player,
        &mut PlayerInput,
        &mut Gathered,
        &OnFoot,
        &mut Weapon,
        &mut Pov,
    )>,
    mut tape: ResMut<Tape>,
    lab: Res<LabState>,
) {
    let mut players: Vec<_> = players.iter_mut().sort::<&Player>().collect();
    for (_, input, gathered, ..) in &mut players {
        **input = gathered.0.clone();
        gathered.0.use_up();
    }
    let inputs = players.iter().map(|(_, input, ..)| (**input).clone());
    let inputs: Vec<PlayerInput> = inputs.collect();
    let bodies: Vec<&OnFoot> = players.iter().map(|(_, _, _, body, ..)| *body).collect();
    let Some(played) = tape.next(lab.scene(), &bodies, &inputs) else {
        return;
    };
    for ((_, input, _, _, weapon, pov), played) in players.iter_mut().zip(played) {
        // So that it also looks like that.
        weapon.set_if_neq(played.weapon);
        **pov = played.pov.clone();
        **input = played;
    }
}
