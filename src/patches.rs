//! The patchGun: each tap fires one white cube, which fills the hole that it lands in. How it flies and
//! finds the edges of the hole is in the engine's `patch_gun.rs`. The patch is drawn by the engine, which
//! also lets it grow.

use crate::{
    camera::{self, Eyes, Pov},
    cast::{Fire, Launched, Shooters},
    settings::Settings,
    weapons::Weapon,
};
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use sdfengine_bevy::{
    growing::Growing,
    pieces::{self, ICE_CREAM},
    simulation::{SceneObject, Simulation},
};
use sdfengine_core::{patch_gun::Cube, timing};

/// A flying cube is drawn this wide, in metres. Its collider is much smaller.
pub const WIDTH: f32 = 0.5;
/// How much of its edges is cut off, in metres.
const BEVEL: f32 = 0.05;
/// A cube starts out around the camera, and only shows once it is this far away, in metres.
const SHOWS_FROM: f32 = 1.5;

pub struct PatchesPlugin;

impl Plugin for PatchesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, make_look).add_systems(
            Update,
            draw_cubes.after(camera::fly).before(pieces::draw_pieces),
        );
    }
}

#[derive(Component)]
pub struct Fired(Cube);

/// The mesh and material of all cubes.
#[derive(Resource)]
pub struct CubeLook(Handle<Mesh>, Handle<StandardMaterial>);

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
pub fn fire(
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<CubeLook>,
    settings: Res<Settings>,
) {
    let _time = timing::span("weapons");
    for Fire {
        from,
        dir,
        launched,
        ..
    } in fires.read().filter(|fire| fire.weapon == Weapon::PatchGun)
    {
        // It never turns, so it is always lined up with the axes of the world.
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(*from),
            Visibility::Hidden,
            Fired(Cube::launch(*from, **dir, settings.patch_speed)),
            SceneObject,
            *launched,
        ));
    }
}

/// Moves the cubes. One that has become a patch is drawn by the engine from then on, and starts out as small
/// as it was.
pub fn advance(
    mut simulation: ResMut<Simulation>,
    mut growing: ResMut<Growing>,
    mut cubes: Query<(Entity, &mut Fired, &Launched)>,
    mut shooters: Shooters,
    mut commands: Commands,
    time: Res<Time>,
) {
    let _time = timing::span("weapons");
    for (entity, mut cube, launched) in cubes.iter_mut().sort::<&Launched>() {
        let cube = &mut cube.0;
        let now = (cube.position, WIDTH * 0.5);
        shooters.spare(launched, now, &mut simulation.0, |world| {
            world.advance_cube(cube, time.delta_secs());
        });
        if !cube.finished() {
            continue;
        }
        commands.entity(entity).despawn();
        shooters.land(launched, (cube.position, WIDTH * 0.5), Vec3::ZERO, 0.0);
        let bodies = &simulation.0.bodies;
        let body = bodies.iter().find(|body| Some(body.id) == cube.patch());
        if let Some(body) = body {
            growing.start(body, cube.position, WIDTH);
        }
    }
}

/// Places the cubes, a little ahead of the simulation so that they move smoothly.
fn draw_cubes(
    mut cubes: Query<(&Fired, &mut Transform, &mut Visibility), Without<Pov>>,
    eyes: Eyes,
    time: Res<Time<Fixed>>,
) {
    for (Fired(cube), mut transform, mut visibility) in &mut cubes {
        transform.translation = cube.position + cube.velocity() * time.overstep().as_secs_f32();
        let away = eyes.distance(transform.translation);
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
