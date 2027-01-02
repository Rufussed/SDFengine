//! The autoRifle: each tap fires one round. How it bores into things is in `bullets.rs`.

use crate::{
    cast::{self, Fire},
    settings::Settings,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{self, SceneObject, Simulation};
use sdfengine_core::bullets::{Bullet, Hole};

/// How far a round flies if it hits nothing, in metres.
const BULLET_RANGE: f32 = 1000.0;
/// The visible part of a round is narrower than the hole it leaves: by this share.
const BULLET_SHARE: f32 = 0.7;
const BULLET_LENGTH: f32 = 1.0;

pub struct RiflePlugin;

impl Plugin for RiflePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_look)
            .add_systems(FixedUpdate, advance.before(simulation::step))
            .add_systems(Update, (fire, draw_rounds).chain().after(cast::cast));
    }
}

#[derive(Component)]
struct Round {
    bullet: Bullet,
    /// In metres per second.
    speed: f32,
    /// How long after the last step of the physics it was fired, in seconds. It is drawn that much later, or it
    /// would be metres away the first time it shows.
    late: f32,
}

/// The radius of the visible part of a round that leaves such a hole.
pub fn bullet_radius(hole: Hole) -> f32 {
    hole.radius * BULLET_SHARE
}

/// The mesh and material that all rounds share. The mesh has a radius of 1.
#[derive(Resource)]
struct RoundLook(Handle<Mesh>, Handle<StandardMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(RoundLook(
        meshes.add(Cylinder::new(1.0, BULLET_LENGTH)),
        materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.45, 0.05),
            // Full brightness, like a tracer.
            unlit: true,
            ..default()
        }),
    ));
}

/// Launches one round straight at whatever is under the tapped point.
fn fire(
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<RoundLook>,
    weapon: Res<Weapon>,
    simulation: Res<Simulation>,
    settings: Res<Settings>,
    time: Res<Time<Fixed>>,
) {
    if *weapon != Weapon::AutoRifle {
        fires.clear();
        return;
    }
    let wide = bullet_radius(settings.hole);
    for Fire { from, dir } in fires.read() {
        let bullet = (simulation.0).launch_bullet(*from, **dir, BULLET_RANGE, settings.hole);
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(bullet.nose())
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, bullet.dir))
                .with_scale(Vec3::new(wide, 1.0, wide)),
            Round {
                bullet,
                speed: settings.bullet_speed,
                late: time.overstep().as_secs_f32(),
            },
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
        let distance = round.speed * time.delta_secs();
        simulation.0.advance_bullet(&mut round.bullet, distance);
        if round.bullet.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the rounds, a little ahead of the simulation so that they move smoothly.
fn draw_rounds(mut rounds: Query<(&Round, &mut Transform)>, time: Res<Time<Fixed>>) {
    for (round, mut transform) in &mut rounds {
        let Round {
            bullet,
            speed,
            late,
        } = round;
        let ahead = speed * (time.overstep().as_secs_f32() - late);
        transform.translation = bullet.nose() + bullet.dir * (ahead - BULLET_LENGTH * 0.5);
    }
}
