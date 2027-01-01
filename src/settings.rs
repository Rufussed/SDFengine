//! What can be changed while the game runs: the numbers of the scene, the player and the weapons. [`GROUPS`] lists
//! them all, with their names and limits. The panel that shows them is `web/panel.js` on the page and `panel.rs` in
//! the desktop app. Both go by that list, so a new number only needs a line there and a place that reads it.

use crate::{
    beam::BeamSize,
    city::Simulation,
    controls, enemies,
    fireball::FireballSize,
    saber::SaberSize,
    shortcuts::{self, json_text},
    sky_settings::{self, SkySettings},
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_core::{
    balls::Ball,
    blood::BloodRule,
    bullets::Hole,
    level::Level,
    physics::World as Physics,
    props::{self, Cube},
    rapier::{enemies::EnemyRules, lab::Abilities},
    scoops,
    splashes::WaterBall,
    trebuchet,
};

/// The mass of a cubic metre of concrete, which is what the engine measures masses in, in kilograms.
const CONCRETE: f32 = 2400.0;

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Settings>().add_systems(
            Update,
            (take_changes, use_in_scene, use_in_hand, tell_page)
                .chain()
                .after(weapons::swap),
        );
    }
}

/// The numbers of the scene that is showing. A scene from Blender can bring its own, see
/// `docs/blender-naming.md`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneSettings {
    /// The distance between grid nodes in most objects. The others change in proportion. Changing it makes the scene start again, see `scenes.rs`.
    pub cell: f32,
    pub fade_volume: f32,
    pub fade_seconds: f32,
    pub patch_radius: f32,
    pub patch_depth: f32,
}

impl SceneSettings {
    /// What a scene starts with, once it is built.
    pub fn of(level_cell: f32, world: &Physics) -> Self {
        Self {
            cell: level_cell,
            fade_volume: world.fade_rule.volume,
            fade_seconds: world.fade_rule.seconds,
            patch_radius: world.patch_limits.radius,
            patch_depth: world.patch_limits.depth,
        }
    }

    /// The numbers of a new version of the same scene, except for those that the player changed.
    fn keep_changes(self, now: &Self, before: &Self) -> Self {
        let keep = |new: f32, now: f32, before: f32| if now == before { new } else { now };
        Self {
            cell: keep(self.cell, now.cell, before.cell),
            fade_volume: keep(self.fade_volume, now.fade_volume, before.fade_volume),
            fade_seconds: keep(self.fade_seconds, now.fade_seconds, before.fade_seconds),
            patch_radius: keep(self.patch_radius, now.patch_radius, before.patch_radius),
            patch_depth: keep(self.patch_depth, now.patch_depth, before.patch_depth),
        }
    }
}

impl Default for SceneSettings {
    fn default() -> Self {
        Self::of(Level::default().own_cell, &Physics::default())
    }
}

/// The singularityLauncher's ball, in metres and metres per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Singularity {
    pub radius: f32,
    pub speed: f32,
    pub range: f32,
}

/// Everything that can be changed. Each weapon reads its part when it fires.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Settings {
    pub scene: SceneSettings,
    /// What the scene says itself.
    pub scene_default: SceneSettings,
    pub sky: SkySettings,
    pub player: Abilities,
    /// How far the camera is behind the player, in metres, where no wall is in the way.
    pub camera_distance: f32,
    /// All of their numbers are in `enemies.rs`.
    pub enemies: EnemyRules,
    pub singularity: Singularity,
    pub hole: Hole,
    pub bullet_speed: f32,
    pub scoop: Ball,
    pub stone: Ball,
    pub cube: Cube,
    pub cube_speed: f32,
    pub doll_density: f32,
    pub doll_speed: f32,
    /// What ragdolls lose where they are cut.
    pub blood: BloodRule,
    pub saber: SaberSize,
    pub beam: BeamSize,
    pub fireball: FireballSize,
    pub water_ball: WaterBall,
    /// How many times as fast as usual fires burn.
    pub burning: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scene: SceneSettings::default(),
            scene_default: SceneSettings::default(),
            sky: SkySettings::default(),
            player: Abilities::default(),
            camera_distance: 5.0,
            enemies: enemies::RULES,
            singularity: Singularity {
                radius: 3.0,
                speed: 250.0,
                range: 1000.0,
            },
            hole: Hole::default(),
            // Slower than the singularityLauncher's balls, so that rounds can be seen flying.
            bullet_speed: 150.0,
            scoop: scoops::usual(),
            stone: trebuchet::usual(),
            cube: Cube::default(),
            cube_speed: 30.0,
            doll_density: props::USUAL_DOLL_DENSITY,
            doll_speed: 30.0,
            blood: BloodRule::default(),
            saber: SaberSize::default(),
            beam: BeamSize::default(),
            fireball: FireballSize::default(),
            water_ball: WaterBall::default(),
            burning: 1.0,
        }
    }
}

impl Settings {
    /// What everything is unless somebody changes it.
    pub fn default_here(&self) -> Self {
        Self {
            scene: self.scene_default,
            scene_default: self.scene_default,
            ..default()
        }
    }

    /// Takes over the numbers of a scene that was just opened. `is_same` says whether it is the one from before,
    /// starting afresh. Then what the player changed stays.
    pub fn open_scene(&mut self, scene: SceneSettings, is_same: bool) {
        self.scene = if is_same {
            scene.keep_changes(&self.scene, &self.scene_default)
        } else {
            scene
        };
        self.scene_default = scene;
    }

    /// How many times as big as its own cells the player wants those of the scene.
    pub fn cell_factor(&self) -> f32 {
        self.scene.cell / self.scene_default.cell
    }
}

/// What a group of settings is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum About {
    Scene,
    Sky,
    Sun,
    Planet,
    RedMoon,
    BlueMoon,
    Clouds,
    PaintedClouds,
    SoftClouds,
    Player,
    Enemies,
    Weapon(Weapon),
}

pub struct Group {
    pub about: About,
    pub settings: &'static [Setting],
}

impl Group {
    pub fn title(&self) -> &'static str {
        match self.about {
            About::Scene => "Scene",
            About::Sky => "Sky",
            About::Sun => "Sun",
            About::Planet => "Ringed planet",
            About::RedMoon => "Red moon",
            About::BlueMoon => "Blue moon",
            About::Clouds => "Clouds",
            About::PaintedClouds => "Painted clouds",
            About::SoftClouds => "Soft clouds",
            About::Player => "Player",
            About::Enemies => "Enemies",
            About::Weapon(weapon) => weapon.name(),
        }
    }

    /// Whether it belongs to the weapon in hand.
    pub fn is_in_hand(&self, weapon: Weapon) -> bool {
        self.about == About::Weapon(weapon)
    }
}

/// One number, and how to get at it.
pub struct Setting {
    /// How the page calls it.
    pub id: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub least: f32,
    pub most: f32,
    pub step: f32,
    /// Whether the slider goes in ever bigger steps, for numbers that can be very different.
    pub is_wide: bool,
    /// If this isn't empty, the number only stands for one of these. The first one is 0.
    pub choices: &'static [&'static str],
    /// What else there is to know about it.
    pub note: &'static str,
    pub get: fn(&Settings) -> f32,
    set: fn(&mut Settings, f32),
}

pub const fn setting(
    id: &'static str,
    label: &'static str,
    unit: &'static str,
    (least, most, step): (f32, f32, f32),
    get: fn(&Settings) -> f32,
    set: fn(&mut Settings, f32),
) -> Setting {
    Setting {
        id,
        label,
        unit,
        least,
        most,
        step,
        is_wide: false,
        choices: &[],
        note: "",
        get,
        set,
    }
}

impl Setting {
    pub const fn wide(self) -> Self {
        Self {
            is_wide: true,
            ..self
        }
    }

    pub const fn note(self, note: &'static str) -> Self {
        Self { note, ..self }
    }

    pub const fn choice(self, choices: &'static [&'static str]) -> Self {
        Self { choices, ..self }
    }

    /// Changes it, within its limits. Anything that isn't a number changes nothing.
    pub fn change(&self, settings: &mut Settings, to: f32) {
        if to.is_finite() {
            (self.set)(settings, to.clamp(self.least, self.most));
        }
    }

    /// How many digits it takes after the point.
    pub fn digits(&self) -> usize {
        [1.0, 0.1]
            .iter()
            .filter(|&&s| self.step < s * 0.999)
            .count()
    }

    /// The number as the panel shows it: on one of the steps of the slider, within its limits.
    pub fn shown(&self, settings: &Settings) -> f32 {
        // The fade rule can have no limit.
        let value = (self.get)(settings).clamp(self.least, self.most);
        let steps = ((value - self.least) / self.step).round();
        (self.least + steps * self.step).min(self.most)
    }

    /// Whether it is another one than usual, as far as can be seen.
    pub fn is_changed(&self, settings: &Settings) -> bool {
        let usual = self.shown(&settings.default_here());
        self.is_other(self.shown(settings), usual)
    }

    /// Whether two shown numbers are different ones.
    pub fn is_other(&self, one: f32, another: f32) -> bool {
        (one - another).abs() > self.step * 0.25
    }
}

/// How heavy something is in the engine, if it weighs this many kilograms and has this volume.
fn density(kilograms: f32, volume: f32) -> f32 {
    kilograms / CONCRETE / volume
}

pub const METRES: &str = "m";
const SPEED: &str = "m/s";
const CUT: &str = "A cut is at least as wide as a grid cell";
const HEAVIER: &str = "Follows the diameter, unless you change it after that";

/// All of them, in the order of the panel. Weapons are in the order in which they are swapped.
pub const GROUPS: &[Group] = &[
    Group {
        about: About::Scene,
        settings: &[
            setting(
                "cell",
                "Grid cell size",
                METRES,
                (0.1, 1.0, 0.05),
                |s| s.scene.cell,
                |s, to| s.scene.cell = to,
            )
            .note("Starts the scene again. Smaller cells look better and are slower"),
            setting(
                "fade_volume",
                "Debris fades if under",
                "m³",
                (0.0, 100.0, 0.5),
                |s| s.scene.fade_volume,
                |s, to| s.scene.fade_volume = to,
            )
            .wide(),
            setting(
                "fade_seconds",
                "Debris fades in",
                "s",
                (0.5, 60.0, 0.5),
                |s| s.scene.fade_seconds,
                |s, to| s.scene.fade_seconds = to,
            )
            .wide(),
        ],
    },
    Group {
        about: About::Sky,
        settings: sky_settings::SKY,
    },
    Group {
        about: About::Sun,
        settings: sky_settings::SUN,
    },
    Group {
        about: About::Planet,
        settings: sky_settings::PLANET,
    },
    Group {
        about: About::RedMoon,
        settings: sky_settings::RED_MOON,
    },
    Group {
        about: About::BlueMoon,
        settings: sky_settings::BLUE_MOON,
    },
    Group {
        about: About::Clouds,
        settings: sky_settings::CLOUDS,
    },
    Group {
        about: About::PaintedClouds,
        settings: sky_settings::PAINTED_CLOUDS,
    },
    Group {
        about: About::SoftClouds,
        settings: sky_settings::SOFT_CLOUDS,
    },
    Group {
        about: About::Player,
        settings: &[
            setting(
                "push",
                "Push force",
                "N",
                (0.0, 50_000.0, 50.0),
                |s| s.player.push,
                |s, to| s.player.push = to,
            )
            .wide()
            .note("A crate of 1 m needs about 2800 N"),
            setting(
                "walk_speed",
                "Walking speed",
                SPEED,
                (1.0, 40.0, 0.5),
                |s| s.player.walk_speed,
                |s, to| s.player.walk_speed = to,
            ),
            setting(
                "running",
                "Running, times faster",
                "x",
                (1.0, 5.0, 0.1),
                |s| s.player.running,
                |s, to| s.player.running = to,
            ),
            setting(
                "stride",
                "Stride length",
                METRES,
                (0.3, 2.5, 0.05),
                |s| s.player.style.stride,
                |s, to| s.player.style.stride = to,
            )
            .wide()
            .note("At 7 m/s, longer when running. Shorter steps also slow the player down"),
            setting(
                "lift",
                "Step height",
                METRES,
                (0.05, 0.6, 0.05),
                |s| s.player.style.lift,
                |s, to| s.player.style.lift = to,
            ),
            setting(
                "lean",
                "Body lean",
                "x",
                (0.0, 5.0, 0.1),
                |s| s.player.style.lean,
                |s, to| s.player.style.lean = to,
            ),
            setting(
                "jump",
                "Jump height",
                METRES,
                (0.0, 50.0, 0.5),
                |s| s.player.jump,
                |s, to| s.player.jump = to,
            ),
            setting(
                "air_jump",
                "Jump in the air",
                METRES,
                (0.0, 50.0, 0.5),
                |s| s.player.air_jump,
                |s, to| s.player.air_jump = to,
            ),
            setting(
                "camera_distance",
                "Camera distance",
                METRES,
                (1.0, 30.0, 0.5),
                |s| s.camera_distance,
                |s, to| s.camera_distance = to,
            )
            .wide(),
        ],
    },
    Group {
        about: About::Enemies,
        settings: &[
            setting(
                "flee_distance",
                "Run away until",
                METRES,
                (0.0, 200.0, 1.0),
                |s| s.enemies.flee_distance,
                |s, to| s.enemies.flee_distance = to,
            )
            .note("How far away from the player they stop"),
            setting(
                "enemy_speed",
                "Running, times your walking speed",
                "x",
                (0.1, 5.0, 0.1),
                |s| s.enemies.run_factor,
                |s, to| s.enemies.run_factor = to,
            ),
            setting(
                "lie_for",
                "Get up after",
                "s",
                (0.0, 60.0, 0.5),
                |s| s.enemies.lie_for,
                |s, to| s.enemies.lie_for = to,
            )
            .wide(),
        ],
    },
    Group {
        about: About::Weapon(Weapon::SingularityLauncher),
        settings: &[
            setting(
                "singularity_diameter",
                "Diameter",
                METRES,
                (1.0, 20.0, 0.5),
                |s| s.singularity.radius * 2.0,
                |s, to| s.singularity.radius = to * 0.5,
            ),
            setting(
                "singularity_speed",
                "Launch speed",
                SPEED,
                (10.0, 500.0, 5.0),
                |s| s.singularity.speed,
                |s, to| s.singularity.speed = to,
            ),
            setting(
                "singularity_range",
                "Range",
                METRES,
                (10.0, 2000.0, 10.0),
                |s| s.singularity.range,
                |s, to| s.singularity.range = to,
            ),
        ],
    },
    Group {
        about: About::Weapon(Weapon::AutoRifle),
        settings: &[
            setting(
                "hole_diameter",
                "Hole diameter",
                METRES,
                (0.3, 4.0, 0.1),
                |s| s.hole.radius * 2.0,
                |s, to| s.hole.radius = to * 0.5,
            )
            .note("Holes that are smaller than a grid cell may not show"),
            setting(
                "hole_depth",
                "Hole depth",
                METRES,
                (0.5, 20.0, 0.5),
                |s| s.hole.depth,
                |s, to| s.hole.depth = to,
            ),
            setting(
                "bullet_speed",
                "Launch speed",
                SPEED,
                (10.0, 500.0, 5.0),
                |s| s.bullet_speed,
                |s, to| s.bullet_speed = to,
            ),
        ],
    },
    Group {
        about: About::Weapon(Weapon::IcecreamLobber),
        settings: &[
            setting(
                "scoop_diameter",
                "Diameter",
                METRES,
                (1.0, 6.0, 0.1),
                |s| s.scoop.radius * 2.0,
                |s, to| s.scoop.radius = to * 0.5,
            )
            .note("Smaller ones find no hold"),
            setting(
                "scoop_weight",
                "Weight",
                "t",
                (0.1, 500.0, 0.1),
                |s| s.scoop.density * s.scoop.volume() * CONCRETE / 1000.0,
                |s, to| s.scoop.density = density(to * 1000.0, s.scoop.volume()),
            )
            .wide()
            .note(HEAVIER),
            setting(
                "scoop_speed",
                "Launch speed",
                SPEED,
                (5.0, 150.0, 1.0),
                |s| s.scoop.speed,
                |s, to| s.scoop.speed = to,
            ),
        ],
    },
    Group {
        about: About::Weapon(Weapon::Trebuchet),
        settings: &[
            setting(
                "stone_diameter",
                "Diameter",
                METRES,
                (0.5, 6.0, 0.1),
                |s| s.stone.radius * 2.0,
                |s, to| s.stone.radius = to * 0.5,
            ),
            setting(
                "stone_weight",
                "Weight",
                "t",
                (0.1, 1000.0, 0.1),
                |s| s.stone.density * s.stone.volume() * CONCRETE / 1000.0,
                |s, to| s.stone.density = density(to * 1000.0, s.stone.volume()),
            )
            .wide()
            .note(HEAVIER),
            setting(
                "stone_speed",
                "Launch speed",
                SPEED,
                (5.0, 150.0, 1.0),
                |s| s.stone.speed,
                |s, to| s.stone.speed = to,
            ),
        ],
    },
    Group {
        about: About::Weapon(Weapon::PatchGun),
        settings: &[
            setting(
                "patch_diameter",
                "Patch diameter, at most",
                METRES,
                (0.5, 20.0, 0.5),
                |s| s.scene.patch_radius * 2.0,
                |s, to| s.scene.patch_radius = to * 0.5,
            ),
            setting(
                "patch_depth",
                "Patch depth, at most",
                METRES,
                (0.2, 20.0, 0.1),
                |s| s.scene.patch_depth,
                |s, to| s.scene.patch_depth = to,
            ),
        ],
    },
    Group {
        about: About::Weapon(Weapon::CrateThrower),
        settings: &[
            setting(
                "crate_side",
                "Size",
                METRES,
                (0.2, 5.0, 0.1),
                |s| s.cube.side,
                |s, to| s.cube.side = to,
            ),
            setting(
                "crate_weight",
                "Weight",
                "kg",
                (1.0, 100_000.0, 1.0),
                |s| s.cube.density * s.cube.side.powi(3) * CONCRETE,
                |s, to| s.cube.density = density(to, s.cube.side.powi(3)),
            )
            .wide()
            .note("Follows the size, unless you change it after that"),
            setting(
                "crate_speed",
                "Launch speed",
                SPEED,
                (0.0, 100.0, 1.0),
                |s| s.cube_speed,
                |s, to| s.cube_speed = to,
            ),
        ],
    },
    Group {
        about: About::Weapon(Weapon::RagdollThrower),
        settings: &[
            setting(
                "doll_weight",
                "Weight",
                "kg",
                (10.0, 1000.0, 1.0),
                |s| s.doll_density * props::doll_volume() * CONCRETE,
                |s, to| s.doll_density = density(to, props::doll_volume()),
            )
            .wide(),
            setting(
                "doll_speed",
                "Launch speed",
                SPEED,
                (0.0, 100.0, 1.0),
                |s| s.doll_speed,
                |s, to| s.doll_speed = to,
            ),
            setting(
                "blood_litres",
                "Blood per cut surface",
                "l",
                (0.0, 5.0, 0.1),
                |s| s.blood.litres,
                |s, to| s.blood.litres = to,
            )
            .note("There are never more than 12 litres at once"),
            setting(
                "blood_seconds",
                "A cut bleeds for",
                "s",
                (1.0, 60.0, 1.0),
                |s| s.blood.seconds,
                |s, to| s.blood.seconds = to,
            ),
        ],
    },
    Group {
        about: About::Weapon(Weapon::Lightsaber),
        settings: &[
            setting(
                "saber_length",
                "Length",
                METRES,
                (0.5, 30.0, 0.1),
                |s| s.saber.length,
                |s, to| s.saber.length = to,
            )
            .wide(),
            setting(
                "saber_thickness",
                "Thickness",
                METRES,
                (0.05, 3.0, 0.05),
                |s| s.saber.thickness,
                |s, to| s.saber.thickness = to,
            )
            .wide()
            .note(CUT),
            setting(
                "saber_in_limbs",
                "Width of cuts in enemies",
                METRES,
                (0.03, 1.0, 0.01),
                |s| s.saber.in_limbs,
                |s, to| s.saber.in_limbs = to,
            )
            .wide(),
        ],
    },
    Group {
        about: About::Weapon(Weapon::LaserBeam),
        settings: &[
            setting(
                "beam_length",
                "Length",
                METRES,
                (5.0, 500.0, 5.0),
                |s| s.beam.length,
                |s, to| s.beam.length = to,
            )
            .wide(),
            setting(
                "beam_thickness",
                "Thickness",
                METRES,
                (0.05, 3.0, 0.05),
                |s| s.beam.thickness,
                |s, to| s.beam.thickness = to,
            )
            .wide()
            .note(CUT),
        ],
    },
    Group {
        about: About::Weapon(Weapon::Fireball),
        settings: &[
            setting(
                "fireball_diameter",
                "Diameter",
                METRES,
                (0.2, 6.0, 0.1),
                |s| s.fireball.radius * 2.0,
                |s, to| s.fireball.radius = to * 0.5,
            )
            .wide(),
            setting(
                "fireball_speed",
                "Launch speed",
                SPEED,
                (5.0, 150.0, 1.0),
                |s| s.fireball.speed,
                |s, to| s.fireball.speed = to,
            ),
            setting(
                "burning",
                "Fires burn, times faster",
                "x",
                (0.1, 10.0, 0.1),
                |s| s.burning,
                |s, to| s.burning = to,
            )
            .wide()
            .note("How fast fire spreads and burns through things. Water puts it out"),
        ],
    },
    Group {
        about: About::Weapon(Weapon::WaterStrike),
        settings: &[
            setting(
                "water_diameter",
                "Diameter",
                METRES,
                (0.5, 5.0, 0.1),
                |s| s.water_ball.radius * 2.0,
                |s, to| s.water_ball.radius = to * 0.5,
            ),
            setting(
                "water_speed",
                "Launch speed",
                SPEED,
                (5.0, 100.0, 1.0),
                |s| s.water_ball.speed,
                |s, to| s.water_ball.speed = to,
            ),
            setting(
                "water_lasts",
                "Water dries up after",
                "s",
                (1.0, 60.0, 1.0),
                |s| s.water_ball.lasts,
                |s, to| s.water_ball.lasts = to,
            )
            .wide(),
        ],
    },
];

/// Takes over what was changed on the page.
fn take_changes(mut settings: ResMut<Settings>) {
    for (id, to) in controls::take_settings() {
        if id == "reset" {
            *settings = settings.default_here();
        }
        let all = GROUPS.iter().flat_map(|group| group.settings);
        for setting in all.filter(|setting| setting.id == id) {
            setting.change(&mut settings, to);
        }
    }
}

/// Lets the world that is showing go by the numbers of the scene. Weapons look up theirs by themselves.
fn use_in_scene(settings: Res<Settings>, mut simulation: ResMut<Simulation>) {
    if !settings.is_changed() {
        return;
    }
    let (world, scene) = (&mut simulation.0, &settings.scene);
    (world.fade_rule.volume, world.fade_rule.seconds) = (scene.fade_volume, scene.fade_seconds);
    world.fires.speed = settings.burning;
    world.patch_limits.radius = scene.patch_radius;
    world.patch_limits.depth = scene.patch_depth;
}

/// The blades have their sizes in places of their own.
fn use_in_hand(settings: Res<Settings>, mut saber: ResMut<SaberSize>, mut beam: ResMut<BeamSize>) {
    if settings.is_changed() {
        saber.set_if_neq(settings.saber);
        beam.set_if_neq(settings.beam);
    }
}

/// Tells the page what there is to show, whenever that changes.
fn tell_page(settings: Res<Settings>, weapon: Res<Weapon>) {
    if cfg!(target_arch = "wasm32") && (settings.is_changed() || weapon.is_changed()) {
        controls::show_settings(&to_json(&settings, *weapon));
    }
}

/// Everything that the panel of the page shows, as JSON.
fn to_json(settings: &Settings, weapon: Weapon) -> String {
    let usual = settings.default_here();
    let one = |setting: &Setting| {
        let digits = setting.digits();
        let choices: Vec<_> = setting.choices.iter().map(|name| json_text(name)).collect();
        format!(
            r#"{{"id":{},"label":{},"unit":{},"note":{},"least":{},"most":{},"step":{},"wide":{},"choices":[{}],"value":{:.digits$},"usual":{:.digits$},"changed":{}}}"#,
            json_text(setting.id),
            json_text(setting.label),
            json_text(setting.unit),
            json_text(setting.note),
            setting.least,
            setting.most,
            setting.step,
            setting.is_wide,
            choices.join(","),
            setting.shown(settings),
            setting.shown(&usual),
            setting.is_changed(settings),
        )
    };
    let groups = GROUPS.iter().map(|group| {
        let all: Vec<_> = group.settings.iter().map(one).collect();
        format!(
            r#"{{"title":{},"inHand":{},"settings":[{}]}}"#,
            json_text(group.title()),
            group.is_in_hand(weapon),
            all.join(",")
        )
    });
    let groups: Vec<_> = groups.collect();
    let weapons = Weapon::ALL.map(|weapon| json_text(weapon.name()));
    let (keys, weapon) = (shortcuts::to_json(), json_text(weapon.name()));
    format!(
        r#"{{"groups":[{}],"keys":{keys},"weapons":[{}],"weapon":{weapon}}}"#,
        groups.join(","),
        weapons.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = &'static Setting> {
        GROUPS.iter().flat_map(|group| group.settings)
    }

    #[test]
    fn every_setting_can_be_changed_and_starts_within_its_limits() {
        for setting in all() {
            let mut settings = Settings::default();
            let start = (setting.get)(&settings);
            let id = setting.id;
            assert!((setting.least..=setting.most).contains(&start), "{id}");
            assert!(!setting.is_changed(&settings), "{id}");
            for to in [setting.least, setting.most] {
                setting.change(&mut settings, to);
                let now = (setting.get)(&settings);
                assert!((now / to - 1.0).abs() < 1e-3 || now == to, "{id}: {now}");
                // The usual choice is often the first one.
                let is_usual = !setting.choices.is_empty() && to == start;
                assert_ne!(setting.is_changed(&settings), is_usual, "{id}");
            }
            setting.change(&mut settings, f32::NAN);
            setting.change(&mut settings, setting.most * 2.0);
            let now = (setting.get)(&settings);
            assert!((now / setting.most - 1.0).abs() < 1e-3, "{id}: {now}");
            assert_eq!(settings.default_here(), Settings::default());
            assert_eq!(all().filter(|other| other.id == id).count(), 1, "{id}");
        }
    }

    #[test]
    fn the_usual_weights_are_as_in_the_readme() {
        let usual = Settings::default();
        let weight = |id: &str| (all().find(|s| s.id == id).unwrap().get)(&usual);
        assert!((weight("crate_weight") - 480.0).abs() < 1.0);
        assert!((weight("scoop_weight") - 10.0).abs() < 0.1);
        assert!((weight("stone_weight") - 20.0).abs() < 0.2);
    }

    #[test]
    fn a_scene_keeps_what_was_changed_until_another_one_opens() {
        let mut settings = Settings::default();
        settings.scene.fade_volume = 50.0;
        let new = SceneSettings {
            fade_volume: 8.0,
            patch_depth: 5.0,
            ..default()
        };
        settings.open_scene(new, true);
        assert_eq!(settings.scene.fade_volume, 50.0);
        assert_eq!(settings.scene.patch_depth, 5.0);
        assert_eq!(settings.default_here().scene, new);
        settings.open_scene(new, false);
        assert_eq!(settings.scene, new);
    }

    #[test]
    fn the_page_gets_all_of_it() {
        let json = to_json(&Settings::default(), Weapon::Trebuchet);
        for setting in all() {
            assert!(json.contains(&format!(r#""id":"{}""#, setting.id)));
        }
        assert_eq!(json.matches(r#""inHand":true"#).count(), 1);
        // Braces and brackets are never in the texts.
        for pair in [['{', '}'], ['[', ']']] {
            let [open, close] = pair.map(|c| json.matches(c).count());
            assert_eq!(open, close);
        }
    }
}
