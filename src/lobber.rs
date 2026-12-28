//! The icecreamLobber: each tap lobs one scoop of ice cream. How it flies and sticks to things is in
//! `scoops.rs`.

use crate::{
    camera::{self, Pov, Tap},
    city::{self, ICE_CREAM, SceneObject, Simulation},
    render::{Look, PieceMaterial, grid_image},
    sky::{SkyImage, sun_direction},
    surfaces::{Pictures, Stack},
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_core::scoops::{self, RADIUS, Scoop};

/// A scoop starts out around the camera, and only shows once it is this far away, in metres.
const SHOWS_FROM: f32 = RADIUS + 1.0;

pub struct LobberPlugin;

impl Plugin for LobberPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, advance.before(city::step))
            .add_systems(
                Update,
                (fire, draw_scoops)
                    .chain()
                    .after(camera::fly)
                    .after(weapons::swap),
            );
    }
}

#[derive(Component)]
struct Flying(Scoop);

/// The mesh and material of all flying scoops. They are drawn in the same way as the bodies that
/// they turn into, so nothing seems to change when they do.
struct ScoopLook(Handle<Mesh>, Handle<PieceMaterial>);

/// Lobs a scoop from the camera towards the tapped point. It falls short of anything far away.
fn fire(
    mut look: Local<Option<ScoopLook>>,
    mut taps: MessageReader<Tap>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
    sky: Res<SkyImage>,
    weapon: Res<Weapon>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
) {
    if *weapon != Weapon::IcecreamLobber {
        taps.clear();
        return;
    }
    let look = look.get_or_insert_with(|| {
        let piece = scoops::template();
        ScoopLook(
            meshes.add(Cuboid::from_size(piece.size())),
            materials.add(PieceMaterial::new(
                piece,
                images.add(grid_image(piece)),
                sky.0.clone(),
                None,
                Look::of(ICE_CREAM, images.add(Stack::new(&Pictures::none()).image())),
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
            Flying(Scoop::lob(transform.translation, *ray.direction)),
            SceneObject,
        ));
    }
}

/// Moves the scoops. One that has stuck to something is drawn by `city.rs` from then on.
fn advance(
    mut simulation: ResMut<Simulation>,
    mut scoops: Query<(Entity, &mut Flying)>,
    mut commands: Commands,
    time: Res<Time>,
) {
    for (entity, mut scoop) in &mut scoops {
        simulation.0.advance_scoop(&mut scoop.0, time.delta_secs());
        if scoop.0.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the scoops, a little ahead of the simulation so that they move smoothly.
fn draw_scoops(
    mut scoops: Query<(&Flying, &mut Transform, &mut Visibility), Without<Pov>>,
    camera: Single<&Transform, With<Pov>>,
    time: Res<Time<Fixed>>,
) {
    for (Flying(scoop), mut transform, mut visibility) in &mut scoops {
        transform.translation = scoop.position + scoop.velocity * time.overstep().as_secs_f32();
        let away = transform.translation.distance(camera.translation);
        let shown = if away > SHOWS_FROM {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
    }
}
