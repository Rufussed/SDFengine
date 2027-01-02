//! Moves what was saved in `assets/settings.txt` into the files beside the levels. Until 2027 everything was in there,
//! with a part for all scenes and one for each scene. Somebody may still have that on their computer without having
//! committed it, so it moves by itself. Whatever can't be moved stays where it is.
//!
//! Once nobody has anything left in that file, it can go, together with this module.

use super::{GLOBAL_HEADER, SCENE_HEADER, file, read_all, read_line, write_part};
use crate::files::{self, OwnScene};
use bevy::prelude::*;

const PATH: &str = "assets/settings.txt";
/// The title of the part for all scenes.
const GLOBAL: &str = "global";

/// Moves what was saved for all scenes together, and for each of the game's own.
pub fn move_all() {
    move_part(GLOBAL, &file::global(), GLOBAL_HEADER);
    for scene in files::own_scenes() {
        move_to(&super::key(&files::listed(&scene.file)));
    }
}

/// Moves what was saved for one scene, by what [`super::key`] says. Only an opened file still has something to move by
/// the time it opens, as nobody knew before where it is.
pub fn move_to(scene: &str) {
    move_part(
        &title_of(files::name(scene)),
        &file::of_scene(scene),
        SCENE_HEADER,
    );
}

/// What the part of a level was called: like its file, but without the number.
fn title_of(level: &str) -> String {
    match OwnScene::from_file(&format!("{level}.glb")) {
        Some(scene) if scene.name().is_empty() => format!("scene {}", scene.number),
        Some(scene) => scene.name().to_owned(),
        None => level.to_owned(),
    }
}

fn move_part(title: &str, to: &str, header: &str) {
    if let Err(problem) = try_to_move(title, to, header) {
        warn!("What was saved in {PATH} for {title} can't be moved. {problem}");
    }
}

fn try_to_move(title: &str, to: &str, header: &str) -> Result<(), String> {
    let old = files::in_project(PATH).to_string_lossy().into_owned();
    let text = file::read(&old)?;
    let (taken, rest) = take(&text, title);
    if taken.is_empty() {
        return Ok(());
    }
    let before = read_all(to)?;
    let mut part = before.clone();
    for (key, text) in taken {
        // What is there already is newer. The other number stays in the old file, in case it was the better one.
        if before.get(&key).is_some_and(|there| *there != text) {
            return Err(format!("{to} has another number for {key} already"));
        }
        part.insert(key, text);
    }
    // In this order, so that it is in both for a moment rather than in none.
    write_part(to, header, &part)?;
    file::write(&old, &rest)?;
    info!("Moved what was saved in {PATH} for {title} to {to}");
    Ok(())
}

/// Takes the lines of a part out of the old file. Returns them and what is left of the file.
fn take(text: &str, title: &str) -> (Vec<(String, String)>, String) {
    let (mut taken, mut is_in) = (Vec::new(), false);
    // The comment at the top, and then each part with its title.
    let mut parts = vec![Vec::new()];
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            is_in = name == title;
            parts.push(vec![line]);
        } else if let Some(pair) = read_line(trimmed).filter(|_| is_in && !trimmed.starts_with('#'))
        {
            taken.push(pair);
        } else if let Some(part) = parts.last_mut() {
            part.push(line);
        }
    }
    let has_lines = |part: &Vec<&str>| part.iter().skip(1).any(|line| !line.trim().is_empty());
    let parts = parts.iter().enumerate();
    let left = parts.filter(|(n, part)| *n == 0 || has_lines(part));
    let left: Vec<_> = left
        .map(|(_, part)| part.join("\n").trim_end().to_owned())
        .collect();
    (taken, left.join("\n\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: &str = "# A comment.\n# Its second line.\n";

    #[test]
    fn a_part_is_taken_out() {
        let text = format!(
            "{TOP}\n[global]\njump = 3\n\n[castle]\nsun_size = 20\nsubstance.a b.flex = 1\n"
        );
        let (taken, rest) = take(&text, "castle");
        let taken: Vec<_> = taken
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        assert_eq!(taken, [("sun_size", "20"), ("substance.a b.flex", "1")]);
        assert_eq!(rest, format!("{TOP}\n[global]\njump = 3\n"));
        // Once all of it has moved, the file is as it is in the repository, so that Git sees no change.
        assert_eq!(take(&rest, GLOBAL).1, TOP);
    }

    #[test]
    fn what_makes_no_sense_stays() {
        let text = format!("{TOP}\n[castle]\njump = 3\n<<<<\n");
        let (taken, rest) = take(&text, "castle");
        assert_eq!(taken.len(), 1);
        assert_eq!(rest, format!("{TOP}\n[castle]\n<<<<\n"));
        assert_eq!(take(&rest, "hut"), (Vec::new(), rest.clone()));
    }

    #[test]
    fn parts_were_called_like_the_level_without_its_number() {
        for (level, title) in [
            ("scene16-spider-room", "spider-room"),
            ("scene11", "scene 11"),
            ("my-room", "my-room"),
        ] {
            assert_eq!(title_of(level), title);
        }
    }
}
