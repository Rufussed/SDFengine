//! Draws the layers of snow and sand of a scene. What makes prints in it is in the engine's `snow.rs`.

use crate::{
    pieces::{self},
    render::net_mesh,
    simulation::{SceneObject, Simulation},
};
use bevy::{
    asset::embedded_asset,
    light::NotShadowCaster,
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use sdfengine_core::{snow::PatchId, substance::Substance, timing};

const SHADER: &str = "embedded://sdfengine_bevy/snow.wesl";

pub struct SnowPlugin;

impl Plugin for SnowPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "snow.wesl");
        app.add_plugins(MaterialPlugin::<SnowMaterial>::default())
            .add_systems(Update, draw.after(pieces::draw_pieces));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct SnowMaterial {
    #[uniform(0)]
    uniform: SnowUniform,
}

/// As in `snow.wesl`.
#[derive(Clone, Copy, ShaderType)]
struct SnowUniform {
    color: Vec4,
    top: Vec4,
    sand: Vec4,
}

impl Material for SnowMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn enable_prepass() -> bool {
        // The camera has no prepass. Shadow maps are drawn either way.
        false
    }
}

/// One mesh of the snow.
#[derive(Component)]
struct Patch(PatchId);

/// Replaces the meshes of the tiles in which something changed.
fn draw(
    mut simulation: ResMut<Simulation>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SnowMaterial>>,
    known: Query<(Entity, &Patch, &MeshMaterial3d<SnowMaterial>)>,
) {
    let _time = timing::span("picture: snow");
    if simulation.0.snow.is_empty() {
        return;
    }
    let snow = &mut simulation.0.snow;
    let changes = snow.take_changes();
    if changes.is_empty() {
        return;
    }
    let shown: HashMap<PatchId, Entity> = known.iter().map(|(e, patch, _)| (patch.0, e)).collect();
    // All of a layer share one material.
    let mut looks: HashMap<usize, Handle<SnowMaterial>> = known
        .iter()
        .map(|(_, patch, look)| (patch.0.0, look.0.clone()))
        .collect();
    for (id, net) in changes {
        let is_flat = id.1.is_none();
        let mesh = Mesh3d(meshes.add(net_mesh(net)));
        if let Some(entity) = shown.get(&id) {
            commands.entity(*entity).insert(mesh);
            continue;
        }
        let look = looks.entry(id.0).or_insert_with(|| {
            let (color, top, depth) = snow.look(id.0);
            let uniform = SnowUniform {
                color: color.extend(depth),
                top,
                sand: Vec4::X * f32::from(snow.substance(id.0) == Substance::Sand),
            };
            materials.add(SnowMaterial { uniform })
        });
        let look = MeshMaterial3d(look.clone());
        let mut patch = commands.spawn((mesh, look, Transform::default(), Patch(id), SceneObject));
        if is_flat {
            // Nothing is below it that could be in its shadow.
            patch.insert(NotShadowCaster);
        }
    }
}
