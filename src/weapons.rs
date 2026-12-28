//! Which weapon a tap fires. The weapons themselves are in `shots.rs`, `rifle.rs`,
//! `lobber.rs` and `trebuchet.rs`.

use crate::controls;
use bevy::prelude::*;

pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Weapon>().add_systems(Update, swap);
    }
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub enum Weapon {
    #[default]
    SingularityLauncher,
    AutoRifle,
    IcecreamLobber,
    Trebuchet,
}

impl Weapon {
    /// What its button says.
    fn name(self) -> &'static str {
        match self {
            Self::SingularityLauncher => "singularityLauncher",
            Self::AutoRifle => "autoRifle",
            Self::IcecreamLobber => "icecreamLobber",
            Self::Trebuchet => "trebuchet",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::SingularityLauncher => Self::AutoRifle,
            Self::AutoRifle => Self::IcecreamLobber,
            Self::IcecreamLobber => Self::Trebuchet,
            Self::Trebuchet => Self::SingularityLauncher,
        }
    }
}

/// Goes to the next weapon when its button or Shift is pressed, and keeps the button's label right.
pub fn swap(mut weapon: ResMut<Weapon>, keys: Res<ButtonInput<KeyCode>>) {
    let shift = keys.any_just_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if controls::take_swap_weapon() || shift {
        *weapon = weapon.next();
    }
    // Also true the first time, which gives the button its first label.
    if weapon.is_changed() {
        controls::show_weapon(weapon.name());
    }
}
