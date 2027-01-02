//! What can be changed while the game runs: the numbers of the scene, the player and the weapons. [`GROUPS`] lists
//! them all, with their names and limits. The panel that shows them is `web/panel.js` on the page and `panel.rs` in
//! the desktop app. Both go by that list, so a new number only needs a line there and a place that reads it.

use crate::{
    beam::BeamSize,
    chase::Leash,
    controls, enemies,
    fireball::FireballSize,
    launch::{self, CONCRETE, Lob},
    players::HasKeys,
    saber::SaberSize,
    saved::Saved,
    shortcuts::{self, json_text},
    sky_settings::{self, SkySettings},
    spawned,
    substances::Substances,
    weapon_substance,
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;
use sdfengine_characters::{
    blood::BloodRule,
    enemies::EnemyRules,
    lab::{Abilities, life::LifeRules},
    ragdoll,
    spider::SpiderRules,
};
use sdfengine_core::{
    behaviour::Change,
    bullets::Hole,
    level::Level,
    patch_gun,
    physics::World as Physics,
    props::Cube,
    scoops,
    splashes::WaterBall,
    trebuchet::{self, Make},
};

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(not(target_arch = "wasm32"))]
        crate::saved::old::move_all();
        let saved = Saved::load();
        let settings = saved.usual().clone();
        app.insert_resource(settings)
            .insert_resource(saved)
            .add_systems(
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
    /// How many things that were thrown stay, see `spawned.rs`.
    pub most_thrown: usize,
    pub sky: SkySettings,
    pub player: Abilities,
    /// What hurts the players, and how much they can take. The sea in there is up to `on_foot.rs`.
    pub life: LifeRules,
    /// The dead are back after so many seconds, if they don't jump before.
    pub respawns_after: f32,
    /// How far the camera is behind the player, in metres, where no wall is in the way.
    pub camera_distance: f32,
    /// How much it lags behind them.
    pub leash: Leash,
    /// All of their numbers are in `enemies.rs`.
    pub enemies: EnemyRules,
    pub spider: SpiderRules,
    pub singularity: Singularity,
    pub hole: Hole,
    pub bullet_speed: f32,
    pub bullet_range: f32,
    pub scoop: Lob,
    pub stone: Lob,
    /// How stones crack things, bounce and roll.
    pub stone_make: Make,
    pub patch_speed: f32,
    pub cube: Cube,
    /// In newtons, as for everything that flies in an arc. See `launch.rs`.
    pub cube_force: f32,
    pub doll_density: f32,
    pub doll_force: f32,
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
            most_thrown: spawned::MOST,
            sky: SkySettings::default(),
            player: Abilities::default(),
            life: LifeRules::default(),
            respawns_after: 5.0,
            camera_distance: 5.0,
            leash: Leash::default(),
            enemies: enemies::RULES,
            spider: enemies::SPIDER,
            singularity: Singularity {
                radius: 3.0,
                speed: 250.0,
                range: 1000.0,
            },
            hole: Hole::default(),
            // Slower than the singularityLauncher's balls, so that rounds can be seen flying.
            bullet_speed: 150.0,
            bullet_range: 1000.0,
            scoop: Lob::like(scoops::usual()),
            stone: Lob::like(trebuchet::usual()),
            stone_make: Make::default(),
            patch_speed: patch_gun::SPEED,
            cube: Cube::default(),
            cube_force: launch::force(THROWN, cube_mass(Cube::default())),
            doll_density: ragdoll::USUAL_DOLL_DENSITY,
            doll_force: launch::force(THROWN, doll_mass(ragdoll::USUAL_DOLL_DENSITY)),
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
    /// How fast a crate leaves, in metres per second.
    pub fn cube_speed(&self) -> f32 {
        launch::speed(self.cube_force, cube_mass(self.cube))
    }

    /// How fast a ragdoll leaves, in metres per second.
    pub fn doll_speed(&self) -> f32 {
        launch::speed(self.doll_force, doll_mass(self.doll_density))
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
    Spider,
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
            About::Spider => "spiderCreature",
            About::Weapon(weapon) => weapon.name(),
        }
    }

    /// Whether it is about what the players are like, and so also shows when somebody right-clicks one.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn is_about_player(&self) -> bool {
        self.about == About::Player
    }

    /// Whether it belongs to a weapon. Such a group only shows while that is in hand, right below the grid of them.
    pub fn is_about_weapon(&self) -> bool {
        matches!(self.about, About::Weapon(_))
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
    /// What follows from it at the moment, if that isn't plain to see.
    pub tells: Option<fn(&Settings) -> String>,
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
        tells: None,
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

    pub const fn tells(self, tells: fn(&Settings) -> String) -> Self {
        Self {
            tells: Some(tells),
            ..self
        }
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
        digits(self.step)
    }

    /// The number as the panel shows it: on one of the steps of the slider, within its limits.
    pub fn shown(&self, settings: &Settings) -> f32 {
        // The fade rule can have no limit.
        let value = (self.get)(settings).clamp(self.least, self.most);
        let steps = ((value - self.least) / self.step).round();
        (self.least + steps * self.step).min(self.most)
    }

    /// The same without what floating point adds, for writing it down.
    pub fn rounded(&self, settings: &Settings) -> f32 {
        let (shown, digits) = (self.shown(settings), self.digits());
        format!("{shown:.digits$}").parse().unwrap_or(shown)
    }

    /// Whether it is another one than usual, as far as can be seen.
    pub fn is_changed(&self, settings: &Settings, usual: &Settings) -> bool {
        self.is_other(self.shown(settings), self.shown(usual))
    }

    /// Whether the file of a scene has a say in it, see [`SceneSettings`].
    pub fn is_of_scene(&self) -> bool {
        const OF_SCENE: [&str; 5] = [
            "cell",
            "fade_volume",
            "fade_seconds",
            "patch_diameter",
            "patch_depth",
        ];
        OF_SCENE.contains(&self.id)
    }

    /// Whether two shown numbers are different ones.
    pub fn is_other(&self, one: f32, another: f32) -> bool {
        (one - another).abs() > self.step * 0.25
    }
}

/// How fast crates and ragdolls leave, unless somebody changes their weight or the force, in metres per second.
const THROWN: f32 = 30.0;

/// In kilograms.
fn cube_mass(cube: Cube) -> f32 {
    cube.density * cube.side * cube.side * cube.side * CONCRETE
}

fn doll_mass(density: f32) -> f32 {
    density * ragdoll::doll_volume() * CONCRETE
}

/// How many digits a number with such steps takes after the point.
pub fn digits(step: f32) -> usize {
    [1.0, 0.1].iter().filter(|&&s| step < s * 0.999).count()
}

/// How heavy something is in the engine, if it weighs this many kilograms and has this volume.
fn density(kilograms: f32, volume: f32) -> f32 {
    kilograms / CONCRETE / volume
}

pub const METRES: &str = "m";
const SPEED: &str = "m/s";
const ACCELERATION: &str = "m/s²";
/// How many times as big as usual cracks can be.
const CRACKS: (f32, f32, f32) = (0.2, 4.0, 0.1);
const CUT: &str = "A cut is at least as wide as a grid cell";
const HEAVIER: &str = "Follows the diameter, unless you change it after that";
const OWN_WEIGHT: &str = "Follows the diameter, unless you change it after that. Another substance below brings its own density";
const FORCE: &str =
    "Pushes it over 10 m before it leaves. With the same force, heavier things leave slower";

fn leaves_at(speed: f32) -> String {
    format!("Leaves at {speed:.0} m/s")
}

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
            setting(
                "most_thrown",
                "Thrown things that stay",
                "",
                (0.0, 40.0, 1.0),
                |s| s.most_thrown as f32,
                |s, to| s.most_thrown = to.round() as usize,
            )
            .note("Crates, ragdolls, stones and scoops of all players together. Beyond that the oldest fades"),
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
            .note("When walking against something. A crate of 1 m needs about 2800 N"),
            setting(
                "shoves",
                "Push and pull when grasping",
                "x",
                (0.0, 50.0, 0.5),
                |s| s.player.shoves,
                |s, to| s.player.shoves = to,
            )
            .wide()
            .note("Times the push force, with the mouse wheel or right bumper held"),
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
                "dips_for",
                "Dip before a jump",
                "s",
                (0.0, 0.5, 0.01),
                |s| s.player.dips_for,
                |s, to| s.player.dips_for = to,
            )
            .wide()
            .note("How long the body presses down before it springs up. At 0 it jumps at once"),
            setting(
                "weight",
                "Weight",
                "kg",
                (20.0, 1000.0, 5.0),
                |s| s.player.weight,
                |s, to| s.player.weight = to,
            )
            .wide()
            .note("More is shoved about less, and hits harder what it runs into"),
            setting(
                "grip",
                "Footing strength",
                "x",
                (0.0, 10.0, 0.1),
                |s| s.player.grip,
                |s, to| s.player.grip = to,
            )
            .wide()
            .note("What each foot holds, in times the own weight. Past that the player slides"),
            setting(
                "trips_at",
                "Falls when sliding at",
                SPEED,
                (0.5, 50.0, 0.5),
                |s| s.player.trips_at,
                |s, to| s.player.trips_at = to,
            )
            .wide()
            .note(
                "Pushed slower than this, the player stays upright, and so does the spiderCreature",
            ),
            setting(
                "pumps",
                "Swinging in a web",
                SPEED,
                (0.0, 10.0, 0.1),
                |s| s.player.pumps,
                |s, to| s.player.pumps = to,
            )
            .wide()
            .note("The push from throwing the body forward or back while stuck, with the keys for forward and back"),
            setting(
                "tears_loose",
                "Tears loose from a web at",
                "N",
                (0.0, 3000.0, 50.0),
                |s| s.player.tears_loose,
                |s, to| s.player.tears_loose = to,
            )
            .wide()
            .note("How hard it has to pull back while the player walks away from it. More stretches it further first"),
            setting(
                "stuck_jump",
                "Jumping in a web",
                "x",
                (0.0, 1.0, 0.05),
                |s| s.player.stuck_jump,
                |s, to| s.player.stuck_jump = to,
            )
            .wide()
            .note("How high a jump goes while stuck, as a share of the usual. At 1 you can jump right out"),
            setting(
                "hurry",
                "Speeding up, stopping",
                ACCELERATION,
                (3.0, 200.0, 1.0),
                |s| s.player.hurry,
                |s, to| s.player.hurry = to,
            )
            .wide()
            .note("Less is more momentum"),
            setting(
                "air_hurry",
                "Steering in the air",
                ACCELERATION,
                (0.0, 200.0, 1.0),
                |s| s.player.air_hurry,
                |s, to| s.player.air_hurry = to,
            ),
            setting(
                "tension",
                "Muscles in a tumble",
                "x",
                (0.0, 5.0, 0.1),
                |s| s.player.tension,
                |s, to| s.player.tension = to,
            )
            .wide()
            .note("0 is a limp ragdoll"),
            setting(
                "lies_for",
                "Lies still for",
                "s",
                (0.0, 10.0, 0.1),
                |s| s.player.lies_for,
                |s, to| s.player.lies_for = to,
            ),
            setting(
                "rises_for",
                "Gets up in",
                "s",
                (0.3, 6.0, 0.1),
                |s| s.player.rises_for,
                |s, to| s.player.rises_for = to,
            ),
            setting(
                "hit_points",
                "Hit points",
                "hp",
                (1.0, 100.0, 1.0),
                |s| s.life.hit_points,
                |s, to| s.life.hit_points = to,
            )
            .wide()
            .note("Without any left, they fall to their knees and die"),
            setting(
                "hurt_by_impact",
                "An impact costs",
                "hp",
                (0.0, 20.0, 0.5),
                |s| s.life.impact,
                |s, to| s.life.impact = to,
            ),
            setting(
                "hurt_by_fall",
                "Being knocked over costs",
                "hp",
                (0.0, 20.0, 0.5),
                |s| s.life.knocked,
                |s, to| s.life.knocked = to,
            ),
            setting(
                "hurt_by_cut",
                "Being carved costs",
                "hp",
                (0.0, 20.0, 0.5),
                |s| s.life.carved,
                |s, to| s.life.carved = to,
            )
            .note("In the head or chest it kills, whatever this says"),
            setting(
                "respawns_after",
                "The dead are back after",
                "s",
                (1.0, 30.0, 0.5),
                |s| s.respawns_after,
                |s, to| s.respawns_after = to,
            )
            .note("Or sooner, with a jump"),
            setting(
                "camera_distance",
                "Camera distance",
                METRES,
                (1.0, 30.0, 0.5),
                |s| s.camera_distance,
                |s, to| s.camera_distance = to,
            )
            .wide(),
            setting(
                "camera_rests_within",
                "Camera rests within",
                METRES,
                (0.0, 5.0, 0.1),
                |s| s.leash.rests_within,
                |s, to| s.leash.rests_within = to,
            )
            .note("How far the player can move before it follows"),
            setting(
                "camera_catches_up_in",
                "Camera catches up in",
                "s",
                (0.0, 2.0, 0.05),
                |s| s.leash.catches_up_in,
                |s, to| s.leash.catches_up_in = to,
            )
            .note("0 follows at once"),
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
        about: About::Spider,
        settings: &[
            setting(
                "spider_speed",
                "Walking speed",
                SPEED,
                (0.2, 3.0, 0.1),
                |s| s.spider.speed,
                |s, to| s.spider.speed = to,
            ),
            setting(
                "spider_grip",
                "Grip of each foot",
                "x",
                (0.05, 5.0, 0.05),
                |s| s.spider.grip,
                |s, to| s.spider.grip = to,
            )
            .wide()
            .note("1 is her own weight. Less makes it easier to knock her off a wall"),
            setting(
                "spider_gets_up",
                "Rolls over after",
                "s",
                (0.5, 30.0, 0.5),
                |s| s.spider.gets_up,
                |s, to| s.spider.gets_up = to,
            )
            .wide()
            .note("About how long she lies on her back"),
            setting(
                "spider_overlaps",
                "Overlap before she lets go",
                METRES,
                (0.1, 1.0, 0.05),
                |s| s.spider.overlaps,
                |s, to| s.spider.overlaps = to,
            )
            .note("If something is deeper in her than this, she is pushed out as a loose body"),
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
            setting(
                "bullet_range",
                "Range",
                METRES,
                (10.0, 2000.0, 10.0),
                |s| s.bullet_range,
                |s, to| s.bullet_range = to,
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
                |s| s.scoop.mass() / 1000.0,
                |s, to| s.scoop.density = density(to * 1000.0, s.scoop.volume()),
            )
            .wide()
            .note(OWN_WEIGHT),
            setting(
                "scoop_force",
                "Launch force",
                "kN",
                (1.0, 100_000.0, 1.0),
                |s| s.scoop.force / 1000.0,
                |s, to| s.scoop.force = to * 1000.0,
            )
            .wide()
            .note(FORCE)
            .tells(|s| leaves_at(s.scoop.ball().speed)),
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
                |s| s.stone.mass() / 1000.0,
                |s, to| s.stone.density = density(to * 1000.0, s.stone.volume()),
            )
            .wide()
            .note(HEAVIER),
            setting(
                "stone_force",
                "Launch force",
                "kN",
                (1.0, 200_000.0, 1.0),
                |s| s.stone.force / 1000.0,
                |s, to| s.stone.force = to * 1000.0,
            )
            .wide()
            .note(FORCE)
            .tells(|s| leaves_at(s.stone.ball().speed)),
            setting(
                "stone_cracks_x",
                "Crack pattern, sideways",
                "x",
                CRACKS,
                |s| s.stone_make.cracks.x,
                |s, to| s.stone_make.cracks.x = to,
            )
            .wide()
            .note("1 is a ring of 8 m across in glass and thick walls. Blocks of a wall always crack right through, and above 1 those around the hit do as well"),
            setting(
                "stone_cracks_y",
                "Crack pattern, up and down",
                "x",
                CRACKS,
                |s| s.stone_make.cracks.y,
                |s, to| s.stone_make.cracks.y = to,
            )
            .wide(),
            setting(
                "stone_cracks_z",
                "Crack pattern, depth",
                "x",
                CRACKS,
                |s| s.stone_make.cracks.z,
                |s, to| s.stone_make.cracks.z = to,
            )
            .wide()
            .note("1 goes 5 m deep. What is thinner than that is knocked right out"),
            setting(
                "stone_bounce",
                "Bounce",
                "",
                (0.0, 1.0, 0.05),
                |s| s.stone_make.bounce,
                |s, to| s.stone_make.bounce = to,
            )
            .note("The share of its speed that it bounces back with"),
            setting(
                "stone_friction",
                "Surface friction",
                "",
                (0.0, 1.0, 0.01),
                |s| s.stone_make.friction,
                |s, to| s.stone_make.friction = to,
            )
            .note("How well it grips what it rolls on. Ice has 0.05, and most things 0.6"),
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
            setting(
                "patch_speed",
                "Launch speed",
                SPEED,
                (10.0, 500.0, 5.0),
                |s| s.patch_speed,
                |s, to| s.patch_speed = to,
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
                |s| cube_mass(s.cube),
                |s, to| s.cube.density = density(to, s.cube.side.powi(3)),
            )
            .wide()
            .note("Follows the size, unless you change it after that. Another substance below brings its own density"),
            setting(
                "crate_force",
                "Launch force",
                "kN",
                (0.0, 10_000.0, 0.1),
                |s| s.cube_force / 1000.0,
                |s, to| s.cube_force = to * 1000.0,
            )
            .wide()
            .note(FORCE)
            .tells(|s| leaves_at(s.cube_speed())),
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
                |s| doll_mass(s.doll_density),
                |s, to| s.doll_density = density(to, ragdoll::doll_volume()),
            )
            .wide(),
            setting(
                "doll_force",
                "Launch force",
                "kN",
                (0.0, 1000.0, 0.1),
                |s| s.doll_force / 1000.0,
                |s, to| s.doll_force = to * 1000.0,
            )
            .wide()
            .note(FORCE)
            .tells(|s| leaves_at(s.doll_speed())),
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
                "fireball_range",
                "Range",
                METRES,
                (10.0, 1000.0, 10.0),
                |s| s.fireball.range,
                |s, to| s.fireball.range = to,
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
                "water_lands",
                "Speed where it hits",
                SPEED,
                (1.0, 40.0, 1.0),
                |s| s.water_ball.lands,
                |s, to| s.water_ball.lands = to,
            )
            .note("It slows down to this just before. Slower makes a quieter splash"),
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
fn take_changes(
    mut settings: ResMut<Settings>,
    saved: Res<Saved>,
    mut substances: ResMut<Substances>,
    player: Single<&Transform, With<HasKeys>>,
) {
    for (id, to) in controls::take_settings() {
        if id == "reset" {
            settings.clone_from(saved.usual());
            substances.reset_thrown();
        }
        weapon_substance::take(&mut substances, &id, to, player.translation);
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
fn tell_page(
    settings: Res<Settings>,
    saved: Res<Saved>,
    substances: Res<Substances>,
    weapon: Single<Ref<Weapon>, With<HasKeys>>,
    mut told: Local<Vec<Change>>,
) {
    if !cfg!(target_arch = "wasm32") {
        return;
    }
    // Something is done with the substances in every step, so they always count as changed.
    let thrown = (Weapon::ALL.into_iter()).filter_map(|weapon| substances.thrown_by(weapon));
    let now: Vec<Change> = thrown
        .flat_map(|of| {
            [
                substances.change_to(&of.kind),
                substances.saved_change_to(&of.kind),
            ]
        })
        .collect();
    if settings.is_changed() || weapon.is_changed() || *told != now {
        controls::show_settings(&to_json(&settings, saved.usual(), &substances, **weapon));
        *told = now;
    }
}

/// Everything that the panel of the page shows, as JSON.
fn to_json(
    settings: &Settings,
    usual: &Settings,
    substances: &Substances,
    weapon: Weapon,
) -> String {
    let one = |setting: &Setting| {
        let digits = setting.digits();
        let choices: Vec<_> = setting.choices.iter().map(|name| json_text(name)).collect();
        format!(
            r#"{{"id":{},"label":{},"unit":{},"note":{},"tells":{},"least":{},"most":{},"step":{},"wide":{},"choices":[{}],"value":{:.digits$},"usual":{:.digits$},"changed":{},"hidden":false}}"#,
            json_text(setting.id),
            json_text(setting.label),
            json_text(setting.unit),
            json_text(setting.note),
            json_text(&setting.tells.map_or(String::new(), |tells| tells(settings))),
            setting.least,
            setting.most,
            setting.step,
            setting.is_wide,
            choices.join(","),
            setting.shown(settings),
            setting.shown(usual),
            setting.is_changed(settings, usual),
        )
    };
    let groups = GROUPS.iter().map(|group| {
        let mut all: Vec<_> = group.settings.iter().map(one).collect();
        if let About::Weapon(weapon) = group.about {
            all.extend(weapon_substance::to_json(substances, weapon));
        }
        format!(
            r#"{{"title":{},"ofWeapon":{},"inHand":{},"settings":[{}]}}"#,
            json_text(group.title()),
            group.is_about_weapon(),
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
        let usual = Settings::default();
        for setting in all() {
            let mut settings = Settings::default();
            let start = (setting.get)(&settings);
            let id = setting.id;
            assert!((setting.least..=setting.most).contains(&start), "{id}");
            assert!(!setting.is_changed(&settings, &usual), "{id}");
            for to in [setting.least, setting.most] {
                setting.change(&mut settings, to);
                let now = (setting.get)(&settings);
                assert!((now / to - 1.0).abs() < 1e-3 || now == to, "{id}: {now}");
                // The usual choice is often the first one.
                let is_usual = !setting.choices.is_empty() && to == start;
                assert_ne!(setting.is_changed(&settings, &usual), is_usual, "{id}");
            }
            setting.change(&mut settings, f32::NAN);
            setting.change(&mut settings, setting.most * 2.0);
            let now = (setting.get)(&settings);
            assert!((now / setting.most - 1.0).abs() < 1e-3, "{id}: {now}");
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
    fn the_page_gets_all_of_it() {
        let usual = Settings::default();
        let json = to_json(&usual, &usual, &Substances::default(), Weapon::Trebuchet);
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
