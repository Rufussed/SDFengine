//! Everything carvable: running its physics, and showing the result. `scenes.rs` puts it there.

use crate::{
    camera,
    physics::World as Physics,
    render::{MAX_MIRRORED, MirroredBox, PieceMaterial, grid_image},
    sky::{SkyImage, sun_direction},
};
use bevy::{platform::collections::HashMap, prelude::*};

pub struct CityPlugin;

impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Simulation>()
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .init_resource::<SceneLook>()
            .init_resource::<OnScreen>()
            .add_systems(FixedUpdate, step)
            .add_systems(Update, draw_pieces.after(camera::fly));
    }
}

/// The physics of every tower and fragment.
#[derive(Resource, Default)]
pub struct Simulation(pub Physics);

/// Marks everything that goes away when the scene changes.
#[derive(Component)]
pub struct SceneObject;

/// How the current scene looks, as far as the pieces need to know.
#[derive(Resource, Default)]
pub struct SceneLook {
    /// Tints of the mirror glass, one for each tower. `None` makes a tower invisible.
    pub tints: Vec<Option<Color>>,
    /// Indestructible boxes that show up in reflections.
    pub mirrored: Vec<MirroredBox>,
}

impl SceneLook {
    /// The glass tint of a tower, by its number, or `None` if it is invisible.
    pub fn glass_tint(&self, tower: u32) -> Option<Color> {
        self.tints.get(tower as usize).copied().flatten()
    }
}

/// The physics bodies that are on screen, by their id.
#[derive(Resource, Default)]
pub struct OnScreen(pub HashMap<u32, Drawn>);

/// What is on screen for one physics body.
pub struct Drawn {
    entity: Entity,
    version: u32,
    transform: Transform,
    material: Handle<PieceMaterial>,
}

pub fn step(mut simulation: ResMut<Simulation>, time: Res<Time>) {
    simulation.0.step(time.delta_secs());
}

/// Keeps one entity per physics body, re-uploading its grid only when it has been cut.
pub fn draw_pieces(
    sky: Res<SkyImage>,
    mut on_screen: ResMut<OnScreen>,
    look: Res<SceneLook>,
    simulation: Res<Simulation>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
) {
    let bodies = &simulation.0.bodies;
    let drawn = &mut on_screen.0;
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
        let Some(tint) = look.glass_tint(body.tower) else {
            continue;
        };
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
            tint,
            sun_direction(),
        ));
        let entity = drawn
            .get(&body.id)
            .map_or_else(|| commands.spawn_empty().id(), |drawn| drawn.entity);
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(body.piece.size()))),
            MeshMaterial3d(material.clone()),
            transform,
            SceneObject,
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
        let pieces = biggest.into_iter().filter_map(|body| {
            Some(MirroredBox {
                centre: drawn.get(&body.id)?.transform.translation.extend(0.0),
                half_size: (body.piece.size() * 0.5).extend(0.0),
                rotation: Vec4::from(body.rotation),
                color: look.glass_tint(body.tower)?.to_linear().to_vec4(),
            })
        });
        let boxes: Vec<_> = look
            .mirrored
            .iter()
            .copied()
            .chain(pieces)
            .take(MAX_MIRRORED)
            .collect();
        for drawn in drawn.values() {
            if let Some(mut material) = materials.get_mut(&drawn.material) {
                material.reflect(&boxes);
            }
        }
    }
}
