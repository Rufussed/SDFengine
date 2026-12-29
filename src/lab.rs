//! The experiment with the physics engine Rapier: swapping it for our own, and the crates, ragdolls and
//! somebody to walk around as that come with it. What they do is in the engine's `rapier/lab.rs`.

use crate::{
    camera::{self, Pov, Tap},
    city::{self, SceneObject, Simulation, StepTimes},
    controls,
    weapons::{self, Weapon},
};
use bevy::{platform::collections::HashMap, prelude::*};
use sdfengine_core::{
    physics::World as Physics,
    rapier::{
        Engine,
        lab::{Lab, Look},
        rapier3d::prelude::{ColliderHandle, Pose, QueryFilter, Ray},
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
            .init_resource::<Drawn>()
            .add_systems(FixedUpdate, walk.before(city::step))
            .add_systems(
                Update,
                (
                    (choose_view, follow_walker).chain().before(camera::fly),
                    (throw, draw)
                        .chain()
                        .after(camera::fly)
                        .after(weapons::swap),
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
        let Some(engine) = physics.engine.as_mut().filter(|_| is_lab) else {
            return;
        };
        self.lab.furnish_skyscraper(engine);
        self.walks = true;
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

    pub fn is_walking(&self) -> bool {
        self.walks && self.lab.walker.is_some()
    }
}

/// V goes from walking to flying and back, Space jumps, and B shoots at the foot of the building.
fn choose_view(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<LabState>,
    mut pov: Single<&mut Pov>,
) {
    if keys.just_pressed(KeyCode::KeyV) | controls::take_walk_button() {
        state.walks = !state.walks;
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
    let Some(engine) = &mut simulation.0.engine else {
        return;
    };
    let jumps = std::mem::take(&mut state.jumps);
    let mut go = Vec2::ZERO;
    if state.is_walking() {
        let held = camera::key_direction(&keys);
        let held = Vec2::new(held.x, held.z) + controls::direction();
        let ahead = pov.ahead();
        let ahead = Vec2::new(ahead.x, ahead.z).normalize_or(Vec2::NEG_Y);
        go = ahead * held.y - ahead.perp() * -held.x;
    }
    state.lab.walk(engine, go, jumps, time.delta_secs());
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
    let Some((at, _)) = state.lab.walker_at(engine) else {
        return;
    };
    let pivot = at + Vec3::Y * ABOVE;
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
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
) {
    let throws = matches!(*weapon, Weapon::CrateThrower | Weapon::RagdollThrower);
    let (Some(engine), true) = (&mut simulation.0.engine, throws) else {
        taps.clear();
        return;
    };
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
            let pose = Pose::from_parts(from, transform.rotation);
            (state.lab).add_crate(engine, pose, Vec3::splat(0.5), velocity);
        } else {
            let turn = Quat::from_rotation_y(transform.rotation.to_euler(EulerRot::YXZ).0);
            state.lab.add_doll(engine, from - Vec3::Y, turn, velocity);
        }
    }
}

/// What is on screen for each collider, and for the walker.
#[derive(Resource, Default)]
struct Drawn {
    scene: u32,
    things: HashMap<ColliderHandle, Entity>,
    walker: Option<Entity>,
}

fn draw(
    state: Res<LabState>,
    simulation: Res<Simulation>,
    mut drawn: ResMut<Drawn>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if drawn.scene != state.scene {
        // The entities went with the old scene.
        *drawn = Drawn {
            scene: state.scene,
            ..default()
        };
    }
    let Some(engine) = &simulation.0.engine else {
        return;
    };
    let mut spawn = |look: Look, color: Color, commands: &mut Commands| {
        let mesh = match look {
            Look::Crate(half) => meshes.add(Cuboid::from_size(half * 2.0)),
            Look::Limb(radius, half) => meshes.add(Capsule3d::new(radius, half * 2.0)),
        };
        let material = StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.8,
            ..default()
        };
        let material = MeshMaterial3d(materials.add(material));
        commands.spawn((Mesh3d(mesh), material, SceneObject)).id()
    };
    let mut gone = drawn.things.clone();
    for thing in &state.lab.things {
        let Some(at) = place(engine, thing.collider) else {
            continue;
        };
        gone.remove(&thing.collider);
        let entity = *drawn.things.entry(thing.collider).or_insert_with(|| {
            let color = match thing.look {
                Look::Crate(_) => Color::linear_rgb(0.45, 0.24, 0.09),
                Look::Limb(..) => Color::linear_rgb(0.8, 0.3, 0.05),
            };
            spawn(thing.look, color, &mut commands)
        });
        commands.entity(entity).insert(at);
    }
    for (collider, entity) in gone {
        drawn.things.remove(&collider);
        commands.entity(entity).despawn();
    }
    let walker = state.lab.walker_at(engine);
    let Some((at, upright)) = walker else {
        return;
    };
    let entity = *drawn.walker.get_or_insert_with(|| {
        let color = Color::linear_rgb(0.05, 0.25, 0.8);
        spawn(Look::Limb(0.35, 0.55), color, &mut commands)
    });
    let shown = if upright {
        Visibility::Inherited
    } else {
        // There is a doll in its place.
        Visibility::Hidden
    };
    commands
        .entity(entity)
        .insert((Transform::from_translation(at), shown));
}

fn place(engine: &Engine, collider: ColliderHandle) -> Option<Transform> {
    let pose = engine.rapier.colliders.get(collider)?.position();
    Some(Transform::from_translation(pose.translation).with_rotation(pose.rotation))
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
