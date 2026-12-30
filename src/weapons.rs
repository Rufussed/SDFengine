//! Which weapon a tap fires. The weapons themselves are in `shots.rs`, `rifle.rs`,
//! `lobber.rs`, `trebuchet.rs`, `patches.rs`, `lab.rs`, `saber.rs` and `beam.rs`.

use crate::{
    controls, patches, rifle,
    scenes::{ctrl_held, scene_step},
    shots,
};
use bevy::{input::keyboard::KeyboardInput, prelude::*};
use sdfengine_core::{scoops, trebuchet};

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
    fn name(self) -> &'static str {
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
    pub fn radius(self) -> f32 {
        match self {
            Self::SingularityLauncher => shots::BALL_RADIUS,
            Self::AutoRifle => rifle::BULLET_RADIUS,
            Self::IcecreamLobber => scoops::RADIUS,
            Self::Trebuchet => trebuchet::RADIUS,
            Self::PatchGun => patches::WIDTH * 0.5,
            // Half of a crate, and of a ragdoll, which starts upright.
            Self::CrateThrower => 0.5,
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

/// Goes to the next weapon when its button or Shift is pressed, and keeps the button's label right.
///
/// Many keyboards need Shift to type the + that goes to the next scene. Shift swaps at once, without
/// waiting for what follows, so the + then brings back `before_shift`: the weapon from before Shift
/// was pressed, as long as it is held.
pub fn swap(
    mut weapon: ResMut<Weapon>,
    keys: Res<ButtonInput<KeyCode>>,
    mut presses: MessageReader<KeyboardInput>,
    mut before_shift: Local<Option<Weapon>>,
) {
    const SHIFT: [KeyCode; 2] = [KeyCode::ShiftLeft, KeyCode::ShiftRight];
    // With Ctrl, Shift is on its way to a + that zooms the page.
    let shift = keys.any_just_pressed(SHIFT) && !ctrl_held(&keys);
    if shift {
        *before_shift = Some(*weapon);
    }
    if controls::take_swap_weapon() || shift {
        *weapon = weapon.next();
    }
    let stepped = presses.read().any(|press| scene_step(press, &keys) != 0);
    if stepped && let Some(before) = before_shift.take() {
        *weapon = before;
    }
    if !keys.any_pressed(SHIFT) {
        *before_shift = None;
    }
    // Also true the first time, which gives the button its first label.
    if weapon.is_changed() {
        controls::show_weapon(weapon.name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::{ButtonState, InputPlugin, keyboard::Key};

    /// Presses or releases a key, and gives the weapon after the next frame.
    fn after(app: &mut App, key_code: KeyCode, logical_key: Key, state: ButtonState) -> Weapon {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        *app.world().resource::<Weapon>()
    }

    #[test]
    fn shift_swaps_unless_it_types_a_plus() {
        use ButtonState::{Pressed, Released};
        use Weapon::{AutoRifle, SingularityLauncher};
        let mut app = App::new();
        app.add_plugins((InputPlugin, WeaponsPlugin));
        let shift = KeyCode::ShiftLeft;
        let plus = Key::Character("+".into());

        assert_eq!(after(&mut app, shift, Key::Shift, Pressed), AutoRifle);
        let typed = after(&mut app, KeyCode::Equal, plus.clone(), Pressed);
        assert_eq!(typed, SingularityLauncher);
        // A second + while Shift is still held changes nothing more.
        after(&mut app, KeyCode::Equal, plus.clone(), Released);
        let typed = after(&mut app, KeyCode::Equal, plus.clone(), Pressed);
        assert_eq!(typed, SingularityLauncher);
        after(&mut app, shift, Key::Shift, Released);

        // Nor does Shift for a + that zooms the page.
        after(&mut app, KeyCode::ControlLeft, Key::Control, Pressed);
        let zooming = after(&mut app, shift, Key::Shift, Pressed);
        assert_eq!(zooming, SingularityLauncher);
        after(&mut app, shift, Key::Shift, Released);
        after(&mut app, KeyCode::ControlLeft, Key::Control, Released);

        // Shift alone swaps for good, also if a + without Shift follows.
        assert_eq!(after(&mut app, shift, Key::Shift, Pressed), AutoRifle);
        assert_eq!(after(&mut app, shift, Key::Shift, Released), AutoRifle);
        let typed = after(&mut app, KeyCode::BracketRight, plus, Pressed);
        assert_eq!(typed, AutoRifle);
    }
}
