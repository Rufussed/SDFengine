//! The window of the desktop app that opens with a right click on an object. It shows what the substance of that is
//! like, and changes it: see `substances.rs`.

use crate::{
    camera::Pov,
    controls,
    panel::{self, FAINT, GREEN, Panel},
    players::HasKeys,
    saved::{Place, Saved},
    substances::Substances,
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
use sdfengine_core::{
    behaviour::{BREAKS_LIKE, Change, FLEX, MOST_SOFT, Nature, TRAITS, Trait},
    ready::READY,
};

/// How far away something can be, in metres.
const REACH: f32 = 1000.0;
/// How wide what is in the window is, in points.
const WIDTH: f32 = 600.0;
const EDGE: f32 = 14.0;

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
    /// What came of saving last.
    told: Option<String>,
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
    let target = match hit {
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
    let mut closes = false;
    let mut told = None;
    show(context, |ui| {
        let (name, about) = match target {
            Target::Nothing(why) => ("Nothing to change".into(), (*why).into()),
            Target::Object(nature) => (title(&nature.kind), describe(nature, &substances)),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).size(20.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                closes = ui.button("Close").clicked();
            });
        });
        ui.label(RichText::new(about).color(FAINT));
        if let Target::Object(nature) = target {
            ui.add_space(8.0);
            draw_swap(ui, nature, &mut substances);
            draw_traits(ui, nature, &mut substances);
            ui.add_space(8.0);
            let last = editor.told.as_deref();
            told = draw_saving(ui, &nature.kind, &mut substances, &mut saved, last);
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

/// Says what else changes along with the object.
fn describe(nature: &Nature, substances: &Substances) -> String {
    let count = substances.count(&nature.kind);
    let mut text = match count {
        0 => "For all crates that you throw.".to_owned(),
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
        let crates = substances.count(&nature.kind) == 0;
        label.inner.on_hover_text(if crates {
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
    if !nature.can(FLEX, &change) {
        ui.label(
            RichText::new("It can't be soft, because of what it is attached to.").color(FAINT),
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
