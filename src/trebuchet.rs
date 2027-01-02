//! The trebuchet: each tap throws one stone. How it flies is in the engine's `trebuchet.rs`, and what it
//! does to walls in `masonry.rs`, and to anything else in `impact.rs`. Stones can't be carved, so they are
//! drawn as ordinary meshes, in the air as well as after they hit something.

use crate::{
    camera::{self, Eyes, Pov},
    cast::{Fire, Launched, Shooters},
    ripples::Ripples,
    settings::Settings,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{SceneObject, Simulation};
use sdfengine_core::{timing, trebuchet::Stone};
use std::collections::HashMap;

/// A stone starts out around the camera, and only shows once its outside is this far away, in metres.
const SHOWS_FROM: f32 = 1.0;

/// The colour of its stones.
const STONE: Color = Color::linear_rgb(0.16, 0.15, 0.14);

pub struct TrebuchetPlugin;

impl Plugin for TrebuchetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Landed>()
            .add_systems(Startup, make_look)
            .add_systems(
                Update,
                (draw_flying, draw_landed).chain().after(camera::fly),
            );
    }
}

#[derive(Component)]
pub struct Thrown(Stone);

/// The mesh and material of all stones. The mesh has a radius of 1.
#[derive(Resource)]
pub struct StoneLook(Handle<Mesh>, Handle<StandardMaterial>);

/// What is on screen for each stone that has hit something, by the id of its body.
#[derive(Resource, Default)]
struct Landed(HashMap<u32, Entity>);

fn make_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(StoneLook(
        meshes.add(Sphere::new(1.0)),
        materials.add(StandardMaterial {
            base_color: STONE,
            perceptual_roughness: 0.95,
            ..default()
        }),
    ));
}

/// Throws a stone from the camera towards the tapped point. It falls short of anything far away.
pub fn fire(
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<StoneLook>,
    settings: Res<Settings>,
) {
    let _time = timing::span("weapons");
    let ball = settings.stone.ball();
    for Fire {
        from,
        dir,
        launched,
        ..
    } in fires.read().filter(|fire| fire.weapon == Weapon::Trebuchet)
    {
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(*from).with_scale(Vec3::splat(ball.radius)),
            Visibility::Hidden,
            Thrown(Stone::launch(ball, settings.stone_make, *from, **dir)),
            SceneObject,
            *launched,
        ));
    }
}

/// Moves the stones. One that has hit something is a body from then on, see [`draw_landed`].
pub fn advance(
    mut simulation: ResMut<Simulation>,
    mut ripples: ResMut<Ripples>,
    mut stones: Query<(Entity, &mut Thrown, &Launched)>,
    mut shooters: Shooters,
    mut commands: Commands,
    time: Res<Time>,
) {
    let _time = timing::span("weapons");
    for (entity, mut stone, launched) in stones.iter_mut().sort::<&Launched>() {
        let now = (stone.0.position, stone.0.ball.radius);
        shooters.spare(launched, now, &mut simulation.0, |world| {
            world.advance_stone(&mut stone.0, time.delta_secs());
        });
        let stone = &stone.0;
        if stone.finished() || ripples.swallow_ball(stone.position, stone.ball.radius) {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the stones in the air, a little ahead of the simulation so that they move smoothly.
fn draw_flying(
    mut stones: Query<(&Thrown, &mut Transform, &mut Visibility), Without<Pov>>,
    eyes: Eyes,
    time: Res<Time<Fixed>>,
) {
    for (Thrown(stone), mut transform, mut visibility) in &mut stones {
        transform.translation = stone.position + stone.velocity * time.overstep().as_secs_f32();
        let away = eyes.distance(transform.translation);
        let shown = if away > stone.ball.radius + SHOWS_FROM {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
    }
}

/// Keeps one entity for each stone that is a body.
fn draw_landed(
    mut landed: ResMut<Landed>,
    mut commands: Commands,
    look: Res<StoneLook>,
    simulation: Res<Simulation>,
) {
    let stones = || simulation.0.bodies.iter().filter(|body| body.is_stone());
    landed.0.retain(|id, entity| {
        let alive = stones().any(|stone| stone.id == *id);
        if !alive {
            // It is gone already if the scene was changed.
            commands.entity(*entity).try_despawn();
        }
        alive
    });
    for stone in stones() {
        let transform = Transform::from_translation(stone.position)
            .with_rotation(stone.rotation)
            .with_scale(Vec3::splat(stone.radius));
        if let Some(entity) = landed.0.get(&stone.id) {
            commands.entity(*entity).try_insert(transform);
        } else {
            let entity = commands.spawn((
                Mesh3d(look.0.clone()),
                MeshMaterial3d(look.1.clone()),
                transform,
                SceneObject,
            ));
            landed.0.insert(stone.id, entity.id());
        }
    }
}
