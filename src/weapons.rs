//! Which weapon a tap fires. The weapons themselves are in `shots.rs` and `rifle.rs`.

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
    UltraCanon,
    AutoRifle,
}

impl Weapon {
    /// What its button says.
    fn name(self) -> &'static str {
        match self {
            Self::UltraCanon => "ultraCanon",
            Self::AutoRifle => "autoRifle",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::UltraCanon => Self::AutoRifle,
            Self::AutoRifle => Self::UltraCanon,
        }
    }
}

/// Goes to the next weapon when the page asks for it, and keeps the button's label right.
pub fn swap(mut weapon: ResMut<Weapon>) {
    if controls::take_swap_weapon() {
        *weapon = weapon.next();
    }
    // Also true the first time, which gives the button its first label.
    if weapon.is_changed() {
        controls::show_weapon(weapon.name());
    }
}
