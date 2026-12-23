//! The towers and the ground: where they stand, running their physics, and showing the result.

use crate::{
    camera,
    physics::World as Physics,
    render::{MAX_MIRRORED, MirroredBox, PieceMaterial, grid_image},
    sky::{SkyImage, sun_direction},
};
use bevy::{platform::collections::HashMap, prelude::*};

/// x, z, width, height, depth and turn of each tower.
const TOWERS: [[f32; 6]; 8] = [
    [0.0, 0.0, 14.0, 70.0, 14.0, 0.1],
    [-30.0, -8.0, 12.0, 52.0, 16.0, -0.2],
    [28.0, -6.0, 16.0, 58.0, 12.0, 0.25],
    [-14.0, -42.0, 16.0, 84.0, 16.0, 0.0],
    [18.0, -46.0, 12.0, 74.0, 14.0, 0.5],
    [-52.0, -40.0, 14.0, 64.0, 14.0, 0.3],
    [54.0, -38.0, 14.0, 78.0, 14.0, -0.15],
    [2.0, -84.0, 18.0, 96.0, 16.0, 0.2],
];
/// Tints of the mirror glass.
const TOWER_COLORS: [Color; 8] = [
    Color::srgb(0.84, 0.87, 0.90), // silver
    Color::srgb(0.50, 0.68, 0.92), // blue
    Color::srgb(0.93, 0.76, 0.48), // gold
    Color::srgb(0.44, 0.80, 0.78), // teal
    Color::srgb(0.92, 0.62, 0.66), // rose
    Color::srgb(0.58, 0.82, 0.58), // green
    Color::srgb(0.72, 0.62, 0.92), // violet
    Color::srgb(0.90, 0.62, 0.46), // copper
];

pub struct CityPlugin;

impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Simulation>()
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .add_systems(Startup, build_city)
            .add_systems(FixedUpdate, step)
            .add_systems(Update, draw_pieces.after(camera::fly));
    }
}

/// The physics of every tower and fragment.
#[derive(Resource, Default)]
pub struct Simulation(pub Physics);

/// What is on screen for one physics body.
pub struct Drawn {
    entity: Entity,
    version: u32,
    transform: Transform,
    material: Handle<PieceMaterial>,
}

fn build_city(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut simulation: ResMut<Simulation>,
) {
    for [x, z, width, height, depth, turn] in TOWERS {
        simulation
            .0
            .add_tower(x, z, Vec3::new(width, height, depth), turn);
    }

    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(20000.0, 20000.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.50, 0.56, 0.48),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        })),
    ));
}

pub fn step(mut simulation: ResMut<Simulation>, time: Res<Time>) {
    simulation.0.step(time.delta_secs());
}

/// Keeps one entity per physics body, re-uploading its grid only when it has been cut.
pub fn draw_pieces(
    sky: Res<SkyImage>,
    mut drawn: Local<HashMap<u32, Drawn>>,
    simulation: Res<Simulation>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
) {
    let bodies = &simulation.0.bodies;
    let mut changed = false;
    drawn.retain(|id, drawn| {
        let alive = bodies.iter().any(|b| b.id == *id);
        if !alive {
            commands.entity(drawn.entity).despawn();
            changed = true;
        }
        alive
    });
    for body in bodies {
        let centre = body.position + body.rotation * body.piece.box_centre();
        let transform = Transform::from_translation(centre).with_rotation(body.rotation);
        if let Some(drawn) = drawn.get_mut(&body.id)
            && drawn.version == body.version
        {
            if drawn.transform != transform {
                drawn.transform = transform;
                commands.entity(drawn.entity).insert(transform);
                changed = true;
            }
            continue;
        }

        changed = true;
        let material = materials.add(PieceMaterial::new(
            &body.piece,
            images.add(grid_image(&body.piece)),
            sky.0.clone(),
            tower_color(body.tower),
            sun_direction(),
        ));
        let entity = drawn
            .get(&body.id)
            .map_or_else(|| commands.spawn_empty().id(), |drawn| drawn.entity);
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(body.piece.size()))),
            MeshMaterial3d(material.clone()),
            transform,
        ));
        drawn.insert(
            body.id,
            Drawn {
                entity,
                version: body.version,
                transform,
                material,
            },
        );
    }

    // The towers mirror each other, so when one moves they all need to know.
    if changed {
        let mut biggest: Vec<_> = bodies.iter().collect();
        biggest.sort_by(|a, b| b.piece.mass.total_cmp(&a.piece.mass));
        let boxes: Vec<MirroredBox> = biggest
            .into_iter()
            .take(MAX_MIRRORED)
            .map(|body| MirroredBox {
                centre: drawn[&body.id].transform.translation.extend(0.0),
                half_size: (body.piece.size() * 0.5).extend(0.0),
                rotation: Vec4::from(body.rotation),
                color: tower_color(body.tower).to_linear().to_vec4(),
            })
            .collect();
        for drawn in drawn.values() {
            if let Some(mut material) = materials.get_mut(&drawn.material) {
                material.reflect(&boxes);
            }
        }
    }
}

/// The glass tint of a tower, by its number.
pub fn tower_color(tower: u32) -> Color {
    TOWER_COLORS[tower as usize % TOWER_COLORS.len()]
}
