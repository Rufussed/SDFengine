//! Shows what is elastic, such as a cube of jelly. How that moves, and what cuts it, is in the engine's `elastic.rs`.

use crate::{
    pieces::{self, SceneLook},
    simulation::{SceneObject, Simulation},
    sky_image::SkyImage,
};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::visibility::NoFrustumCulling,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use sdfengine_core::{elastic::ElasticMesh, timing};

const SHADER: &str = "embedded://sdfengine_bevy/jelly.wesl";

pub struct JellyPlugin;

impl Plugin for JellyPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "jelly.wesl");
        app.add_plugins(MaterialPlugin::<JellyMaterial>::default())
            .add_systems(Update, draw.after(pieces::draw_pieces));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct JellyMaterial {
    #[texture(0)]
    #[sampler(1)]
    sky: Handle<Image>,
    /// Linear.
    #[uniform(2)]
    color: Vec4,
}

impl Material for JellyMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn enable_prepass() -> bool {
        // The camera has no prepass. Shadow maps are drawn either way.
        false
    }
}

/// One elastic thing on the screen.
#[derive(Component)]
struct Jelly {
    id: u32,
    version: u32,
    /// Whether it lay still when its mesh was made, so that the mesh will do until something happens.
    is_still: bool,
}

/// Makes a new mesh for everything elastic that moved or was cut.
fn draw(
    simulation: Res<Simulation>,
    look: Res<SceneLook>,
    sky: Res<SkyImage>,
    steps: Res<Time<Fixed>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<JellyMaterial>>,
    mut shown: Query<(Entity, &mut Jelly)>,
) {
    let _time = timing::span("picture: jelly");
    let elastics = &simulation.0.elastics;
    let mut known: HashMap<u32, (Entity, Mut<Jelly>)> = HashMap::default();
    // A new scene uses the same ids again, and with a new look all of them need another material.
    let is_new = look.is_changed();
    for (entity, jelly) in &mut shown {
        if !is_new && elastics.iter().any(|e| e.id == jelly.id) {
            known.insert(jelly.id, (entity, jelly));
        } else {
            commands.entity(entity).try_despawn();
        }
    }
    for elastic in elastics {
        if let Some((entity, jelly)) = known.get_mut(&elastic.id) {
            if jelly.is_still && elastic.asleep && jelly.version == elastic.version {
                continue;
            }
            (jelly.version, jelly.is_still) = (elastic.version, elastic.asleep);
            // The camera may follow a character between two steps, so its body has to be there too.
            let share = if elastic.has_bones() {
                steps.overstep_fraction()
            } else {
                1.0
            };
            let mesh = Mesh3d(meshes.add(mesh_of(elastic.mesh_between(share))));
            commands.entity(*entity).try_insert(mesh);
            continue;
        }
        let Some(tint) = look.glass_tint(elastic.tower) else {
            continue;
        };
        let material = JellyMaterial {
            sky: sky.0.clone(),
            color: tint.to_linear().to_vec4(),
        };
        commands.spawn((
            Mesh3d(meshes.add(mesh_of(elastic.mesh()))),
            MeshMaterial3d(materials.add(material)),
            Transform::default(),
            Jelly {
                id: elastic.id,
                version: elastic.version,
                is_still: elastic.asleep,
            },
            // The mesh changes shape all the time, so its bounds can't be trusted.
            NoFrustumCulling,
            SceneObject,
        ));
    }
}

/// The shader finds in the colour where each corner is in the shape at rest.
fn mesh_of(mesh: ElasticMesh) -> Mesh {
    let rest: Vec<_> = mesh.rest.iter().map(|&[x, y, z]| [x, y, z, 1.0]).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, mesh.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, mesh.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, rest)
    .with_inserted_indices(Indices::U32(mesh.indices))
}
