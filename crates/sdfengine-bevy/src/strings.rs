//! Draws strings and nets of them, such as spider webs. How they move, and what cuts them, is in the engine's `strings.rs`.

use crate::{
    ground::MatteMaterial,
    pieces::{self, SceneLook},
    simulation::{SceneObject, Simulation},
};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
};
use sdfengine_core::{strings::StringMesh, surface::Surface, timing};

pub struct StringsPlugin;

impl Plugin for StringsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw.after(pieces::draw_pieces));
    }
}

/// One net on the screen.
#[derive(Component)]
struct Drawn {
    id: u32,
    version: u32,
    /// Whether it hung still when its mesh was made, so that the mesh will do until something happens.
    is_still: bool,
}

/// Makes a new mesh for every net that moved or was cut.
fn draw(
    simulation: Res<Simulation>,
    look: Res<SceneLook>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<MatteMaterial>>,
    mut shown: Query<(Entity, &mut Drawn)>,
) {
    let _time = timing::span("picture: webs");
    let nets = &simulation.0.strings;
    let mut known: HashMap<u32, (Entity, Mut<Drawn>)> = HashMap::default();
    // Those of the last scene go by themselves, and a new scene uses the same ids again.
    if !look.is_changed() {
        for (entity, drawn) in &mut shown {
            if nets.iter().any(|net| net.id == drawn.id) {
                known.insert(drawn.id, (entity, drawn));
            } else {
                commands.entity(entity).try_despawn();
            }
        }
    }
    for net in nets {
        if let Some((entity, drawn)) = known.get_mut(&net.id) {
            if drawn.is_still && net.asleep && drawn.version == net.version {
                continue;
            }
            (drawn.version, drawn.is_still) = (net.version, net.asleep);
            let mesh = Mesh3d(meshes.add(mesh_of(net.mesh())));
            commands.entity(*entity).try_insert(mesh);
            continue;
        }
        let surface = look.strings.get(net.number as usize);
        // Images, metal and the like don't show on something this thin.
        let plain = Surface {
            color: surface.map_or(Vec3::splat(0.8), |s| s.color),
            roughness: surface.map_or(0.5, |s| s.roughness),
            ..default()
        };
        let Some(material) = MatteMaterial::of(&plain) else {
            continue;
        };
        commands.spawn((
            Mesh3d(meshes.add(mesh_of(net.mesh()))),
            MeshMaterial3d(materials.add(material)),
            Transform::default(),
            Drawn {
                id: net.id,
                version: net.version,
                is_still: net.asleep,
            },
            // The mesh changes shape all the time, so its bounds can't be trusted.
            NoFrustumCulling,
            SceneObject,
        ));
    }
}

fn mesh_of(mesh: StringMesh) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, mesh.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, mesh.normals)
    .with_inserted_indices(Indices::U32(mesh.indices))
}
