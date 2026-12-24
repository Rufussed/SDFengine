//! Runs the water of a scene along with its physics, and shows it. How it flows is in `water.rs`.

use crate::{
    city::{self, SceneObject, Simulation},
    sky::{SkyImage, sun_direction},
    water::{RATE, Water},
    water_jets,
    water_surface::{self, Surface},
};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    light::NotShadowCaster,
    mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};

const SHADER: &str = "embedded://sdfengine/water.wesl";
/// Chunks whose mesh is rebuilt per frame, at most. The others wait for the next frame.
const MAX_REBUILDS: usize = 14;

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "water.wesl");
        app.add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .init_resource::<Flood>()
            .add_systems(Startup, prepare_look)
            .add_systems(FixedUpdate, flow.after(city::step))
            .add_systems(Update, draw.after(city::draw_pieces));
    }
}

/// The water in the current scene, if it has any.
#[derive(Resource, Default)]
pub struct Flood {
    pub water: Option<Water>,
    /// The entity that shows each chunk. They are removed with the rest of the scene.
    drawn: HashMap<usize, Entity>,
    /// The entity that shows the water in the air.
    jets: Option<Entity>,
    /// Time that passed since the water last moved, in seconds.
    waited: f32,
    /// Where something was cut in that time.
    changed: Vec<(Vec3, Vec3)>,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct WaterMaterial {
    #[texture(0)]
    #[sampler(1)]
    sky: Handle<Image>,
    /// Direction towards the sun.
    #[uniform(2)]
    sun: Vec4,
}

impl Material for WaterMaterial {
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
        // Water hides the water behind it. Without this, every layer of a waterfall would show.
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_write_enabled = Some(true);
        }
        Ok(())
    }
}

#[derive(Resource)]
struct WaterLook(Handle<WaterMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut materials: ResMut<Assets<WaterMaterial>>,
    sky: Res<SkyImage>,
) {
    commands.insert_resource(WaterLook(materials.add(WaterMaterial {
        sky: sky.0.clone(),
        sun: sun_direction().extend(0.0),
    })));
}

/// Moves the water, less often than the physics runs.
fn flow(mut flood: ResMut<Flood>, mut simulation: ResMut<Simulation>, time: Res<Time>) {
    let changed = std::mem::take(&mut simulation.0.changed);
    let flood = &mut *flood;
    let Some(water) = &mut flood.water else {
        return;
    };
    flood.changed.extend(changed);
    flood.waited += time.delta_secs();
    // The small allowance keeps rounding from adding a step now and then.
    if flood.waited < 1.0 / RATE - 1e-3 {
        return;
    }
    flood.waited = 0.0;
    let spray = water.step(&simulation.0, &std::mem::take(&mut flood.changed));
    simulation.0.effects.extend(spray);
}

/// Rebuilds the meshes of the chunks in which water moved.
fn draw(
    mut flood: ResMut<Flood>,
    look: Res<WaterLook>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let flood = &mut *flood;
    let Some(water) = &mut flood.water else {
        return;
    };
    // The first time, everything has to be there at once.
    let limit = if flood.drawn.is_empty() {
        usize::MAX
    } else {
        MAX_REBUILDS
    };
    for chunk in water.take_dirty(limit) {
        let surface = water_surface::build(water, chunk);
        if surface.positions.is_empty() {
            if let Some(entity) = flood.drawn.remove(&chunk) {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let entity = *flood
            .drawn
            .entry(chunk)
            .or_insert_with(|| show(&mut commands, &look));
        commands
            .entity(entity)
            .insert(Mesh3d(meshes.add(to_mesh(surface))));
    }

    // Drops move every frame. The physics runs more often than the water, so this is smooth.
    if !water.drops.is_empty() {
        let surface = water_jets::build(&water.drops, flood.waited);
        let entity = *flood.jets.get_or_insert_with(|| show(&mut commands, &look));
        commands
            .entity(entity)
            .insert(Mesh3d(meshes.add(to_mesh(surface))));
    } else if let Some(entity) = flood.jets.take() {
        commands.entity(entity).despawn();
    }
}

/// Adds something that looks like water. It still needs a mesh.
fn show(commands: &mut Commands, look: &WaterLook) -> Entity {
    commands
        .spawn((
            MeshMaterial3d(look.0.clone()),
            Transform::default(),
            NotShadowCaster,
            SceneObject,
        ))
        .id()
}

fn to_mesh(surface: Surface) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, surface.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, surface.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, surface.uvs)
}
