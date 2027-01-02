//! What the objects of a level are like as substances, and changing that while the game runs: how strong they are,
//! how they break, what they weigh, how they burn, and whether they are rigid or soft.
//!
//! A change is about a *kind* of object and not about a single one. Objects are of the same kind if they have the same
//! `substance`, or else the same material. Numbers at the end of those names don't count, so all the shades of stone
//! that a castle has are one kind. See [`kind_of`].
//!
//! A change can also swap the whole substance for one of those in [`READY`], and then its look goes along.
//!
//! [`TRAITS`] lists everything that can be changed. An editor only has to go through that.

use crate::{
    elastic::Elasticity,
    flip, imprint,
    level::{Carvable, Level},
    physics::{Body, FRICTION, World},
    props,
    ready::{READY, Ready},
    snow::{self, Plan},
    substance::Substance,
    surface::Surface,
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
pub const BREAKS_LIKE: [(&str, Substance); 6] = [
    ("concrete", Substance::Concrete),
    ("glass", Substance::Glass),
    ("wood", Substance::Wood),
    ("iron", Substance::Iron),
    ("snow", Substance::Snow),
    ("sand", Substance::Sand),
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
    /// How well it takes prints, from 0 for not at all to 1 for crisp ones. See `imprint.rs`.
    pub imprint: f32,
    /// From 0 for rigid to 1 for floppy. The other two only matter if it isn't 0. See [`Elasticity`].
    pub flex: f32,
    pub stiffness: f32,
    pub tears_at: f32,
    /// Whether what is there already keeps the density that it has, because that was up to whoever made it.
    pub keeps_density: bool,
}

impl Behaviour {
    /// What is usual for something rigid that breaks like this.
    pub fn of(substance: Substance) -> Self {
        let Elasticity {
            stiffness,
            tears_at,
            ..
        } = Elasticity::default();
        Self {
            breaks_like: substance,
            strength: substance.strength(),
            crumble: substance.crumble(),
            density: substance.density(),
            flammable: substance.flammable(),
            surface_friction: FRICTION,
            imprint: substance.imprint(),
            flex: 0.0,
            stiffness,
            tears_at,
            keeps_density: false,
        }
    }

    /// That of a ready-made substance.
    pub fn of_ready(ready: &Ready) -> Self {
        let mut now = Self::of(ready.breaks_like);
        for of in &TRAITS {
            if let Some((_, to)) = ready.values.iter().find(|(name, _)| *name == of.name) {
                (of.set)(&mut now, *to);
            }
        }
        now
    }

    /// How it stretches, if it isn't rigid.
    pub fn elastic(&self) -> Option<Elasticity> {
        (self.flex >= LEAST_FLEX).then_some(Elasticity {
            stiffness: self.stiffness,
            tears_at: self.tears_at,
            flex: self.flex,
        })
    }

    /// Whether the scene has to be built again to get from the one to the other. Anything else can change at once.
    pub fn needs_rebuild(&self, other: &Self) -> bool {
        // What takes prints has a finer grid.
        let takes_prints = |one: &Self| one.imprint >= imprint::LEAST;
        self.breaks_like != other.breaks_like
            || takes_prints(self) != takes_prints(other)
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
pub const FLAMMABLE: usize = 4;
pub const SURFACE_FRICTION: usize = 5;
pub const IMPRINT: usize = 6;
pub const FLEX: usize = 7;
const COUNT: usize = 10;

pub const TRAITS: [Trait; COUNT] = [
    Trait {
        name: "breaks_like",
        label: "Breaks like",
        unit: "",
        note: "The shape of cuts and debris. Starts the scene again",
        least: 0.0,
        most: (BREAKS_LIKE.len() - 1) as f32,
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
        name: "imprint",
        label: "Imprintability",
        unit: "",
        note: "How well feet and whatever falls on it leave prints. 0 takes none, sand has 0.3 and its prints round out, snow \
            has 1 and keeps them crisp. Going from 0 to more starts the scene again",
        least: 0.0,
        most: 1.0,
        step: 0.05,
        is_wide: false,
        is_for_soft: false,
        get: |b| b.imprint,
        set: |b, to| b.imprint = to,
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

/// What was changed about a kind of object.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change {
    /// The one of [`READY`] that it is made of instead, by its place.
    swap: Option<usize>,
    /// The new value of each of the [`TRAITS`], as far as it has one.
    values: [Option<f32>; COUNT],
}

/// What the swap is called among the names of the [`TRAITS`].
pub const SWAP: &str = "substance";
/// What is written for that if something is what it is by itself, although elsewhere it is swapped.
pub const NO_SWAP: &str = "own";

impl Change {
    /// What it is made of instead of its own substance.
    pub fn swap(&self) -> Option<&'static Ready> {
        self.swap.map(|place| &READY[place])
    }

    /// Makes it one of [`READY`] as that is, or its own substance again. What was changed about the one from before means
    /// nothing any more.
    pub fn swapped(to: Option<usize>) -> Self {
        Self {
            swap: to.filter(|place| *place < READY.len()),
            values: [None; COUNT],
        }
    }

    /// Sets one of the [`TRAITS`], within its limits, or sets it back.
    pub fn set(&mut self, place: usize, to: Option<f32>) {
        let of = &TRAITS[place];
        self.values[place] = to
            .filter(|to| to.is_finite())
            .map(|to| to.clamp(of.least, of.most));
    }

    pub fn get(&self, place: usize) -> Option<f32> {
        self.values[place]
    }

    pub fn is_empty(&self) -> bool {
        self.swap.is_none() && self.values.iter().all(Option::is_none)
    }

    /// Sets one by the name of its property. Returns whether that made sense.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        if name == SWAP {
            self.swap = Ready::named(value);
            return self.swap.is_some() || value == NO_SWAP;
        }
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
        let swap = self.swap().map(|ready| (SWAP, ready.name.to_owned()));
        let set = self.values.iter().enumerate();
        let set = set.filter_map(|(n, value)| {
            let value = (*value)?;
            let text = if n == BREAKS {
                BREAKS_LIKE[value as usize].0.into()
            } else {
                value.to_string()
            };
            Some((TRAITS[n].name, text))
        });
        swap.into_iter().chain(set)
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
    /// Whether it can be swapped for something soft. Some things only are as soft as that says.
    can_be_soft: bool,
    /// Where its middle is when the level starts.
    centre: Vec3,
    pub unbreakable: bool,
    /// Whether it stays rigid because too many others are soft already, and so isn't swapped for something soft either.
    left_out: bool,
    /// Whether it is a layer of snow or sand, see `snow.rs`.
    pub is_layer: bool,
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
        is_usual[IMPRINT] = carvable.imprint.is_none();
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
        can[IMPRINT] = !carvable.unbreakable && !is_limb && carvable.hinge.is_none();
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
                imprint: carvable.imprint(),
                flex: elastic.map_or(0.0, |e| e.flex.max(LEAST_FLEX)),
                stiffness: usual_elastic.stiffness,
                tears_at: usual_elastic.tears_at,
                keeps_density: false,
            },
            is_usual,
            can,
            can_be_soft,
            centre: carvable.shape.centre,
            unbreakable: carvable.unbreakable,
            left_out: false,
            is_layer: false,
        }
    }

    /// That of the crates that the player throws. What those weigh is up to the weapon, as long as they are of wood.
    pub fn of_crates() -> Self {
        let usual = Behaviour {
            density: props::CRATE_DENSITY,
            keeps_density: true,
            ..Behaviour::of(Substance::Wood)
        };
        let mut nature = Self::made("crate", usual, &[]);
        nature.can = [true; COUNT];
        (nature.can[BREAKS], nature.can[DENSITY]) = (false, false);
        nature
    }

    /// That of something which a game makes, and which can be swapped for anything. Besides that, only some of the
    /// [`TRAITS`] can be changed, and how soft it is once it was swapped for something soft.
    pub fn made(kind: &str, usual: Behaviour, traits: &[usize]) -> Self {
        Self {
            kind: kind.into(),
            usual,
            is_usual: [false; COUNT],
            can: std::array::from_fn(|place| traits.contains(&place)),
            can_be_soft: true,
            centre: Vec3::ZERO,
            unbreakable: false,
            left_out: false,
            is_layer: false,
        }
    }

    /// That of a layer of snow or sand. It can become the other of the two, and take prints better
    /// or worse.
    fn of_layer(plan: &Plan) -> Self {
        let mut can = [false; COUNT];
        can[IMPRINT] = true;
        Self {
            kind: plan.kind.clone(),
            usual: Behaviour {
                imprint: plan.imprint,
                ..Behaviour::of(plan.substance)
            },
            can,
            can_be_soft: false,
            centre: plan.shape.centre,
            is_layer: true,
            ..Self::of_crates()
        }
    }

    /// That of the scoops of the icecreamLobber, which are white stone. They stick to things, so they can't be soft. What
    /// those weigh is up to the weapon too, as long as they are of that stone.
    pub fn of_scoops() -> Self {
        let mut can = [true; COUNT];
        can[BREAKS] = false;
        can[DENSITY] = false;
        can[FLEX..].fill(false);
        Self {
            can_be_soft: false,
            kind: "scoop".into(),
            usual: Behaviour {
                keeps_density: true,
                ..Behaviour::of(Substance::Concrete)
            },
            can,
            ..Self::of_crates()
        }
    }

    /// Whether one of the [`TRAITS`] can be changed, once it is changed like this.
    pub fn can(&self, place: usize, change: &Change) -> bool {
        if self.can[place] {
            return true;
        }
        let Some(ready) = self.swap(change).filter(|_| !self.is_layer) else {
            return false;
        };
        let is_made = self.can_be_soft && !self.can[FLEX];
        // Whatever a game makes moves about, and only what stays where it is takes prints.
        let fits = place != BREAKS && place != IMPRINT && (place < FLEX || ready.is_soft());
        place == DENSITY || is_made && fits
    }

    /// One of the same kind that stays rigid, whatever is soft.
    pub fn rigid(&self) -> Self {
        Self {
            left_out: true,
            ..self.clone()
        }
    }

    pub fn can_be_soft(&self) -> bool {
        self.can_be_soft
    }

    /// Whether it can be swapped for that. Not everything can be soft.
    pub fn can_become(&self, ready: &Ready) -> bool {
        let is_loose = [Substance::Snow, Substance::Sand].contains(&ready.breaks_like);
        if self.is_layer {
            return is_loose;
        }
        self.can_be_soft || !ready.is_soft()
    }

    /// What it is made of instead after a change.
    fn swap(&self, change: &Change) -> Option<&'static Ready> {
        let fits = |ready: &&Ready| self.can_become(ready) && !(self.left_out && ready.is_soft());
        change.swap().filter(fits)
    }

    /// What it is like after a change.
    pub fn with(&self, change: &Change) -> Behaviour {
        let swap = self.swap(change);
        let mut now = swap.map_or(self.usual, Behaviour::of_ready);
        let is_usual = |place: usize| match swap {
            Some(ready) => !ready.says(TRAITS[place].name),
            None => self.is_usual[place],
        };
        let value = |place: usize| change.values[place].filter(|_| self.can(place, change));
        if let Some(like) = value(BREAKS) {
            (TRAITS[BREAKS].set)(&mut now, like);
            let like = now.breaks_like;
            if is_usual(STRENGTH) {
                now.strength = like.strength();
            }
            if is_usual(CRUMBLE) {
                now.crumble = like.crumble();
            }
            if is_usual(DENSITY) && now.flex == 0.0 {
                now.density = like.density();
            }
            if is_usual(IMPRINT) {
                now.imprint = like.imprint();
            }
            if is_usual(FLAMMABLE) {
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
        let mut natures: Vec<Nature> = carvables
            .map(|(n, carvable)| Nature::of(carvable, limbs.contains(&n)))
            .collect();
        let wanted = |nature: &Nature| {
            let change = changes.get(&nature.kind).filter(|c| !c.is_empty())?;
            Some((change, nature.with(change)))
        };
        let gets_soft = |n: &usize| {
            let was_soft = self.carvables[*n].elastic.is_some();
            !was_soft && wanted(&natures[*n]).is_some_and(|(_, now)| now.elastic().is_some())
        };
        let mut new_soft: Vec<usize> = (0..natures.len()).filter(gets_soft).collect();
        if let Some(near) = near {
            let far = |n: &usize| natures[*n].centre.distance_squared(near);
            new_soft.sort_by(|a, b| far(a).total_cmp(&far(b)));
        }
        for &n in new_soft.iter().skip(MOST_SOFT) {
            natures[n].left_out = true;
        }
        for (carvable, nature) in self.carvables.iter_mut().zip(&natures) {
            let Some((change, now)) = wanted(nature) else {
                continue;
            };
            if let Some(ready) = nature.swap(change) {
                // Leaves stay leaves, or a tree would turn into thousands of blocks.
                let is_leafy = carvable.surface.is_leafy;
                carvable.surface = Surface {
                    is_leafy,
                    ..ready.surface()
                };
                carvable.inside = ready.inside();
                (carvable.color, carvable.finish) =
                    (carvable.surface.color, carvable.surface.finish);
            }
            carvable.breaks_like = Some(now.breaks_like);
            carvable.strength = Some(now.strength);
            carvable.crumble = Some(now.crumble);
            carvable.density = Some(now.density);
            carvable.flammable = now.flammable;
            carvable.surface_friction = Some(now.surface_friction);
            carvable.imprint = Some(now.imprint);
            // That of a loose block is what makes it one, so it stays there.
            carvable.friction = carvable.friction.map(|_| now.surface_friction);
            carvable.elastic = now.elastic().filter(|_| !nature.left_out);
        }
        natures
    }
}

impl Level {
    /// The same as [`Self::change_behaviour`] for the layers of snow and sand, by their number.
    pub fn change_layers(&mut self, changes: &Changes) -> Vec<Nature> {
        let natures: Vec<Nature> = self.snow.iter().map(Nature::of_layer).collect();
        for (plan, nature) in self.snow.iter_mut().zip(&natures) {
            if let Some(change) = changes.get(&nature.kind) {
                plan.imprint = nature.with(change).imprint;
                if let Some(ready) = nature.swap(change) {
                    (plan.substance, plan.color) = (ready.breaks_like, ready.surface().color);
                }
            }
        }
        natures
    }
}

impl World {
    /// Changes what is there already. `of` says what the bodies of a tower are like now, or nothing for those that
    /// stay as they are. What only a new level can do is left out, see [`Behaviour::needs_rebuild`].
    pub fn change_behaviour(&mut self, of: impl Fn(u32) -> Option<Behaviour>) {
        self.snow
            .change_imprints(|layer| Some(of(snow::tower_of(layer))?.imprint));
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
    /// never move have none. Layers of snow have a number as well, see [`snow::tower_of`].
    pub fn first_thing(&self, origin: Vec3, dir: Vec3, range: f32) -> Option<(f32, Option<u32>)> {
        let bodies = self.bodies.iter();
        let bodies =
            bodies.filter_map(|b| Some((b.first_material(origin, dir, range)?, Some(b.tower))));
        let elastic = self.first_elastic(origin, dir, range);
        let elastic = elastic.map(|(far, tower)| (far, Some(tower)));
        let solids = self.solids.iter();
        let solids = solids.filter_map(|s| Some((s.stops_ball(origin, dir, 0.0)?.0, None)));
        let snow = self.snow.first_hit(origin, dir, range);
        let snow = snow.map(|(far, layer)| (far, Some(snow::tower_of(layer))));
        let hits = bodies.chain(elastic).chain(solids).chain(snow);
        hits.filter(|(far, _)| *far < range)
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

impl Body {
    /// Turns it into something rigid that is all of this, also where it was covered by something else until now.
    pub fn become_all(&mut self, now: &Behaviour) {
        self.piece.substance = now.breaks_like;
        self.piece.skin = None;
        self.behave(now);
    }

    /// Returns whether it can bear another load than before, or is another one itself.
    pub(crate) fn behave(&mut self, now: &Behaviour) -> bool {
        let strength = self.strength();
        self.strength = Some(now.strength);
        self.crumble = Some(now.crumble);
        self.flammable = now.flammable;
        self.imprint = Some(now.imprint);
        if self.friction() != now.surface_friction {
            self.surface_friction = Some(now.surface_friction);
            self.friction = self.friction.map(|_| now.surface_friction);
        }
        if now.flammable == 0.0 {
            // Nothing would ever put that out.
            self.put_out();
        }
        let density = self.piece.density;
        if !now.keeps_density && density != now.density {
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
    use crate::level::Finish;
    use glam::Quat;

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
    fn a_layer_of_snow_can_become_sand() {
        let mut level = scene("scene09-snow-garden");
        let natures = level.change_layers(&Changes::new());
        assert_eq!(natures[0].kind, "snow");
        let named = |name: &str| &READY[Ready::named(name).unwrap()];
        assert!(natures[0].can_become(named("sand")) && !natures[0].can_become(named("wood")));
        let changes = Changes::from([("snow".into(), change(&[("substance", "sand")]))]);
        level.change_layers(&changes);
        let plan = &level.snow[0];
        assert_eq!((plan.substance, plan.imprint), (Substance::Sand, 0.3));
        let world = World::from_level(&mut level);
        let from = Vec3::new(0.0, 3.0, 6.0);
        let (far, tower) = world.first_thing(from, Vec3::NEG_Y, 9.0).unwrap();
        assert!((far - 2.8).abs() < 0.03, "{far}");
        assert_eq!(tower.and_then(snow::layer_of), Some(0));
    }

    #[test]
    fn a_crate_can_become_a_block_of_snow() {
        let mut world = World::default();
        world.add_crate(Vec3::Y * 0.5, glam::Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
        let coarse = world.bodies[0].piece.cell;
        let snow = Nature::of_crates().with(&change(&[("substance", "snow")]));
        assert_eq!(snow.imprint, 1.0);
        for _ in 0..3 {
            world.treat_crates(&snow);
        }
        let body = &world.bodies[0];
        assert_eq!((body.imprint(), body.piece.cell), (1.0, coarse / 2.0));
        assert_eq!(body.version, 1, "only the first time");
        (0..600).for_each(|_| world.step(1.0 / 60.0));
        assert!(world.bodies.len() == 1 && !world.bodies[0].is_fading());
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
    fn a_swap_changes_all_that_something_is() {
        let mut level = scene("scene03-castle-wall");
        let swapped = change(&[("substance", "ice"), ("crumble", "0.1")]);
        let natures = level.change_behaviour(&Changes::from([("stone".into(), swapped)]), None);
        let stone = natures.iter().position(|n| n.kind == "stone").unwrap();
        let carvable = &level.carvables[stone];
        assert_eq!(carvable.surface.finish, Finish::Plain);
        assert_eq!(carvable.substance(), Substance::Glass);
        assert_eq!(carvable.surface_friction, Some(0.05));
        assert_eq!(
            (carvable.strength, carvable.crumble),
            (Some(1000.0), Some(0.1))
        );
        // And everything that isn't said is as usual for what it breaks like.
        let iron = natures[stone].with(&change(&[("substance", "iron")]));
        assert_eq!(iron, Behaviour::of(Substance::Iron));
        let mut again = Change::default();
        for (name, value) in swapped.write() {
            assert!(again.read(name, &value));
        }
        assert_eq!(again, swapped);
        assert!(!again.read("substance", "cheese"));
    }

    #[test]
    fn whatever_is_too_much_to_be_jelly_stays_what_it_was() {
        let mut level = scene("scene03-castle-wall");
        let jelly = Changes::from([("stone".into(), change(&[("substance", "jelly")]))]);
        let natures = level.change_behaviour(&jelly, None);
        let mut soft = 0;
        for (carvable, nature) in level.carvables.iter().zip(&natures) {
            if nature.kind == "stone" {
                let is_soft = carvable.elastic.is_some();
                assert_eq!(carvable.surface.finish == Finish::Stone, !is_soft);
                assert_eq!(nature.with(&jelly["stone"]).flex > 0.0, is_soft);
                soft += usize::from(is_soft);
            }
        }
        assert_eq!(soft, MOST_SOFT);
    }

    #[test]
    fn crates_turn_into_anything_and_back_while_they_fly() {
        let mut world = World::default();
        let velocity = Vec3::new(3.0, 0.0, 0.0);
        world.add_crate(Vec3::Y * 50.0, Quat::IDENTITY, Vec3::ONE, velocity);
        let crates = Nature::of_crates();
        let turn = |world: &mut World, name: &str| {
            let now = crates.with(&change(&[("substance", name)]));
            world.turn_crates(&now, Vec3::ZERO);
            world.treat_crates(&now);
        };
        turn(&mut world, "iron");
        let iron = &world.bodies[0];
        assert!(
            (iron.piece.mass / 3.2 - 1.0).abs() < 0.1,
            "{}",
            iron.piece.mass
        );
        turn(&mut world, "jelly");
        assert!(world.bodies.is_empty());
        let jelly = &world.elastics[0];
        assert!((jelly.mass() * 2.4 - 1.0).abs() < 0.1, "{}", jelly.mass());
        (0..30).for_each(|_| world.step(1.0 / 60.0));
        turn(&mut world, "wood");
        assert!(world.elastics.is_empty());
        let wood = &world.bodies[0];
        assert!(
            (wood.piece.mass / 0.3 - 1.0).abs() < 0.1,
            "{}",
            wood.piece.mass
        );
        assert!((wood.velocity.x - 3.0).abs() < 0.1, "{}", wood.velocity);
        assert!((wood.position - Vec3::new(1.5, 48.8, 0.0)).length() < 0.2);
        // Nothing but a swap says what they weigh.
        let mass = wood.piece.mass;
        world.treat_crates(&crates.with(&Change::default()));
        assert_eq!(world.bodies[0].piece.mass, mass);
    }

    #[test]
    fn only_the_nearest_crates_turn_soft_and_none_is_lost() {
        let mut world = World::default();
        for n in 0..20 {
            let at = Vec3::new(2.0 * n as f32, 0.5, 0.0);
            world.add_crate(at, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
        }
        let jelly = Nature::of_crates().with(&change(&[("substance", "jelly")]));
        world.turn_crates(&jelly, Vec3::ZERO);
        assert_eq!((world.elastics.len(), world.bodies.len()), (MOST_SOFT, 8));
        assert!(world.bodies.iter().all(|b| b.position.x > 23.0));
        // One that is thrown now turns soft in any case, and the oldest goes for that.
        let first = world.elastics[0].id;
        let thrown = world.add_crate(Vec3::Y * 9.0, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
        world.soften_crate(thrown, &jelly);
        assert_eq!((world.elastics.len(), world.bodies.len()), (MOST_SOFT, 8));
        assert!(world.elastics.iter().all(|e| e.id != first));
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
