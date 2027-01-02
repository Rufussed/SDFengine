//! Who plays. Everybody is one entity, which is also their camera, and everything that is theirs hangs on that: where they
//! look, their body, their weapon, and what they do with their controls. So nothing else has to know how many there are.
//! The second one comes and goes in `second_player.rs`.

use crate::{
    arms::Arms,
    beam::Beam,
    camera::Held,
    cast::Cast,
    chase::Chase,
    figure::OnScreen,
    gamepad::Pad,
    input::{Gathered, PlayerInput},
    made_of::MadeOf,
    on_foot::OnFoot,
    respawn::Dead,
    saber::Saber,
    weapons::{Memory, Weapon},
};
use bevy::prelude::*;

/// The colour of each player.
const COLORS: [Color; 2] = [
    Color::linear_rgb(0.05, 0.25, 0.8),
    Color::linear_rgb(0.8, 0.04, 0.03),
];

/// One of those who play, counted from 0.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[require(
    PlayerInput,
    Gathered,
    OnFoot,
    Chase,
    Dead,
    Weapon,
    Memory,
    Held,
    Cast,
    Saber,
    Beam,
    Arms,
    MadeOf,
    Pad,
    OnScreen
)]
pub struct Player(pub u32);

impl Player {
    /// How many there can be.
    pub const MOST: u32 = COLORS.len() as u32;

    pub fn color(self) -> Color {
        COLORS[self.0 as usize % COLORS.len()]
    }
}

/// Is on the one player who has the keyboard, the mouse, the touches, and the buttons of the page and the panel.
#[derive(Component)]
pub struct HasKeys;
