//! The autoRifle: each tap fires one round. How it bores into things is in `bullets.rs`.

use crate::{
    camera,
    cast::{Fire, Launched, Shooters},
    settings::Settings,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{SceneObject, Simulation};
use sdfengine_core::{
    bullets::{Bullet, Hole},
    timing,
};

/// How far a round flies if it hits nothing, in metres.
const BULLET_RANGE: f32 = 1000.0;
/// The visible part of a round is narrower than the hole it leaves: by this share.
const BULLET_SHARE: f32 = 0.7;
const BULLET_LENGTH: f32 = 1.0;

pub struct RiflePlugin;

impl Plugin for RiflePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_look)
            .add_systems(Update, draw_rounds.after(camera::fly));
    }
}

#[derive(Component)]
pub struct Round {
    bullet: Bullet,
    /// In metres per second.
    speed: f32,
    /// Whether it was launched in the last step, and hasn't moved yet.
    is_new: bool,
}

/// The radius of the visible part of a round that leaves such a hole.
pub fn bullet_radius(hole: Hole) -> f32 {
    hole.radius * BULLET_SHARE
}

/// The mesh and material that all rounds share. The mesh has a radius of 1.
#[derive(Resource)]
pub struct RoundLook(Handle<Mesh>, Handle<StandardMaterial>);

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
pub fn fire(
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<RoundLook>,
    simulation: Res<Simulation>,
    settings: Res<Settings>,
) {
    let _time = timing::span("weapons");
    let wide = bullet_radius(settings.hole);
    for Fire {
        from,
        dir,
        launched,
        ..
    } in fires.read().filter(|fire| fire.weapon == Weapon::AutoRifle)
    {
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
                is_new: true,
            },
            SceneObject,
            *launched,
        ));
    }
}

/// Moves the rounds. Each disappears once it is embedded and has cut its hole.
pub fn advance(
    mut simulation: ResMut<Simulation>,
    mut rounds: Query<(Entity, &mut Round, &Launched)>,
    mut shooters: Shooters,
    settings: Res<Settings>,
    mut commands: Commands,
    time: Res<Time>,
) {
    let _time = timing::span("weapons");
    for (entity, mut round, launched) in rounds.iter_mut().sort::<&Launched>() {
        round.is_new = false;
        let distance = round.speed * time.delta_secs();
        let now = (round.bullet.nose(), settings.hole.radius);
        shooters.spare(launched, now, &mut simulation.0, |world| {
            world.advance_bullet(&mut round.bullet, distance);
        });
        if round.bullet.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the rounds between their last two steps, as the player is. So they first show where they start.
fn draw_rounds(mut rounds: Query<(&Round, &mut Transform)>, time: Res<Time<Fixed>>) {
    let late = (time.timestep() - time.overstep()).as_secs_f32();
    for (round, mut transform) in &mut rounds {
        let behind = if round.is_new {
            0.0
        } else {
            round.speed * late
        };
        let bullet = &round.bullet;
        transform.translation = bullet.nose() - bullet.dir * (behind + BULLET_LENGTH * 0.5);
    }
}
