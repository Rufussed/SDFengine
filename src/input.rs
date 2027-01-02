//! What a player does, one step of the simulation at a time. Keys, buttons, touches and controllers are read once a frame
//! and gathered here, and everything that decides what happens reads only this. So the same inputs, step by step, play
//! the same game again: see `replay.rs`.

use crate::{
    aim::Sights,
    camera::{self, Held, Pov, Tap},
    controls,
    gamepad::Pad,
    lab::LabState,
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
        app.init_resource::<PlayerInput>()
            .init_resource::<Gathered>()
            .add_systems(
                RunFixedMainLoop,
                gather.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop),
            );
    }
}

/// What one player does in one step. It holds nothing about anybody else, and nothing that the simulation can find out
/// by itself.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct PlayerInput {
    /// Where to go: right and ahead as the player sees it, not yet limited to 1.
    pub go: Vec2,
    pub runs: bool,
    pub jumps: bool,
    /// Crouches, or stands up again. The other one says which, whatever they did before.
    pub ducks: bool,
    pub crouches: Option<bool>,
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
#[derive(Resource, Default)]
pub struct Gathered(PlayerInput);

fn gather(
    mut gathered: ResMut<Gathered>,
    (keys, pad, held): (Res<ButtonInput<KeyCode>>, Res<Pad>, Res<Held>),
    mut taps: MessageReader<Tap>,
    weapon: Res<Weapon>,
    sights: Sights,
    pov: Single<&Pov>,
) {
    let input = &mut gathered.0;
    let pointed = camera::key_direction(&keys);
    input.go = Vec2::new(pointed.x, pointed.z) + controls::direction() + pad.go;
    input.runs = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    input.jumps |= keys.just_pressed(KeyCode::Space) | controls::take_jump_button() | pad.jumped;
    input.ducks ^= keys.just_pressed(KeyCode::KeyX);
    input.crouches = pad.crouches.or(input.crouches);
    input.swaps_view ^= controls::take_walk_button()
        | pad.swapped_view
        | keys.any_just_pressed([KeyCode::KeyP, KeyCode::KeyV]);
    input.blasts |= keys.just_pressed(KeyCode::KeyB) | controls::take_blast_button();
    input.holds_fire = held.is_down();
    let aims = taps.read().filter_map(|Tap(at)| sights.at(*at));
    input.taps.extend(aims);
    let swung = Way::KEYS.iter().find(|(key, _)| keys.just_pressed(*key));
    input.swings = swung.map(|&(_, way)| way).or(input.swings);
    input.levels ^= keys.just_pressed(KeyCode::KeyH);
    input.weapon = *weapon;
    input.pov = pov.clone();
}

/// Starts a step: hands over what the player does in it, or what the tape says.
pub fn take(
    mut input: ResMut<PlayerInput>,
    mut gathered: ResMut<Gathered>,
    mut tape: ResMut<Tape>,
    lab: Res<LabState>,
    mut weapon: ResMut<Weapon>,
    mut pov: Single<&mut Pov>,
) {
    *input = gathered.0.clone();
    gathered.0.use_up();
    if let Some(played) = tape.next(&lab, &input) {
        // So that it also looks like that.
        weapon.set_if_neq(played.weapon);
        **pov = played.pov.clone();
        *input = played;
    }
}
