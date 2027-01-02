//! What was changed about the substances of the showing scene, and where that goes. The engine's `behaviour.rs` knows
//! what can be changed and does it. Here is what is to be different, as long as the game runs and in
//! the `-overrides.txt` files beside the levels, see `saved.rs`. The window to change it with is `substance_editor.rs`.

// Without that window, the page only shows what is saved.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use crate::saved::{Place, Saved};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{self, Simulation};
use sdfengine_core::{
    behaviour::{Behaviour, Change, Changes, Nature, TRAITS},
    level::Level,
    props,
};

/// How the keys start in the file. After that come the kind of object and the name of the property.
const START: &str = "substance.";
/// Changes only count once nobody has changed anything for so long, in seconds. A building is checked all over if it
/// gets weaker, which takes too long for every step of a slider.
const RESTS: f32 = 0.3;

pub struct SubstancesPlugin;

impl Plugin for SubstancesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Substances>()
            .add_systems(FixedUpdate, treat_crates.before(simulation::step))
            .add_systems(Update, use_changes);
    }
}

#[derive(Resource)]
pub struct Substances {
    /// What each carvable object of the scene is like without any change, by its number.
    natures: Vec<Nature>,
    crates: Nature,
    /// What is saved for the scene and for all of them together.
    saved: Changes,
    /// What is to be, and what already is.
    wanted: Changes,
    used: Changes,
    rested: f32,
    /// Whether the scene has to be built again for that.
    rebuild: bool,
    /// Where something was changed last. Not everything can be soft, but what is there should be.
    pub near: Option<Vec3>,
}

impl Default for Substances {
    fn default() -> Self {
        Self {
            natures: Vec::new(),
            crates: Nature::of_crates(),
            saved: Changes::new(),
            wanted: Changes::new(),
            used: Changes::new(),
            rested: 0.0,
            rebuild: false,
            near: None,
        }
    }
}

/// The change to a kind, which is none if it isn't in there.
fn of(changes: &Changes, kind: &str) -> Change {
    changes.get(kind).copied().unwrap_or_default()
}

/// Puts together what the file says. Also returns the keys that make no sense.
fn read<'a>(
    texts: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> (Changes, Vec<&'a String>) {
    let (mut changes, mut problems) = (Changes::new(), Vec::new());
    for (key, text) in texts {
        let parts = key.strip_prefix(START).and_then(|key| key.rsplit_once('.'));
        let is_read = parts.is_some_and(|(kind, name)| {
            let change = changes.entry(kind.to_owned()).or_default();
            change.read(name, text)
        });
        if !is_read {
            problems.push(key);
        }
    }
    (changes, problems)
}

/// What has to be written down so that a kind is saved as it is now. `None` stands for what has to go.
fn to_save(
    place: Place,
    kind: &str,
    now: &Change,
    global: &Change,
) -> Vec<(String, Option<String>)> {
    let now: Vec<_> = now.write().collect();
    let global: Vec<_> = global.write().collect();
    let in_list = |list: &[(&str, String)], name: &str| {
        let found = list.iter().find(|(own, _)| *own == name);
        found.map(|(_, text)| text.clone())
    };
    let texts = TRAITS.iter().map(|of| {
        let text = in_list(&now, of.name);
        // What is the same everywhere needs no line for the scene.
        let is_known = place == Place::Scene && text == in_list(&global, of.name);
        (
            format!("{START}{kind}.{}", of.name),
            text.filter(|_| !is_known),
        )
    });
    texts.collect()
}

impl Substances {
    /// Changes a level that was just read. `scene` is the name that its settings are saved under. If it is the one
    /// from before, starting afresh, then what was changed but not saved stays.
    pub fn open_scene(&mut self, level: &mut Level, saved: &Saved, scene: &str, is_same: bool) {
        self.saved = self.look_up(saved, scene);
        if !is_same {
            self.wanted = self.saved.clone();
            self.near = None;
        }
        let near = self.near.or(level.start.map(|(at, _)| at));
        self.natures = level.change_behaviour(&self.wanted, near);
        self.used = self.wanted.clone();
        self.rebuild = false;
    }

    fn look_up(&self, saved: &Saved, scene: &str) -> Changes {
        let texts = saved.texts(scene, START);
        let (changes, problems) = read(&texts);
        for key in problems {
            warn!("This line of the saved settings makes no sense: {key}");
        }
        changes
    }

    /// Whether the scene has to be built again, since this was last asked.
    pub fn take_rebuild(&mut self) -> bool {
        std::mem::take(&mut self.rebuild)
    }

    /// What something in the world is like by nature, by the number of its tower. Not everything has something to change.
    pub fn nature(&self, tower: u32) -> Option<&Nature> {
        if tower == props::CRATE {
            return Some(&self.crates);
        }
        self.natures.get(tower as usize)
    }

    /// How many objects of the scene are of this kind.
    pub fn count(&self, kind: &str) -> usize {
        self.natures.iter().filter(|n| n.kind == kind).count()
    }

    /// What is to be different about a kind now.
    pub fn change_to(&self, kind: &str) -> Change {
        of(&self.wanted, kind)
    }

    /// The same if only what is saved counts.
    pub fn saved_change_to(&self, kind: &str) -> Change {
        of(&self.saved, kind)
    }

    pub fn set_change(&mut self, kind: &str, change: Change) {
        if self.change_to(kind) != change {
            self.wanted.insert(kind.to_owned(), change);
            self.rested = 0.0;
        }
    }

    /// What the things of a tower are like now, if `has` says that their kind changed.
    fn behaviour(&self, tower: u32, has: impl Fn(&str) -> bool) -> Option<Behaviour> {
        let nature = self.nature(tower).filter(|n| has(&n.kind))?;
        Some(nature.with(&self.change_to(&nature.kind)))
    }

    /// Whether a kind is different now than it was.
    fn is_changed(&self, kind: &str) -> bool {
        of(&self.wanted, kind) != of(&self.used, kind)
    }

    fn needs_rebuild(&self) -> bool {
        self.natures.iter().any(|nature| {
            let [now, before] =
                [&self.wanted, &self.used].map(|c| nature.with(&of(c, &nature.kind)));
            now.needs_rebuild(&before)
        })
    }
}

/// Saving, which is up to the window.
#[cfg(not(target_arch = "wasm32"))]
impl Substances {
    /// Whether anything about a kind is saved there.
    pub fn is_saved(&self, saved: &Saved, kind: &str, place: Place) -> bool {
        let start = format!("{START}{kind}.");
        match place {
            // No scene has an empty name.
            Place::Global => !saved.texts("", &start).is_empty(),
            Place::Scene => saved.has_own_text(&start),
        }
    }

    /// Saves what a kind is like now.
    pub fn save(&mut self, saved: &mut Saved, kind: &str, place: Place) -> Result<(), String> {
        let global = of(&self.look_up(saved, ""), kind);
        saved.save_texts(place, &to_save(place, kind, &self.change_to(kind), &global))?;
        self.saved = self.look_up(saved, saved.scene());
        // What was taken back in this scene only may still be there for all of them.
        self.set_change(kind, self.saved_change_to(kind));
        Ok(())
    }

    /// Takes it out of the file again, and goes back to what it is without that.
    pub fn forget(&mut self, saved: &mut Saved, kind: &str, place: Place) -> Result<(), String> {
        let none = Change::default();
        saved.save_texts(place, &to_save(place, kind, &none, &none))?;
        self.saved = self.look_up(saved, saved.scene());
        self.set_change(kind, self.saved_change_to(kind));
        Ok(())
    }
}

/// Lets the world go by what was changed.
fn use_changes(
    mut substances: ResMut<Substances>,
    mut simulation: ResMut<Simulation>,
    time: Res<Time<Real>>,
) {
    let all = &mut *substances;
    if all.wanted == all.used {
        return;
    }
    all.rested += time.delta_secs();
    if all.rested < RESTS {
        return;
    }
    if all.needs_rebuild() {
        all.rebuild = true;
    } else {
        let change = |tower| all.behaviour(tower, |kind| all.is_changed(kind));
        simulation.0.change_behaviour(change);
    }
    all.used = all.wanted.clone();
}

/// Crates come flying at any time, and are made without knowing of any change.
fn treat_crates(substances: Res<Substances>, mut simulation: ResMut<Simulation>) {
    if of(&substances.used, &substances.crates.kind).is_empty() {
        return;
    }
    let is_crate = |tower: &u32| *tower == props::CRATE;
    let world = &mut simulation.0;
    world.change_behaviour(|t| {
        Some(t)
            .filter(is_crate)
            .and_then(|t| substances.behaviour(t, |_| true))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn change(all: &[(&str, &str)]) -> Change {
        let mut change = Change::default();
        assert!(all.iter().all(|(name, value)| change.read(name, value)));
        change
    }

    /// What is in the file after saving this.
    fn file(texts: Vec<(String, Option<String>)>) -> BTreeMap<String, String> {
        let kept = texts
            .into_iter()
            .filter_map(|(key, text)| Some((key, text?)));
        kept.collect()
    }

    #[test]
    fn what_is_saved_can_be_read_again() {
        let now = change(&[("strength", "12.5"), ("breaks_like", "iron")]);
        let texts = file(to_save(
            Place::Global,
            "castle stone",
            &now,
            &Change::default(),
        ));
        assert_eq!(texts["substance.castle stone.breaks_like"], "iron");
        let (read, problems) = read(&texts);
        assert!(problems.is_empty());
        assert_eq!(of(&read, "castle stone"), now);
    }

    #[test]
    fn a_scene_only_keeps_what_is_different_there() {
        let global = change(&[("strength", "12"), ("crumble", "0.5")]);
        let now = change(&[("strength", "12"), ("crumble", "0.7")]);
        let texts = file(to_save(Place::Scene, "wood", &now, &global));
        assert_eq!(
            texts.into_keys().collect::<Vec<_>>(),
            ["substance.wood.crumble"]
        );
    }

    #[test]
    fn lines_without_sense_are_told() {
        let texts = [
            ("substance.wood.taste", "3"),
            ("substance.wood.strength", "high"),
        ];
        let texts = BTreeMap::from(texts.map(|(a, b)| (a.to_owned(), b.to_owned())));
        assert_eq!(read(&texts).1.len(), 2);
    }

    #[test]
    fn the_projects_files_make_sense() {
        let mut saved = Saved::load();
        for scene in crate::files::own_scenes() {
            let scene = crate::saved::key(&crate::files::listed(&scene.file));
            saved.look_up(&scene);
            let texts = saved.texts(&scene, START);
            assert!(read(&texts).1.is_empty());
        }
    }
}
