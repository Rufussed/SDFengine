//! Keeps two images of the sky up to date, which mirrors, water and matte surfaces take their light from.
//!
//! The sky changes slowly, so each frame draws only a part of them: a band of the big one, and one side of the
//! small cube for Bevy's own materials.

use crate::{heavens::Heavens, sky::SkyShine};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset, load_embedded_asset},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{sampler, storage_buffer_read_only, texture_2d, uniform_buffer},
            encase::{StorageBuffer, UniformBuffer},
            *,
        },
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
};

/// The size of the big image. The rows below the sky hold the soft light on matte surfaces. `sky.wesl` has the same.
const WIDTH: u32 = 1536;
const SKY_ROWS: u32 = 768;
const ROWS: u32 = SKY_ROWS + 16;
/// Each frame draws this share of it.
const BANDS: u32 = 16;
/// How wide each side of the cube is, and in how many sizes there is one.
const CUBE: u32 = 64;
const SIZES: u32 = CUBE.ilog2() + 1;
/// Light can be far brighter than white.
const FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// Which way the middle of each side of a cube is, and which way its picture goes across and down.
const SIDES: [[Vec3; 3]; 6] = [
    [Vec3::X, Vec3::NEG_Z, Vec3::NEG_Y],
    [Vec3::NEG_X, Vec3::Z, Vec3::NEG_Y],
    [Vec3::Y, Vec3::X, Vec3::Z],
    [Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z],
    [Vec3::Z, Vec3::X, Vec3::NEG_Y],
    [Vec3::NEG_Z, Vec3::NEG_X, Vec3::NEG_Y],
];

pub struct SkyMapPlugin;

impl Plugin for SkyMapPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "sky_map.wesl");
        app.add_systems(PreStartup, prepare_buffer);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .add_systems(RenderStartup, prepare_pipelines)
                .add_systems(ExtractSchedule, take_images)
                .add_systems(
                    Render,
                    draw.in_set(RenderSystems::Render)
                        .before(bevy::render::renderer::render_system),
                );
        }
    }
}

/// The big image. Everything that shows a sharp picture of the sky looks it up there.
#[derive(Resource, Clone)]
pub struct SkyImage(pub Handle<Image>);

/// [`Heavens`] in memory of the graphics card, for the background and the images.
#[derive(Resource, Clone)]
pub struct HeavensBuffer(pub Buffer);

impl HeavensBuffer {
    pub fn show(&self, now: &Heavens, queue: &RenderQueue) {
        queue.write_buffer(&self.0, 0, &bytes_of(now));
    }
}

fn bytes_of(now: &Heavens) -> Vec<u8> {
    let mut bytes = StorageBuffer::new(Vec::new());
    bytes.write(now).expect("a vector has room for it");
    bytes.into_inner()
}

fn prepare_buffer(mut commands: Commands, device: Res<RenderDevice>) {
    let buffer = device.create_buffer_with_data(&BufferInitDescriptor {
        label: Some("heavens"),
        contents: &bytes_of(&Heavens::at(0.0)),
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
    });
    commands.insert_resource(HeavensBuffer(buffer));
}

pub fn unrolled_image() -> Image {
    let mut image = blank(WIDTH, ROWS, 1, 1);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

pub fn cube_image() -> Image {
    let mut image = blank(CUBE, CUBE, 6, SIZES);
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

/// An image that the graphics card can draw on. It is black at first.
pub fn blank(width: u32, height: u32, layers: u32, sizes: u32) -> Image {
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: layers,
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        FORMAT,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = sizes;
    image.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
    image
}

/// What the shader reads for one side of the cube, in one size.
#[derive(ShaderType)]
struct Side {
    /// The last part is how blurred it is.
    ahead: Vec4,
    /// The last part is its width in pixels.
    across: Vec4,
    down: Vec4,
}

#[derive(Resource)]
struct SkyPipelines {
    unrolled_layout: BindGroupLayoutDescriptor,
    unrolled: CachedRenderPipelineId,
    cube_layout: BindGroupLayoutDescriptor,
    cube: CachedRenderPipelineId,
}

fn prepare_pipelines(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let shader: Handle<Shader> = load_embedded_asset!(assets.as_ref(), "sky_map.wesl");
    let unrolled_layout = BindGroupLayoutDescriptor::new(
        "unrolled sky",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            ((0, storage_buffer_read_only::<Heavens>(false)),),
        ),
    );
    let cube_layout = BindGroupLayoutDescriptor::new(
        "side of the sky",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (1, uniform_buffer::<Side>(false)),
                (2, texture_2d(TextureSampleType::Float { filterable: true })),
                (3, sampler(SamplerBindingType::Filtering)),
            ),
        ),
    );
    let pipeline =
        |label: &'static str, entry: &'static str, layout: &BindGroupLayoutDescriptor| {
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some(label.into()),
                layout: vec![layout.clone()],
                vertex: VertexState {
                    shader: shader.clone(),
                    entry_point: Some("vertex".into()),
                    ..default()
                },
                fragment: Some(FragmentState {
                    shader: shader.clone(),
                    entry_point: Some(entry.into()),
                    targets: vec![Some(ColorTargetState {
                        format: FORMAT,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    ..default()
                }),
                ..default()
            })
        };
    commands.insert_resource(SkyPipelines {
        unrolled: pipeline("unrolled sky", "unrolled", &unrolled_layout),
        cube: pipeline("side of the sky", "cube_side", &cube_layout),
        unrolled_layout,
        cube_layout,
    });
}

/// Where the images are, as the render world knows them.
#[derive(Resource)]
struct Images {
    unrolled: AssetId<Image>,
    cube: AssetId<Image>,
}

fn take_images(
    mut commands: Commands,
    images: Extract<Option<Res<SkyImage>>>,
    shine: Extract<Option<Res<SkyShine>>>,
    buffer: Extract<Option<Res<HeavensBuffer>>>,
    known: Option<Res<HeavensBuffer>>,
) {
    if let (None, Some(images), Some(shine), Some(buffer)) = (known, &*images, &*shine, &*buffer) {
        commands.insert_resource(Images {
            unrolled: images.0.id(),
            cube: shine.around.id(),
        });
        commands.insert_resource((*buffer).clone());
    }
}

/// What is made once and used for every drawing after that.
struct Prepared {
    unrolled_view: TextureView,
    unrolled_group: BindGroup,
    sides: Vec<(TextureView, BindGroup)>,
}

/// Draws the next part of both.
#[expect(clippy::too_many_arguments, reason = "they are all needed for drawing")]
fn draw(
    pipelines: Res<SkyPipelines>,
    cache: Res<PipelineCache>,
    images: Option<Res<Images>>,
    buffer: Option<Res<HeavensBuffer>>,
    textures: Res<RenderAssets<GpuImage>>,
    (device, queue): (Res<RenderDevice>, Res<RenderQueue>),
    mut prepared: Local<Option<Prepared>>,
    mut turn: Local<u32>,
) {
    let (Some(images), Some(buffer)) = (images, buffer) else {
        return;
    };
    let (Some(unrolled), Some(cube)) = (textures.get(images.unrolled), textures.get(images.cube))
    else {
        return;
    };
    let (Some(unrolled_pipeline), Some(cube_pipeline)) = (
        cache.get_render_pipeline(pipelines.unrolled),
        cache.get_render_pipeline(pipelines.cube),
    ) else {
        return;
    };
    let prepared = prepared
        .get_or_insert_with(|| prepare(&pipelines, &cache, &device, &buffer, unrolled, cube));
    let mut encoder =
        device.create_command_encoder(&CommandEncoderDescriptor { label: Some("sky") });

    // Everything at once the first time.
    let is_first = *turn == 0;
    let bands = if is_first {
        0..BANDS
    } else {
        *turn % BANDS..*turn % BANDS + 1
    };
    let height = ROWS / BANDS;
    let rows = [bands.start * height, (bands.end - bands.start) * height];
    let (view, group) = (&prepared.unrolled_view, &prepared.unrolled_group);
    draw_on(&mut encoder, view, unrolled_pipeline, group, Some(rows));

    let count = prepared.sides.len();
    let side = *turn as usize % count;
    let sides = if is_first { 0..count } else { side..side + 1 };
    for (view, group) in &prepared.sides[sides] {
        draw_on(&mut encoder, view, cube_pipeline, group, None);
    }
    queue.submit([encoder.finish()]);
    *turn = turn.wrapping_add(1).max(1);
}

/// Fills an image, or only this many of its rows from the first number on.
fn draw_on(
    encoder: &mut CommandEncoder,
    view: &TextureView,
    pipeline: &RenderPipeline,
    group: &BindGroup,
    rows: Option<[u32; 2]>,
) {
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("sky"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Load,
                store: StoreOp::Store,
            },
        })],
        ..default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &**group, &[]);
    if let Some([first, count]) = rows {
        pass.set_scissor_rect(0, first, WIDTH, count);
    }
    pass.draw(0..3, 0..1);
}

fn prepare(
    pipelines: &SkyPipelines,
    cache: &PipelineCache,
    device: &RenderDevice,
    buffer: &HeavensBuffer,
    unrolled: &GpuImage,
    cube: &GpuImage,
) -> Prepared {
    let unrolled_group = device.create_bind_group(
        "unrolled sky",
        &cache.get_bind_group_layout(&pipelines.unrolled_layout),
        &BindGroupEntries::with_indices(((0, buffer.0.as_entire_binding()),)),
    );
    let layout = cache.get_bind_group_layout(&pipelines.cube_layout);
    let sizes = (0..SIZES).flat_map(|size| (0..6).map(move |n| (size, n)));
    let sides = sizes.map(|(size, n)| {
        let [ahead, across, down] = SIDES[n as usize];
        // Bevy looks for a surface of this roughness in this size, and rougher ones mirror a wider part of the sky.
        let rough = size as f32 / (SIZES - 1) as f32;
        let side = Side {
            ahead: ahead.extend(0.012 + 0.9 * rough * rough),
            across: across.extend((CUBE >> size) as f32),
            down: down.extend(0.0),
        };
        let mut bytes = UniformBuffer::new(Vec::new());
        bytes.write(&side).expect("a vector has room for it");
        let side = device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("side of the sky"),
            contents: &bytes.into_inner(),
            usage: BufferUsages::UNIFORM,
        });
        let view = cube.texture.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2),
            base_mip_level: size,
            mip_level_count: Some(1),
            base_array_layer: n,
            array_layer_count: Some(1),
            ..default()
        });
        let group = device.create_bind_group(
            "side of the sky",
            &layout,
            &BindGroupEntries::with_indices((
                (1, side.as_entire_binding()),
                (2, &unrolled.texture_view),
                (3, &unrolled.sampler),
            )),
        );
        (view, group)
    });
    Prepared {
        unrolled_view: unrolled.texture.create_view(&default()),
        unrolled_group,
        sides: sides.collect(),
    }
}
