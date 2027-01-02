//! The singularityLauncher and its balls. What they do to towers, and what stops them, is in `physics.rs`.

use crate::{
    cast::{self, Fire},
    lab::LabState,
    settings::{Settings, Singularity},
    weapons::Weapon,
};
use bevy::{
    asset::embedded_asset, prelude::*, render::render_resource::AsBindGroup, shader::ShaderRef,
};
use sdfengine_bevy::{
    rehearsal,
    simulation::{self, SceneObject, Simulation},
};
use sdfengine_core::physics::Shot;

const SHADER: &str = "embedded://sdfengine/singularity.wesl";

pub struct ShotsPlugin;

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "singularity.wesl");
        app.add_plugins(MaterialPlugin::<SingularityMaterial>::default())
            .add_systems(Startup, prepare_look)
            .add_systems(FixedUpdate, advance.before(simulation::step))
            .add_systems(Update, (fire, draw_balls).chain().after(cast::cast));
    }
}

#[derive(Component)]
struct Ball {
    shot: Shot,
    /// In metres per second.
    speed: f32,
    /// How long after the last step of the physics it was fired, in seconds. It is drawn that much later, or it
    /// would be metres away the first time it shows.
    late: f32,
}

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

/// The mesh and material that all balls share. The mesh has a radius of 1.
#[derive(Resource)]
struct BallLook(Handle<Mesh>, Handle<SingularityMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SingularityMaterial>>,
) {
    let look = BallLook(
        meshes.add(Sphere::new(1.0)),
        materials.add(SingularityMaterial {}),
    );
    commands.spawn(rehearsal::of(look.0.clone(), look.1.clone()));
    commands.insert_resource(look);
}

/// Launches the balls.
fn fire(
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<BallLook>,
    weapon: Res<Weapon>,
    simulation: Res<Simulation>,
    settings: Res<Settings>,
    mut lab: ResMut<LabState>,
    time: Res<Time<Fixed>>,
) {
    let late = time.overstep().as_secs_f32();
    let ball = settings.singularity;
    for (from, dir) in lab.blasts() {
        launch(&mut commands, &simulation, &look, ball, from, dir, late);
    }
    if *weapon != Weapon::SingularityLauncher {
        fires.clear();
        return;
    }
    for Fire { from, dir } in fires.read() {
        launch(&mut commands, &simulation, &look, ball, *from, **dir, late);
    }
}

#[allow(clippy::too_many_arguments)]
fn launch(
    commands: &mut Commands,
    simulation: &Simulation,
    look: &BallLook,
    ball: Singularity,
    from: Vec3,
    to: Vec3,
    late: f32,
) {
    let shot = simulation.0.launch(from, to, ball.radius, ball.range);
    commands.spawn((
        Mesh3d(look.0.clone()),
        MeshMaterial3d(look.1.clone()),
        // The arms wind around the way it flies.
        Transform::from_translation(shot.position())
            .looking_to(shot.dir, Vec3::Y)
            .with_scale(Vec3::splat(ball.radius)),
        Ball {
            shot,
            speed: ball.speed,
            late,
        },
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
        let speed = ball.speed;
        simulation
            .0
            .advance_shot(&mut ball.shot, speed * time.delta_secs());
        if ball.shot.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the balls, a little ahead of the simulation so that they move smoothly at any frame rate.
fn draw_balls(mut balls: Query<(&Ball, &mut Transform)>, time: Res<Time<Fixed>>) {
    for (Ball { shot, speed, late }, mut transform) in &mut balls {
        let ahead = speed * (time.overstep().as_secs_f32() - late);
        transform.translation = shot.position() + shot.dir * ahead;
    }
}
