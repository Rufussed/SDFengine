//! Shows the blood of ragdolls that are cut. Where it comes from and how it flows is in `blood.rs` of the characters.

use crate::settings::Settings;
use bevy::{
    asset::embedded_asset, light::NotShadowCaster, platform::collections::HashMap, prelude::*,
    render::render_resource::AsBindGroup, shader::ShaderRef,
};
use sdfengine_bevy::{
    pieces::{self},
    simulation::{SceneObject, Simulation},
    sky_image::SkyImage,
    water_view::to_mesh,
};
use sdfengine_characters::blood::{BlockId, Blood};
use sdfengine_core::timing;

const SHADER: &str = "embedded://sdfengine/blood.wesl";

pub struct BloodPlugin;

impl Plugin for BloodPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "blood.wesl");
        app.add_plugins(MaterialPlugin::<BloodMaterial>::default())
            .init_resource::<Spilt>()
            .add_systems(Startup, prepare_look)
            .add_systems(Update, draw.after(pieces::draw_pieces));
    }
}

/// The blood in the current scene.
#[derive(Resource, Default)]
pub struct Spilt {
    blood: Blood,
    /// The entity that shows each block. They are removed with the rest of the scene.
    drawn: HashMap<BlockId, Entity>,
}

impl Spilt {
    /// How much blood there is, in litres.
    pub fn litres(&self) -> f32 {
        self.blood.litres()
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct BloodMaterial {
    #[texture(0)]
    #[sampler(1)]
    sky: Handle<Image>,
}

impl Material for BloodMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Resource)]
struct BloodLook(Handle<BloodMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut materials: ResMut<Assets<BloodMaterial>>,
    sky: Res<SkyImage>,
) {
    commands.insert_resource(BloodLook(
        materials.add(BloodMaterial { sky: sky.0.clone() }),
    ));
}

pub fn flow(
    mut spilt: ResMut<Spilt>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    let _time = timing::span("blood");
    spilt.blood.rule = settings.blood;
    spilt.blood.step(&mut simulation.0, time.delta_secs());
}

/// Rebuilds the meshes of the blocks in which something moved.
fn draw(
    mut spilt: ResMut<Spilt>,
    look: Res<BloodLook>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let _time = timing::span("picture: blood");
    let Spilt { blood, drawn } = &mut *spilt;
    for (block, surface) in blood.take_changes() {
        if surface.positions.is_empty() {
            if let Some(entity) = drawn.remove(&block) {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let entity = drawn.entry(block).or_insert_with(|| {
            let look = MeshMaterial3d(look.0.clone());
            let parts = (look, Transform::default(), NotShadowCaster, SceneObject);
            commands.spawn(parts).id()
        });
        let mesh = Mesh3d(meshes.add(to_mesh(surface)));
        commands.entity(*entity).insert(mesh);
    }
}
