//! What the objects of a level are like as substances, and changing that while the game runs: how strong they are,
//! how they break, what they weigh, how they burn, and whether they are rigid or soft.
//!
//! A change is about a *kind* of object and not about a single one. Objects are of the same kind if they have the same
//! `substance`, or else the same material. Numbers at the end of those names don't count, so all the shades of stone
//! that a castle has are one kind. See [`kind_of`].
//!
//! [`TRAITS`] lists everything that can be changed. An editor only has to go through that.

use crate::{
    elastic::Elasticity,
    flip,
    level::{Carvable, Level},
    physics::{Body, FRICTION, World},
    props,
    substance::Substance,
};
use glam::Vec3;
use std::{collections::BTreeMap, sync::OnceLock};

/// No more objects than this become soft because of a change, those nearest to where it was made. Each of them takes
/// a lot of work as long as it moves, so a whole castle of jelly would bring the game to a halt.
pub const MOST_SOFT: usize = 12;
/// What something is like inside of the engine if it weighs as much as water.
const WATER: f32 = flip::DENSITY;
/// Something elastic with less flex than this is rigid.
const LEAST_FLEX: f32 = 0.01;

/// What can be chosen for `breaks_like`, in the order of the numbers that stand for them.
pub const BREAKS_LIKE: [(&str, Substance); 4] = [
    ("concrete", Substance::Concrete),
    ("glass", Substance::Glass),
    ("wood", Substance::Wood),
    ("iron", Substance::Iron),
];

/// How an object behaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behaviour {
    pub breaks_like: Substance,
    pub strength: f32,
    pub crumble: f32,
    /// Mass of a cubic metre, where concrete has 1.
    pub density: f32,
    pub flammable: f32,
    /// How well things and feet hold on to its surface.
    pub surface_friction: f32,
    /// From 0 for rigid to 1 for floppy. The other two only matter if it isn't 0. See [`Elasticity`].
    pub flex: f32,
    pub stiffness: f32,
    pub tears_at: f32,
}

impl Behaviour {
    /// How it stretches, if it isn't rigid.
    fn elastic(&self) -> Option<Elasticity> {
        (self.flex >= LEAST_FLEX).then_some(Elasticity {
            stiffness: self.stiffness,
            tears_at: self.tears_at,
            flex: self.flex,
        })
    }

    /// Whether the scene has to be built again to get from the one to the other. Anything else can change at once.
    pub fn needs_rebuild(&self, other: &Self) -> bool {
        self.breaks_like != other.breaks_like
            || self.elastic().is_some() != other.elastic().is_some()
    }
}

/// One thing about a [`Behaviour`] that can be changed.
pub struct Trait {
    /// What the custom property is called, see `docs/blender-naming.md`.
    pub name: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub note: &'static str,
    pub least: f32,
    pub most: f32,
    pub step: f32,
    /// Whether it can be very different, so that a slider should go in ever bigger steps.
    pub is_wide: bool,
    /// Whether it only matters to what is soft.
    pub is_for_soft: bool,
    pub get: fn(&Behaviour) -> f32,
    set: fn(&mut Behaviour, f32),
}

/// The place of each in [`TRAITS`].
const BREAKS: usize = 0;
const STRENGTH: usize = 1;
const CRUMBLE: usize = 2;
pub const DENSITY: usize = 3;
const FLAMMABLE: usize = 4;
pub const SURFACE_FRICTION: usize = 5;
pub const FLEX: usize = 6;
const COUNT: usize = 9;

pub const TRAITS: [Trait; COUNT] = [
    Trait {
        name: "breaks_like",
        label: "Breaks like",
        unit: "",
        note: "The shape of cuts and debris. Starts the scene again",
        least: 0.0,
        most: 3.0,
        step: 1.0,
        is_wide: false,
        is_for_soft: false,
        get: |b| {
            let place = BREAKS_LIKE.iter().position(|(_, s)| *s == b.breaks_like);
            place.unwrap_or_default() as f32
        },
        set: |b, to| b.breaks_like = BREAKS_LIKE[to as usize].1,
    },
    Trait {
        name: "strength",
        label: "Strength",
        unit: "m",
        note: "How high a pillar of it can get before it crushes its own base. Glass has 350, concrete 14000",
        least: 1.0,
        most: 1e6,
        step: 1.0,
        is_wide: true,
        is_for_soft: false,
        get: |b| b.strength,
        set: |b, to| b.strength = to,
    },
    Trait {
        name: "crumble",
        label: "Crumbliness",
        unit: "",
        note: "0 is one clean break, 1 is many small pieces",
        least: 0.0,
        most: 1.0,
        step: 0.05,
        is_wide: false,
        is_for_soft: false,
        get: |b| b.crumble,
        set: |b, to| b.crumble = to,
    },
    Trait {
        name: "density",
        label: "Density",
        unit: "x water",
        note: "Concrete has 2.4. Under 1 it floats",
        least: 0.01,
        most: 20.0,
        step: 0.01,
        is_wide: true,
        is_for_soft: false,
        get: |b| b.density / WATER,
        set: |b, to| b.density = to * WATER,
    },
    Trait {
        name: "flammable",
        label: "Flammability",
        unit: "x wood",
        note: "How fast it burns. At 0 it can't",
        least: 0.0,
        most: 20.0,
        step: 0.1,
        is_wide: true,
        is_for_soft: false,
        get: |b| b.flammable,
        set: |b, to| b.flammable = to,
    },
    Trait {
        name: "surface_friction",
        label: "Surface friction",
        unit: "",
        note: "How well things and feet hold on to it. Ice has 0.05, and most things 0.6",
        least: 0.0,
        most: 1.0,
        step: 0.01,
        is_wide: false,
        is_for_soft: false,
        get: |b| b.surface_friction,
        set: |b, to| b.surface_friction = to,
    },
    Trait {
        name: "flex",
        label: "Flex",
        unit: "",
        note: "0 is rigid, 1 is floppy like wet cloth. Going from rigid to soft or back starts the scene again",
        least: 0.0,
        most: 1.0,
        step: 0.05,
        is_wide: false,
        is_for_soft: false,
        get: |b| b.flex,
        set: |b, to| b.flex = if to < LEAST_FLEX { 0.0 } else { to },
    },
    Trait {
        name: "elastic",
        label: "Stiffness",
        unit: "kPa",
        note: "How hard it is to stretch: 30 for wobbly jelly, 1000 for soft rubber",
        least: 5.0,
        most: 5000.0,
        step: 1.0,
        is_wide: true,
        is_for_soft: true,
        get: |b| b.stiffness,
        set: |b, to| b.stiffness = to,
    },
    Trait {
        name: "tears_at",
        label: "Tears at",
        unit: "x",
        note: "How far it can be stretched before it tears",
        least: 1.1,
        most: 10.0,
        step: 0.1,
        is_wide: false,
        is_for_soft: true,
        get: |b| b.tears_at,
        set: |b, to| b.tears_at = to,
    },
];

/// What was changed about a kind of object: the new value of each of the [`TRAITS`], as far as it has one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change([Option<f32>; COUNT]);

impl Change {
    /// Sets one of the [`TRAITS`], within its limits, or sets it back.
    pub fn set(&mut self, place: usize, to: Option<f32>) {
        let of = &TRAITS[place];
        self.0[place] = to
            .filter(|to| to.is_finite())
            .map(|to| to.clamp(of.least, of.most));
    }

    pub fn get(&self, place: usize) -> Option<f32> {
        self.0[place]
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    /// This one, completed with another where it says nothing.
    pub fn or(self, other: Self) -> Self {
        Self(std::array::from_fn(|n| self.0[n].or(other.0[n])))
    }

    /// Sets one by the name of its property. Returns whether that made sense.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        // What was saved before `softness` got its new name.
        let name = if name == "softness" { "flex" } else { name };
        let Some(place) = TRAITS.iter().position(|of| of.name == name) else {
            return false;
        };
        let value = if place == BREAKS {
            let named = BREAKS_LIKE.iter().position(|(name, _)| *name == value);
            named.map(|n| n as f32)
        } else {
            value.parse().ok().filter(|v: &f32| v.is_finite())
        };
        if value.is_some() {
            self.set(place, value);
        }
        value.is_some()
    }

    /// The names of the properties that it changes and their values, for [`Self::read`].
    pub fn write(&self) -> impl Iterator<Item = (&'static str, String)> {
        let set = self.0.iter().enumerate();
        set.filter_map(|(n, value)| {
            let value = (*value)?;
            let text = if n == BREAKS {
                BREAKS_LIKE[value as usize].0.into()
            } else {
                value.to_string()
            };
            Some((TRAITS[n].name, text))
        })
    }
}

/// What was changed, by the kind of object.
pub type Changes = BTreeMap<String, Change>;

/// The kind that objects with this substance or material belong to: the words of its name in small letters, without
/// numbers at the end. `Castle Stone 3` and `castle-stone.001` are both `castle stone`.
pub fn kind_of(name: &str) -> String {
    let name = name.to_lowercase();
    let words = name.split(|c: char| !c.is_alphanumeric());
    let mut words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let is_number = |word: &&str| word.bytes().all(|b| b.is_ascii_digit());
    while words.len() > 1 && words.last().is_some_and(is_number) {
        words.pop();
    }
    words.join(" ")
}

/// What an object is like before anything is changed about it.
#[derive(Clone, Debug)]
pub struct Nature {
    pub kind: String,
    usual: Behaviour,
    /// Which of those come from its substance. They become others if it breaks like something else.
    is_usual: [bool; COUNT],
    /// Which of the [`TRAITS`] it has.
    can: [bool; COUNT],
    /// Where its middle is when the level starts.
    centre: Vec3,
    pub unbreakable: bool,
}

impl Nature {
    fn of(carvable: &Carvable, is_limb: bool) -> Self {
        let substance = carvable.substance();
        let elastic = carvable.elastic;
        let usual_elastic = elastic.unwrap_or_default();
        let mut is_usual = [false; COUNT];
        is_usual[STRENGTH] = carvable.strength.is_none();
        is_usual[CRUMBLE] = carvable.crumble.is_none();
        is_usual[DENSITY] = carvable.density.is_none();
        is_usual[FLAMMABLE] = carvable.flammable == substance.flammable();
        let usual_density = if elastic.is_some() {
            crate::elastic::DENSITY
        } else {
            substance.density()
        };
        // Those that hang on something would lose that, and so would limbs and leaves.
        let can_be_soft = !carvable.unbreakable
            && !is_limb
            && carvable.hinge.is_none()
            && carvable.attached_to.is_none()
            && !carvable.surface.is_leafy;
        let mut can = [true; COUNT];
        can[FLEX..].fill(can_be_soft);
        Self {
            kind: carvable.kind.clone(),
            usual: Behaviour {
                breaks_like: substance,
                strength: carvable.strength.unwrap_or(substance.strength()),
                crumble: carvable.crumble.unwrap_or(substance.crumble()),
                density: carvable.density.unwrap_or(usual_density),
                flammable: carvable.flammable,
                surface_friction: (carvable.friction)
                    .or(carvable.surface_friction)
                    .unwrap_or(FRICTION),
                flex: elastic.map_or(0.0, |e| e.flex.max(LEAST_FLEX)),
                stiffness: usual_elastic.stiffness,
                tears_at: usual_elastic.tears_at,
            },
            is_usual,
            can,
            centre: carvable.shape.centre,
            unbreakable: carvable.unbreakable,
        }
    }

    /// That of the crates that the player throws. What those weigh is up to the weapon.
    pub fn of_crates() -> Self {
        let wood = Substance::Wood;
        let Elasticity {
            stiffness,
            tears_at,
            ..
        } = Elasticity::default();
        let mut can = [true; COUNT];
        can[BREAKS] = false;
        can[DENSITY] = false;
        can[FLEX..].fill(false);
        Self {
            kind: "crate".into(),
            usual: Behaviour {
                breaks_like: wood,
                strength: wood.strength(),
                crumble: wood.crumble(),
                density: props::CRATE_DENSITY,
                flammable: wood.flammable(),
                surface_friction: FRICTION,
                flex: 0.0,
                stiffness,
                tears_at,
            },
            is_usual: [false; COUNT],
            can,
            centre: Vec3::ZERO,
            unbreakable: false,
        }
    }

    /// Whether one of the [`TRAITS`] can be changed.
    pub fn can(&self, place: usize) -> bool {
        self.can[place]
    }

    /// What it is like after a change.
    pub fn with(&self, change: &Change) -> Behaviour {
        let mut now = self.usual;
        let value = |place: usize| change.0[place].filter(|_| self.can[place]);
        if let Some(like) = value(BREAKS) {
            (TRAITS[BREAKS].set)(&mut now, like);
            let like = now.breaks_like;
            if self.is_usual[STRENGTH] {
                now.strength = like.strength();
            }
            if self.is_usual[CRUMBLE] {
                now.crumble = like.crumble();
            }
            if self.is_usual[DENSITY] && now.flex == 0.0 {
                now.density = like.density();
            }
            if self.is_usual[FLAMMABLE] {
                now.flammable = like.flammable();
            }
        }
        for (place, of) in TRAITS.iter().enumerate().skip(1) {
            if let Some(to) = value(place) {
                (of.set)(&mut now, to);
            }
        }
        now
    }
}

impl Level {
    /// Changes what its objects are like, before [`World::from_level`] builds them. Returns what each of the carvable
    /// ones was like before that, by its number. Too many can't be soft at once: `near` says where that matters most.
    pub fn change_behaviour(&mut self, changes: &Changes, near: Option<Vec3>) -> Vec<Nature> {
        let limbs: Vec<usize> = self.rig_parts.iter().map(|part| part.carvable).collect();
        let carvables = self.carvables.iter().enumerate();
        let natures: Vec<Nature> = carvables
            .map(|(n, carvable)| Nature::of(carvable, limbs.contains(&n)))
            .collect();
        let mut new_soft = Vec::new();
        for (n, (carvable, nature)) in self.carvables.iter_mut().zip(&natures).enumerate() {
            let Some(change) = changes.get(&nature.kind).filter(|c| !c.is_empty()) else {
                continue;
            };
            let now = nature.with(change);
            carvable.breaks_like = Some(now.breaks_like);
            carvable.strength = Some(now.strength);
            carvable.crumble = Some(now.crumble);
            carvable.density = Some(now.density);
            carvable.flammable = now.flammable;
            carvable.surface_friction = Some(now.surface_friction);
            // That of a loose block is what makes it one, so it stays there.
            carvable.friction = carvable.friction.map(|_| now.surface_friction);
            let was_soft = carvable.elastic.is_some();
            carvable.elastic = now.elastic();
            if !was_soft && carvable.elastic.is_some() {
                new_soft.push(n);
            }
        }
        if let Some(near) = near {
            let far = |n: &usize| natures[*n].centre.distance_squared(near);
            new_soft.sort_by(|a, b| far(a).total_cmp(&far(b)));
        }
        for &n in new_soft.iter().skip(MOST_SOFT) {
            self.carvables[n].elastic = None;
        }
        natures
    }
}

impl World {
    /// Changes what is there already. `of` says what the bodies of a tower are like now, or nothing for those that
    /// stay as they are. What only a new level can do is left out, see [`Behaviour::needs_rebuild`].
    pub fn change_behaviour(&mut self, of: impl Fn(u32) -> Option<Behaviour>) {
        for body in &mut self.bodies {
            let Some(now) = of(body.tower) else {
                continue;
            };
            if body.behave(&now) && body.part.is_some() {
                // What stood so far may be too weak now, or what is on it too heavy.
                self.disturbed.push(body.id);
            }
        }
        for elastic in &mut self.elastics {
            if let Some(now) = of(elastic.tower)
                && let Some(elasticity) = now.elastic()
            {
                elastic.become_like(elasticity, now.density);
            }
        }
    }

    /// The first thing along a line: how far off it is, and the number of its tower if it is carvable. Things that
    /// never move have none.
    pub fn first_thing(&self, origin: Vec3, dir: Vec3, range: f32) -> Option<(f32, Option<u32>)> {
        let bodies = self.bodies.iter();
        let bodies =
            bodies.filter_map(|b| Some((b.first_material(origin, dir, range)?, Some(b.tower))));
        let elastic = self.first_elastic(origin, dir, range);
        let elastic = elastic.map(|(far, tower)| (far, Some(tower)));
        let solids = self.solids.iter();
        let solids = solids.filter_map(|s| Some((s.stops_ball(origin, dir, 0.0)?.0, None)));
        let hits = bodies.chain(elastic).chain(solids);
        hits.filter(|(far, _)| *far < range)
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

impl Body {
    /// Returns whether it can bear another load than before, or is another one itself.
    fn behave(&mut self, now: &Behaviour) -> bool {
        let strength = self.strength();
        self.strength = Some(now.strength);
        self.crumble = Some(now.crumble);
        self.flammable = now.flammable;
        if self.friction() != now.surface_friction {
            self.surface_friction = Some(now.surface_friction);
            self.friction = self.friction.map(|_| now.surface_friction);
        }
        if now.flammable == 0.0 {
            // Nothing would ever put that out.
            self.put_out();
        }
        let density = self.piece.density;
        // That of a crate is up to whoever threw it.
        if self.tower != props::CRATE && density != now.density {
            self.piece.set_density(now.density);
            self.blocks = OnceLock::new();
            self.wake();
        }
        let is_other = strength != now.strength || density != self.piece.density;
        if is_other {
            self.borne = 0.0;
        }
        is_other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(name: &str) -> Level {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/scenes/");
        Level::from_glb(&std::fs::read(format!("{folder}{name}.glb")).unwrap()).unwrap()
    }

    fn change(all: &[(&str, &str)]) -> Change {
        let mut change = Change::default();
        for (name, value) in all {
            assert!(change.read(name, value), "{name} {value}");
        }
        change
    }

    #[test]
    fn names_that_only_differ_by_a_number_are_one_kind() {
        for (name, kind) in [
            ("Castle Stone 3", "castle stone"),
            ("stone-0", "stone"),
            ("Weathered Basalt.002", "weathered basalt"),
            ("Wood", "wood"),
            ("7", "7"),
            ("", ""),
        ] {
            assert_eq!(kind_of(name), kind);
        }
    }

    #[test]
    fn a_change_can_be_written_down_and_read_again() {
        let all = [
            ("breaks_like", "wood"),
            ("strength", "70"),
            ("flex", "0.25"),
        ];
        let one = change(&all);
        let mut again = Change::default();
        for (name, value) in one.write() {
            assert!(again.read(name, &value));
        }
        assert_eq!(one, again);
        assert!(!again.read("strength", "strong") && !again.read("taste", "1"));
        assert_eq!(one, again);
        assert!(Change::default().read("softness", "0.5"), "its old name");
        assert!(again.read("crumble", "7"));
        assert_eq!(again.get(CRUMBLE), Some(1.0));
    }

    #[test]
    fn what_breaks_like_something_else_gets_its_usual_numbers() {
        let mut level = scene("scene02-skyscraper");
        let natures = level.change_behaviour(&Changes::new(), None);
        let concrete = natures.iter().find(|n| n.kind == "concrete").unwrap();
        let usual = concrete.with(&Change::default());
        assert_eq!(usual.breaks_like, Substance::Concrete);
        let wood = concrete.with(&change(&[("breaks_like", "wood"), ("crumble", "0.9")]));
        assert_eq!(wood.strength, Substance::Wood.strength());
        assert_eq!((wood.crumble, wood.flammable), (0.9, 1.0));
        assert!(wood.needs_rebuild(&usual));
    }

    #[test]
    fn all_of_a_kind_change_and_nothing_else_does() {
        let mut level = scene("scene02-skyscraper");
        let changes = Changes::from([("glass".into(), change(&[("strength", "9")]))]);
        let natures = level.change_behaviour(&changes, None);
        for (carvable, nature) in level.carvables.iter().zip(&natures) {
            assert_eq!(carvable.strength == Some(9.0), nature.kind == "glass");
        }
    }

    #[test]
    fn a_standing_building_falls_once_it_is_too_weak() {
        let mut level = scene("scene02-skyscraper");
        let natures = level.change_behaviour(&Changes::new(), None);
        let mut world = World::from_level(&mut level);
        let standing = |world: &World| world.bodies.iter().filter(|b| b.anchored).count();
        let run = |world: &mut World| (0..120).for_each(|_| world.step(1.0 / 60.0));
        run(&mut world);
        let before = standing(&world);
        assert!(before > 0);
        let weaken = |to: &str| {
            let weak = change(&[("strength", to)]);
            let natures = &natures;
            move |tower: u32| {
                let nature = natures.get(tower as usize)?;
                (nature.kind == "concrete").then(|| nature.with(&weak))
            }
        };
        // Changing it to something strong enough does nothing.
        world.change_behaviour(weaken("100000"));
        run(&mut world);
        assert_eq!(standing(&world), before);
        world.change_behaviour(weaken("5"));
        run(&mut world);
        assert!(
            standing(&world) < before,
            "{} of {before}",
            standing(&world)
        );
    }

    #[test]
    fn fire_goes_out_on_what_no_longer_burns() {
        let mut level = scene("scene10-wooden-hut");
        let natures = level.change_behaviour(&Changes::new(), None);
        let mut world = World::from_level(&mut level);
        let n = world
            .bodies
            .iter()
            .position(|b| b.flammable == 1.0)
            .unwrap();
        let tower = world.bodies[n].tower;
        world.ignite(world.bodies[n].position, 3.0);
        (0..30).for_each(|_| world.step(1.0 / 60.0));
        let burns = |world: &World| {
            world
                .bodies
                .iter()
                .any(|b| b.tower == tower && b.is_burning())
        };
        assert!(burns(&world));
        let stone = natures[tower as usize].with(&change(&[("flammable", "0")]));
        world.change_behaviour(|t| (t == tower).then_some(stone));
        assert!(!burns(&world));
    }

    #[test]
    fn rigid_things_turn_soft_but_not_too_many() {
        let soft = Changes::from([("stone".into(), change(&[("flex", "0.5")]))]);
        let mut level = scene("scene03-castle-wall");
        let natures = level.change_behaviour(&Changes::new(), None);
        let near = natures[40].centre;
        let natures = level.change_behaviour(&soft, Some(near));
        assert!(natures.iter().filter(|n| n.kind == "stone").count() > 300);
        let count = level
            .carvables
            .iter()
            .filter(|c| c.elastic.is_some())
            .count();
        assert_eq!(count, MOST_SOFT);
        assert!(level.carvables[40].elastic.is_some());
        let world = World::from_level(&mut level);
        assert_eq!(world.elastics.len(), MOST_SOFT);
    }

    #[test]
    fn soft_things_can_turn_rigid_softer_or_heavier() {
        let mut level = scene("scene15-jelly");
        let natures = level.change_behaviour(&Changes::new(), None);
        let jelly = natures.iter().position(|n| n.kind == "jelly").unwrap();
        let usual = natures[jelly].with(&Change::default());
        assert!(usual.flex > 0.0);
        let mut world = World::from_level(&mut level);
        let softer = natures[jelly].with(&change(&[("flex", "0.8"), ("density", "3")]));
        assert!(!softer.needs_rebuild(&usual));
        let mass = |world: &World| {
            let found = world.elastics.iter().find(|e| e.tower == jelly as u32);
            found.unwrap().mass()
        };
        let before = mass(&world);
        world.change_behaviour(|tower| (tower == jelly as u32).then_some(softer));
        assert!((mass(&world) / before - 3.0).abs() < 0.1, "{before}");

        let mut level = scene("scene15-jelly");
        let rigid = Changes::from([("jelly".into(), change(&[("flex", "0")]))]);
        level.change_behaviour(&rigid, None);
        let world = World::from_level(&mut level);
        assert!(world.elastics.iter().all(|e| e.tower != jelly as u32));
        assert!(world.bodies.iter().any(|b| b.tower == jelly as u32));
    }

    #[test]
    fn a_line_finds_the_first_thing() {
        let mut level = scene("scene02-skyscraper");
        let natures = level.change_behaviour(&Changes::new(), None);
        let world = World::from_level(&mut level);
        let body = &world.bodies[0];
        let from = body.position + Vec3::new(0.0, 3.0, 200.0);
        let (far, tower) = world.first_thing(from, Vec3::NEG_Z, 400.0).unwrap();
        assert!(far < 200.0);
        assert!(natures.get(tower.unwrap() as usize).is_some());
        let sky = world.first_thing(from, Vec3::Y, 400.0);
        assert!(sky.is_none_or(|(_, tower)| tower.is_some()));
    }
}
