//! The panel of the desktop app, with all keys and everything that can be changed. The C key or the button at the
//! top left opens it. The web page draws its own, with the same contents: see `web/panel.js`. What is in it comes
//! from `shortcuts.rs` and `settings.rs`.

use crate::{
    controls,
    settings::{GROUPS, Group, Setting, Settings},
    shortcuts::{TOPICS, Topic},
    weapons::Weapon,
};
use bevy::prelude::*;
use bevy_egui::{
    EguiContexts, EguiGlobalSettings, EguiInput, EguiPlugin, EguiPreUpdateSet,
    EguiPrimaryContextPass,
    egui::{
        Align, Align2, Area, Button, Color32, Context, Event, FontId, Frame, Grid, Id, Key, Layout,
        Margin, RichText, ScrollArea, Sense, Slider, Stroke, TextWrapMode, Ui, Vec2,
        style::ScrollStyle,
    },
};

/// How far everything is from the edges of the window, and the height of the button with a gap below, in points.
const EDGE: f32 = 14.0;
const BELOW_BUTTON: f32 = 54.0;
/// How wide each of the two columns is, and the names of the settings in the second one.
const KEYS_WIDTH: f32 = 330.0;
const SETTINGS_WIDTH: f32 = 410.0;
const LABEL_WIDTH: f32 = 160.0;
const SLIDER_WIDTH: f32 = 130.0;

const BACK: Color32 = Color32::from_rgba_premultiplied(17, 26, 35, 246);
const KEY_BACK: Color32 = Color32::from_rgb(52, 68, 86);
const TEXT: Color32 = Color32::from_rgb(232, 238, 244);
const FAINT: Color32 = Color32::from_rgb(158, 174, 190);
const GREEN: Color32 = Color32::from_rgb(75, 227, 107);
const ACCENT: Color32 = Color32::from_rgb(255, 178, 84);

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default())
            .init_resource::<Panel>()
            .add_systems(Startup, keep_input_to_itself)
            .add_systems(
                PreUpdate,
                leave_tab_alone
                    .after(EguiPreUpdateSet::ProcessInput)
                    .before(EguiPreUpdateSet::BeginPass),
            )
            .add_systems(EguiPrimaryContextPass, draw);
    }
}

/// Whether the panel is open. `mouse.rs` opens and closes it, since the mouse has to be free meanwhile.
#[derive(Resource, Default)]
pub struct Panel {
    pub is_open: bool,
    /// Whether the mouse was captured when it opened.
    took_mouse: bool,
    /// Whether that is to be so again now.
    pub gives_back: bool,
}

impl Panel {
    pub fn toggle(&mut self, is_captured: bool) {
        self.is_open = !self.is_open;
        if self.is_open {
            self.took_mouse = is_captured;
        } else {
            self.gives_back = self.took_mouse;
        }
    }
}

/// Clicks on the panel shouldn't fire, and typing a number shouldn't change the scene.
fn keep_input_to_itself(mut egui: ResMut<EguiGlobalSettings>) {
    egui.enable_absorb_bevy_input_system = true;
}

fn draw(
    mut contexts: EguiContexts,
    mut panel: ResMut<Panel>,
    mut settings: ResMut<Settings>,
    mut weapon: ResMut<Weapon>,
) -> Result {
    let context = contexts.ctx_mut()?;
    if draw_button(context) {
        panel.toggle(false);
    }
    if !panel.is_open {
        let_go_of_keys(context);
        return Ok(());
    }
    // Only what really changes counts as a change, because a new cell size loads the scene again.
    let mut changed = settings.clone();
    let mut chosen = *weapon;
    let mut goes_on = false;
    let height = context.content_rect().height() - BELOW_BUTTON - EDGE;
    Area::new(Id::new("panel"))
        .anchor(Align2::LEFT_TOP, Vec2::new(EDGE, BELOW_BUTTON))
        .show(context, |ui| {
            let frame = Frame::new()
                .fill(BACK)
                .corner_radius(12)
                .inner_margin(Margin::same(18));
            frame.show(ui, |ui| {
                style(ui);
                let most = height - 36.0;
                let scroll = ScrollArea::vertical().max_height(most);
                scroll.min_scrolled_height(most).show(ui, |ui| {
                    let player = RichText::new("Player on / off (P)").strong();
                    let player = Button::new(player.size(14.0)).min_size(Vec2::new(150.0, 30.0));
                    if ui.add(player).clicked() {
                        controls::press_lab("walk");
                        goes_on = true;
                    }
                    ui.add_space(8.0);
                    ui.horizontal_top(|ui| {
                        column(ui, KEYS_WIDTH, draw_keys);
                        ui.add_space(24.0);
                        column(ui, SETTINGS_WIDTH, |ui| {
                            draw_weapons(ui, &mut chosen);
                            draw_settings(ui, &mut changed, chosen);
                        });
                    });
                });
            });
        });
    settings.set_if_neq(changed);
    weapon.set_if_neq(chosen);
    if goes_on {
        // The one who walks can go on at once.
        panel.toggle(false);
    }
    Ok(())
}

/// Tab swaps weapons. In the panel it would also choose a number to type, and that would then take all other keys
/// away from the game.
fn leave_tab_alone(mut inputs: Query<&mut EguiInput>) {
    for mut input in &mut inputs {
        let is_tab = |event: &Event| matches!(event, Event::Key { key: Key::Tab, .. });
        input.0.events.retain(|event| !is_tab(event));
    }
}

/// Gives the keys back to the game, if somebody was typing when the panel closed.
fn let_go_of_keys(context: &Context) {
    context.memory_mut(|memory| {
        if let Some(chosen) = memory.focused() {
            memory.surrender_focus(chosen);
        }
    });
}

fn column(ui: &mut Ui, width: f32, draw: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.set_width(width);
        draw(ui);
    });
}

fn style(ui: &mut Ui) {
    let style = ui.style_mut();
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.widgets.inactive.bg_fill = KEY_BACK;
    style.visuals.widgets.inactive.weak_bg_fill = KEY_BACK;
    style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.7);
    style.visuals.slider_trailing_fill = true;
    style.spacing.slider_width = SLIDER_WIDTH;
    style.spacing.scroll = ScrollStyle::solid();
}

/// Returns whether it was clicked.
fn draw_button(context: &mut Context) -> bool {
    // Clicks fire while the mouse is captured, wherever the pointer was before.
    let is_free = !controls::mouse_captured();
    let area = Area::new(Id::new("controls button"))
        .anchor(Align2::LEFT_TOP, Vec2::new(EDGE, EDGE))
        .interactable(is_free);
    let shown = area.show(context, |ui| {
        let text = RichText::new("Controls (C key)").color(Color32::WHITE);
        let button = Button::new(text.size(14.0).strong())
            .fill(Color32::from_rgba_unmultiplied(27, 42, 58, 150))
            .stroke(Stroke::new(1.5, Color32::from_white_alpha(200)))
            .corner_radius(10)
            .sense(Sense::CLICK)
            .wrap_mode(TextWrapMode::Extend)
            .min_size(Vec2::new(0.0, 32.0));
        ui.add(button).clicked()
    });
    shown.inner && is_free
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(20.0).strong());
    ui.add_space(4.0);
}

fn draw_keys(ui: &mut Ui) {
    heading(ui, "Keys");
    for topic in TOPICS.iter().filter(|topic| !topic.is_touch) {
        draw_topic(ui, topic);
    }
}

/// All weapons, with a green border around the one in hand.
fn draw_weapons(ui: &mut Ui, chosen: &mut Weapon) {
    const COLUMNS: usize = 3;
    const GAP: f32 = 8.0;
    heading(ui, "Weapons");
    let size = Vec2::new((SETTINGS_WIDTH + GAP) / COLUMNS as f32 - GAP, 30.0);
    let grid = Grid::new("weapons").spacing([GAP, GAP]);
    grid.show(ui, |ui| {
        for row in Weapon::ALL.chunks(COLUMNS) {
            for &weapon in row {
                let border = if weapon == *chosen {
                    Stroke::new(2.0, GREEN)
                } else {
                    Stroke::NONE
                };
                let button = Button::new(weapon.name()).stroke(border).min_size(size);
                if ui.add(button).clicked() {
                    *chosen = weapon;
                }
            }
            ui.end_row();
        }
    });
    ui.add_space(14.0);
}

fn draw_topic(ui: &mut Ui, topic: &Topic) {
    ui.add_space(8.0);
    ui.label(RichText::new(topic.title).color(ACCENT).strong());
    let grid = Grid::new(topic.title).num_columns(2).min_col_width(96.0);
    grid.spacing([12.0, 6.0]).show(ui, |ui| {
        for (keys, what) in topic.keys {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                keys.split(' ').for_each(|key| draw_key(ui, key));
            });
            ui.label(*what);
            ui.end_row();
        }
    });
}

/// A key as it looks on a keyboard.
fn draw_key(ui: &mut Ui, key: &str) {
    let margin = Margin::symmetric(7, 3);
    let frame = Frame::new().fill(KEY_BACK).corner_radius(5);
    frame.inner_margin(margin).show(ui, |ui| {
        ui.label(RichText::new(key).font(FontId::monospace(12.5)));
    });
}

fn draw_settings(ui: &mut Ui, settings: &mut Settings, weapon: Weapon) {
    ui.horizontal(|ui| {
        heading(ui, "Settings");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Reset all").clicked() {
                *settings = settings.default_here();
            }
        });
    });
    // What is in hand is what somebody most likely wants to change.
    let (in_hand, others): (Vec<_>, Vec<_>) =
        GROUPS.iter().partition(|group| group.is_in_hand(weapon));
    for group in in_hand.into_iter().chain(others) {
        draw_group(ui, group, settings, weapon);
    }
}

fn draw_group(ui: &mut Ui, group: &Group, settings: &mut Settings, weapon: Weapon) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(group.title()).color(ACCENT).strong());
        if group.is_in_hand(weapon) {
            ui.label(RichText::new("in hand").color(FAINT).small());
        }
    });
    let grid = Grid::new(group.title()).num_columns(3);
    grid.spacing([8.0, 4.0]).show(ui, |ui| {
        for setting in group.settings {
            draw_setting(ui, setting, settings);
            ui.end_row();
        }
    });
}

fn draw_slider(ui: &mut Ui, setting: &Setting, value: &mut f32) {
    let slider = Slider::new(value, setting.least..=setting.most)
        .step_by(f64::from(setting.step))
        .fixed_decimals(setting.digits())
        .logarithmic(setting.is_wide)
        .suffix(format!(" {}", setting.unit));
    ui.add(slider);
}

fn draw_setting(ui: &mut Ui, setting: &Setting, settings: &mut Settings) {
    let label = ui.scope(|ui| {
        ui.set_width(LABEL_WIDTH);
        ui.label(setting.label)
    });
    if !setting.note.is_empty() {
        label.inner.on_hover_text(setting.note);
    }
    let shown = setting.shown(settings);
    let mut value = shown;
    if setting.choices.is_empty() {
        draw_slider(ui, setting, &mut value);
    } else {
        ui.horizontal(|ui| {
            for (n, name) in setting.choices.iter().enumerate() {
                ui.selectable_value(&mut value, n as f32, *name);
            }
        });
    }
    if setting.is_other(value, shown) {
        setting.change(settings, value);
    }
    let is_changed = setting.is_changed(settings);
    let reset = ui.add_visible(is_changed, Button::new("Reset").small());
    if reset.clicked() {
        setting.change(settings, (setting.get)(&settings.default_here()));
    }
}
