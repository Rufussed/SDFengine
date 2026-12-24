//! The ultraCanon and its balls. What they do to towers, and what stops them, is in `physics.rs`.

use crate::{
    camera::{self, Pov, Tap},
    city::{self, SceneObject, Simulation},
    physics::Shot,
    weapons::{self, Weapon},
};
use bevy::prelude::*;

const BALL_RADIUS: f32 = 3.0;
const BALL_SPEED: f32 = 250.0;
/// How far a ball flies before it vanishes, in metres.
const BALL_RANGE: f32 = 1000.0;

pub struct ShotsPlugin;

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_look)
            .add_systems(FixedUpdate, advance.before(city::step))
            .add_systems(
                Update,
                (fire, draw_balls)
                    .chain()
                    .after(camera::fly)
                    .after(weapons::swap),
            );
    }
}

#[derive(Component)]
struct Ball(Shot);

/// The mesh and material that all balls share.
#[derive(Resource)]
struct BallLook(Handle<Mesh>, Handle<StandardMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(BallLook(
        meshes.add(Sphere::new(BALL_RADIUS)),
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.90, 0.16, 0.10),
            perceptual_roughness: 0.6,
            ..default()
        }),
    ));
}

/// Launches a ball from the camera towards whatever is under the tapped point.
fn fire(
    mut taps: MessageReader<Tap>,
    mut commands: Commands,
    look: Res<BallLook>,
    weapon: Res<Weapon>,
    simulation: Res<Simulation>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
) {
    if *weapon != Weapon::UltraCanon {
        taps.clear();
        return;
    }
    let (camera, transform) = *camera;
    for Tap(tapped) in taps.read() {
        let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), *tapped) else {
            continue;
        };
        let shot = simulation.0.launch(
            transform.translation,
            *ray.direction,
            BALL_RADIUS,
            BALL_RANGE,
        );
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(shot.position()),
            Ball(shot),
            SceneObject,
        ));
    }
}

/// Moves the balls, cutting whatever they reach.
fn advance(
    mut simulation: ResMut<Simulation>,
    mut balls: Query<(Entity, &mut Ball)>,
    mut commands: Commands,
    time: Res<Time>,
) {
    for (entity, mut ball) in &mut balls {
        simulation
            .0
            .advance_shot(&mut ball.0, BALL_SPEED * time.delta_secs());
        if ball.0.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the balls, a little ahead of the simulation so that they move smoothly at any frame rate.
fn draw_balls(mut balls: Query<(&Ball, &mut Transform)>, time: Res<Time<Fixed>>) {
    let ahead = BALL_SPEED * time.overstep().as_secs_f32();
    for (ball, mut transform) in &mut balls {
        transform.translation = ball.0.position() + ball.0.dir * ahead;
    }
}
