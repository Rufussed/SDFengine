//! What was changed about the substances of the showing scene, and where that goes. The engine's `behaviour.rs` knows
//! what can be changed and does it. Here is what is to be different, as long as the game runs and in
//! the `-overrides.txt` files beside the levels, see `saved.rs`. The window to change it with is `substance_editor.rs`.

// Without that window, the page only shows what is saved.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use crate::{
    players::Player,
    saved::{Place, Saved},
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::{
    pieces::SceneLook,
    scene_look::own_look,
    simulation::{Draws, Simulation},
};
use sdfengine_core::{
    behaviour::{Behaviour, Change, Changes, FLAMMABLE, NO_SWAP, Nature, SWAP, TRAITS},
    level::Level,
    physics::World as Physics,
    props,
    ready::Ready,
    scoops, snow,
    substance::Substance,
};
use std::collections::BTreeMap;

/// How the keys start in the file. After that come the kind of object and the name of the property.
const START: &str = "substance.";
/// Changes only count once nobody has changed anything for so long, in seconds. A building is checked all over if it
/// gets weaker, which takes too long for every step of a slider.
const RESTS: f32 = 0.3;

pub struct SubstancesPlugin;

impl Plugin for SubstancesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Substances>()
            .add_systems(Update, (use_changes, paint_thrown).chain().before(Draws));
    }
}

/// Crates are to turn into something else.
struct Turn {
    /// Whether they were swapped for something before.
    was_swapped: bool,
}

#[derive(Resource)]
pub struct Substances {
    /// What each carvable object of the scene is like without any change, by its number.
    natures: Vec<Nature>,
    /// The same for its layers of snow and sand.
    layers: Vec<Nature>,
    /// The same for what the players throw.
    crates: Nature,
    scoops: Nature,
    /// The same for each player.
    players: Vec<Nature>,
    /// What is saved for the scene and for all of them together.
    saved: Changes,
    /// What is to be, and what already is.
    wanted: Changes,
    used: Changes,
    rested: f32,
    /// Whether the scene has to be built again for that.
    rebuild: bool,
    /// What became of the crates, if they have to turn into something else in the next step.
    turns_crates: Option<Turn>,
    /// Whether scoops that were something else have just become ice cream again.
    restores_scoops: bool,
    /// Where something was changed last. Not everything can be soft, but what is there should be.
    pub near: Option<Vec3>,
}

impl Default for Substances {
    fn default() -> Self {
        Self {
            natures: Vec::new(),
            layers: Vec::new(),
            crates: Nature::of_crates(),
            scoops: Nature::of_scoops(),
            players: (0..Player::MOST).map(of_flesh).collect(),
            saved: Changes::new(),
            wanted: Changes::new(),
            used: Changes::new(),
            rested: 0.0,
            rebuild: false,
            turns_crates: None,
            restores_scoops: false,
            near: None,
        }
    }
}

/// What is in a file, by its key.
type Texts = BTreeMap<String, String>;

/// What a player is like who isn't swapped for anything. They are a kind of their own each. How much they weigh is in the
/// settings.
fn of_flesh(player: u32) -> Nature {
    let usual = Behaviour {
        flammable: 0.0,
        ..Behaviour::of(Substance::Wood)
    };
    Nature::made(&format!("player {}", player + 1), usual, &[FLAMMABLE])
}

/// The change to a kind, which is none if it isn't in there.
fn of(changes: &Changes, kind: &str) -> Change {
    changes.get(kind).copied().unwrap_or_default()
}

/// Puts together what the files say, those for all scenes first and then those for this one, which count more. Also returns
/// the keys that make no sense.
fn read(global: &Texts, scene: &Texts) -> (Changes, Vec<String>) {
    let (mut changes, mut problems) = (Changes::new(), Vec::new());
    for texts in [global, scene] {
        let parts = |key: &str| {
            let (kind, name) = key.strip_prefix(START)?.rsplit_once('.')?;
            Some((kind.to_owned(), name.to_owned()))
        };
        // What is known about one substance means nothing for another.
        for (kind, name) in texts.keys().filter_map(|key| parts(key)) {
            if name == SWAP {
                changes.remove(&kind);
            }
        }
        for (key, text) in texts {
            let is_read = parts(key).is_some_and(|(kind, name)| {
                let change = changes.entry(kind).or_default();
                change.read(&name, text)
            });
            if !is_read {
                problems.push(key.clone());
            }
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
    let name_of = |change: &Change| change.swap().map(|ready| ready.name);
    // It starts afresh then, whatever is saved for all scenes.
    let is_other = place == Place::Scene && name_of(now) != name_of(global);
    let now_all: Vec<_> = now.write().collect();
    let global: Vec<_> = global.write().collect();
    let in_list = |list: &[(&str, String)], name: &str| {
        let found = list.iter().find(|(own, _)| *own == name);
        found.map(|(_, text)| text.clone())
    };
    let names = [SWAP].into_iter().chain(TRAITS.iter().map(|of| of.name));
    let texts = names.map(|name| {
        let mut text = in_list(&now_all, name);
        if is_other && name == SWAP {
            text = text.or(Some(NO_SWAP.to_owned()));
        }
        // What is the same everywhere needs no line for the scene.
        let is_known = place == Place::Scene && !is_other && text == in_list(&global, name);
        (format!("{START}{kind}.{name}"), text.filter(|_| !is_known))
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
        self.layers = level.change_layers(&self.wanted);
        self.used = self.wanted.clone();
        self.rebuild = false;
        // Some are in the scene from the start.
        let is_changed = !of(&self.used, &self.crates.kind).is_empty();
        self.turns_crates = is_changed.then_some(Turn { was_swapped: false });
        self.restores_scoops = false;
    }

    fn look_up(&self, saved: &Saved, scene: &str) -> Changes {
        let (global, own) = (saved.texts("", START), saved.own_texts(scene, START));
        let (changes, problems) = read(&global, &own);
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
        if [props::CRATE, props::SOFT_CRATE].contains(&tower) {
            return Some(&self.crates);
        }
        if tower == scoops::TOWER {
            return Some(&self.scoops);
        }
        if let Some(layer) = snow::layer_of(tower) {
            return self.layers.get(layer);
        }
        self.natures.get(tower as usize)
    }

    /// What this weapon throws is like by nature, if it throws something whose substance can be changed.
    pub fn thrown_by(&self, weapon: Weapon) -> Option<&Nature> {
        match weapon {
            Weapon::CrateThrower => Some(&self.crates),
            Weapon::IcecreamLobber => Some(&self.scoops),
            _ => None,
        }
    }

    /// Goes back to what is saved about everything that the players throw.
    pub fn reset_thrown(&mut self) {
        for kind in [&self.crates, &self.scoops].map(|nature| nature.kind.clone()) {
            self.set_change(&kind, self.saved_change_to(&kind));
        }
    }

    /// What a crate is like that is thrown now.
    pub fn of_crate(&self) -> Behaviour {
        self.crates.with(&of(&self.used, &self.crates.kind))
    }

    /// How dense scoops are now, if the weapon makes them this dense.
    pub fn scoop_density(&self, of_weapon: f32) -> f32 {
        let now = self.scoops.with(&of(&self.used, &self.scoops.kind));
        if now.keeps_density {
            of_weapon
        } else {
            now.density
        }
    }

    /// What a player is like by nature.
    pub fn nature_of(&self, player: Player) -> &Nature {
        &self.players[player.0 as usize % self.players.len()]
    }

    /// What a player is made of instead of flesh, if anything, and what they are like now.
    pub fn of_player(&self, player: Player) -> (Option<&'static Ready>, Behaviour) {
        let nature = self.nature_of(player);
        let change = of(&self.used, &nature.kind);
        (change.swap(), nature.with(&change))
    }

    /// How many objects of the scene are of this kind.
    pub fn count(&self, kind: &str) -> usize {
        let all = self.natures.iter().chain(&self.layers);
        all.filter(|n| n.kind == kind).count()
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
        let nature = self.natures.get(tower as usize);
        // What is thrown has `treat_thrown`.
        let nature = nature.filter(|n| has(&n.kind))?;
        Some(nature.with(&self.change_to(&nature.kind)))
    }

    /// Whether a kind is different now than it was.
    fn is_changed(&self, kind: &str) -> bool {
        of(&self.wanted, kind) != of(&self.used, kind)
    }

    fn needs_rebuild(&self) -> bool {
        self.natures.iter().chain(&self.layers).any(|nature| {
            let swap = |changes| of(changes, &nature.kind).swap().map(|ready| ready.name);
            if swap(&self.wanted) != swap(&self.used) {
                // Its look goes along.
                return true;
            }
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
pub fn use_changes(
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
    if all.is_changed(&all.crates.kind) {
        let was_swapped = of(&all.used, &all.crates.kind).swap().is_some();
        all.turns_crates = Some(Turn { was_swapped });
    }
    all.restores_scoops |= of(&all.used, &all.scoops.kind).swap().is_some()
        && of(&all.wanted, &all.scoops.kind).swap().is_none();
    all.used = all.wanted.clone();
}

/// Crates and scoops look like what they are made of. Too many of them can't be soft, so the others still look as usual then.
fn paint_thrown(substances: Res<Substances>, mut look: ResMut<SceneLook>) {
    let (crates, scoops) = (&substances.crates, &substances.scoops);
    for (nature, tower, is_soft) in [
        (crates, props::CRATE, false),
        (crates, props::SOFT_CRATE, true),
        (scoops, scoops::TOWER, false),
    ] {
        let swap = of(&substances.used, &nature.kind).swap();
        let now = swap
            .filter(|ready| ready.is_soft() == is_soft)
            .map(|ready| own_look(&ready.surface(), ready.inside().as_ref(), ready.breaks_like));
        if look.own.get(&tower) == now.as_ref() {
            continue;
        }
        match now {
            Some(now) => look.own.insert(tower, now),
            None => look.own.remove(&tower),
        };
    }
}

/// Makes crates and scoops what they are to be. New ones come flying at any time, and are made without knowing of any
/// change.
pub fn treat_thrown(mut substances: ResMut<Substances>, mut simulation: ResMut<Simulation>) {
    let all = substances.bypass_change_detection();
    treat_crates(all, &mut simulation.0);
    treat_scoops(all, &mut simulation.0);
}

fn treat_scoops(all: &mut Substances, world: &mut Physics) {
    let change = of(&all.used, &all.scoops.kind);
    let is_restored = std::mem::take(&mut all.restores_scoops);
    if change.is_empty() && !is_restored {
        return;
    }
    let mut now = all.scoops.with(&change);
    // Scoops of iron that turn back into ice cream lose that weight.
    now.keeps_density &= !is_restored;
    world.treat_thrown(scoops::TOWER, &now);
}

fn treat_crates(all: &mut Substances, world: &mut Physics) {
    let change = of(&all.used, &all.crates.kind);
    let turns = std::mem::take(&mut all.turns_crates);
    if change.is_empty() && turns.is_none() {
        return;
    }
    let mut rigid = all.crates.rigid().with(&change);
    if let Some(Turn { was_swapped }) = turns {
        let near = all.near.unwrap_or_default();
        world.turn_crates(&all.crates.with(&change), near);
        // Crates of iron that turn back into wood lose that weight.
        rigid.keeps_density &= !was_swapped;
    }
    world.treat_crates(&rigid);
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (read, problems) = read(&texts, &Texts::new());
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
    fn a_scene_can_have_another_substance_than_all_others() {
        let global = change(&[("substance", "jelly"), ("flex", "0.6")]);
        let all = file(to_save(Place::Global, "stone", &global, &Change::default()));
        for now in [
            change(&[("substance", "ice"), ("crumble", "0.2")]),
            change(&[("strength", "70")]),
            change(&[("substance", "jelly"), ("flex", "0.6"), ("tears_at", "3")]),
            Change::default(),
        ] {
            let own = file(to_save(Place::Scene, "stone", &now, &global));
            let (read, problems) = read(&all, &own);
            assert!(problems.is_empty());
            assert_eq!(of(&read, "stone"), now);
        }
    }

    #[test]
    fn lines_without_sense_are_told() {
        let texts = [
            ("substance.wood.taste", "3"),
            ("substance.wood.strength", "high"),
        ];
        let texts = BTreeMap::from(texts.map(|(a, b)| (a.to_owned(), b.to_owned())));
        assert_eq!(read(&texts, &Texts::new()).1.len(), 2);
    }

    #[test]
    fn the_projects_files_make_sense() {
        let mut saved = Saved::load();
        for scene in crate::files::own_scenes() {
            let scene = crate::saved::key(&crate::files::listed(&scene.file));
            saved.look_up(&scene);
            let (global, own) = (saved.texts("", START), saved.own_texts(&scene, START));
            assert!(read(&global, &own).1.is_empty());
        }
    }
}
