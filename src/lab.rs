//! The experiment with the physics engine Rapier: swapping it for our own, and the crates, ragdolls and
//! somebody to walk around as that come with it. What they do is in the engine's `props.rs` and
//! `rapier/lab.rs`, and `figure.rs` draws the one who walks.

use crate::{
    camera::{self, Pov, Tap},
    city::{self, Simulation, StepTimes},
    controls,
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_core::{
    physics::World as Physics,
    props::DOLL,
    rapier::{
        lab::{Lab, Stance},
        rapier3d::prelude::{QueryFilter, Ray},
    },
};
use std::sync::atomic::{AtomicBool, Ordering};

/// The index of the scene with the crates and the walker: the skyscraper, which is 50 m wide.
pub const SCENE: usize = 2;
/// How far the camera is behind the walker, and how far above their middle it looks, in metres.
const BEHIND: f32 = 5.0;
const ABOVE: f32 = 1.6;
/// How fast things are thrown, and how far in front of the camera they appear.
const THROW_SPEED: f32 = 30.0;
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
            .add_systems(FixedUpdate, walk.before(city::step))
            .add_systems(
                Update,
                (
                    (choose_view, follow_walker).chain().before(camera::fly),
                    throw.after(camera::fly).after(weapons::swap),
                    show_speed,
                ),
            );
    }
}

/// The crates and dolls of the scene that is showing, and whether the player walks or flies.
#[derive(Resource, Default)]
pub struct LabState {
    lab: Lab,
    walks: bool,
    jumps: bool,
    /// Where the camera flew before it went behind the walker.
    flew_at: Option<Pov>,
    /// How many shots at the foot of the building are still to come, and in how many seconds the next.
    blasts: (usize, f32),
    /// Counts the scenes that were opened, so that the old things go.
    scene: u32,
}

/// Whether P or its button asks for the other physics. The scene starts again then.
pub fn take_other_engine(keys: &ButtonInput<KeyCode>) -> bool {
    let asked = keys.just_pressed(KeyCode::KeyP) | controls::take_engine_button();
    if asked {
        USE_RAPIER.fetch_xor(true, Ordering::Relaxed);
    }
    asked
}

impl LabState {
    /// Called for each new scene. Only the one of the experiment gets things to play with.
    pub fn open(&mut self, physics: &mut Physics, is_lab: bool) {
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

    pub fn is_walking(&self) -> bool {
        self.walks && self.lab.walker.is_some()
    }
}

/// V goes from walking to flying and back, in any scene. The first time, somebody drops from where the camera is.
/// Space jumps, and B shoots at the foot of the building.
fn choose_view(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    mut pov: Single<&mut Pov>,
) {
    if keys.just_pressed(KeyCode::KeyV) | controls::take_walk_button() {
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

/// Moves the walker where the keys or the buttons point, as seen by the camera.
fn walk(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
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
        go = ahead * held.y - ahead.perp() * -held.x;
    }
    (state.lab).walk(&mut simulation.0, go, jumps, time.delta_secs());
}

/// Keeps the camera behind the walker, and out of walls.
fn follow_walker(
    mut state: ResMut<LabState>,
    simulation: Res<Simulation>,
    mut pov: Single<&mut Pov>,
) {
    let Some(engine) = simulation.0.engine.as_ref().filter(|_| state.is_walking()) else {
        return;
    };
    let Some(stance) = state.stance() else {
        return;
    };
    let pivot = stance.at + Vec3::Y * ABOVE;
    let back = Ray::new(pivot, -pov.ahead());
    // Only walls that stand get in its way.
    let fixed = QueryFilter::only_fixed();
    let queries = engine.rapier.query_pipeline_with_filter(fixed);
    let free = queries.cast_ray(&back, BEHIND, true);
    let distance = free.map_or(BEHIND, |(_, distance)| (distance - 0.3).max(0.5));
    state.flew_at.get_or_insert_with(|| pov.clone());
    pov.follow(pivot, distance);
}

/// Throws a crate or a ragdoll from the camera towards the tapped point.
fn throw(
    mut taps: MessageReader<Tap>,
    weapon: Res<Weapon>,
    state: Res<LabState>,
    mut simulation: ResMut<Simulation>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
) {
    let throws = matches!(*weapon, Weapon::CrateThrower | Weapon::RagdollThrower);
    let physics = &mut simulation.0;
    if !throws || physics.engine.is_none() {
        taps.clear();
        return;
    }
    let ahead = if state.is_walking() { BEHIND } else { 0.0 } + THROW_FROM;
    let (camera, transform) = *camera;
    for Tap(tapped) in taps.read() {
        let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), *tapped) else {
            continue;
        };
        let (from, velocity) = (
            transform.translation + *ray.direction * ahead,
            *ray.direction * THROW_SPEED,
        );
        if *weapon == Weapon::CrateThrower {
            physics.add_crate(from, transform.rotation, Vec3::ONE, velocity);
        } else {
            let turn = Quat::from_rotation_y(transform.rotation.to_euler(EulerRot::YXZ).0);
            physics.add_doll(from - Vec3::Y, turn, DOLL, velocity);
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
