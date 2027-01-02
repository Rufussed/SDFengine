//! The singularityLauncher and its balls. What they do to towers, and what stops them, is in `physics.rs`.

use crate::{
    camera,
    cast::{Fire, Launched},
    lab::LabState,
    settings::{Settings, Singularity},
    weapons::Weapon,
};
use bevy::{
    asset::embedded_asset, prelude::*, render::render_resource::AsBindGroup, shader::ShaderRef,
};
use sdfengine_bevy::{
    rehearsal,
    simulation::{SceneObject, Simulation},
};
use sdfengine_core::{physics::Shot, timing};

const SHADER: &str = "embedded://sdfengine/singularity.wesl";

pub struct ShotsPlugin;

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "singularity.wesl");
        app.add_plugins(MaterialPlugin::<SingularityMaterial>::default())
            .add_systems(Startup, prepare_look)
            .add_systems(Update, draw_balls.after(camera::fly));
    }
}

#[derive(Component)]
pub struct Ball {
    shot: Shot,
    /// In metres per second.
    speed: f32,
    /// Whether it was launched in the last step, and hasn't moved yet.
    is_new: bool,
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
pub struct BallLook(Handle<Mesh>, Handle<SingularityMaterial>);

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
pub fn fire(
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<BallLook>,
    simulation: Res<Simulation>,
    settings: Res<Settings>,
    mut lab: ResMut<LabState>,
    time: Res<Time>,
) {
    let _time = timing::span("weapons");
    let ball = settings.singularity;
    for (from, dir) in lab.blasts(time.delta_secs()) {
        let number = Launched(lab.launch());
        launch(&mut commands, &simulation, &look, ball, (from, dir), number);
    }
    for Fire {
        from, dir, number, ..
    } in fires
        .read()
        .filter(|fire| fire.weapon == Weapon::SingularityLauncher)
    {
        let way = (*from, **dir);
        launch(
            &mut commands,
            &simulation,
            &look,
            ball,
            way,
            Launched(*number),
        );
    }
}

fn launch(
    commands: &mut Commands,
    simulation: &Simulation,
    look: &BallLook,
    ball: Singularity,
    (from, to): (Vec3, Vec3),
    number: Launched,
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
            is_new: true,
        },
        SceneObject,
        number,
    ));
}

/// Moves the balls, cutting whatever they reach.
pub fn advance(
    mut simulation: ResMut<Simulation>,
    mut balls: Query<(Entity, &mut Ball, &Launched)>,
    mut commands: Commands,
    time: Res<Time>,
) {
    let _time = timing::span("weapons");
    for (entity, mut ball, _) in balls.iter_mut().sort::<&Launched>() {
        ball.is_new = false;
        let speed = ball.speed;
        simulation
            .0
            .advance_shot(&mut ball.shot, speed * time.delta_secs());
        if ball.shot.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the balls between their last two steps, as the player is. So they first show where they start.
fn draw_balls(mut balls: Query<(&Ball, &mut Transform)>, time: Res<Time<Fixed>>) {
    let late = (time.timestep() - time.overstep()).as_secs_f32();
    for (ball, mut transform) in &mut balls {
        let behind = if ball.is_new { 0.0 } else { ball.speed * late };
        transform.translation = ball.shot.position() - ball.shot.dir * behind;
    }
}
