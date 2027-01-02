//! Which weapon a tap fires. The weapons themselves are in `shots.rs`, `rifle.rs`,
//! `lobber.rs`, `trebuchet.rs`, `patches.rs`, `lab.rs`, `saber.rs`, `beam.rs`,
//! `fireball.rs` and `water_strike.rs`.

use crate::{
    camera::{self, Tap},
    controls,
    gamepad::Pad,
    patches,
    players::{HasKeys, Player},
    rifle,
    scenes::ctrl_held,
    settings::Settings,
};
use bevy::prelude::*;

pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, swap.after(camera::fly));
    }
}

/// What a player has in hand.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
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
    Fireball,
    WaterStrike,
}

impl Weapon {
    /// All of them, in the order in which they are swapped.
    pub const ALL: [Self; 11] = [
        Self::SingularityLauncher,
        Self::AutoRifle,
        Self::IcecreamLobber,
        Self::Trebuchet,
        Self::PatchGun,
        Self::CrateThrower,
        Self::RagdollThrower,
        Self::Lightsaber,
        Self::LaserBeam,
        Self::Fireball,
        Self::WaterStrike,
    ];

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
            Self::Fireball => "fireball",
            Self::WaterStrike => "waterStrike",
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
            Self::Fireball => settings.fireball.radius,
            Self::WaterStrike => settings.water_ball.radius,
            Self::Lightsaber | Self::LaserBeam => 0.0,
        }
    }

    /// How far in front of the camera what it fires appears if nobody walks, in metres. Crates would start in the camera.
    pub fn starts_ahead(self) -> f32 {
        match self {
            Self::CrateThrower | Self::RagdollThrower => 2.0,
            _ => 0.0,
        }
    }

    /// Whether it is a blade that cuts what it touches, and fires nothing.
    pub fn is_blade(self) -> bool {
        matches!(self, Self::Lightsaber | Self::LaserBeam)
    }

    fn next(self) -> Self {
        let all = Self::ALL;
        let now = all.iter().position(|&weapon| weapon == self);
        all[now.map_or(0, |now| (now + 1) % all.len())]
    }
}

/// Remembers which weapon was used before the one in hand, to go back and forth between two.
#[derive(Component, Default)]
pub struct Memory {
    in_hand: Weapon,
    /// Whether that was fired since it was taken in hand.
    is_used: bool,
    before: Option<Weapon>,
}

impl Memory {
    /// Notes what is in hand now. One that was only passed on the way to another doesn't count as used, unless the
    /// player went back from it on purpose.
    fn note(&mut self, now: Weapon, went_back: bool) {
        if now == self.in_hand {
            return;
        }
        let counts = self.is_used || went_back || self.before.is_none_or(|before| before == now);
        if counts {
            self.before = Some(self.in_hand);
        }
        (self.in_hand, self.is_used) = (now, false);
    }
}

/// Goes to the next weapon when its button, Tab or the controller's B is pressed, back to the one before for X, or to the one
/// picked on the page, and keeps the names on the page right. The desktop app has `weapon_tag.rs` for that.
pub fn swap(
    mut players: Query<(
        Entity,
        &Player,
        &mut Weapon,
        &mut Memory,
        &Pad,
        Has<HasKeys>,
    )>,
    mut taps: MessageReader<Tap>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    let fired: Vec<Entity> = taps.read().map(|tap| tap.by).collect();
    for (entity, player, mut weapon, mut memory, pad, has_keys) in &mut players {
        // The panel may have changed it.
        memory.note(*weapon, false);
        memory.is_used |= fired.contains(&entity);
        let mut is_next = pad.next_weapon;
        if has_keys {
            // With Alt, Ctrl or Cmd, Tab is on its way to another window or browser tab.
            let elsewhere =
                ctrl_held(&keys) || keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
            is_next |= keys.just_pressed(KeyCode::Tab) && !elsewhere;
            is_next |= controls::take_swap_weapon();
        }
        if is_next {
            *weapon = weapon.next();
        }
        if has_keys && let Some(name) = controls::take_chosen_weapon() {
            let named = Weapon::ALL.into_iter().find(|weapon| weapon.name() == name);
            *weapon = named.unwrap_or(*weapon);
        }
        memory.note(*weapon, false);
        if pad.last_weapon
            && let Some(before) = memory.before
        {
            *weapon = before;
            memory.note(before, true);
        }
        // Also true the first time, which gives the page its first label.
        if weapon.is_changed() {
            controls::show_weapon(player.0, weapon.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swapping_goes_through_all_of_them() {
        let mut weapon = Weapon::default();
        for expected in Weapon::ALL {
            assert_eq!(weapon, expected);
            weapon = weapon.next();
        }
        assert_eq!(weapon, Weapon::default());
    }

    #[test]
    fn x_goes_back_and_forth_between_the_two_used_last() {
        use Weapon::{AutoRifle, IcecreamLobber, SingularityLauncher, Trebuchet};
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .add_message::<Tap>()
            .add_plugins(WeaponsPlugin);
        let player = app.world_mut().spawn((Player(0), HasKeys)).id();
        let mut press = |button: &str| {
            *app.world_mut().get_mut::<Pad>(player).unwrap() = Pad {
                next_weapon: button == "B",
                last_weapon: button == "X",
                ..default()
            };
            if button == "fire" {
                app.world_mut().write_message(Tap {
                    by: player,
                    at: Vec2::ZERO,
                });
            }
            app.update();
            *app.world().get::<Weapon>(player).unwrap()
        };
        // There is none before the first.
        assert_eq!(press("X"), SingularityLauncher);
        assert_eq!(press("B"), AutoRifle);
        press("fire");
        // The lobber is only passed.
        assert_eq!(press("B"), IcecreamLobber);
        assert_eq!(press("B"), Trebuchet);
        for expected in [AutoRifle, Trebuchet, AutoRifle, Trebuchet] {
            assert_eq!(press("X"), expected);
        }
        // All the way round to the one it would go back to.
        for _ in 0..Weapon::ALL.len() - 2 {
            press("B");
        }
        assert_eq!(press("nothing"), AutoRifle);
        assert_ne!(press("X"), AutoRifle);
        assert_eq!(press("X"), AutoRifle);
    }

    #[test]
    fn tab_swaps_and_shift_or_alt_tab_does_not() {
        use Weapon::{AutoRifle, IcecreamLobber, SingularityLauncher};
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .add_message::<Tap>();
        app.add_plugins(WeaponsPlugin);
        let player = app.world_mut().spawn((Player(0), HasKeys)).id();
        // Holds these keys for a frame.
        let mut after = |held: &[KeyCode]| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            held.iter().for_each(|&key| keys.press(key));
            app.update();
            *app.world().get::<Weapon>(player).unwrap()
        };
        assert_eq!(after(&[KeyCode::ShiftLeft]), SingularityLauncher);
        assert_eq!(after(&[KeyCode::Tab]), AutoRifle);
        assert_eq!(after(&[KeyCode::AltLeft, KeyCode::Tab]), AutoRifle);
        // Also while running.
        assert_eq!(after(&[KeyCode::ShiftLeft, KeyCode::Tab]), IcecreamLobber);
    }
}
