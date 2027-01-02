//! What was saved from the panel: numbers for one scene, or for all of them. Those of a scene are beside its GLB file,
//! in a file with the same name and `-overrides.txt`, such as `scene04-castle-overrides.txt`. Those for all scenes are
//! in `assets/scenes/global-overrides.txt`. They belong to the project like the scenes do, so a commit makes them count
//! for everybody. Only the desktop app writes them. The web page has the versions from when it was built.
//!
//! A number that is saved for the scene counts most, then one that is saved for all scenes, then what the scene's own
//! file says, and then `Settings::default`. Without any of these files, everything is as usual.
//!
//! Other parts of the game can keep texts of their own in them. Their keys start with a name and a dot, as in
//! `substance.Castle Stone 1.strength = 3`. See [`Saved::texts`] and [`Saved::save_texts`].

// The page only reads what is saved.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use crate::{
    controls,
    settings::{GROUPS, Group, SceneSettings, Setting, Settings},
};
use bevy::prelude::*;
use std::{collections::BTreeMap, fmt::Write, path::Path};

#[cfg(not(target_arch = "wasm32"))]
pub mod old;

/// The first lines of a file, for one scene and for all of them.
const SCENE_HEADER: &str = "\
# Saved from the Linux app, for the level with the same name as this file. Counts more than global-overrides.txt.
# Lines can be changed or deleted by hand.
";
const GLOBAL_HEADER: &str = "\
# Saved from the Linux app, for all levels that have nothing else in a file of their own.
# Lines can be changed or deleted by hand.
";
/// What the name of such a file has after that of its level.
const ENDING: &str = "-overrides.txt";

/// The name that the settings of a scene are kept under: the path of its GLB file, without the ending.
pub fn key(path: &str) -> String {
    Path::new(path)
        .with_extension("")
        .to_string_lossy()
        .into_owned()
}

/// Where a group of settings can be saved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// For the scene that is showing.
    Scene,
    /// For all scenes that have nothing of their own.
    Global,
}

/// The lines of one file, by what is before the `=`: the name of a setting, or some other key.
type Part = BTreeMap<String, String>;

/// The number in a line, if there is one.
fn number(text: &str) -> Option<f32> {
    text.parse().ok().filter(|number: &f32| number.is_finite())
}

fn every_setting() -> impl Iterator<Item = &'static Setting> {
    GROUPS.iter().flat_map(|group| group.settings)
}

/// What a line says, if it makes sense.
fn read_line(line: &str) -> Option<(String, String)> {
    let (key, text) = line.split_once('=')?;
    let (key, text) = (key.trim(), text.trim());
    // Those of settings have to be numbers.
    let fits = !key.is_empty() && (key.contains('.') || number(text).is_some());
    fits.then(|| (key.to_owned(), text.to_owned()))
}

/// Reads a file. Also returns the lines that make no sense, which are left out.
fn parse(text: &str) -> (Part, Vec<String>) {
    let (mut part, mut problems) = (Part::new(), Vec::new());
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match read_line(line) {
            Some((key, text)) => _ = part.insert(key, text),
            None => problems.push(line.to_owned()),
        }
    }
    (part, problems)
}

/// The file with these lines in it, in the order of the panel.
fn to_text(header: &str, part: &Part) -> String {
    let mut text = format!("{header}\n");
    let known = every_setting().filter_map(|s| part.get_key_value(s.id));
    // Perhaps from a newer version of the game.
    let others = (part.iter()).filter(|(id, _)| every_setting().all(|s| s.id != *id));
    for (key, value) in known.chain(others) {
        _ = writeln!(text, "{key} = {value}");
    }
    text
}

/// What is in the files that were read.
#[derive(Clone, Debug, Default, PartialEq)]
struct Values {
    global: Part,
    /// By what [`key`] says.
    scenes: BTreeMap<String, Part>,
}

impl Values {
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

/// Reads one of the files, as far as it makes sense.
fn read_or_warn(path: &str) -> Part {
    let text = file::read(path).unwrap_or_else(|problem| {
        warn!("{problem}");
        String::new()
    });
    let (part, problems) = parse(&text);
    for line in problems {
        warn!("{path}: this line makes no sense: {line}");
    }
    part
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

    /// Reads what is saved for all scenes, when the game starts.
    pub fn load() -> Self {
        Self::new(Values {
            global: read_or_warn(&file::global()),
            ..default()
        })
    }

    /// Reads what is saved for a scene that is about to open. What is saved for all of them is read again too, as
    /// both may have changed, for example by a pull. `scene` is what [`key`] says.
    pub fn look_up(&mut self, scene: &str) {
        self.values.global = read_or_warn(&file::global());
        let part = read_or_warn(&file::of_scene(scene));
        self.values.scenes.insert(scene.to_owned(), part);
        self.values.scenes.retain(|_, part| !part.is_empty());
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
    /// count more. `scene` is what [`key`] says of one that was looked up, or [`Saved::scene`].
    pub fn texts(&self, scene: &str, start: &str) -> BTreeMap<String, String> {
        self.values.texts(scene, start)
    }

    /// Only those that are saved for the scene itself.
    pub fn own_texts(&self, scene: &str, start: &str) -> BTreeMap<String, String> {
        let part = self.values.scenes.get(scene).into_iter().flatten();
        part.filter(|(key, _)| key.starts_with(start))
            .map(|(key, text)| (key.clone(), text.clone()))
            .collect()
    }

    /// The cell size of a scene that was just looked up, if its GLB file says `own`.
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
    /// The name of the file that is written there.
    pub fn file_name(&self, place: Place) -> String {
        let path = match place {
            Place::Scene => file::of_scene(&self.scene),
            Place::Global => file::global(),
        };
        crate::files::name(&path).to_owned()
    }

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
        let (global, own) = (file::global(), file::of_scene(&self.scene));
        // They may have changed since the scene was opened, for example by a pull.
        let before = Values {
            global: read_all(&global)?,
            scenes: [(self.scene.clone(), read_all(&own)?)].into(),
        };
        let mut values = before.clone();
        change(&mut values);
        let none = Part::new();
        let part = values.scenes.get(&self.scene).unwrap_or(&none);
        // What counts for all scenes may have to go from the scene's own file, so that goes last.
        if values.global != before.global {
            write_part(&global, GLOBAL_HEADER, &values.global)?;
        }
        if *part != before.scenes[&self.scene] {
            write_part(&own, SCENE_HEADER, part)?;
        }
        self.usual = values.usual(Some(&self.scene), self.own);
        self.values = values;
        Ok(())
    }
}

/// Reads a file that is about to be written, which has to make sense, or something in it would get lost.
#[cfg(not(target_arch = "wasm32"))]
fn read_all(path: &str) -> Result<Part, String> {
    let (part, problems) = parse(&file::read(path)?);
    match problems.first() {
        Some(line) => Err(format!("{path} has a line that makes no sense: {line}")),
        None => Ok(part),
    }
}

/// Writes a file, or removes it if there is nothing to keep in it.
#[cfg(not(target_arch = "wasm32"))]
fn write_part(path: &str, header: &str, part: &Part) -> Result<(), String> {
    if part.is_empty() {
        return file::remove(path);
    }
    file::write(path, &to_text(header, part))
}

/// The files beside the levels.
#[cfg(not(target_arch = "wasm32"))]
mod file {
    use super::ENDING;
    use crate::files;
    use std::{fs, io::ErrorKind};

    /// The path of the file for all scenes.
    pub fn global() -> String {
        let path = files::in_project(&format!("assets/scenes/global{ENDING}"));
        path.to_string_lossy().into_owned()
    }

    /// The path of the file of a scene, by what [`super::key`] says.
    pub fn of_scene(scene: &str) -> String {
        format!("{scene}{ENDING}")
    }

    /// Without a file, nothing is saved yet.
    pub fn read(path: &str) -> Result<String, String> {
        match fs::read_to_string(path) {
            Err(problem) if problem.kind() != ErrorKind::NotFound => {
                Err(format!("{path}: {problem}"))
            }
            text => Ok(text.unwrap_or_default()),
        }
    }

    pub fn write(path: &str, text: &str) -> Result<(), String> {
        // A game that stops halfway leaves the old version.
        let new = format!("{path}.new");
        fs::write(&new, text)
            .and_then(|()| fs::rename(&new, path))
            .map_err(|problem| format!("{path}: {problem}"))
    }

    pub fn remove(path: &str) -> Result<(), String> {
        match fs::remove_file(path) {
            Err(problem) if problem.kind() != ErrorKind::NotFound => {
                Err(format!("{path}: {problem}"))
            }
            _ => Ok(()),
        }
    }
}

/// The versions of them from when the page was built.
#[cfg(target_arch = "wasm32")]
mod file {
    use super::ENDING;

    /// The names and texts of the files, which `build.rs` wrote down.
    const FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/overrides.rs"));

    pub fn global() -> String {
        format!("global{ENDING}")
    }

    pub fn of_scene(scene: &str) -> String {
        format!("{scene}{ENDING}")
    }

    /// Without a file, nothing is saved.
    pub fn read(path: &str) -> Result<String, String> {
        let name = crate::files::name(path);
        let found = FILES.iter().find(|(file, _)| *file == name);
        Ok(found.map_or_else(String::new, |(_, text)| (*text).to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{files, settings::About};

    fn group(about: About) -> &'static Group {
        GROUPS.iter().find(|group| group.about == about).unwrap()
    }

    fn own(cell: f32) -> SceneSettings {
        SceneSettings { cell, ..default() }
    }

    /// Writes everything down and reads it again.
    fn reread(values: &Values) -> Values {
        let again = |part| {
            let (read, problems) = parse(&to_text(SCENE_HEADER, part));
            assert!(problems.is_empty(), "{problems:?}");
            read
        };
        let scenes = values.scenes.iter();
        Values {
            global: again(&values.global),
            scenes: scenes
                .map(|(key, part)| (key.clone(), again(part)))
                .collect(),
        }
    }

    #[test]
    fn the_files_of_the_project_only_have_settings_that_there_are() {
        let scenes = files::own_scenes().into_iter();
        let paths = scenes.map(|scene| file::of_scene(&key(&files::listed(&scene.file))));
        for path in paths.chain([file::global()]) {
            for id in read_all(&path).unwrap().keys() {
                let is_known = every_setting().any(|setting| setting.id == id);
                assert!(is_known || id.contains('.'), "{path}: {id}");
            }
        }
    }

    #[test]
    fn every_overrides_file_of_the_project_has_its_level() {
        let folder = files::in_project("assets/scenes");
        for file in std::fs::read_dir(&folder).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            if let Some(level) = name.strip_suffix(ENDING).filter(|level| *level != "global") {
                let level = folder.join(format!("{level}.glb"));
                assert!(level.exists(), "{name} is for a level that isn't there");
            }
        }
    }

    #[test]
    fn the_file_is_beside_the_level_and_called_like_it() {
        let file = file::of_scene(&key("/levels/scene16-spider-room.glb"));
        assert_eq!(file, "/levels/scene16-spider-room-overrides.txt");
        assert_eq!(file::of_scene(&key("my.room.glb")), "my.room-overrides.txt");
        assert!(file::global().ends_with("assets/scenes/global-overrides.txt"));
    }

    #[test]
    fn a_file_is_there_as_long_as_something_is_saved() {
        let folder = std::env::temp_dir().join(format!("sdfengine-saved-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let scene = key(&folder.join("hall.glb").to_string_lossy());
        let mut saved = Saved::default();
        saved.look_up(&scene);
        let mut settings = Settings::default();
        saved.open_scene(&mut settings, &scene, own(0.5), false);
        settings.sky.sun.size = 20.0;
        let sun = group(About::Sun);
        saved.save(sun, Place::Scene, &settings).unwrap();
        let file = folder.join("hall-overrides.txt");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("sun_size = 20")
        );
        let mut other = Saved::default();
        other.look_up(&scene);
        assert_eq!(other.texts(&scene, "sun_size")["sun_size"], "20");
        saved.forget(sun, Place::Scene, &mut settings).unwrap();
        assert!(!file.exists());
        std::fs::remove_dir_all(&folder).unwrap();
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
        let read = reread(&values);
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
            let mut parts = values.scenes.values().chain([&values.global]);
            assert!(parts.all(|part| !part.contains_key("cell")), "{place:?}");
        }
        assert_eq!(values.usual(Some("hut"), own(0.5)).scene.cell, 0.5);
        assert_eq!(values.usual(Some("hut"), own(0.5)).scene.fade_seconds, 20.0);
        settings.scene.cell = 0.3;
        values.save(scene, Place::Scene, "castle", own(0.2), &settings);
        assert_eq!(values.usual(Some("castle"), own(0.2)).scene.cell, 0.3);
    }

    #[test]
    fn what_was_changed_stays_as_long_as_it_belongs_there() {
        let values = Values {
            scenes: [("castle".to_owned(), parse("sun_size = 20\n").0)].into(),
            ..default()
        };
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
        let (part, problems) = parse("# jump = 3\njump = high\njump = 4\n<<<<\n");
        assert_eq!(problems, ["jump = high", "<<<<"]);
        assert_eq!(part["jump"], "4");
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
        let mut values = reread(&values);
        let of = |values: &Values, scene| values.texts(scene, "substance.").remove(key);
        assert_eq!(of(&values, "castle").as_deref(), Some("5"));
        assert_eq!(of(&values, "hut").as_deref(), Some("3"));
        assert_eq!(values.texts("hut", "substance.").len(), 1);
        values.save_texts(Place::Global, "castle", &[(key.to_owned(), None)]);
        assert_eq!(of(&values, "castle"), None);
    }
}
