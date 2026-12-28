//! The patchGun: each tap fires one white cube, which fills the hole that it lands in. How it flies and
//! finds the edges of the hole is in the engine's `patch_gun.rs`. The patch is drawn by `city.rs`, but this
//! says how much of it has grown.

use crate::{
    camera::{self, Pov, Tap},
    city::{self, ICE_CREAM, SceneObject, Simulation},
    weapons::{self, Weapon},
};
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use sdfengine_core::{patch_gun::Cube, physics::Body};
use std::collections::HashMap;

/// A flying cube is drawn this wide, in metres. Its collider is much smaller.
const WIDTH: f32 = 0.5;
/// How much of its edges is cut off, in metres.
const BEVEL: f32 = 0.05;
/// How long a patch takes to grow, in seconds.
const GROWS_FOR: f32 = 0.6;
/// A cube starts out around the camera, and only shows once it is this far away, in metres.
const SHOWS_FROM: f32 = 1.5;

pub struct PatchesPlugin;

impl Plugin for PatchesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Growing>()
            .add_systems(Startup, make_look)
            .add_systems(FixedUpdate, advance.before(city::step))
            .add_systems(
                Update,
                (fire, grow, draw_cubes)
                    .chain()
                    .after(camera::fly)
                    .before(city::draw_pieces)
                    .after(weapons::swap),
            );
    }
}

#[derive(Component)]
struct Fired(Cube);

/// The mesh and material of all cubes.
#[derive(Resource)]
struct CubeLook(Handle<Mesh>, Handle<StandardMaterial>);

fn make_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(CubeLook(
        meshes.add(bevelled_box(Vec3::splat(WIDTH * 0.5))),
        materials.add(StandardMaterial {
            base_color: ICE_CREAM.with_alpha(1.0),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            // It is so small that it would look grey from its dark side.
            emissive: LinearRgba::rgb(0.45, 0.45, 0.45),
            ..default()
        }),
    ));
}

/// Fires a cube from the camera straight at whatever is under the tapped point.
fn fire(
    mut taps: MessageReader<Tap>,
    mut commands: Commands,
    look: Res<CubeLook>,
    weapon: Res<Weapon>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
) {
    if *weapon != Weapon::PatchGun {
        taps.clear();
        return;
    }
    let (camera, transform) = *camera;
    for Tap(tapped) in taps.read() {
        let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), *tapped) else {
            continue;
        };
        // It never turns, so it is always lined up with the axes of the world.
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(transform.translation),
            Visibility::Hidden,
            Fired(Cube::new(transform.translation, *ray.direction)),
            SceneObject,
        ));
    }
}

/// Moves the cubes. One that has become a patch is drawn by `city.rs` from then on, and starts out as small
/// as it was.
fn advance(
    mut simulation: ResMut<Simulation>,
    mut growing: ResMut<Growing>,
    mut cubes: Query<(Entity, &mut Fired)>,
    mut commands: Commands,
    time: Res<Time>,
) {
    for (entity, mut cube) in &mut cubes {
        let cube = &mut cube.0;
        simulation.0.advance_cube(cube, time.delta_secs());
        if !cube.finished() {
            continue;
        }
        commands.entity(entity).despawn();
        let bodies = &simulation.0.bodies;
        let body = bodies.iter().find(|body| Some(body.id) == cube.patch());
        if let Some(body) = body {
            let start = Growth {
                from: body.to_local(cube.position),
                age: 0.0,
            };
            growing.0.insert(body.id, start);
        }
    }
}

/// The patches that are still growing, by the id of their body. They already are as solid as they get, so
/// this is only for show.
#[derive(Resource, Default)]
pub struct Growing(HashMap<u32, Growth>);

struct Growth {
    /// Where the cube stopped, as the body sees it.
    from: Vec3,
    /// In seconds.
    age: f32,
}

impl Growing {
    /// Makes a patch smaller that is still growing. `transform` is where its box belongs in the end.
    pub fn shrink(&self, body: &Body, transform: &mut Transform) {
        let Some(growth) = self.0.get(&body.id) else {
            return;
        };
        // Fast at first, then slower.
        let left = 1.0 - (growth.age / GROWS_FOR).min(1.0);
        let least = (WIDTH / body.piece.size().max_element()).min(1.0);
        let size = 1.0 - (1.0 - least) * left * left;
        let from = body.to_world(growth.from);
        transform.translation = from + (transform.translation - from) * size;
        transform.scale *= size;
    }
}

fn grow(mut growing: ResMut<Growing>, time: Res<Time>) {
    growing.0.retain(|_, growth| {
        growth.age += time.delta_secs();
        growth.age < GROWS_FOR
    });
}

/// Places the cubes, a little ahead of the simulation so that they move smoothly.
fn draw_cubes(
    mut cubes: Query<(&Fired, &mut Transform, &mut Visibility), Without<Pov>>,
    camera: Single<&Transform, With<Pov>>,
    time: Res<Time<Fixed>>,
) {
    for (Fired(cube), mut transform, mut visibility) in &mut cubes {
        transform.translation = cube.position + cube.velocity() * time.overstep().as_secs_f32();
        let away = transform.translation.distance(camera.translation);
        let shown = if away > SHOWS_FROM {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
    }
}

/// A box with its edges and corners cut off, all of them flat.
fn bevelled_box(half: Vec3) -> Mesh {
    let inner = half - BEVEL;
    let mut triangles: Vec<[Vec3; 3]> = Vec::new();
    let signs = [-1.0, 1.0];
    let unit = |axis: usize, sign: f32| {
        let mut unit = Vec3::ZERO;
        unit[axis] = sign;
        unit
    };
    // The corner of the side that faces along `axis`, in one of the eight corners of the box.
    let corner = |axis: usize, towards: Vec3| {
        let mut p = towards * inner;
        p[axis] = towards[axis] * half[axis];
        p
    };
    let mut quad = |[a, b, c, d]: [Vec3; 4]| triangles.extend([[a, b, c], [a, c, d]]);
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for one in signs {
            // A side.
            let around = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            quad(around.map(|(a, b)| corner(axis, unit(axis, one) + unit(u, a) + unit(v, b))));
            // An edge that runs along `axis`.
            for other in signs {
                let end = |along: f32| unit(axis, along) + unit(u, one) + unit(v, other);
                let [low, high] = [end(-1.0), end(1.0)];
                quad([
                    corner(u, low),
                    corner(u, high),
                    corner(v, high),
                    corner(v, low),
                ]);
            }
        }
    }
    for x in signs {
        for y in signs {
            for z in signs {
                triangles.push([0, 1, 2].map(|axis| corner(axis, Vec3::new(x, y, z))));
            }
        }
    }

    let mut positions = Vec::with_capacity(triangles.len() * 3);
    let mut normals = Vec::with_capacity(triangles.len() * 3);
    for [a, b, c] in triangles {
        let normal = (b - a).cross(c - a).normalize();
        // The middle of the box is behind every triangle.
        let outwards = normal.dot(a) > 0.0;
        let (b, c, normal) = if outwards {
            (b, c, normal)
        } else {
            (c, b, -normal)
        };
        positions.extend([a, b, c]);
        normals.extend([normal; 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
}
