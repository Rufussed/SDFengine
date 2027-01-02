//! The sky and its light. A sun, a planet with rings and two moons are on their way around us all the time, over an
//! ocean with a curved horizon, and clouds drift by. `heavens.rs` knows where they are, `heavens.wesl` draws them, and `sky_map.rs` keeps
//! images of all that for mirrors and matte surfaces. This here moves the clock and steers the light.

use crate::{
    heavens::{DAY, Heavens, RIPPLES, smooth, to_screen},
    settings::Settings,
    sky_map::{self, CloudImage, HeavensBuffer, SkyMapPlugin},
};
use bevy::{
    asset::embedded_asset,
    light::{DirectionalLightShadowMap, EnvironmentMapLight, GlobalAmbientLight},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::{
        render_resource::{
            AsBindGroup, Buffer, RenderPipelineDescriptor, SpecializedMeshPipelineError,
        },
        renderer::RenderQueue,
    },
    shader::{ShaderRef, load_shader_library},
};
use sdfengine_bevy::pieces::SceneLook;
use sdfengine_bevy::simulation::Simulation;
use sdfengine_bevy::sky_image::SkyImage;

/// How wide each of the sun's shadow maps is. `sharpness.rs` halves it where that is too much.
pub const SHADOW_PIXELS: usize = 2048;
const SHADER: &str = "embedded://sdfengine/background.wesl";
/// Farther away than anything else, for sorting.
const BEHIND_ALL: f32 = -1e6;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "now.wesl");
        load_shader_library!(app, "heavens.wesl");
        load_shader_library!(app, "clouds.wesl");
        load_shader_library!(app, "cloud_image.wesl");
        load_shader_library!(app, "soft_clouds.wesl");
        embedded_asset!(app, "background.wesl");
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let shine = SkyShine {
            around: images.add(sky_map::cube_image()),
            nothing: images.add(black_cube()),
        };
        let sky = images.add(sky_map::unrolled_image());
        let clouds = images.add(sky_map::cloud_image());
        app.add_plugins((MaterialPlugin::<SkyMaterial>::default(), SkyMapPlugin))
            .insert_resource(SkyImage(sky))
            .insert_resource(CloudImage(clouds))
            .insert_resource(shine)
            .insert_resource(ClearColor(Color::BLACK))
            .insert_resource(DirectionalLightShadowMap {
                size: SHADOW_PIXELS,
            })
            .init_resource::<SkyClock>()
            .init_resource::<Ripples>()
            .add_systems(Update, (ripple, turn).chain())
            .add_systems(PostUpdate, shine_on.before(TransformSystems::Propagate));
    }
}

/// The sky and the ocean as a cube, for ordinary materials that are smooth enough to mirror them.
#[derive(Resource)]
pub struct SkyShine {
    pub around: Handle<Image>,
    /// A black one. The light that matte surfaces get from the sky is a `GlobalAmbientLight`.
    nothing: Handle<Image>,
}

impl SkyShine {
    /// Goes on the camera, in scenes where something is smooth enough. It costs a tenth of the frame rate.
    pub fn light(&self) -> EnvironmentMapLight {
        EnvironmentMapLight {
            diffuse_map: self.nothing.clone(),
            specular_map: self.around.clone(),
            // Undoes the camera's exposure, so that a mirror is as bright as what it shows.
            intensity: 1.2,
            ..default()
        }
    }
}

fn black_cube() -> Image {
    let mut image = sky_map::cube_image();
    let sizes = image.texture_descriptor.mip_level_count;
    let texels: u32 = (0..sizes).map(|size| (image.width() >> size).pow(2)).sum();
    image.data = Some(vec![0; (texels * 6 * 8) as usize]);
    image
}

/// The time in the sky, in seconds since 00:00 on the first day, as if a day took [`DAY`].
#[derive(Resource, Default)]
struct SkyClock {
    seconds: f32,
    /// `start` and `start_time` of the settings when it was set.
    start: (f32, f32),
    /// How far the planet and the moons are ahead of their usual places, in rounds. Random times have random phases.
    leads: [f32; 3],
    now: Heavens,
}

/// Any number from 0 to 1, another one each time the game is started.
fn chance() -> f32 {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::prelude::wasm_bindgen;
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_namespace = Math)]
            fn random() -> f64;
        }
        random() as f32
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::hash::{BuildHasher, RandomState};
        (RandomState::new().hash_one(0) >> 40) as f32 / (1 << 24) as f32
    }
}

/// Moves everything on. Each scene begins at some time by day, unless the player gives a time.
fn turn(
    mut clock: ResMut<SkyClock>,
    settings: Res<Settings>,
    look: Res<SceneLook>,
    time: Res<Time>,
    ripples: Res<Ripples>,
    buffer: Res<HeavensBuffer>,
    queue: Res<RenderQueue>,
) {
    let sky = &settings.sky;
    if look.is_changed() || clock.start != (sky.start, sky.start_time) {
        clock.start = (sky.start, sky.start_time);
        (clock.seconds, clock.leads) = if sky.start > 0.5 {
            (sky.start_time / 24.0 * DAY, [0.0; 3])
        } else {
            (Heavens::daytime(chance()), [chance(), chance(), chance()])
        };
        clock.now = Heavens::at(clock.seconds, clock.leads, sky);
    }
    let night = 1.0 - smooth(-0.15, -0.03, clock.now.sun.y);
    let hurry = 1.0 + (sky.night_speed - 1.0) * night;
    clock.seconds += time.delta_secs() * hurry * sky.speed * DAY / (sky.day * 60.0);
    clock.now = Heavens::at(clock.seconds + sky.ahead / 24.0 * DAY, clock.leads, sky);
    clock.now.ripples = ripples.0;
    clock.now.more.w = RIPPLES as f32;
    buffer.show(&clock.now, &queue);
}

/// What fell into the sea lately, as [`Heavens::ripples`] has it.
#[derive(Resource)]
struct Ripples([Vec4; RIPPLES]);

/// How many seconds ripples last. `heavens.wesl` has the same.
const RIPPLES_LAST: f32 = 7.0;

impl Default for Ripples {
    fn default() -> Self {
        Self([Vec4::new(0.0, 0.0, RIPPLES_LAST, 0.0); RIPPLES])
    }
}

impl Ripples {
    fn start(&mut self, at: Vec3, size: f32) {
        // Parts of one thing, such as the limbs of a ragdoll, make one splash.
        let same = self.0.iter_mut().find(|ripple| {
            let apart = Vec2::new(ripple.x, ripple.y).distance(at.xz());
            ripple.z < 0.5 && apart < (size + ripple.w).max(2.0)
        });
        if let Some(ripple) = same {
            ripple.w = ripple.w.max(size);
            return;
        }
        // In place of the oldest.
        let oldest = self.0.iter_mut().max_by(|a, b| a.z.total_cmp(&b.z));
        *oldest.expect("there are some") = Vec4::new(at.x, at.z, 0.0, size);
    }
}

/// Starts ripples where something fell into the sea, and lets the others grow.
fn ripple(mut ripples: ResMut<Ripples>, mut simulation: ResMut<Simulation>, time: Res<Time>) {
    for ripple in &mut ripples.0 {
        ripple.z = (ripple.z + time.delta_secs()).min(RIPPLES_LAST);
    }
    if !simulation.0.drowned.is_empty() {
        for (at, size) in std::mem::take(&mut simulation.0.drowned) {
            ripples.start(at, size);
        }
    }
}

/// Is on the sun of `lamps.rs` while that follows the sky, which is in scenes without a sun of their own.
#[derive(Component)]
pub struct SkySun;

/// Lights the scene as the sky is right now.
fn shine_on(
    clock: Res<SkyClock>,
    sun: Option<Single<(&mut DirectionalLight, &mut Transform), With<SkySun>>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut fogs: Query<(&mut DistanceFog, &Transform), Without<SkySun>>,
) {
    let now = &clock.now;
    if let Some(sun) = sun {
        let (mut light, mut place) = sun.into_inner();
        let beam = now.beam();
        // The alpha tells `light.wesl` that the colour counts.
        let color = beam.color;
        light.color = Color::linear_rgba(color.x, color.y, color.z, 0.0);
        light.illuminance = beam.strength;
        *place = Transform::default().looking_to(-beam.towards, Vec3::Y);
    }
    let around = now.around();
    ambient.color = Color::linear_rgb(around.x, around.y, around.z);
    // For the camera's exposure.
    ambient.brightness = 1.2;
    for (mut fog, camera) in &mut fogs {
        if !matches!(fog.falloff, FogFalloff::Linear { .. }) {
            continue;
        }
        // What is behind the middle of the picture, at the horizon.
        let ahead = camera.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
        let haze = to_screen(now.air(ahead));
        fog.color = Color::linear_rgb(haze.x, haze.y, haze.z);
    }
}

/// The background. Put it on a box around the camera.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct SkyMaterial {
    #[storage(0, read_only, buffer, visibility(fragment))]
    now: Buffer,
    #[texture(1)]
    #[sampler(2)]
    clouds: Handle<Image>,
}

impl SkyMaterial {
    pub fn new(buffer: &HeavensBuffer, clouds: &CloudImage) -> Self {
        Self {
            now: buffer.memory.clone(),
            clouds: clouds.0.clone(),
        }
    }
}

impl Material for SkyMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// It hides everything behind it, but this has it drawn after all that is solid, and only where that left room.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// Before glass and water.
    fn depth_bias(&self) -> f32 {
        BEHIND_ALL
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
        // The camera sees the box from inside.
        descriptor.primitive.cull_mode = None;
        let targets = descriptor.fragment.iter_mut().flat_map(|f| &mut f.targets);
        for target in targets.flatten() {
            target.blend = None;
        }
        Ok(())
    }
}
