//! Shows the glass shards and dust. How they move is in `particles.rs`.

use crate::{
    camera::Pov,
    city::{self, SceneLook, Simulation},
    sky::{SkyImage, sun_direction},
};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::visibility::NoFrustumCulling,
    mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};
use sdfengine_core::{
    particles::{Particles, Vertices},
    patch_gun, scoops,
};

const SHADER: &str = "embedded://sdfengine/particle.wesl";

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "particle.wesl");
        app.add_plugins(MaterialPlugin::<ParticleMaterial>::default())
            .add_systems(Startup, spawn_cloud)
            .add_systems(Update, update_cloud.after(city::draw_pieces));
    }
}

/// The single mesh that shows all particles.
#[derive(Component)]
struct ParticleCloud;

/// Draws both shards and dust, told apart by their uv.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct ParticleMaterial {
    #[texture(0)]
    #[sampler(1)]
    sky: Handle<Image>,
    /// Direction towards the sun.
    #[uniform(2)]
    sun: Vec4,
}

impl Material for ParticleMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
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
        // Shards tumble, so both sides show.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

fn spawn_cloud(
    mut commands: Commands,
    mut materials: ResMut<Assets<ParticleMaterial>>,
    sky: Res<SkyImage>,
) {
    commands.spawn((
        ParticleCloud,
        MeshMaterial3d(materials.add(ParticleMaterial {
            sky: sky.0.clone(),
            sun: sun_direction().extend(0.0),
        })),
        Transform::default(),
        Visibility::Hidden,
        // The mesh changes shape all the time, so its bounds can't be trusted.
        NoFrustumCulling,
    ));
}

/// Turns what happened in the simulation into particles, then moves and draws them.
fn update_cloud(
    mut particles: Local<Particles>,
    mut simulation: ResMut<Simulation>,
    look: Res<SceneLook>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    cloud: Single<(Entity, &mut Visibility), With<ParticleCloud>>,
    camera: Single<&Transform, With<Pov>>,
    time: Res<Time>,
) {
    for effect in std::mem::take(&mut simulation.0.effects) {
        let glass = match effect.tower() {
            Some(tower) => look.glass_tint(tower),
            None => Some(Color::WHITE),
        };
        // Nothing flies off an invisible tower.
        let Some(glass) = glass else { continue };
        // Scoops and patches are stone as well, only white.
        let is_white = |tower| tower == scoops::TOWER || patch_gun::is_patch(tower);
        let concrete = glass.alpha() < 0.1 || effect.tower().is_some_and(is_white);
        particles.burst(&effect, (!concrete).then(|| glass.to_linear().to_vec3()));
    }
    // Capped so that particles don't jump after a slow frame.
    let dt = time.delta_secs().min(0.05);
    particles.trickle(dt, &simulation.0, |tower| look.dust_color(tower));
    particles.step(dt, &simulation.0);

    let (entity, mut visibility) = cloud.into_inner();
    let vertices = particles.vertices(camera.translation, Mat3::from_quat(camera.rotation));
    if vertices.positions.is_empty() {
        visibility.set_if_neq(Visibility::Hidden);
    } else {
        visibility.set_if_neq(Visibility::Visible);
        commands
            .entity(entity)
            .insert(Mesh3d(meshes.add(cloud_mesh(vertices))));
    }
}

fn cloud_mesh(vertices: Vertices) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vertices.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vertices.uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vertices.colors)
}
