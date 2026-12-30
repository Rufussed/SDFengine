//! Somebody to walk around as in any scene, the crates and ragdolls of one of them, and swapping the physics
//! engine Rapier for our own. What they do is in the engine's `props.rs` and
//! `rapier/lab.rs`, and `figure.rs` draws the one who walks.

use crate::{
    camera::{self, Pov},
    cast::{self, Fire},
    city::{self, Simulation, StepTimes},
    controls,
    settings::Settings,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_core::{
    physics::World as Physics,
    props::DOLL,
    rapier::{
        arms::Arm,
        enemies::EnemyRules,
        lab::{Lab, Stance},
        rapier3d::prelude::{QueryFilter, Ray},
    },
};
use std::sync::atomic::{AtomicBool, Ordering};

/// The number of the scene with the crates and the walker: the skyscraper, which is 50 m wide.
pub const SCENE: usize = 3;
/// How far above the walker's middle the camera looks, in metres. How far behind them it is, is in the settings.
const ABOVE: f32 = 1.6;
/// How far in front of the camera thrown things appear, in metres.
const THROW_FROM: f32 = 2.0;

/// The shots that B fires: how many, how long between two of them, and how far apart they fly.
const BLASTS: usize = 19;
const BLAST_PAUSE: f32 = 0.2;
const BLAST_GAP: f32 = 4.5;

static USE_RAPIER: AtomicBool = AtomicBool::new(true);

pub struct LabPlugin;

impl Plugin for LabPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LabState>()
            .add_systems(FixedUpdate, (walk, flee).chain().before(city::step))
            .add_systems(
                Update,
                (
                    (choose_view, follow_walker).chain().before(camera::fly),
                    throw.after(cast::cast),
                    show_speed,
                ),
            );
    }
}

/// The crates and dolls of the scene that is showing, and whether the player walks or flies.
#[derive(Resource, Default)]
pub struct LabState {
    lab: Lab,
    /// Where the walker was one step ago.
    was_at: Vec3,
    walks: bool,
    jumps: bool,
    /// Where the camera flew before it went behind the walker.
    flew_at: Option<Pov>,
    /// How many shots at the foot of the building are still to come, and in how many seconds the next.
    blasts: (usize, f32),
    /// Counts the scenes that were opened, so that the old things go.
    scene: u32,
}

/// Whether O or its button asks for the other physics. The scene starts again then.
pub fn take_other_engine(keys: &ButtonInput<KeyCode>) -> bool {
    let asked = keys.just_pressed(KeyCode::KeyO) | controls::take_engine_button();
    if asked {
        USE_RAPIER.fetch_xor(true, Ordering::Relaxed);
    }
    asked
}

impl LabState {
    /// Called for each new scene. Only one of them gets things to play with. If it is a new version of the one
    /// that was showing, whoever walks there stays where they are.
    pub fn open(&mut self, physics: &mut Physics, is_lab: bool, is_again: bool) {
        let walked = self.stance().map(|stance| stance.at - Vec3::Y);
        let (walks, flew_at) = (self.walks, self.flew_at.take());
        *self = Self {
            scene: self.scene + 1,
            ..default()
        };
        if !USE_RAPIER.load(Ordering::Relaxed) {
            return;
        }
        physics.use_rapier();
        if is_lab {
            self.lab.furnish_skyscraper(physics);
            self.walks = true;
        }
        if is_again && let Some(feet) = walked {
            // A little higher, as the floor may be a little higher now.
            self.lab.add_walker(physics, feet + Vec3::Y * 0.1);
            (self.walks, self.flew_at) = (walks, flew_at);
        }
    }

    /// The shots that are due now: where they start, and which way they fly. They are the same each time,
    /// so that both kinds of physics can be seen with the same collapse.
    pub fn blasts(&mut self) -> Vec<(Vec3, Vec3)> {
        let (left, wait) = &mut self.blasts;
        let mut due = Vec::new();
        while *left > 0 && *wait <= 0.0 {
            let across = (BLASTS - *left) as f32 - (BLASTS - 1) as f32 / 2.0;
            due.push((Vec3::new(across * BLAST_GAP, 8.0, 150.0), Vec3::NEG_Z));
            *left -= 1;
            *wait += BLAST_PAUSE;
        }
        due
    }

    /// Changes with every scene that is opened.
    pub fn scene(&self) -> u32 {
        self.scene
    }

    /// The one who walks, if there is anybody.
    pub fn stance(&self) -> Option<Stance> {
        self.lab.stance()
    }

    /// The same for drawing. The physics takes 60 steps a second, and many screens show more pictures than that,
    /// so this is between the last two steps. `share` is how far, from 0 to 1.
    pub fn seen(&self, share: f32) -> Option<Stance> {
        let stance = self.lab.stance()?;
        let at = between_steps(self.was_at, stance.at, share);
        Some(Stance { at, ..stance })
    }

    /// See [`Lab::hold`].
    pub fn hold(
        &mut self,
        physics: &mut Physics,
        facing: Quat,
        hands: [Vec3; 2],
    ) -> Option<[Arm; 2]> {
        self.lab.hold(physics, facing, hands)
    }

    pub fn is_walking(&self) -> bool {
        self.walks && self.lab.walker.is_some()
    }
}

/// A place between those of the last two steps, unless something was moved there at once.
fn between_steps(before: Vec3, now: Vec3, share: f32) -> Vec3 {
    const JUMPED: f32 = 2.0;
    if before.distance(now) < JUMPED {
        before.lerp(now, share)
    } else {
        now
    }
}

/// P or V goes from walking to flying and back, in any scene. The first time, somebody drops from where the camera is.
/// Space jumps, and B shoots at the foot of the building.
fn choose_view(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    mut pov: Single<&mut Pov>,
) {
    if keys.any_just_pressed([KeyCode::KeyP, KeyCode::KeyV]) | controls::take_walk_button() {
        state.walks = !state.walks;
        if state.walks && state.lab.walker.is_none() {
            let at = pov.transform().translation;
            state.lab.add_walker(&mut simulation.0, at - Vec3::Y);
        }
        if let Some(before) = state.flew_at.take() {
            **pov = before;
        }
    }
    if keys.just_pressed(KeyCode::KeyB) | controls::take_blast_button() {
        state.blasts = (BLASTS, 0.0);
    }
    state.blasts.1 -= time.delta_secs();
    state.jumps |= keys.just_pressed(KeyCode::Space) | controls::take_jump_button();
}

/// Moves the walker where the keys or the buttons point, as seen by the camera. They run while Shift is held.
pub fn walk(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    pov: Single<&Pov>,
    time: Res<Time>,
) {
    let jumps = std::mem::take(&mut state.jumps);
    let mut go = Vec2::ZERO;
    if state.is_walking() {
        let held = camera::key_direction(&keys);
        let held = Vec2::new(held.x, held.z) + controls::direction();
        let ahead = pov.ahead();
        let ahead = Vec2::new(ahead.x, ahead.z).normalize_or(Vec2::NEG_Y);
        go = (ahead * held.y - ahead.perp() * -held.x).clamp_length_max(1.0);
        if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            go *= settings.player.running;
        }
    }
    if let Some(stance) = state.stance() {
        state.was_at = stance.at;
    }
    state.lab.abilities = settings.player;
    (state.lab).walk(&mut simulation.0, go, jumps, time.delta_secs());
}

/// Ragdolls get up and run away from the player, or from the camera while that flies.
fn flee(
    settings: Res<Settings>,
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    pov: Single<&Pov>,
    time: Res<Time>,
) {
    let walker = state.stance().filter(|_| state.is_walking());
    let player = walker.map_or(pov.transform().translation, |stance| stance.at);
    let rules = EnemyRules {
        walk_speed: settings.player.walk_speed,
        ..settings.enemies
    };
    let enemies = &mut state.lab.enemies;
    enemies.step(&mut simulation.0, Some(player), &rules, time.delta_secs());
}

/// Keeps the camera behind the walker, and out of walls.
fn follow_walker(
    mut state: ResMut<LabState>,
    simulation: Res<Simulation>,
    steps: Res<Time<Fixed>>,
    settings: Res<Settings>,
    mut pov: Single<&mut Pov>,
) {
    let Some(engine) = simulation.0.engine.as_ref().filter(|_| state.is_walking()) else {
        return;
    };
    let Some(stance) = state.seen(steps.overstep_fraction()) else {
        return;
    };
    let pivot = stance.at + Vec3::Y * ABOVE;
    let back = Ray::new(pivot, -pov.ahead());
    // Only walls that stand get in its way.
    let fixed = QueryFilter::only_fixed();
    let queries = engine.rapier.query_pipeline_with_filter(fixed);
    let wanted = settings.camera_distance;
    let free = queries.cast_ray(&back, wanted, true);
    let distance = free.map_or(wanted, |(_, distance)| (distance - 0.3).max(0.5));
    state.flew_at.get_or_insert_with(|| pov.clone());
    pov.follow(pivot, distance);
}

/// Throws a crate or a ragdoll towards what was aimed at.
fn throw(
    mut fires: MessageReader<Fire>,
    weapon: Res<Weapon>,
    state: Res<LabState>,
    settings: Res<Settings>,
    mut simulation: ResMut<Simulation>,
) {
    let throws = matches!(*weapon, Weapon::CrateThrower | Weapon::RagdollThrower);
    let physics = &mut simulation.0;
    if !throws || physics.engine.is_none() {
        fires.clear();
        return;
    }
    // Not into the camera, if it comes from there.
    let ahead = if state.is_walking() { 0.0 } else { THROW_FROM };
    for Fire { from, dir } in fires.read() {
        let from = *from + **dir * ahead;
        let turn = Quat::from_rotation_y((-dir.x).atan2(-dir.z));
        if *weapon == Weapon::CrateThrower {
            let velocity = **dir * settings.cube_speed;
            physics.add_cube(from, turn, settings.cube, velocity);
        } else {
            let velocity = **dir * settings.doll_speed;
            let feet = from - Vec3::Y;
            physics.add_doll_of(settings.doll_density, feet, turn, DOLL, velocity);
        }
    }
}

/// Tells once a second which physics runs, and how long its steps take.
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
    let engine = if simulation.0.engine.is_some() {
        "Rapier"
    } else {
        "own physics"
    };
    let awake = simulation.0.bodies.iter().filter(|b| !b.asleep).count();
    let text = format!(
        "{engine}: {mean:.1} ms a step, worst {worst:.1}, {awake} pieces moving, {:.0} fps",
        *frames as f32 / since
    );
    (*last, *frames) = (time.elapsed_secs(), 0);
    times.0.clear();
    #[cfg(target_arch = "wasm32")]
    controls::show_stats(&text);
    #[cfg(not(target_arch = "wasm32"))]
    {
        window.title = format!("SDFengine, {text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_walker_is_drawn_between_two_steps_but_not_on_the_way_of_a_jump_in_place() {
        let (before, now) = (Vec3::ZERO, Vec3::X * 0.1);
        assert_eq!(between_steps(before, now, 0.0), before);
        assert!(between_steps(before, now, 0.5).distance(Vec3::X * 0.05) < 1e-6);
        assert_eq!(between_steps(before, Vec3::X * 9.0, 0.5), Vec3::X * 9.0);
    }
}
