//! The autoRifle: each tap fires one round. How it bores into things is in `bullets.rs`.

use crate::{
    camera::{self, Pov, Tap},
    city::{self, SceneObject, Simulation},
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_core::bullets::Bullet;

/// Slower than the singularityLauncher's balls, so that rounds can be seen flying.
const BULLET_SPEED: f32 = 150.0;
/// How far a round flies if it hits nothing, in metres.
const BULLET_RANGE: f32 = 1000.0;
/// The visible part of a round, which is narrower than the hole it leaves.
const BULLET_RADIUS: f32 = 0.25;
const BULLET_LENGTH: f32 = 1.0;

pub struct RiflePlugin;

impl Plugin for RiflePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_look)
            .add_systems(FixedUpdate, advance.before(city::step))
            .add_systems(
                Update,
                (fire, draw_rounds)
                    .chain()
                    .after(camera::fly)
                    .after(weapons::swap),
            );
    }
}

#[derive(Component)]
struct Round(Bullet);

/// The mesh and material that all rounds share.
#[derive(Resource)]
struct RoundLook(Handle<Mesh>, Handle<StandardMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(RoundLook(
        meshes.add(Cylinder::new(BULLET_RADIUS, BULLET_LENGTH)),
        materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.45, 0.05),
            // Full brightness, like a tracer.
            unlit: true,
            ..default()
        }),
    ));
}

/// Launches one round from the camera straight at whatever is under the tapped point.
fn fire(
    mut taps: MessageReader<Tap>,
    mut commands: Commands,
    look: Res<RoundLook>,
    weapon: Res<Weapon>,
    simulation: Res<Simulation>,
    camera: Single<(&Camera, &Transform, &Pov)>,
) {
    if *weapon != Weapon::AutoRifle {
        taps.clear();
        return;
    }
    let (camera, transform, pov) = *camera;
    for Tap(tapped) in taps.read() {
        let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), *tapped) else {
            continue;
        };
        // From beside the player, if there is one, and not from the camera behind them.
        let from = transform.translation + *ray.direction * pov.distance();
        let bullet = (simulation.0).launch_bullet(from, *ray.direction, BULLET_RANGE);
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(bullet.nose())
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, bullet.dir)),
            Round(bullet),
            SceneObject,
        ));
    }
}

/// Moves the rounds. Each disappears once it is embedded and has cut its hole.
fn advance(
    mut simulation: ResMut<Simulation>,
    mut rounds: Query<(Entity, &mut Round)>,
    mut commands: Commands,
    time: Res<Time>,
) {
    for (entity, mut round) in &mut rounds {
        simulation
            .0
            .advance_bullet(&mut round.0, BULLET_SPEED * time.delta_secs());
        if round.0.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the rounds, a little ahead of the simulation so that they move smoothly.
fn draw_rounds(mut rounds: Query<(&Round, &mut Transform)>, time: Res<Time<Fixed>>) {
    let ahead = BULLET_SPEED * time.overstep().as_secs_f32();
    for (Round(bullet), mut transform) in &mut rounds {
        transform.translation = bullet.nose() + bullet.dir * (ahead - BULLET_LENGTH * 0.5);
    }
}
