//! The sky photograph and the sunlight that matches it. Mirrors and water reflect the same sky.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    light::{
        CascadeShadowConfigBuilder, DirectionalLightShadowMap, EnvironmentMapLight,
        GlobalAmbientLight,
    },
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
        TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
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
/// How wide each of the sun's shadow maps is. `sharpness.rs` halves it where that is too much.
pub const SHADOW_PIXELS: usize = 2048;
const SKY_SHADER: &str = "embedded://sdfengine/background.wesl";
/// Kloofendal 48d Partly Cloudy (Pure Sky) by Greg Zaal, from Poly Haven. Public domain (CC0).
const SKY_JPEG: &[u8] = include_bytes!("../assets/sky.jpg");

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "sky.wesl");
        load_shader_library!(app, "haze.wesl");
        embedded_asset!(app, "background.wesl");
        // Loaded right away, so that it's there for everything that reflects it.
        let photo = sky_image();
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let shine = SkyShine {
            around: images.add(mirrored_sky(&photo)),
            nothing: images.add(cube_image(1, vec![Vec3::ZERO; 6], 1)),
        };
        let sky = images.add(photo);
        app.add_plugins(MaterialPlugin::<SkyMaterial>::default())
            .insert_resource(SkyImage(sky))
            .insert_resource(shine)
            .insert_resource(ClearColor(HAZE))
            .insert_resource(DirectionalLightShadowMap {
                size: SHADOW_PIXELS,
            })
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

/// The sky and the ground as a cube, for ordinary materials that are smooth enough to mirror them.
#[derive(Resource)]
pub struct SkyShine {
    around: Handle<Image>,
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
        // Four shadow maps, each for a stretch of about four times the distance of the one before. Close to
        // the camera, one of their pixels is under 2 cm wide, so that even thin arms have a shadow. A single
        // map for everything has pixels of 70 cm.
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            minimum_distance: 0.1,
            first_cascade_far_bound: 15.0,
            maximum_distance: 600.0,
            // Where two of them overlap, both are read, which takes time.
            overlap_proportion: 0.1,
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

/// How many pixels wide each side of the cube in [`SkyShine`] is.
const SHINE_SIDE: usize = 64;

/// What a mirror would show in every direction. The smaller versions are for rougher surfaces.
fn mirrored_sky(photo: &Image) -> Image {
    // Which way the middle of each side is, and which way its picture goes across and down.
    const SIDES: [[Vec3; 3]; 6] = [
        [Vec3::X, Vec3::NEG_Z, Vec3::NEG_Y],
        [Vec3::NEG_X, Vec3::Z, Vec3::NEG_Y],
        [Vec3::Y, Vec3::X, Vec3::Z],
        [Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z],
        [Vec3::Z, Vec3::X, Vec3::NEG_Y],
        [Vec3::NEG_Z, Vec3::NEG_X, Vec3::NEG_Y],
    ];
    let place = |n: usize| (n as f32 + 0.5) / SHINE_SIDE as f32 * 2.0 - 1.0;
    let mut data = Vec::new();
    let mut levels = 0;
    for [ahead, across, down] in SIDES {
        let pixels = (0..SHINE_SIDE).flat_map(|y| (0..SHINE_SIDE).map(move |x| (x, y)));
        let mut picture: Vec<Vec3> = pixels
            .map(|(x, y)| {
                let towards = (ahead + across * place(x) + down * place(y)).normalize();
                // Cubes are seen from inside, which turns front and back around.
                seen(photo, towards * Vec3::new(1.0, 1.0, -1.0))
            })
            .collect();
        let mut side = SHINE_SIDE;
        levels = 1;
        data.append(&mut picture.clone());
        while side > 1 {
            side /= 2;
            levels += 1;
            let pixels = (0..side * side).map(|n| {
                let first = n / side * 4 * side + n % side * 2;
                let below = first + side * 2;
                (picture[first] + picture[first + 1] + picture[below] + picture[below + 1]) / 4.0
            });
            picture = pixels.collect();
            data.append(&mut picture.clone());
        }
    }
    cube_image(SHINE_SIDE as u32, data, levels)
}

/// The colour on the screen of the sky or the ground in a direction. The same sums as in `sky.wesl`.
fn seen(photo: &Image, towards: Vec3) -> Vec3 {
    const PACKED: (f32, f32) = (32.0, 4.0);
    let to_screen = |light: Vec3| Vec3::ONE - (-light).exp();
    if towards.y < 0.0 {
        return to_screen(Vec3::new(0.170, 0.212, 0.128));
    }
    let size = photo.texture_descriptor.size;
    let around = towards.x.atan2(-towards.z) / std::f32::consts::TAU + 0.1975;
    let up = towards.y.min(1.0).asin() / std::f32::consts::FRAC_PI_2;
    let x = (around.rem_euclid(1.0) * size.width as f32) as u32 % size.width;
    let y = (((1.0 - up) * size.height as f32) as u32).min(size.height - 1);
    let first = ((y * size.width + x) * 4) as usize;
    let data = photo.data.as_ref().expect("it was just unpacked");
    let stored = Vec3::from_slice(&[0, 1, 2].map(|n| data[first + n] as f32 / 255.0));
    let light = ((stored * (1.0 + PACKED.0 * PACKED.1).ln()).exp() - 1.0) / PACKED.1 * 2.0;
    let haze = Vec3::new(0.84, 0.90, 1.09);
    let above = (towards.y / 0.08).min(1.0);
    to_screen(haze.lerp(light, above * above * (3.0 - 2.0 * above)))
}

/// Six square pictures, each followed by its smaller versions.
fn cube_image(side: u32, pixels: Vec<Vec3>, levels: u32) -> Image {
    let halves = pixels.iter().flat_map(|p| p.extend(1.0).to_array());
    let mut image = Image::new_uninit(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(
        halves
            .flat_map(|part| half::f16::from_f32(part).to_le_bytes())
            .collect(),
    );
    image.texture_descriptor.mip_level_count = levels;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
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
