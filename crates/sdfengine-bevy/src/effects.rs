//! Shows dust, spray and sparks. How they move is in `particles.rs`. The loose chunks are in `debris.rs`.

use crate::{
    attached::Attachments,
    debris::Debris,
    pieces::{self, SceneLook},
    rehearsal,
    simulation::Simulation,
    views::View,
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
    timing,
};

const SHADER: &str = "embedded://sdfengine_bevy/particle.wesl";

/// The area in square metres that each ember of burning leaves stands for.
const LEAF_AREA: f32 = 0.15;

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "particle.wesl");
        app.add_plugins(MaterialPlugin::<ParticleMaterial>::default())
            .init_resource::<Trails>()
            .add_systems(Startup, prepare_look)
            .add_systems(Update, update_cloud.after(pieces::draw_pieces));
    }
}

/// Bits of the tails of fireballs that are still to be made: where, the velocity of the ball and its radius.
#[derive(Resource, Default)]
pub struct Trails(pub Vec<(Vec3, Vec3, f32)>);

/// The single mesh that shows all particles to one camera, since they are turned towards it.
#[derive(Component)]
pub struct ParticleCloud(View);

#[derive(Resource)]
pub struct ParticleLook(Handle<ParticleMaterial>);

/// Draws both dust and sparks, told apart by their uv.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct ParticleMaterial {}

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
        // A spark can face either way, so both sides show.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ParticleMaterial>>,
) {
    let material = materials.add(ParticleMaterial {});
    let nothing = cloud_mesh(Vertices {
        positions: vec![[0.0; 3]; 3],
        normals: vec![[0.0, 1.0, 0.0]; 3],
        uvs: vec![[0.0; 2]; 3],
        colors: vec![[0.0; 4]; 3],
    });
    commands.spawn(rehearsal::of(meshes.add(nothing), material.clone()));
    commands.insert_resource(ParticleLook(material));
}

/// Turns what happened in the simulation into particles, then moves and draws them.
pub fn update_cloud(
    mut particles: Local<Particles>,
    mut debris: ResMut<Debris>,
    mut simulation: ResMut<Simulation>,
    look: Res<SceneLook>,
    attachments: Res<Attachments>,
    mut trails: ResMut<Trails>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    material: Res<ParticleLook>,
    mut clouds: Query<(Entity, &ParticleCloud, &mut Visibility)>,
    cameras: Query<(&Transform, &View), With<Camera3d>>,
    time: Res<Time>,
) {
    let _time = timing::span("picture: dust, sparks and smoke");
    for effect in std::mem::take(&mut simulation.0.effects) {
        // Nothing flies off an invisible tower.
        let hidden = (effect.tower()).is_some_and(|tower| look.glass_tint(tower).is_none());
        if !hidden {
            particles.burst(&effect);
            if let Some(makeup) = effect.tower().and_then(|tower| look.makeup(tower)) {
                debris.0.burst(&effect, makeup);
            }
        }
    }
    // Capped so that particles don't jump after a slow frame.
    let dt = time.delta_secs().min(0.05);
    particles.trickle(dt, &simulation.0, |tower| look.dust_color(tower));
    for (at, velocity, radius) in trails.0.drain(..) {
        particles.trail(at, velocity, radius);
    }
    let leaves = attachments.embers();
    particles.burn(dt, &simulation.0, &leaves, leaves.len() as f32 * LEAF_AREA);
    particles.step(dt, &simulation.0);

    for (entity, ParticleCloud(of), _) in &clouds {
        if !cameras.iter().any(|(_, view)| view == of) {
            commands.entity(entity).despawn();
        }
    }
    for (camera, view) in &cameras {
        let vertices = particles.vertices(camera.translation, Mat3::from_quat(camera.rotation));
        let cloud = clouds.iter_mut().find(|(_, cloud, _)| cloud.0 == *view);
        if vertices.positions.is_empty() {
            if let Some((.., mut visibility)) = cloud {
                visibility.set_if_neq(Visibility::Hidden);
            }
            continue;
        }
        let mesh = Mesh3d(meshes.add(cloud_mesh(vertices)));
        if let Some((entity, _, mut visibility)) = cloud {
            visibility.set_if_neq(Visibility::Visible);
            commands.entity(entity).insert(mesh);
        } else {
            commands.spawn((
                ParticleCloud(*view),
                view.alone(),
                mesh,
                MeshMaterial3d(material.0.clone()),
                Transform::default(),
                // The mesh changes shape all the time, so its bounds can't be trusted.
                NoFrustumCulling,
            ));
        }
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
