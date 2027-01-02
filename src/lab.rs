//! Who and what is in a scene besides its level: where the first player starts, the crates and ragdolls of some scenes, the
//! enemies and the gingerbread men. What the players do is in `on_foot.rs`.

use crate::{
    cast::{Fire, Launched},
    enemies,
    gingerbread::Gingerbread,
    input::PlayerInput,
    on_foot::OnFoot,
    settings::Settings,
    substances::Substances,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{Simulation, StepTimes};
use sdfengine_characters::{enemies::Enemies, spider::Spiders};
use sdfengine_core::{
    maths,
    physics::World as Physics,
    random::Random,
    rig::{Creature, RigPart},
};

/// The name of the scene with the crates and the walker: the skyscraper, which is 50 m wide.
const SKYSCRAPER: &str = "skyscraper";
/// The one with the snow, where the player starts on foot too.
const GARDEN: &str = "snow-garden";
/// The one with snow on one side and sand on the other.
const BEACH: &str = "snow-and-sand";
/// The one with flights of stairs to walk on.
const STAIRS: &str = "stairs";
/// The one with elastic things.
const JELLY: &str = "jelly";
/// The one with the spider webs.
const WEB: &str = "web";
const HOOP: &str = "hoop-web";
/// The one with the soft characters.
const GINGERBREAD: &str = "gingerbread";

/// The shots that B fires: how many, how long between two of them, and how far apart they fly.
const BLASTS: usize = 19;
const BLAST_PAUSE: f32 = 0.2;
const BLAST_GAP: f32 = 4.5;

pub struct LabPlugin;

impl Plugin for LabPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LabState>()
            .add_systems(Update, show_speed);
    }
}

/// Everybody in the scene that is showing but the players.
#[derive(Resource, Default)]
pub struct LabState {
    enemies: Enemies,
    spiders: Spiders,
    /// Whoever is made of jelly, which can be the player.
    pub gingerbread: Gingerbread,
    /// How many shots at the foot of the building are still to come, and in how many seconds the next.
    blasts: (usize, f32),
    /// Counts what was launched, so that it moves in that order.
    launched: u32,
    /// For whatever has a say in what happens. It starts afresh with each scene.
    pub random: Random,
    /// Counts the scenes that were opened, so that the old things go.
    scene: u32,
}

impl LabState {
    /// Called for each new scene, with the parts of the creatures in it and those as a whole. Some of the game's own get
    /// things to play with, by their `name`, and the first `player` a place to stand. If it is a new version of the one that was showing, whoever walks there stays
    /// where they are. Returns what is wrong with any of the creatures.
    pub fn open(
        &mut self,
        physics: &mut Physics,
        parts: &[RigPart],
        creatures: &[Creature],
        name: &str,
        player: &mut OnFoot,
        is_again: bool,
    ) -> Vec<String> {
        let before = player.leave_world();
        *self = Self {
            scene: self.scene + 1,
            ..default()
        };
        self.spiders = Spiders::awaken(physics, parts);
        let lab = &mut player.lab;
        let (soft, problems) = Gingerbread::awaken(physics, lab, creatures);
        self.gingerbread = soft;
        match name {
            SKYSCRAPER => lab.furnish_skyscraper(physics),
            GARDEN => lab.furnish_garden(physics),
            BEACH => lab.furnish_beach(physics),
            STAIRS => lab.furnish_stairs(physics),
            WEB => lab.furnish_web(physics),
            HOOP => lab.furnish_hoop(physics),
            JELLY => lab.furnish_jelly(physics),
            GINGERBREAD if !self.gingerbread.is_player() => {
                self.gingerbread = Gingerbread::wake(physics, lab);
            }
            _ => {}
        }
        player.begin();
        if is_again {
            player.go_on(physics, before);
        }
        problems
    }

    /// The shots that are due now: where they start, and which way they fly. They are the same each time,
    /// so that a collapse can be compared before and after a change.
    pub fn blasts(&mut self, dt: f32) -> Vec<(Vec3, Vec3)> {
        let (left, wait) = &mut self.blasts;
        *wait -= dt;
        let mut due = Vec::new();
        while *left > 0 && *wait <= 0.0 {
            let across = (BLASTS - *left) as f32 - (BLASTS - 1) as f32 / 2.0;
            due.push((Vec3::new(across * BLAST_GAP, 8.0, 150.0), Vec3::NEG_Z));
            *left -= 1;
            *wait += BLAST_PAUSE;
        }
        due
    }

    /// Counts something that is launched now, `by` this player if it was one.
    pub fn launch(&mut self, by: Option<Entity>) -> Launched {
        self.launched += 1;
        let number = self.launched;
        Launched { number, by }
    }

    /// Changes with every scene that is opened.
    pub fn scene(&self) -> u32 {
        self.scene
    }

    pub fn enemies(&mut self) -> &mut Enemies {
        &mut self.enemies
    }

    pub fn spiders(&mut self) -> &mut Spiders {
        &mut self.spiders
    }
}

/// Somebody shoots at the foot of the building.
pub fn start_blasts(players: Query<&PlayerInput>, mut state: ResMut<LabState>) {
    if players.iter().any(|input| input.blasts) {
        state.blasts = (BLASTS, 0.0);
    }
}

/// Throws a crate or a ragdoll towards what was aimed at.
pub fn throw(
    mut state: ResMut<LabState>,
    mut fires: MessageReader<Fire>,
    settings: Res<Settings>,
    substances: Res<Substances>,
    mut simulation: ResMut<Simulation>,
) {
    let physics = &mut simulation.0;
    for Fire {
        weapon, from, dir, ..
    } in fires.read()
    {
        let turn = Quat::from_rotation_y(maths::atan2(-dir.x, -dir.z));
        match weapon {
            Weapon::CrateThrower => {
                let velocity = **dir * settings.cube_speed();
                let id = physics.add_cube(*from, turn, settings.cube, velocity);
                physics.note_spawned(&[id]);
                physics.soften_crate(id, &substances.of_crate());
            }
            Weapon::RagdollThrower => {
                let velocity = **dir * settings.doll_speed();
                let density = settings.doll_density;
                enemies::fire(physics, &mut state.random, density, *from, velocity);
            }
            _ => {}
        }
    }
}

/// Tells once a second how long the steps of the physics take.
fn show_speed(
    time: Res<Time<Real>>,
    mut last: Local<f32>,
    mut frames: Local<u32>,
    mut times: ResMut<StepTimes>,
    simulation: Res<Simulation>,
    #[cfg(not(target_arch = "wasm32"))] mut window: Single<
        &mut Window,
        With<bevy::window::PrimaryWindow>,
    >,
) {
    *frames += 1;
    let since = time.elapsed_secs() - *last;
    if since < 1.0 {
        return;
    }
    let count = times.0.len().max(1) as f32;
    let mean = times.0.iter().sum::<f32>() / count;
    let worst = times.0.iter().copied().fold(0.0, f32::max);
    let awake = simulation.0.bodies.iter().filter(|b| !b.asleep).count();
    let text = format!(
        "{mean:.1} ms a step, worst {worst:.1}, {awake} pieces moving, {:.0} fps",
        *frames as f32 / since
    );
    (*last, *frames) = (time.elapsed_secs(), 0);
    times.0.clear();
    #[cfg(target_arch = "wasm32")]
    crate::controls::show_stats(&text);
    #[cfg(not(target_arch = "wasm32"))]
    {
        window.title = format!("SDFengine, {text}");
    }
}
