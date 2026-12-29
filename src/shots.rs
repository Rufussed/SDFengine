//! The singularityLauncher and its balls. What they do to towers, and what stops them, is in `physics.rs`.

use crate::{
    camera::{self, Pov, Tap},
    city::{self, SceneObject, Simulation},
    lab::LabState,
    weapons::{self, Weapon},
};
use bevy::{
    asset::embedded_asset, prelude::*, render::render_resource::AsBindGroup, shader::ShaderRef,
};
use sdfengine_core::physics::Shot;

const BALL_RADIUS: f32 = 3.0;
const BALL_SPEED: f32 = 250.0;
/// How far a ball flies before it vanishes, in metres.
const BALL_RANGE: f32 = 1000.0;

const SHADER: &str = "embedded://sdfengine/singularity.wesl";

pub struct ShotsPlugin;

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "singularity.wesl");
        app.add_plugins(MaterialPlugin::<SingularityMaterial>::default())
            .add_systems(Startup, prepare_look)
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

/// Black with white arms that swirl. The shader does it all, so there is nothing to set.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct SingularityMaterial {}

impl Material for SingularityMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn enable_prepass() -> bool {
        // The camera has no prepass. Shadow maps are drawn either way.
        false
    }
}

/// The mesh and material that all balls share.
#[derive(Resource)]
struct BallLook(Handle<Mesh>, Handle<SingularityMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SingularityMaterial>>,
) {
    commands.insert_resource(BallLook(
        meshes.add(Sphere::new(BALL_RADIUS)),
        materials.add(SingularityMaterial {}),
    ));
}

/// Launches a ball from the camera towards whatever is under the tapped point.
fn fire(
    mut taps: MessageReader<Tap>,
    mut commands: Commands,
    look: Res<BallLook>,
    weapon: Res<Weapon>,
    simulation: Res<Simulation>,
    mut lab: ResMut<LabState>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
) {
    for (from, dir) in lab.blasts() {
        launch(&mut commands, &simulation, &look, from, dir);
    }
    if *weapon != Weapon::SingularityLauncher {
        taps.clear();
        return;
    }
    let (camera, transform) = *camera;
    for Tap(tapped) in taps.read() {
        let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), *tapped) else {
            continue;
        };
        let from = transform.translation;
        launch(&mut commands, &simulation, &look, from, *ray.direction);
    }
}

fn launch(commands: &mut Commands, simulation: &Simulation, look: &BallLook, from: Vec3, to: Vec3) {
    let shot = simulation.0.launch(from, to, BALL_RADIUS, BALL_RANGE);
    commands.spawn((
        Mesh3d(look.0.clone()),
        MeshMaterial3d(look.1.clone()),
        // The arms wind around the way it flies.
        Transform::from_translation(shot.position()).looking_to(shot.dir, Vec3::Y),
        Ball(shot),
        SceneObject,
    ));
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
