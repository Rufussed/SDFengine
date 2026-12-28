//! The trebuchet: each tap throws one stone. How it flies is in the engine's `trebuchet.rs`, and what it
//! does to walls in `masonry.rs`.

use crate::{
    camera::{self, Pov, Tap},
    city::{self, STONE, SceneObject, Simulation},
    render::{Look, PieceMaterial, grid_image},
    sky::{SkyImage, sun_direction},
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_core::trebuchet::{self, RADIUS, Stone};

/// A stone starts out around the camera, and only shows once it is this far away, in metres.
const SHOWS_FROM: f32 = RADIUS + 1.0;

pub struct TrebuchetPlugin;

impl Plugin for TrebuchetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, advance.before(city::step))
            .add_systems(
                Update,
                (fire, draw_stones)
                    .chain()
                    .after(camera::fly)
                    .after(weapons::swap),
            );
    }
}

#[derive(Component)]
struct Thrown(Stone);

/// The mesh and material of all flying stones. They are drawn in the same way as the bodies that
/// they turn into, so nothing seems to change when they do.
struct StoneLook(Handle<Mesh>, Handle<PieceMaterial>);

/// Throws a stone from the camera towards the tapped point. It falls short of anything far away.
fn fire(
    mut look: Local<Option<StoneLook>>,
    mut taps: MessageReader<Tap>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
    sky: Res<SkyImage>,
    weapon: Res<Weapon>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
) {
    if *weapon != Weapon::Trebuchet {
        taps.clear();
        return;
    }
    let look = look.get_or_insert_with(|| {
        let piece = trebuchet::template();
        StoneLook(
            meshes.add(Cuboid::from_size(piece.size())),
            materials.add(PieceMaterial::new(
                piece,
                images.add(grid_image(piece)),
                sky.0.clone(),
                None,
                Look::of(STONE),
                sun_direction(),
                false,
            )),
        )
    });
    let (camera, transform) = *camera;
    for Tap(tapped) in taps.read() {
        let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), *tapped) else {
            continue;
        };
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(transform.translation),
            Visibility::Hidden,
            Thrown(Stone::lob(transform.translation, *ray.direction)),
            SceneObject,
        ));
    }
}

/// Moves the stones. One that has hit something is drawn by `city.rs` from then on.
fn advance(
    mut simulation: ResMut<Simulation>,
    mut stones: Query<(Entity, &mut Thrown)>,
    mut commands: Commands,
    time: Res<Time>,
) {
    for (entity, mut stone) in &mut stones {
        simulation.0.advance_stone(&mut stone.0, time.delta_secs());
        if stone.0.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the stones, a little ahead of the simulation so that they move smoothly.
fn draw_stones(
    mut stones: Query<(&Thrown, &mut Transform, &mut Visibility), Without<Pov>>,
    camera: Single<&Transform, With<Pov>>,
    time: Res<Time<Fixed>>,
) {
    for (Thrown(stone), mut transform, mut visibility) in &mut stones {
        transform.translation = stone.position + stone.velocity * time.overstep().as_secs_f32();
        let away = transform.translation.distance(camera.translation);
        let shown = if away > SHOWS_FROM {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
    }
}
