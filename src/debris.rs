//! Shows the loose chunks that fly off where something breaks. How they move is in `chunks.rs` of the engine. They
//! look like the inside of what they come from, and are drawn by the same shader.

use crate::{
    city::{SceneLook, SceneObject, Simulation},
    effects,
    render::{Look, Mirrors, PieceMaterial, blank_grid},
    sky_map::{SkyImage, sun_direction},
};
use bevy::{
    asset::RenderAssetUsages, camera::visibility::NoFrustumCulling, light::NotShadowCaster,
    mesh::PrimitiveTopology, prelude::*,
};
use sdfengine_core::chunks::{Chunks, Vertices};

pub struct DebrisPlugin;

impl Plugin for DebrisPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Debris>()
            .add_systems(Update, draw_chunks.after(effects::update_cloud));
    }
}

/// All loose chunks. `effects.rs` adds to them.
#[derive(Resource, Default)]
pub struct Debris(pub Chunks);

/// Chunks that look the same, whichever towers they are from. One mesh shows them all.
struct Batch {
    look: Look,
    entity: Entity,
}

fn draw_chunks(
    mut debris: ResMut<Debris>,
    mut batches: Local<Vec<Batch>>,
    // Goes with the look of any scene.
    mut blank: Local<Option<Handle<Image>>>,
    look: Res<SceneLook>,
    simulation: Res<Simulation>,
    sky: Res<SkyImage>,
    mirrors: Res<Mirrors>,
    time: Res<Time>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
) {
    let chunks = &mut debris.0;
    if look.is_changed() {
        // Another scene. The entities went with the old one, and the numbers of its towers mean nothing here.
        chunks.clear();
        batches.clear();
    }
    // As for the dust.
    chunks.step(time.delta_secs().min(0.05), &simulation.0);

    // Which towers each batch shows now.
    let mut shown: Vec<Vec<u32>> = vec![Vec::new(); batches.len()];
    for tower in chunks.towers() {
        let Some(look) = look.look_of_chunks(tower) else {
            continue;
        };
        let known = batches.iter().position(|batch| batch.look.is_same(&look));
        let batch = known.unwrap_or_else(|| {
            let blank = blank.get_or_insert_with(|| images.add(blank_grid()));
            let material = PieceMaterial::of_chunks(
                look.clone(),
                blank.clone(),
                sky.0.clone(),
                sun_direction(),
                &mirrors,
            );
            let entity = commands.spawn((
                MeshMaterial3d(materials.add(material)),
                Transform::default(),
                SceneObject,
                // They are smaller than a pixel of the shadow map.
                NotShadowCaster,
                // The mesh changes shape all the time, so its bounds can't be trusted.
                NoFrustumCulling,
            ));
            batches.push(Batch {
                look,
                entity: entity.id(),
            });
            shown.push(Vec::new());
            batches.len() - 1
        });
        shown[batch].push(tower);
    }

    let mut shown = shown.into_iter();
    batches.retain(|batch| {
        let towers = shown.next().unwrap_or_default();
        if towers.is_empty() {
            commands.entity(batch.entity).despawn();
            return false;
        }
        let vertices = chunks.vertices(|tower| towers.contains(&tower));
        (commands.entity(batch.entity)).insert(Mesh3d(meshes.add(mesh_of(vertices))));
        true
    });
}

/// A mesh with everything that the graphics card has to know about chunks, but nothing to see.
pub fn sample() -> Mesh {
    mesh_of(Vertices {
        positions: vec![[0.0; 3]; 3],
        normals: vec![[0.0, 1.0, 0.0]; 3],
        patterns: vec![[0.0; 3]; 3],
        rotations: vec![[0.0, 0.0, 0.0, 1.0]; 3],
    })
}

/// The shader finds the pattern in both sets of texture coordinates, and the rotation in the colour.
fn mesh_of(vertices: Vertices) -> Mesh {
    let patterns = vertices.patterns;
    let first: Vec<_> = patterns.iter().map(|&[x, y, _]| [x, y]).collect();
    let second: Vec<_> = patterns.iter().map(|&[_, _, z]| [z, 0.0]).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vertices.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, first)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, second)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vertices.rotations)
}
