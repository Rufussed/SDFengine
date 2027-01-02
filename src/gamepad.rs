//! Game controllers. This turns what is held on them into one [`Pad`], and the files that read the keys read that too.
//! Which button does what is decided here, and listed in `shortcuts.rs`. Bevy knows the buttons by where they are, so
//! they are in the same places on any make of controller. With two players, this also says whose controller is whose.

use crate::{
    controls,
    players::{HasKeys, Player},
};
use bevy::{
    input::{InputSystems, touch::Touches},
    prelude::*,
};

/// Sticks seldom rest exactly in the middle. Closer to it than this share of the way, they count as let go.
const DEAD: f32 = 0.15;
/// How fast a stick that is pushed all the way turns the camera sideways, and up or down, in radians a second.
const TURN: Vec2 = Vec2::new(3.0, 2.0);
/// The turning goes with this power of how far the stick is pushed, so that small pushes aim finely.
const TURN_POWER: f32 = 2.0;
/// The trigger fires once it is pulled this share of the way, and lets go again below the second one.
const PULLED: f32 = 0.4;
const LET_GO: f32 = 0.25;

pub struct GamepadPlugin;

impl Plugin for GamepadPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, read.after(InputSystems))
            .add_systems(Update, show_aim);
    }
}

/// What a player does with their controller in this frame. If they have several, all count.
#[derive(Component, Default, Clone, Debug, PartialEq)]
pub struct Pad {
    /// Where to walk or fly: right and forward, at most 1 long. Less for a stick that is only pushed a little.
    pub go: Vec2,
    /// How fast to turn the camera: to the left and up, in radians a second.
    pub turn: Vec2,
    /// Whether the trigger is held, and whether it was pulled just now.
    pub fires: bool,
    pub fired: bool,
    pub jumped: bool,
    /// Whether to crouch or to stand up, if either was asked for.
    pub crouches: Option<bool>,
    /// Whether the button to grasp things is held.
    pub grasps: bool,
    /// Whether to go from walking to flying, or back.
    pub swapped_view: bool,
    /// Whether to take the next weapon, or the one that was used before this.
    pub next_weapon: bool,
    pub last_weapon: bool,
    /// How many scenes to go forward.
    pub scene_step: isize,
    /// Whether it was used last, and not a finger or the mouse. Then there is a crosshair to aim with.
    pub aims: bool,
}

impl Pad {
    /// What these controllers do now, if this is what they did in the last frame.
    fn next<'a>(&self, pads: impl Iterator<Item = &'a Gamepad>) -> Self {
        let mut now = Self::default();
        let pulled = if self.fires { LET_GO } else { PULLED };
        for pad in pads {
            now.go += past_dead(pad.left_stick());
            let look = past_dead(pad.right_stick());
            let speed = look.length().powf(TURN_POWER);
            now.turn += look.normalize_or_zero() * speed * TURN * Vec2::new(-1.0, 1.0);
            let trigger = pad.get(GamepadButton::RightTrigger2).unwrap_or(0.0);
            now.fires |= trigger > pulled;
            now.jumped |= pad.just_pressed(GamepadButton::South);
            if pad.just_pressed(GamepadButton::DPadDown) {
                now.crouches = Some(true);
            } else if pad.just_pressed(GamepadButton::DPadUp) {
                now.crouches = Some(false);
            }
            now.swapped_view |= pad.just_pressed(GamepadButton::North);
            now.next_weapon |= pad.just_pressed(GamepadButton::East);
            now.last_weapon |= pad.just_pressed(GamepadButton::West);
            // The one without a 2 is the bumper.
            now.grasps |= pad.pressed(GamepadButton::RightTrigger);
            now.scene_step += isize::from(pad.just_pressed(GamepadButton::DPadRight));
            now.scene_step -= isize::from(pad.just_pressed(GamepadButton::DPadLeft));
        }
        now.go = now.go.clamp_length_max(1.0);
        now.turn = now.turn.clamp(-TURN, TURN);
        now.fired = now.fires && !self.fires;
        let is_used = now != Self::default();
        now.aims = self.aims || is_used;
        now
    }
}

/// Where a stick is, from 0 at the edge of the middle that doesn't count to 1.
fn past_dead(stick: Vec2) -> Vec2 {
    let share = ((stick.length() - DEAD) / (1.0 - DEAD)).clamp(0.0, 1.0);
    stick.normalize_or_zero() * share
}

/// Which player has the controller that was connected as number `n` of `pads`, for so many players. On their own, somebody
/// has all of them. Two have one each, in the order in which they were connected. If there is only one, it is the
/// second player's, as the first has the keyboard and the mouse.
fn owner(n: usize, pads: usize, players: usize) -> Option<u32> {
    match (players, pads) {
        (..=1, _) => Some(0),
        (_, 1) => Some(1),
        _ => (n < players).then_some(n as u32),
    }
}

fn read(
    mut players: Query<(&Player, &mut Pad, Has<HasKeys>)>,
    pads: Query<(Entity, &Gamepad)>,
    // Those that are connected, in that order.
    mut known: Local<Vec<Entity>>,
    touches: Res<Touches>,
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
) {
    known.retain(|&pad| pads.contains(pad));
    let mut new: Vec<Entity> = pads.iter().map(|(pad, _)| pad).collect();
    new.retain(|pad| !known.contains(pad));
    new.sort_unstable();
    known.append(&mut new);
    // Controllers also reach a window that is behind another one. Browsers look after that themselves, and there it
    // would be wrong to ask, as the page only has the focus once it was clicked. With two windows, either will do.
    let listens = cfg!(target_arch = "wasm32") || windows.iter().any(|window| window.focused);
    let is_clicked = touches.any_just_pressed() || buttons.get_just_pressed().len() > 0;
    let count = players.iter().count();
    for (player, mut pad, has_keys) in &mut players {
        let is_own = |n: usize| owner(n, known.len(), count) == Some(player.0);
        let own = known.iter().enumerate().filter(|(n, _)| is_own(*n));
        let own: Vec<&Gamepad> = own
            .filter_map(|(_, id)| Some(pads.get(*id).ok()?.1))
            .collect();
        *pad = pad.next(own.iter().copied().filter(|_| listens));
        if own.is_empty() || has_keys && is_clicked {
            pad.aims = false;
        }
    }
}

/// Has the page show its crosshair. The desktop app has its own, see `mouse.rs`.
fn show_aim(pad: Single<&Pad, With<HasKeys>>, mut shown: Local<bool>) {
    if pad.aims != *shown {
        *shown = pad.aims;
        controls::show_aim(pad.aims);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GamepadAxis::{LeftStickX, LeftStickY, RightStickX, RightStickY};

    /// A controller with its sticks and its trigger like this.
    fn pad(axes: &[(GamepadAxis, f32)], trigger: f32) -> Gamepad {
        let mut pad = Gamepad::default();
        for &(axis, value) in axes {
            pad.analog_mut().set(axis, value);
        }
        pad.analog_mut().set(GamepadButton::RightTrigger2, trigger);
        pad
    }

    #[test]
    fn each_player_gets_a_controller_and_a_single_one_goes_to_the_second() {
        let owners = |pads: usize, players| -> Vec<_> {
            (0..pads).map(|n| owner(n, pads, players)).collect()
        };
        assert_eq!(owners(3, 1), [Some(0); 3]);
        assert_eq!(owners(1, 2), [Some(1)]);
        assert_eq!(owners(2, 2), [Some(0), Some(1)]);
        assert_eq!(owners(3, 2), [Some(0), Some(1), None]);
    }

    #[test]
    fn sticks_walk_and_look() {
        let none = Pad::default();
        let resting = pad(&[(LeftStickX, 0.1), (RightStickY, -0.1)], 0.0);
        assert_eq!(none.next([&resting].into_iter()), none);
        let pushed = pad(&[(LeftStickY, 1.0), (RightStickX, 1.0)], 0.0);
        let now = none.next([&pushed].into_iter());
        assert_eq!((now.go, now.aims), (Vec2::Y, true));
        // To the right, as angles go to the left.
        assert_eq!(now.turn, Vec2::new(-TURN.x, 0.0));
        // Two of them aren't faster than one.
        assert_eq!(none.next([&pushed, &pushed].into_iter()), now);
        let half = pad(&[(LeftStickY, 0.5), (RightStickY, 0.5)], 0.0);
        let now = none.next([&half].into_iter());
        assert!(now.go.y > 0.3 && now.go.y < 0.5);
        assert!(now.turn.y > 0.0 && now.turn.y < 0.3 * TURN.y);
    }

    #[test]
    fn the_trigger_fires_once_each_time_it_is_pulled() {
        let mut now = Pad::default();
        let mut shots = Vec::new();
        for trigger in [0.1, 0.5, 1.0, 0.35, 0.5, 0.1, 0.9] {
            now = now.next([&pad(&[], trigger)].into_iter());
            shots.push((now.fired, now.fires));
        }
        let (shot, held, no) = ((true, true), (false, true), (false, false));
        assert_eq!(shots, [no, shot, held, held, held, no, shot]);
    }

    #[test]
    fn buttons_count_in_the_frame_they_are_pressed() {
        let mut pad = Gamepad::default();
        let press = |pad: &mut Gamepad, button| {
            pad.digital_mut().reset_all();
            pad.digital_mut().press(button);
            Pad::default().next([&*pad].into_iter())
        };
        assert!(press(&mut pad, GamepadButton::South).jumped);
        let down = press(&mut pad, GamepadButton::DPadDown).crouches;
        let up = press(&mut pad, GamepadButton::DPadUp).crouches;
        assert_eq!([down, up], [Some(true), Some(false)]);
        assert!(press(&mut pad, GamepadButton::North).swapped_view);
        assert!(press(&mut pad, GamepadButton::East).next_weapon);
        assert!(press(&mut pad, GamepadButton::West).last_weapon);
        assert_eq!(press(&mut pad, GamepadButton::DPadLeft).scene_step, -1);
        assert_eq!(press(&mut pad, GamepadButton::DPadRight).scene_step, 1);
        let grasps = press(&mut pad, GamepadButton::RightTrigger);
        assert!(grasps.grasps && grasps.scene_step == 0);
        // Held on, it does nothing more.
        pad.digital_mut().clear();
        assert!(
            Pad::default().next([&pad].into_iter()).grasps,
            "but this is held"
        );
        pad.digital_mut().release(GamepadButton::RightTrigger);
        assert_eq!(Pad::default().next([&pad].into_iter()), Pad::default());
    }
}
