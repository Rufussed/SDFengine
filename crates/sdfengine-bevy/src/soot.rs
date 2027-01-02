//! Shows the soot of fireballs on what can't be carved. Where it is comes from the engine's `soot.rs`, and carvable
//! things show theirs as in `fires.rs`.

use crate::{
    pieces::{self},
    rehearsal,
    simulation::Simulation,
};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::visibility::NoFrustumCulling,
    light::NotShadowCaster,
    mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};
use sdfengine_core::{soot::Corner, timing};

const SHADER: &str = "embedded://sdfengine_bevy/soot.wesl";

pub struct SootPlugin;

impl Plugin for SootPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "soot.wesl");
        app.add_plugins(MaterialPlugin::<SootMaterial>::default())
            .add_systems(Startup, prepare)
            .add_systems(Update, draw.after(pieces::draw_pieces));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct SootMaterial {}

impl Material for SootMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// Before everything else that can be seen through, because it is part of the surface behind that.
    fn depth_bias(&self) -> f32 {
        -1e6
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // The one above is only meant for the order. This keeps it in front of its surface from far away.
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.bias.constant = 60;
            depth.bias.slope_scale = 1.0;
        }
        Ok(())
    }
}

/// All marks are one mesh.
#[derive(Component)]
struct Marks;

fn prepare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SootMaterial>>,
) {
    let material = materials.add(SootMaterial {});
    let nothing = Corner {
        position: Vec3::ZERO,
        normal: Vec3::Y,
        place: Vec3::ONE,
    };
    let mesh = meshes.add(mesh_of([nothing; 3].into_iter()));
    commands.spawn(rehearsal::of(mesh, material.clone()));
    commands.spawn((
        Marks,
        MeshMaterial3d(material),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
        NotShadowCaster,
    ));
}

fn draw(
    simulation: Res<Simulation>,
    marks: Single<(Entity, &mut Visibility), With<Marks>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shown: Local<u32>,
) {
    let _time = timing::span("picture: soot");
    let soot = &simulation.0.soot;
    if soot.version == *shown {
        return;
    }
    *shown = soot.version;
    let (entity, mut visibility) = marks.into_inner();
    if soot.version == 0 {
        // A new scene.
        *visibility = Visibility::Hidden;
        return;
    }
    *visibility = Visibility::Visible;
    let mesh = meshes.add(mesh_of(soot.corners()));
    commands.entity(entity).insert(Mesh3d(mesh));
}

fn mesh_of(corners: impl Iterator<Item = Corner>) -> Mesh {
    let (mut positions, mut normals, mut places) = (Vec::new(), Vec::new(), Vec::new());
    for corner in corners {
        positions.push(corner.position.to_array());
        normals.push(corner.normal.to_array());
        places.push(corner.place.extend(1.0).to_array());
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, places)
}
