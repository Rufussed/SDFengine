//! The window of the desktop app that opens with a right click on an object. It shows what the substance of that is
//! like, and changes it: see `substances.rs`. With one on a player it shows what there is to change about those, which is
//! the same as in the panel.

use crate::{
    camera::Pov,
    controls,
    on_foot::OnFoot,
    panel::{self, FAINT, GREEN, Panel},
    players::{HasKeys, Player},
    saved::{Place, Saved},
    settings::{GROUPS, Settings},
    substances::Substances,
    weapons::Weapon,
};
use bevy::{prelude::*, window::PrimaryWindow};
use bevy_egui::{
    EguiContexts, EguiPrimaryContextPass,
    egui::{
        Align, Align2, Area, Button, Context, Id, Layout, RichText, ScrollArea, Slider, Stroke, Ui,
        Vec2,
    },
};
use sdfengine_bevy::simulation::Simulation;
use sdfengine_characters::ragdoll::fallen_player;
use sdfengine_core::{
    behaviour::{BREAKS_LIKE, Change, MOST_SOFT, Nature, TRAITS, Trait},
    ready::READY,
};

/// How far away something can be, in metres.
const REACH: f32 = 1000.0;
/// How wide what is in the window is, in points.
const WIDTH: f32 = 600.0;
const EDGE: f32 = 14.0;
/// A player is a pillar as thick as this for a click, and from so far below their middle to so far above it, in metres.
const PLAYER_RADIUS: f32 = 0.35;
const PLAYER_REACHES: [f32; 2] = [-1.0, 1.0];

pub struct SubstanceEditorPlugin;

impl Plugin for SubstanceEditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Editor>()
            .add_systems(Update, pick)
            .add_systems(EguiPrimaryContextPass, draw);
    }
}

/// What the window is about.
enum Target {
    Object(Nature),
    Player(Player),
    /// There is nothing to change, and this is why.
    Nothing(&'static str),
}

#[derive(Resource, Default)]
pub struct Editor {
    target: Option<Target>,
    /// The scene that it was opened in.
    scene: String,
    /// Whether the mouse was captured when it opened.
    took_mouse: bool,
    /// Whether that is to be so again now.
    pub gives_back: bool,
    /// What came of saving last, and whether that was about the settings of players.
    told: Option<(bool, String)>,
}

impl Editor {
    pub fn is_open(&self) -> bool {
        self.target.is_some()
    }

    /// Closes it. The mouse stays free.
    pub fn close(&mut self) {
        (self.target, self.told) = (None, None);
    }

    fn open(&mut self, target: Target, scene: &str) {
        if !self.is_open() {
            self.took_mouse = controls::mouse_captured();
        }
        self.close();
        self.target = Some(target);
        self.scene = scene.to_owned();
    }
}

/// Opens the window for what is under the crosshair, or under the pointer if the mouse is free.
fn pick(
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &Transform, &Pov), With<HasKeys>>,
    players: Query<(&Player, &OnFoot)>,
    simulation: Res<Simulation>,
    saved: Res<Saved>,
    mut substances: ResMut<Substances>,
    mut editor: ResMut<Editor>,
    mut panel: ResMut<Panel>,
) {
    if !buttons.just_pressed(MouseButton::Right) {
        return;
    }
    let middle = window.size() * 0.5;
    let at = if controls::mouse_captured() {
        middle
    } else {
        window.cursor_position().unwrap_or(middle)
    };
    let (camera, transform, pov) = *camera;
    let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), at) else {
        return;
    };
    // The camera is behind the player, and what is in between isn't meant.
    let from = ray.origin + *ray.direction * pov.distance();
    let hit = simulation.0.first_thing(from, *ray.direction, REACH);
    let far = hit.map_or(REACH, |(far, _)| far + pov.distance());
    // Somebody who lies on the ground is a ragdoll, which is a thing like any other.
    let fallen = |player: &Player| hit.is_some_and(|(_, t)| t == Some(fallen_player(player.0)));
    let standing = players.iter().filter_map(|(player, body)| {
        let stance = body.stance()?;
        let there = if fallen(player) {
            Some(far)
        } else {
            let there = to_pillar(ray.origin, *ray.direction, stance.at);
            there.filter(|there| stance.upright && *there < far)
        };
        Some((there?, *player))
    });
    let player = standing.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let target = match hit {
        _ if let Some((_, player)) = player => Target::Player(player),
        None => {
            editor.close();
            return;
        }
        Some((_, None)) => {
            Target::Nothing("This is fixed and unbreakable, so it has no substance.")
        }
        Some((far, Some(tower))) => match substances.nature(tower).cloned() {
            Some(nature) => {
                substances.near = Some(from + *ray.direction * far);
                Target::Object(nature)
            }
            None => Target::Nothing(
                "This didn't come with the scene, so it has no substance to change.",
            ),
        },
    };
    panel.is_open = false;
    editor.open(target, saved.scene());
}

/// How far along a line it meets a player whose middle is there, if it does.
fn to_pillar(from: Vec3, dir: Vec3, middle: Vec3) -> Option<f32> {
    let across = dir.with_y(0.0).length_squared();
    let to = middle - from;
    // Where it is closest to the axis. Looking straight down, that is the axis itself.
    let along = if across > 1e-6 {
        to.with_y(0.0).dot(dir) / across
    } else {
        to.y * dir.y
    };
    let off = dir * along - to;
    let is_beside = off.with_y(0.0).length() < PLAYER_RADIUS;
    let [low, high] = PLAYER_REACHES;
    (along > 0.0 && is_beside && (low..high).contains(&off.y)).then_some(along)
}

/// A name with a capital.
fn title(kind: &str) -> String {
    let mut letters = kind.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

fn draw(
    mut contexts: EguiContexts,
    mut editor: ResMut<Editor>,
    mut substances: ResMut<Substances>,
    mut saved: ResMut<Saved>,
    mut settings: ResMut<Settings>,
    weapon: Single<&Weapon, With<HasKeys>>,
) -> Result {
    let context = contexts.ctx_mut()?;
    let editor = &mut *editor;
    if editor.scene != saved.scene() {
        // What it is about is gone.
        editor.close();
    }
    let Some(target) = &editor.target else {
        return Ok(());
    };
    // Everything that has a substance, and maybe a player who it is that of.
    let nature = match target {
        Target::Object(nature) => Some(nature.clone()),
        Target::Player(player) => Some(substances.nature_of(*player).clone()),
        Target::Nothing(_) => None,
    };
    let mut closes = false;
    let mut told = None;
    let last = |is_settings: bool| {
        let last = editor.told.as_ref();
        last.filter(|(of, _)| *of == is_settings)
            .map(|(_, text)| text.as_str())
    };
    show(context, |ui| {
        let (name, about) = match target {
            Target::Nothing(why) => ("Nothing to change".into(), (*why).into()),
            Target::Object(nature) => (title(&nature.kind), describe(nature, &substances)),
            Target::Player(player) => (
                format!("Player {}", player.0 + 1),
                describe_player(&substances.change_to(&substances.nature_of(*player).kind)),
            ),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).size(20.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                closes = ui.button("Close").clicked();
            });
        });
        ui.label(RichText::new(about).color(FAINT));
        if let Some(nature) = &nature {
            ui.add_space(8.0);
            let done = draw_substance(ui, nature, &mut substances, &mut saved, last(false));
            told = done.map(|text| (false, text));
        }
        if let Target::Player(_) = target {
            let done = draw_player(ui, &mut settings, &mut saved, **weapon, last(true));
            told = told.take().or(done.map(|text| (true, text)));
        }
    });
    if told.is_some() {
        editor.told = told;
    }
    if closes {
        editor.close();
        editor.gives_back = editor.took_mouse;
    }
    Ok(())
}

/// All there is to change about the substance of something, and the buttons to save it. Returns what came of saving it.
pub fn draw_substance(
    ui: &mut Ui,
    nature: &Nature,
    substances: &mut Substances,
    saved: &mut Saved,
    told: Option<&str>,
) -> Option<String> {
    draw_swap(ui, nature, substances);
    draw_traits(ui, nature, substances);
    ui.add_space(8.0);
    draw_saving(ui, &nature.kind, substances, saved, told)
}

/// The settings of the panel that are about players. Returns what came of saving them.
fn draw_player(
    ui: &mut Ui,
    settings: &mut ResMut<Settings>,
    saved: &mut Saved,
    weapon: Weapon,
    told: Option<&str>,
) -> Option<String> {
    let mut changed = settings.clone();
    let mut done = None;
    for group in GROUPS.iter().filter(|group| group.is_about_player()) {
        let ask = panel::draw_group(ui, group, &mut changed, saved, weapon, told);
        done = done.or(ask.map(|ask| ask.carry_out(group, &mut changed, saved)));
    }
    settings.set_if_neq(changed);
    done
}

fn show(context: &Context, contents: impl FnOnce(&mut Ui)) {
    let window = context.content_rect();
    let width = WIDTH.min(window.width() - 2.0 * EDGE - 56.0);
    let height = window.height() - 2.0 * EDGE - 36.0;
    // To the right, so that the object in the middle of the screen stays in sight if there is room.
    let area = Area::new(Id::new("substance")).anchor(Align2::RIGHT_TOP, Vec2::new(-EDGE, EDGE));
    area.show(context, |ui| {
        panel::frame().show(ui, |ui| {
            panel::style(ui, width);
            // Without the least height, it would stay as low as it was when there was less in it.
            let scroll = ScrollArea::vertical().max_height(height);
            scroll.min_scrolled_height(height).show(ui, |ui| {
                ui.set_width(width);
                contents(ui);
            });
        });
    });
}

fn describe_player(change: &Change) -> String {
    match change.swap() {
        Some(ready) if ready.is_soft() => {
            format!(
                "Of {}, so they wobble and nothing knocks them over.",
                ready.name
            )
        }
        Some(ready) => format!("Of {}, so they don't bleed.", ready.name),
        None => "Of flesh and blood.".into(),
    }
}

/// Says what else changes along with the object.
fn describe(nature: &Nature, substances: &Substances) -> String {
    let count = substances.count(&nature.kind);
    let mut text = match count {
        0 => format!("For every {} that you throw.", nature.kind),
        1 => "The only object of this substance in the scene.".to_owned(),
        _ => format!("For all {count} objects of this substance in the scene."),
    };
    if nature.unbreakable {
        text += " This one is unbreakable, whatever its strength.";
    }
    let flex = nature.with(&substances.change_to(&nature.kind)).flex;
    if (count > MOST_SOFT || count == 0) && flex > 0.0 {
        text +=
            &format!(" Only the {MOST_SOFT} nearest become soft, because soft things are slow.");
    }
    text
}

/// The substances that it can be made of instead.
fn draw_swap(ui: &mut Ui, nature: &Nature, substances: &mut Substances) {
    let change = substances.change_to(&nature.kind);
    let now = change.swap().map(|ready| ready.name);
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = panel::GAP;
        let label = ui.horizontal(|ui| {
            ui.set_width(panel::LABEL_WIDTH);
            ui.label("Substance")
        });
        let is_live = substances.count(&nature.kind) == 0;
        label.inner.on_hover_text(if is_live {
            "Swaps all of it, with its look"
        } else {
            "Swaps all of it, with its look. Starts the scene again"
        });
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(now.is_none(), "as it was").clicked() && now.is_some() {
                chosen = Some(None);
            }
            for (place, ready) in READY.iter().enumerate() {
                let is_now = now == Some(ready.name);
                if nature.can_become(ready)
                    && ui.selectable_label(is_now, ready.name).clicked()
                    && !is_now
                {
                    chosen = Some(Some(place));
                }
            }
        });
    });
    if let Some(chosen) = chosen {
        // Back to what is saved, if that is the same substance.
        let saved = substances.saved_change_to(&nature.kind);
        let new = Change::swapped(chosen);
        let is_saved = saved.swap().map(|r| r.name) == new.swap().map(|r| r.name);
        substances.set_change(&nature.kind, if is_saved { saved } else { new });
    }
}

fn draw_traits(ui: &mut Ui, nature: &Nature, substances: &mut Substances) {
    let saved = substances.saved_change_to(&nature.kind);
    let mut change = substances.change_to(&nature.kind);
    let now = nature.with(&change);
    for (place, of) in TRAITS.iter().enumerate() {
        if !nature.can(place, &change) || (of.is_for_soft && now.flex == 0.0) {
            continue;
        }
        let shown = (of.get)(&now);
        let mut value = shown;
        ui.push_id(of.name, |ui| {
            let is_changed = change.get(place) != saved.get(place);
            if draw_trait(ui, of, &mut value, is_changed) {
                change.set(place, saved.get(place));
            } else if value != shown {
                change.set(place, Some(value));
            }
        });
    }
    if !nature.can_be_soft() && !nature.is_layer {
        ui.label(
            RichText::new("It can't be soft, because of what it is or will be attached to.")
                .color(FAINT),
        );
    }
    substances.set_change(&nature.kind, change);
}

/// Returns whether it is to go back to what is saved.
fn draw_trait(ui: &mut Ui, of: &Trait, value: &mut f32, is_changed: bool) -> bool {
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = panel::GAP;
        let label = ui.horizontal(|ui| {
            ui.set_width(panel::LABEL_WIDTH);
            ui.label(of.label)
        });
        label.inner.on_hover_text(of.note);
        if of.name == "breaks_like" {
            for (n, (name, _)) in BREAKS_LIKE.iter().enumerate() {
                ui.selectable_value(value, n as f32, *name);
            }
        } else {
            let digits = [1.0, 0.1].iter().filter(|&&s| of.step < s * 0.999);
            // It rounds what isn't on one of its steps, and that isn't a change.
            let steps = ((*value - of.least) / of.step).round();
            let shown = (of.least + steps * of.step).clamp(of.least, of.most);
            let mut new = shown;
            let slider = Slider::new(&mut new, of.least..=of.most)
                .step_by(f64::from(of.step))
                .fixed_decimals(digits.count())
                .logarithmic(of.is_wide)
                .suffix(format!(" {}", of.unit));
            if ui.add(slider).changed() && (new - shown).abs() > of.step * 0.25 {
                *value = new;
            }
        }
        let layout = Layout::right_to_left(Align::Center);
        let reset = |ui: &mut Ui| ui.add_visible(is_changed, Button::new("Reset").small());
        ui.with_layout(layout, reset).inner.clicked()
    });
    row.inner
}

/// The buttons that save it, as in the panel. Returns what came of that.
fn draw_saving(
    ui: &mut Ui,
    kind: &str,
    substances: &mut Substances,
    saved: &mut Saved,
    told: Option<&str>,
) -> Option<String> {
    let places = [(Place::Scene, "per scene"), (Place::Global, "global")];
    let is_saved = places.map(|(place, _)| substances.is_saved(saved, kind, place));
    let is_current = substances.change_to(kind) == substances.saved_change_to(kind);
    let mut done = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = panel::GAP;
        ui.set_min_height(24.0);
        ui.label(RichText::new("Save:").color(FAINT));
        let scene = format!(
            "Only for the scene that is showing, in {}",
            saved.file_name(Place::Scene)
        );
        let all = format!(
            "For this substance in all scenes that have nothing saved of their own, in {}",
            saved.file_name(Place::Global)
        );
        for (n, help) in [scene, all].into_iter().enumerate() {
            let (place, name) = places[n];
            let is_hidden = place == Place::Global && is_saved[0];
            let border = if is_saved[n] && is_current && !is_hidden {
                Stroke::new(2.0, GREEN)
            } else {
                Stroke::NONE
            };
            let button = Button::new(name)
                .stroke(border)
                .min_size(Vec2::new(90.0, 24.0));
            if ui.add(button).on_hover_text(help).clicked() {
                let text = if substances.change_to(kind).is_empty() && !is_saved.contains(&true) {
                    Ok("Nothing to save, all of it is as usual")
                } else {
                    substances.save(saved, kind, place).map(|()| "Saved")
                };
                done = Some(text);
            }
        }
        // First what counts most.
        if let Some(n) = is_saved.iter().position(|&is| is) {
            let (place, name) = places[n];
            let text = RichText::new(format!("Forget {name}")).color(FAINT);
            let button = ui.add(Button::new(text).frame(false));
            let button = button.on_hover_text("Takes what was saved out again");
            if button.clicked() {
                done = Some(substances.forget(saved, kind, place).map(|()| "Forgotten"));
            }
        }
        if let Some(told) = told {
            ui.label(RichText::new(told).color(GREEN));
        }
    });
    done.map(|done| match done {
        Ok(text) => text.to_owned(),
        Err(problem) => format!("Not saved. {problem}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_meets_a_player_from_head_to_toe() {
        let meets = |from: Vec3, to: Vec3| {
            to_pillar(from, (to - from).normalize(), Vec3::Y).map(|far| far.round())
        };
        let from = Vec3::new(0.0, 1.0, 5.0);
        assert_eq!(meets(from, Vec3::Y), Some(5.0));
        assert_eq!(meets(from, Vec3::Y * 1.9), Some(5.0));
        assert_eq!(meets(from, Vec3::Y * 2.2), None);
        assert_eq!(meets(from, Vec3::new(0.6, 1.0, 0.0)), None);
        // Not those behind, and from right above too.
        assert_eq!(meets(from, Vec3::new(0.0, 1.0, 9.0)), None);
        assert_eq!(meets(Vec3::Y * 9.0, Vec3::ZERO), Some(8.0));
    }
}
