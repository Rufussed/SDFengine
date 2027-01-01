//! What was saved from the panel: numbers for one scene, or for all of them. They are in `assets/settings.txt`, which
//! belongs to the project like the scenes do, so a commit makes them count for everybody. Only the desktop app
//! writes it. The web page has the version from when it was built.
//!
//! A number that is saved for the scene counts most, then one that is saved for all scenes, then what the scene's own
//! file says, and then `Settings::default`.
//!
//! Other parts of the game can keep texts of their own in it. Their keys start with a name and a dot, as in
//! `substance.Castle Stone 1.strength = 3`. See [`Saved::texts`] and [`Saved::save_texts`].

// The page only reads what is saved.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use crate::{
    controls,
    settings::{GROUPS, Group, SceneSettings, Setting, Settings},
};
use bevy::prelude::*;
use std::{collections::BTreeMap, fmt::Write};

/// The first lines of the file.
const HEADER: &str = "\
# Settings that were saved from the Controls panel of the Linux app. [global] counts for all scenes, and a part with
# the name of a scene counts more than that in this scene. Lines can be changed or deleted by hand.
";
const GLOBAL: &str = "global";

/// Where a group of settings can be saved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// For the scene that is showing.
    Scene,
    /// For all scenes that have nothing of their own.
    Global,
}

/// The lines of one part of the file, by what is before the `=`: the name of a setting, or some other key.
type Part = BTreeMap<String, String>;

/// The number in a line, if there is one.
fn number(text: &str) -> Option<f32> {
    text.parse().ok().filter(|number: &f32| number.is_finite())
}

fn every_setting() -> impl Iterator<Item = &'static Setting> {
    GROUPS.iter().flat_map(|group| group.settings)
}

/// What is in the file.
#[derive(Clone, Debug, Default, PartialEq)]
struct Values {
    global: Part,
    scenes: BTreeMap<String, Part>,
}

impl Values {
    /// Reads the file. Also returns the lines that make no sense, which are left out.
    fn parse(text: &str) -> (Self, Vec<String>) {
        let (mut values, mut problems) = (Self::default(), Vec::new());
        let mut part: Option<&mut Part> = None;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let title = line.strip_prefix('[').and_then(|l| l.strip_suffix(']'));
            if let Some(title) = title {
                part = Some(match title {
                    GLOBAL => &mut values.global,
                    scene => values.scenes.entry(scene.to_owned()).or_default(),
                });
                continue;
            }
            let pair = line.split_once('=');
            let pair = pair.map(|(key, text)| (key.trim().to_owned(), text.trim().to_owned()));
            // Those of settings have to be numbers.
            let fits = |(key, text): &(String, String)| {
                !key.is_empty() && (key.contains('.') || number(text).is_some())
            };
            match (pair.filter(fits), &mut part) {
                (Some((key, text)), Some(part)) => _ = part.insert(key, text),
                _ => problems.push(line.to_owned()),
            }
        }
        (values, problems)
    }

    /// The file with these numbers in it, in the order of the panel.
    fn to_text(&self) -> String {
        let mut text = HEADER.to_owned();
        let scenes = self.scenes.iter().map(|(name, part)| (name.as_str(), part));
        for (title, part) in std::iter::once((GLOBAL, &self.global)).chain(scenes) {
            if part.is_empty() {
                continue;
            }
            _ = writeln!(text, "\n[{title}]");
            let known = every_setting().filter_map(|s| part.get_key_value(s.id));
            // Perhaps from a newer version of the game.
            let others = (part.iter()).filter(|(id, _)| every_setting().all(|s| s.id != *id));
            for (key, value) in known.chain(others) {
                _ = writeln!(text, "{key} = {value}");
            }
        }
        text
    }

    /// What is saved for a scene only.
    fn of_scene(&self, scene: &str, id: &str) -> Option<f32> {
        number(self.scenes.get(scene)?.get(id)?)
    }

    /// What everything is in a scene unless somebody changes it. Without a scene, only what counts for all of them
    /// is taken into account.
    fn usual(&self, scene: Option<&str>, own: SceneSettings) -> Settings {
        let mut settings = Settings {
            scene: own,
            scene_default: own,
            ..default()
        };
        // What the address of the page says about fading debris counts for more.
        let has_fade = controls::fade_rule().is_some();
        // In this order, because weights follow sizes.
        for setting in every_setting().filter(|s| !(has_fade && s.id.starts_with("fade_"))) {
            let saved = scene.and_then(|scene| self.of_scene(scene, setting.id));
            if let Some(saved) =
                saved.or_else(|| self.global.get(setting.id).and_then(|text| number(text)))
            {
                setting.change(&mut settings, saved);
            }
        }
        settings
    }

    /// Saves a group of settings. `own` is what the scene's file says.
    fn save(
        &mut self,
        group: &Group,
        place: Place,
        scene: &str,
        own: SceneSettings,
        now: &Settings,
    ) {
        let of_file = Self::default().usual(None, own);
        let everywhere = self.usual(None, own);
        self.forget(group, Place::Scene, scene);
        match place {
            Place::Scene => {
                // If all of it is as in other scenes, there is nothing to save.
                if group
                    .settings
                    .iter()
                    .all(|s| !s.is_changed(now, &everywhere))
                {
                    return;
                }
                let part = self.scenes.entry(scene.to_owned()).or_default();
                for setting in group.settings {
                    // The scene's file keeps its say about the numbers that it has, where nobody changed them.
                    let leaves = setting.is_of_scene()
                        && !self.global.contains_key(setting.id)
                        && !setting.is_changed(now, &of_file);
                    if !leaves {
                        part.insert(setting.id.to_owned(), setting.rounded(now).to_string());
                    }
                }
            }
            Place::Global => {
                let usual = Settings::default();
                for setting in group.settings {
                    // What is special about this scene's file isn't meant for the others, unless it was changed.
                    let counts = if self.global.contains_key(setting.id) {
                        setting.is_changed(now, &usual) || setting.is_changed(now, &of_file)
                    } else {
                        setting.is_changed(now, &of_file)
                    };
                    if counts {
                        self.global
                            .insert(setting.id.to_owned(), setting.rounded(now).to_string());
                    } else {
                        self.global.remove(setting.id);
                    }
                }
            }
        }
    }

    /// Takes a group of settings out again.
    fn forget(&mut self, group: &Group, place: Place, scene: &str) {
        let part = match place {
            Place::Scene => self.scenes.get_mut(scene),
            Place::Global => Some(&mut self.global),
        };
        if let Some(part) = part {
            part.retain(|id, _| group.settings.iter().all(|setting| setting.id != id));
        }
        self.scenes.retain(|_, part| !part.is_empty());
    }
}

impl Values {
    /// All texts that count in a scene and whose keys start like this.
    fn texts(&self, scene: &str, start: &str) -> Part {
        let parts = [Some(&self.global), self.scenes.get(scene)];
        let lines = parts.into_iter().flatten().flatten();
        lines
            .filter(|(key, _)| key.starts_with(start))
            .map(|(key, text)| (key.clone(), text.clone()))
            .collect()
    }

    /// Saves texts, or takes those out that are `None`. What is saved for all scenes counts in this one too.
    fn save_texts(&mut self, place: Place, scene: &str, texts: &[(String, Option<String>)]) {
        for (key, text) in texts {
            if let Some(part) = self.scenes.get_mut(scene) {
                part.remove(key);
            }
            let part = match place {
                Place::Scene => self.scenes.entry(scene.to_owned()).or_default(),
                Place::Global => &mut self.global,
            };
            match text {
                Some(text) => part.insert(key.clone(), text.clone()),
                None => part.remove(key),
            };
        }
        self.scenes.retain(|_, part| !part.is_empty());
    }
}

/// What was saved, and what follows from it for the scene that is showing.
#[derive(Resource)]
pub struct Saved {
    values: Values,
    /// The name of the scene, and what its file says.
    scene: String,
    own: SceneSettings,
    usual: Settings,
}

impl Default for Saved {
    fn default() -> Self {
        Self::new(Values::default())
    }
}

impl Saved {
    fn new(values: Values) -> Self {
        let own = SceneSettings::default();
        Self {
            usual: values.usual(None, own),
            scene: String::new(),
            values,
            own,
        }
    }

    /// Reads the file when the game starts.
    pub fn load() -> Self {
        let (values, problems) = Values::parse(&file::read().unwrap_or_default());
        for line in problems {
            warn!("{}: this line makes no sense: {line}", file::PATH);
        }
        Self::new(values)
    }

    /// What everything is in this scene, unless somebody changes it.
    pub fn usual(&self) -> &Settings {
        &self.usual
    }

    /// The name that settings of the showing scene are saved under.
    pub fn scene(&self) -> &str {
        &self.scene
    }

    /// All texts that are saved for a scene or for all of them, and whose keys start like this. Those for the scene
    /// count more. `scene` is its name, see `Choice::key` in `scenes.rs`, or [`Saved::scene`].
    pub fn texts(&self, scene: &str, start: &str) -> BTreeMap<String, String> {
        self.values.texts(scene, start)
    }

    /// The cell size of a scene that is about to open, if its file says `own`.
    pub fn cell_of(&self, scene: &str, own: SceneSettings) -> f32 {
        self.values.usual(Some(scene), own).scene.cell
    }

    /// Goes over to a scene that was just opened, whose file says `own`. `is_same` says whether it is the one from
    /// before, starting afresh. Then whatever was changed but not saved stays. In another scene only that
    /// stays which doesn't belong to either of them.
    pub fn open_scene(
        &mut self,
        settings: &mut Settings,
        scene: &str,
        own: SceneSettings,
        is_same: bool,
    ) {
        let usual = self.values.usual(Some(scene), own);
        let mut next = usual.clone();
        for setting in every_setting() {
            let belongs = setting.is_of_scene()
                || [scene, &self.scene].map(|s| self.values.of_scene(s, setting.id)) != [None; 2];
            if setting.is_changed(settings, &self.usual) && (is_same || !belongs) {
                setting.change(&mut next, (setting.get)(settings));
            }
        }
        *settings = next;
        (self.scene, self.own, self.usual) = (scene.to_owned(), own, usual);
    }
}

/// Saving, which is up to the panel of the desktop app.
#[cfg(not(target_arch = "wasm32"))]
impl Saved {
    /// Whether something of this group is saved there.
    pub fn has(&self, group: &Group, place: Place) -> bool {
        let part = match place {
            Place::Scene => self.values.scenes.get(&self.scene),
            Place::Global => Some(&self.values.global),
        };
        part.is_some_and(|part| group.settings.iter().any(|s| part.contains_key(s.id)))
    }

    /// Whether a text whose key starts like this is saved for the showing scene alone.
    pub fn has_own_text(&self, start: &str) -> bool {
        let part = self.values.scenes.get(&self.scene);
        part.is_some_and(|part| part.keys().any(|key| key.starts_with(start)))
    }

    /// Whether what is saved there is what the group is now.
    pub fn is_up_to_date(&self, group: &Group, place: Place, settings: &Settings) -> bool {
        let is_hidden = place == Place::Global && self.has(group, Place::Scene);
        let mut all = group.settings.iter();
        self.has(group, place) && !is_hidden && all.all(|s| !s.is_changed(settings, &self.usual))
    }

    /// Writes what a group is now into the file.
    pub fn save(&mut self, group: &Group, place: Place, settings: &Settings) -> Result<(), String> {
        let (scene, own) = (self.scene.clone(), self.own);
        self.write(|values| values.save(group, place, &scene, own, settings))
    }

    /// Takes a group out of the file again, and goes back to what it is without that.
    pub fn forget(
        &mut self,
        group: &Group,
        place: Place,
        settings: &mut Settings,
    ) -> Result<(), String> {
        let scene = self.scene.clone();
        self.write(|values| values.forget(group, place, &scene))?;
        for setting in group.settings {
            setting.change(settings, (setting.get)(&self.usual));
        }
        Ok(())
    }

    /// Writes texts into the file, for the scene that is showing or for all of them. `None` takes one out. Keys need a
    /// dot in them and can't have a `=`, and neither can have line breaks.
    pub fn save_texts(
        &mut self,
        place: Place,
        texts: &[(String, Option<String>)],
    ) -> Result<(), String> {
        let is_bad = |(key, text): &&(String, Option<String>)| {
            let breaks = text.as_ref().is_some_and(|text| text.contains('\n'));
            breaks || !key.contains('.') || key.contains(['=', '\n']) || key.starts_with(['#', '['])
        };
        if let Some((key, _)) = texts.iter().find(is_bad) {
            return Err(format!("{key} can't be written down"));
        }
        let scene = self.scene.clone();
        self.write(|values| values.save_texts(place, &scene, texts))
    }

    fn write(&mut self, change: impl FnOnce(&mut Values)) -> Result<(), String> {
        // It may have changed since the game started, for example by a pull.
        let (mut values, problems) = Values::parse(&file::read()?);
        if let Some(line) = problems.first() {
            return Err(format!(
                "{} has a line that makes no sense: {line}",
                file::PATH
            ));
        }
        change(&mut values);
        file::write(&values.to_text())?;
        self.usual = values.usual(Some(&self.scene), self.own);
        self.values = values;
        Ok(())
    }
}

/// The file in the folder of the project.
#[cfg(not(target_arch = "wasm32"))]
mod file {
    use crate::files;
    use std::{fs, io::ErrorKind};

    pub const PATH: &str = "assets/settings.txt";

    /// Without a file, nothing is saved yet.
    pub fn read() -> Result<String, String> {
        let path = files::in_project(PATH);
        match fs::read_to_string(&path) {
            Err(problem) if problem.kind() != ErrorKind::NotFound => {
                Err(format!("{}: {problem}", path.display()))
            }
            text => Ok(text.unwrap_or_default()),
        }
    }

    pub fn write(text: &str) -> Result<(), String> {
        let path = files::in_project(PATH);
        // A game that stops halfway leaves the old version.
        let new = path.with_extension("new");
        fs::write(&new, text)
            .and_then(|()| fs::rename(&new, &path))
            .map_err(|problem| format!("{}: {problem}", path.display()))
    }
}

/// The version of it from when the page was built.
#[cfg(target_arch = "wasm32")]
mod file {
    pub const PATH: &str = "assets/settings.txt";

    pub fn read() -> Result<String, String> {
        Ok(include_str!("../assets/settings.txt").to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::About;

    fn group(about: About) -> &'static Group {
        GROUPS.iter().find(|group| group.about == about).unwrap()
    }

    fn own(cell: f32) -> SceneSettings {
        SceneSettings { cell, ..default() }
    }

    #[test]
    fn the_file_of_the_project_only_has_settings_that_there_are() {
        let (values, problems) = Values::parse(include_str!("../assets/settings.txt"));
        assert!(problems.is_empty(), "{problems:?}");
        for id in values
            .scenes
            .values()
            .chain([&values.global])
            .flat_map(|part| part.keys())
        {
            let is_known = every_setting().any(|setting| setting.id == id);
            assert!(is_known || id.contains('.'), "{id}");
        }
    }

    #[test]
    fn what_is_written_can_be_read_again() {
        let mut settings = Settings::default();
        for setting in every_setting() {
            setting.change(&mut settings, setting.least + setting.step);
        }
        let mut values = Values::default();
        for group in GROUPS {
            values.save(group, Place::Scene, "castle", own(0.5), &settings);
        }
        let (read, problems) = Values::parse(&values.to_text());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(read, values);
        let usual = read.usual(Some("castle"), own(0.5));
        for setting in every_setting() {
            assert!(!setting.is_changed(&settings, &usual), "{}", setting.id);
        }
        // Other scenes have none of it.
        assert_eq!(read.usual(Some("hut"), own(0.5)), Settings::default());
    }

    #[test]
    fn a_scene_counts_more_than_all_of_them() {
        let (sun, mut values) = (group(About::Sun), Values::default());
        let of = |size| {
            let mut settings = Settings::default();
            settings.sky.sun.size = size;
            settings
        };
        let size = |values: &Values, scene| values.usual(Some(scene), own(0.5)).sky.sun.size;
        values.save(sun, Place::Scene, "castle", own(0.5), &of(20.0));
        values.save(sun, Place::Global, "hut", own(0.5), &of(5.0));
        assert_eq!((size(&values, "castle"), size(&values, "hut")), (20.0, 5.0));
        // Saved from the castle, it counts there too.
        values.save(sun, Place::Global, "castle", own(0.5), &of(7.0));
        assert_eq!((size(&values, "castle"), size(&values, "hut")), (7.0, 7.0));
        // The same as everywhere needs nothing of its own.
        values.save(sun, Place::Scene, "hut", own(0.5), &of(7.0));
        assert!(values.scenes.is_empty());
        values.forget(sun, Place::Global, "hut");
        assert_eq!(values, Values::default());
    }

    #[test]
    fn cells_from_a_scenes_file_stay_there_unless_changed() {
        let (scene, mut values) = (group(About::Scene), Values::default());
        let mut settings = values.usual(Some("castle"), own(0.2));
        settings.scene.fade_seconds = 20.0;
        for place in [Place::Scene, Place::Global] {
            values.save(scene, place, "castle", own(0.2), &settings);
            assert!(!values.to_text().contains("cell ="), "{place:?}");
        }
        assert_eq!(values.usual(Some("hut"), own(0.5)).scene.cell, 0.5);
        assert_eq!(values.usual(Some("hut"), own(0.5)).scene.fade_seconds, 20.0);
        settings.scene.cell = 0.3;
        values.save(scene, Place::Scene, "castle", own(0.2), &settings);
        assert_eq!(values.usual(Some("castle"), own(0.2)).scene.cell, 0.3);
    }

    #[test]
    fn what_was_changed_stays_as_long_as_it_belongs_there() {
        let (values, _) = Values::parse("[castle]\nsun_size = 20\n");
        let mut saved = Saved::new(values);
        let mut settings = saved.usual().clone();
        saved.open_scene(&mut settings, "hut", own(0.5), false);
        settings.scene.fade_volume = 50.0;
        settings.player.jump = 9.0;
        settings.sky.sun.size = 12.0;
        // Starting again changes nothing.
        let before = settings.clone();
        saved.open_scene(&mut settings, "hut", own(0.5), true);
        assert_eq!(settings, before);
        saved.open_scene(&mut settings, "castle", own(0.2), false);
        assert_eq!(settings.scene, own(0.2));
        assert_eq!((settings.player.jump, settings.sky.sun.size), (9.0, 20.0));
    }

    #[test]
    fn lines_without_sense_are_told() {
        let (values, problems) = Values::parse("jump = 3\n[global]\njump = high\njump = 4\n<<<<\n");
        assert_eq!(problems, ["jump = 3", "jump = high", "<<<<"]);
        assert_eq!(values.global["jump"], "4");
    }

    #[test]
    fn other_texts_can_be_kept_too() {
        let text = |key: &str, text: &str| (key.to_owned(), Some(text.to_owned()));
        let mut values = Values::default();
        let key = "substance.Castle Stone 1.strength";
        values.save_texts(
            Place::Global,
            "hut",
            &[text(key, "3"), text("other.a", "b c")],
        );
        values.save_texts(Place::Scene, "castle", &[text(key, "5")]);
        let (mut values, problems) = Values::parse(&values.to_text());
        assert!(problems.is_empty(), "{problems:?}");
        let of = |values: &Values, scene| values.texts(scene, "substance.").remove(key);
        assert_eq!(of(&values, "castle").as_deref(), Some("5"));
        assert_eq!(of(&values, "hut").as_deref(), Some("3"));
        assert_eq!(values.texts("hut", "substance.").len(), 1);
        values.save_texts(Place::Global, "castle", &[(key.to_owned(), None)]);
        assert_eq!(of(&values, "castle"), None);
    }
}
