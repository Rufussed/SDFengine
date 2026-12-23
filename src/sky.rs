//! The sky photograph and the sunlight that matches it. Mirrors and shards reflect the same sky.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, GlobalAmbientLight},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
        TextureDimension, TextureFormat,
    },
    shader::{ShaderRef, load_shader_library},
};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// Average colour of the photograph along the horizon.
pub const HAZE: Color = Color::srgb(0.782, 0.799, 0.838);
/// The sun in the photograph is in this direction, once turned as in `sky.wesl`.
const SUN_POSITION: Vec3 = Vec3::new(60.0, 110.0, 80.0);
const SKY_SHADER: &str = "embedded://sdfengine/background.wesl";
/// Kloofendal 48d Partly Cloudy (Pure Sky) by Greg Zaal, from Poly Haven. Public domain (CC0).
const SKY_JPEG: &[u8] = include_bytes!("../assets/sky.jpg");

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "sky.wesl");
        embedded_asset!(app, "background.wesl");
        // Loaded right away, so that it's there for everything that reflects it.
        let sky = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(sky_image());
        app.add_plugins(MaterialPlugin::<SkyMaterial>::default())
            .insert_resource(SkyImage(sky))
            .insert_resource(ClearColor(HAZE))
            .insert_resource(DirectionalLightShadowMap { size: 2048 })
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.75, 0.85, 1.0),
                brightness: 0.45,
                ..default()
            })
            .add_systems(Startup, spawn_sun);
    }
}

#[derive(Resource)]
pub struct SkyImage(pub Handle<Image>);

pub fn sun_direction() -> Vec3 {
    SUN_POSITION.normalize()
}

fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.95, 0.85),
            illuminance: 3.2,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 1,
            minimum_distance: 1.0,
            maximum_distance: 600.0,
            ..default()
        }
        .build(),
        Transform::from_translation(SUN_POSITION).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// The background. Put it on a box around the camera.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct SkyMaterial {
    #[texture(0)]
    #[sampler(1)]
    pub sky: Handle<Image>,
}

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        SKY_SHADER.into()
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
        Ok(())
    }
}

/// Unpacks the sky photograph. Its colours stay packed on a log scale until the shader reads them.
fn sky_image() -> Image {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(SKY_JPEG), options);
    let data = decoder.decode().expect("the built-in sky is a valid JPEG");
    let (width, height) = decoder.dimensions().expect("the header has been read");
    let mut image = Image::new(
        Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}
