//! Which weapon a tap fires. The weapons themselves are in `shots.rs`, `rifle.rs`,
//! `lobber.rs`, `trebuchet.rs`, `patches.rs`, `lab.rs`, `saber.rs` and `beam.rs`.

use crate::{controls, patches, rifle, scenes::ctrl_held, settings::Settings};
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
    PatchGun,
    CrateThrower,
    RagdollThrower,
    Lightsaber,
    LaserBeam,
}

impl Weapon {
    /// What its button says.
    pub fn name(self) -> &'static str {
        match self {
            Self::SingularityLauncher => "singularityLauncher",
            Self::AutoRifle => "autoRifle",
            Self::IcecreamLobber => "icecreamLobber",
            Self::Trebuchet => "trebuchet",
            Self::PatchGun => "patchGun",
            Self::CrateThrower => "crateThrower",
            Self::RagdollThrower => "ragdollThrower",
            Self::Lightsaber => "lightsaber",
            Self::LaserBeam => "laserBeam",
        }
    }

    /// How big what it fires is, from the middle to the outside, in metres. A shot starts at least this far above
    /// the floor.
    pub fn radius(self, settings: &Settings) -> f32 {
        match self {
            Self::SingularityLauncher => settings.singularity.radius,
            Self::AutoRifle => rifle::bullet_radius(settings.hole),
            Self::IcecreamLobber => settings.scoop.radius,
            Self::Trebuchet => settings.stone.radius,
            Self::PatchGun => patches::WIDTH * 0.5,
            Self::CrateThrower => settings.cube.side * 0.5,
            // Half of a ragdoll, which starts upright.
            Self::RagdollThrower => 1.0,
            Self::Lightsaber | Self::LaserBeam => 0.0,
        }
    }

    /// Whether it is a blade that cuts what it touches, and fires nothing.
    pub fn is_blade(self) -> bool {
        matches!(self, Self::Lightsaber | Self::LaserBeam)
    }

    fn next(self) -> Self {
        match self {
            Self::SingularityLauncher => Self::AutoRifle,
            Self::AutoRifle => Self::IcecreamLobber,
            Self::IcecreamLobber => Self::Trebuchet,
            Self::Trebuchet => Self::PatchGun,
            Self::PatchGun => Self::CrateThrower,
            Self::CrateThrower => Self::RagdollThrower,
            Self::RagdollThrower => Self::Lightsaber,
            Self::Lightsaber => Self::LaserBeam,
            Self::LaserBeam => Self::SingularityLauncher,
        }
    }
}

/// Goes to the next weapon when its button or Tab is pressed, and keeps the button's label right.
pub fn swap(mut weapon: ResMut<Weapon>, keys: Res<ButtonInput<KeyCode>>) {
    // With Alt, Ctrl or Cmd, Tab is on its way to another window or browser tab.
    let elsewhere = ctrl_held(&keys) || keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let tab = keys.just_pressed(KeyCode::Tab) && !elsewhere;
    if controls::take_swap_weapon() || tab {
        *weapon = weapon.next();
    }
    // Also true the first time, which gives the button its first label.
    if weapon.is_changed() {
        controls::show_weapon(weapon.name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_swaps_and_shift_or_alt_tab_does_not() {
        use Weapon::{AutoRifle, IcecreamLobber, SingularityLauncher};
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.add_plugins(WeaponsPlugin);
        // Holds these keys for a frame.
        let mut after = |held: &[KeyCode]| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            held.iter().for_each(|&key| keys.press(key));
            app.update();
            *app.world().resource::<Weapon>()
        };
        assert_eq!(after(&[KeyCode::ShiftLeft]), SingularityLauncher);
        assert_eq!(after(&[KeyCode::Tab]), AutoRifle);
        assert_eq!(after(&[KeyCode::AltLeft, KeyCode::Tab]), AutoRifle);
        // Also while running.
        assert_eq!(after(&[KeyCode::ShiftLeft, KeyCode::Tab]), IcecreamLobber);
    }
}
