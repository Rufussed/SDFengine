//! What is at the bottom right of each player's window in the desktop app: the name of their weapon, and the button for the
//! next scene. The web page draws its own, see `index.html`. Only the first player has a mouse, so only theirs can be clicked.

use crate::{
    controls,
    panel::Panel,
    players::{HasKeys, Player},
    weapons::Weapon,
};
use bevy::{ecs::schedule::ScheduleLabel, prelude::*};
use bevy_egui::{
    EguiContext, EguiPrimaryContextPass, EguiSchedule,
    egui::{
        Align, Align2, Area, Button, Color32, Context, Id, Layout, RichText, Sense, Stroke,
        TextWrapMode, Vec2,
    },
};

/// How far they are from the edges of the window, how high each is, and the gap between them, in points.
const EDGE: f32 = 14.0;
const HEIGHT: f32 = 44.0;
const GAP: f32 = 10.0;

pub struct WeaponTagPlugin;

impl Plugin for WeaponTagPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(prepare_window)
            .add_systems(EguiPrimaryContextPass, draw_first)
            .add_systems(OtherWindowPass, draw_others);
    }
}

/// When the windows of everybody but the first player are drawn into.
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct OtherWindowPass;

/// The first player's window gets what it takes to draw such things by itself. All others need to ask for it.
fn prepare_window(new: On<Add<Player>>, players: Query<&Player>, mut commands: Commands) {
    if players.get(new.entity).is_ok_and(|player| player.0 > 0) {
        commands
            .entity(new.entity)
            .insert(EguiSchedule::new(OtherWindowPass));
    }
}

/// The panel would be in the same place.
fn draw_first(player: Single<(&mut EguiContext, &Weapon), With<HasKeys>>, panel: Res<Panel>) {
    if panel.is_open {
        return;
    }
    let (mut context, weapon) = player.into_inner();
    draw(context.get_mut(), *weapon, true);
}

fn draw_others(mut players: Query<(&mut EguiContext, &Weapon), Without<HasKeys>>) {
    for (mut context, weapon) in &mut players {
        draw(context.get_mut(), *weapon, false);
    }
}

fn draw(context: &Context, weapon: Weapon, has_mouse: bool) {
    // Clicks fire while the mouse is captured, wherever the pointer was before.
    let is_free = has_mouse && !controls::mouse_captured();
    let button = |text: &str| {
        let text = RichText::new(text).color(Color32::WHITE);
        Button::new(text.size(16.0).strong())
            .fill(Color32::from_rgba_unmultiplied(27, 42, 58, 102))
            .stroke(Stroke::new(1.5, Color32::from_white_alpha(200)))
            .corner_radius(14)
            .sense(if is_free {
                Sense::CLICK
            } else {
                Sense::hover()
            })
            .wrap_mode(TextWrapMode::Extend)
            .min_size(Vec2::new(0.0, HEIGHT))
    };
    Area::new(Id::new("weapon tag"))
        .anchor(Align2::RIGHT_BOTTOM, Vec2::splat(-EDGE))
        .interactable(is_free)
        .show(context, |ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            ui.spacing_mut().button_padding.x = 18.0;
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                if ui.add(button(weapon.name())).clicked() {
                    controls::swap_weapon();
                }
                if has_mouse && ui.add(button("Next ›")).clicked() {
                    controls::next_scene();
                }
            });
        });
}
