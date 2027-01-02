//! The panel of the desktop app, with all keys and everything that can be changed. The C key or the button at the
//! top left opens it. The web page draws its own, with the same contents: see `web/panel.js`. What is in it comes
//! from `shortcuts.rs` and `settings.rs`.

use crate::{
    controls,
    players::HasKeys,
    saved::{Place, Saved},
    second_player::SecondPlayer,
    settings::{About, GROUPS, Group, Setting, Settings},
    shortcuts::{TOPICS, Topic},
    substance_editor::{self, Editor},
    substances::Substances,
    weapons::Weapon,
};
use bevy::prelude::*;
use bevy_egui::{
    EguiContexts, EguiGlobalSettings, EguiInput, EguiPlugin, EguiPreUpdateSet,
    EguiPrimaryContextPass,
    egui::{
        Align, Align2, Area, Button, Color32, Context, Event, FontId, Frame, Grid, Id, Key, Label,
        Layout, Margin, RichText, ScrollArea, Sense, Slider, Stroke, TextWrapMode, Ui, Vec2,
        style::ScrollStyle,
    },
};

/// How far everything is from the edges of the window, and the height of the button with a gap below, in points.
const EDGE: f32 = 14.0;
const BELOW_BUTTON: f32 = 54.0;
/// How wide everything in the panel is at most, and the names, sliders and numbers of the settings in it.
const WIDTH: f32 = 880.0;
pub const LABEL_WIDTH: f32 = 230.0;
const NUMBER_WIDTH: f32 = 90.0;
const RESET_WIDTH: f32 = 50.0;
/// The keys are in columns above them, this wide at least, of which this much is for the keys themselves.
const KEYS_WIDTH: f32 = 250.0;
const KEY_WIDTH: f32 = 104.0;
pub const GAP: f32 = 8.0;

const BACK: Color32 = Color32::from_rgba_premultiplied(17, 26, 35, 246);
const KEY_BACK: Color32 = Color32::from_rgb(52, 68, 86);
const TEXT: Color32 = Color32::from_rgb(232, 238, 244);
pub const FAINT: Color32 = Color32::from_rgb(158, 174, 190);
pub const GREEN: Color32 = Color32::from_rgb(75, 227, 107);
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
    /// What came of saving last, and for which group.
    told: Option<(About, String)>,
    /// The same for what the weapon in hand throws.
    told_of_substance: Option<(Weapon, String)>,
}

impl Panel {
    pub fn toggle(&mut self, is_captured: bool) {
        self.is_open = !self.is_open;
        self.told = None;
        self.told_of_substance = None;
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
    mut saved: ResMut<Saved>,
    mut substances: ResMut<Substances>,
    player: Single<(&mut Weapon, &Transform), With<HasKeys>>,
    editor: Res<Editor>,
    mut second: ResMut<SecondPlayer>,
) -> Result {
    let (mut weapon, place) = player.into_inner();
    let context = contexts.ctx_mut()?;
    if draw_button(context) {
        panel.toggle(false);
    }
    if !panel.is_open {
        if !editor.is_open() {
            let_go_of_keys(context);
        }
        return Ok(());
    }
    // Only what really changes counts as a change, because a new cell size loads the scene again.
    let mut changed = settings.clone();
    let mut chosen = *weapon;
    let mut goes_on = false;
    let window = context.content_rect();
    let height = window.height() - BELOW_BUTTON - EDGE - 36.0;
    // The frame and the bar for scrolling take the rest.
    let width = WIDTH.min(window.width() - 2.0 * EDGE - 56.0);
    let mut asks = None;
    Area::new(Id::new("panel"))
        .anchor(Align2::LEFT_TOP, Vec2::new(EDGE, BELOW_BUTTON))
        .show(context, |ui| {
            frame().show(ui, |ui| {
                style(ui, width);
                let scroll = ScrollArea::vertical().max_height(height);
                scroll.min_scrolled_height(height).show(ui, |ui| {
                    ui.set_width(width);
                    let player = RichText::new("Player on / off (P)").strong();
                    let player = Button::new(player.size(14.0)).min_size(Vec2::new(150.0, 30.0));
                    let text = if second.is_wanted {
                        "Remove Player 2"
                    } else {
                        "Spawn Player 2"
                    };
                    let other = RichText::new(text).strong();
                    let other = Button::new(other.size(14.0)).min_size(Vec2::new(150.0, 30.0));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        if ui.add(player).clicked() {
                            controls::press_lab("walk");
                            goes_on = true;
                        }
                        let help = "Opens a second window, for another player with a game controller. Move it to \
                                    another monitor if there is one. With a single controller, player 2 has that.";
                        let mut other = ui.add(other);
                        if !second.is_wanted {
                            other = other.on_hover_text(help);
                        }
                        if other.clicked() {
                            second.is_wanted = !second.is_wanted;
                            goes_on = true;
                        }
                    });
                    ui.add_space(8.0);
                    draw_keys(ui, width);
                    draw_weapons(ui, width, &mut chosen);
                    let told = panel.told.as_ref();
                    asks = draw_in_hand(ui, &mut changed, &saved, chosen, told);
                    let last = panel.told_of_substance.as_ref();
                    let last = last.filter(|(weapon, _)| *weapon == chosen);
                    let last = last.map(|(_, text)| text.as_str());
                    let done = draw_thrown(
                        ui,
                        chosen,
                        &mut substances,
                        &mut saved,
                        place.translation,
                        last,
                    );
                    if let Some(done) = done {
                        panel.told_of_substance = Some((chosen, done));
                    }
                    ui.add_space(18.0);
                    let told = panel.told.as_ref();
                    let (ask, resets) = draw_settings(ui, &mut changed, &saved, chosen, told);
                    asks = asks.take().or(ask);
                    if resets {
                        substances.reset_thrown();
                    }
                });
            });
        });
    if let Some((group, ask)) = asks {
        let text = ask.carry_out(group, &mut changed, &mut saved);
        panel.told = Some((group.about, text));
    }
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

/// What is behind everything in a window.
pub fn frame() -> Frame {
    Frame::new()
        .fill(BACK)
        .corner_radius(12)
        .inner_margin(Margin::same(18))
}

pub fn style(ui: &mut Ui, width: f32) {
    let style = ui.style_mut();
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.widgets.inactive.bg_fill = KEY_BACK;
    style.visuals.widgets.inactive.weak_bg_fill = KEY_BACK;
    style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.7);
    style.visuals.slider_trailing_fill = true;
    style.spacing.slider_width = width - LABEL_WIDTH - NUMBER_WIDTH - RESET_WIDTH - 3.0 * GAP;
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

/// The keys by topic, in columns next to each other.
fn draw_keys(ui: &mut Ui, width: f32) {
    heading(ui, "Keys");
    let topics = || TOPICS.iter().filter(|topic| !topic.is_touch);
    // A title takes as much room as a key.
    let length = |topic: &Topic| topic.keys.len() + 1;
    let count = ((width / KEYS_WIDTH) as usize).clamp(1, topics().count());
    let total: usize = topics().map(length).sum();
    let mut columns = vec![Vec::new(); count];
    let mut before = 0;
    for topic in topics() {
        // By where its middle is.
        let middle = 2 * before + length(topic);
        columns[(middle * count / (2 * total)).min(count - 1)].push(topic);
        before += length(topic);
    }
    let each = (width - GAP * (count - 1) as f32) / count as f32;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for column in columns {
            ui.vertical(|ui| {
                ui.set_width(each);
                ui.spacing_mut().item_spacing.y = 6.0;
                column.iter().for_each(|topic| draw_topic(ui, topic));
            });
        }
    });
    ui.add_space(18.0);
}

/// All weapons, with a green border around the one in hand.
fn draw_weapons(ui: &mut Ui, width: f32, chosen: &mut Weapon) {
    /// How wide each is at least, in points.
    const LEAST: f32 = 130.0;
    let columns = (((width + GAP) / (LEAST + GAP)) as usize).max(1);
    heading(ui, "Weapons");
    let size = Vec2::new((width + GAP) / columns as f32 - GAP, 30.0);
    let grid = Grid::new("weapons").spacing([GAP, GAP]);
    grid.show(ui, |ui| {
        for row in Weapon::ALL.chunks(columns) {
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
    ui.add_space(4.0);
}

fn draw_topic(ui: &mut Ui, topic: &Topic) {
    ui.add_space(4.0);
    ui.label(RichText::new(topic.title).color(ACCENT).strong());
    for (keys, what) in topic.keys {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.horizontal(|ui| {
                ui.set_width(KEY_WIDTH);
                keys.split(' ').for_each(|key| draw_key(ui, key));
            });
            ui.add(Label::new(*what).wrap());
        });
    }
}

/// A key as it looks on a keyboard.
fn draw_key(ui: &mut Ui, key: &str) {
    let margin = Margin::symmetric(7, 3);
    let frame = Frame::new().fill(KEY_BACK).corner_radius(5);
    frame.inner_margin(margin).show(ui, |ui| {
        ui.label(RichText::new(key).font(FontId::monospace(12.5)));
    });
}

/// What somebody wants to have done with a group.
#[derive(Clone, Copy)]
pub enum Ask {
    Save(Place),
    Forget(Place),
}

impl Ask {
    /// Does it, and returns what came of that.
    pub fn carry_out(self, group: &Group, settings: &mut Settings, saved: &mut Saved) -> String {
        let (done, text) = match self {
            Self::Save(place) => (saved.save(group, place, settings), "Saved"),
            Self::Forget(place) => (saved.forget(group, place, settings), "Forgotten"),
        };
        match (done, self) {
            (Err(problem), _) => format!("Not saved. {problem}"),
            (Ok(()), Self::Save(place)) if !saved.has(group, place) => {
                "Nothing to save, all of it is as usual".into()
            }
            _ => text.to_owned(),
        }
    }
}

/// What there is to change about the weapon in hand, right below the grid of them. Returns what is to be saved, if a button
/// for that was clicked.
fn draw_in_hand(
    ui: &mut Ui,
    settings: &mut Settings,
    saved: &Saved,
    weapon: Weapon,
    told: Option<&(About, String)>,
) -> Option<(&'static Group, Ask)> {
    let in_hand = GROUPS.iter().filter(|group| group.is_in_hand(weapon));
    draw_groups(ui, in_hand, settings, saved, weapon, told)
}

/// What the weapon in hand throws is made of, if there is anything to change about that. Returns what came of saving it.
fn draw_thrown(
    ui: &mut Ui,
    weapon: Weapon,
    substances: &mut Substances,
    saved: &mut Saved,
    near: Vec3,
    told: Option<&str>,
) -> Option<String> {
    let nature = substances.thrown_by(weapon)?.clone();
    let before = substances.change_to(&nature.kind);
    ui.add_space(10.0);
    let title = format!("What a {} is made of", nature.kind);
    ui.label(RichText::new(title).color(ACCENT).strong());
    let done = ui.push_id("thrown", |ui| {
        substance_editor::draw_substance(ui, &nature, substances, saved, told)
    });
    if substances.change_to(&nature.kind) != before {
        // If not all of them can be soft, then those around the player.
        substances.near = Some(near);
    }
    done.inner
}

/// Everything but the weapons. Returns what is to be saved, if a button for that was clicked, and whether all of it goes
/// back to what is saved.
fn draw_settings(
    ui: &mut Ui,
    settings: &mut Settings,
    saved: &Saved,
    weapon: Weapon,
    told: Option<&(About, String)>,
) -> (Option<(&'static Group, Ask)>, bool) {
    let mut resets = false;
    ui.horizontal(|ui| {
        heading(ui, "Settings");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let reset = ui.button("Reset all");
            if reset.on_hover_text("Back to what is saved").clicked() {
                settings.clone_from(saved.usual());
                resets = true;
            }
        });
    });
    let others = GROUPS.iter().filter(|group| !group.is_about_weapon());
    let asks = draw_groups(ui, others, settings, saved, weapon, told);
    (asks, resets)
}

fn draw_groups(
    ui: &mut Ui,
    groups: impl Iterator<Item = &'static Group>,
    settings: &mut Settings,
    saved: &Saved,
    weapon: Weapon,
    told: Option<&(About, String)>,
) -> Option<(&'static Group, Ask)> {
    let mut asks = None;
    for group in groups {
        let told = told.filter(|(about, _)| *about == group.about);
        let told = told.map(|(_, text)| text.as_str());
        let ask = draw_group(ui, group, settings, saved, weapon, told);
        asks = asks.or(ask.map(|ask| (group, ask)));
    }
    asks
}

/// A group of settings with the buttons to save it. Returns whether one of those was clicked.
pub fn draw_group(
    ui: &mut Ui,
    group: &Group,
    settings: &mut Settings,
    saved: &Saved,
    weapon: Weapon,
    told: Option<&str>,
) -> Option<Ask> {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(group.title()).color(ACCENT).strong());
        if group.is_in_hand(weapon) {
            ui.label(RichText::new("in hand").color(FAINT).small());
        }
    });
    for setting in group.settings {
        ui.push_id(setting.id, |ui| {
            draw_setting(ui, setting, settings, saved.usual())
        });
    }
    draw_saving(ui, group, settings, saved, told)
}

/// The buttons that save a group. One has a green border while what is saved there is what the group is now.
fn draw_saving(
    ui: &mut Ui,
    group: &Group,
    settings: &Settings,
    saved: &Saved,
    told: Option<&str>,
) -> Option<Ask> {
    let mut ask = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        // So that the label is level with the buttons.
        ui.set_min_height(24.0);
        ui.label(RichText::new("Save:").color(FAINT));
        let scene = format!(
            "Only for the scene that is showing, in {}",
            saved.file_name(Place::Scene)
        );
        let all = format!(
            "For all scenes that have nothing saved of their own, in {}",
            saved.file_name(Place::Global)
        );
        for (place, name, help) in [
            (Place::Scene, "per scene", scene),
            (Place::Global, "global", all),
        ] {
            let border = if saved.is_up_to_date(group, place, settings) {
                Stroke::new(2.0, GREEN)
            } else {
                Stroke::NONE
            };
            let button = Button::new(name)
                .stroke(border)
                .min_size(Vec2::new(90.0, 24.0));
            if ui.add(button).on_hover_text(help).clicked() {
                ask = Some(Ask::Save(place));
            }
        }
        // First what counts most.
        let places = [(Place::Scene, "per scene"), (Place::Global, "global")];
        if let Some((place, name)) = places
            .into_iter()
            .find(|(place, _)| saved.has(group, *place))
        {
            let text = RichText::new(format!("Forget {name}")).color(FAINT);
            let button = ui.add(Button::new(text).frame(false));
            if button
                .on_hover_text("Takes what was saved out again")
                .clicked()
            {
                ask = Some(Ask::Forget(place));
            }
        }
        if let Some(told) = told {
            ui.label(RichText::new(told).color(GREEN));
        }
    });
    ask
}

fn draw_slider(ui: &mut Ui, setting: &Setting, value: &mut f32) {
    let slider = Slider::new(value, setting.least..=setting.most)
        .step_by(f64::from(setting.step))
        .fixed_decimals(setting.digits())
        .logarithmic(setting.is_wide)
        .suffix(format!(" {}", setting.unit));
    ui.add(slider);
}

fn draw_setting(ui: &mut Ui, setting: &Setting, settings: &mut Settings, usual: &Settings) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let label = ui.horizontal(|ui| {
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
            for (n, name) in setting.choices.iter().enumerate() {
                ui.selectable_value(&mut value, n as f32, *name);
            }
        }
        if setting.is_other(value, shown) {
            setting.change(settings, value);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let is_changed = setting.is_changed(settings, usual);
            if ui
                .add_visible(is_changed, Button::new("Reset").small())
                .clicked()
            {
                setting.change(settings, (setting.get)(usual));
            }
        });
    });
    if let Some(tells) = setting.tells {
        ui.horizontal(|ui| {
            ui.add_space(LABEL_WIDTH + GAP);
            ui.label(RichText::new(tells(settings)).color(FAINT).small());
        });
    }
}
