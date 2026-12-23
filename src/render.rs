//! Draws pieces by raymarching their distance grid inside an ordinary box mesh, and the sky.

use crate::piece::{CELL, Piece};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
        TextureDimension, TextureFormat,
    },
    shader::{ShaderRef, load_shader_library},
};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

const SHADER: &str = "embedded://sdfengine/piece.wesl";
const SKY_SHADER: &str = "embedded://sdfengine/background.wesl";
/// Kloofendal 48d Partly Cloudy (Pure Sky) by Greg Zaal, from Poly Haven. Public domain (CC0).
const SKY_JPEG: &[u8] = include_bytes!("../assets/sky.jpg");

pub struct PieceRenderPlugin;

impl Plugin for PieceRenderPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "sky.wesl");
        embedded_asset!(app, "piece.wesl");
        embedded_asset!(app, "background.wesl");
        app.add_plugins((
            MaterialPlugin::<PieceMaterial>::default(),
            MaterialPlugin::<SkyMaterial>::default(),
        ));
    }
}

/// How many towers and fragments can show up in reflections, biggest first.
pub const MAX_MIRRORED: usize = 24;

/// A plain box, as seen in the mirrors of other pieces. Holes are left out.
#[derive(Clone, Copy, Default, ShaderType)]
pub struct MirroredBox {
    pub centre: Vec4,
    pub half_size: Vec4,
    pub rotation: Vec4,
    pub color: Vec4,
}

#[derive(Clone, Copy, ShaderType)]
pub struct PieceUniform {
    color: Vec4,
    half_size: Vec3,
    cell: f32,
    /// Position of the box's corner within its original tower.
    tower_corner: Vec3,
    mirrored_count: u32,
    /// Number of grid nodes along each axis.
    dims: Vec3,
    /// Direction from the scene towards the sun.
    sun: Vec3,
    mirrored: [MirroredBox; MAX_MIRRORED],
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct PieceMaterial {
    #[uniform(0)]
    uniform: PieceUniform,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    grid: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    sky: Handle<Image>,
}

impl PieceMaterial {
    pub fn new(
        piece: &Piece,
        grid: Handle<Image>,
        sky: Handle<Image>,
        color: Color,
        sun: Vec3,
    ) -> Self {
        Self {
            uniform: PieceUniform {
                color: color.to_linear().to_vec4(),
                half_size: piece.size() * 0.5,
                cell: CELL,
                tower_corner: piece.tower_corner,
                mirrored_count: 0,
                dims: piece.dims.as_vec3(),
                sun,
                mirrored: [default(); MAX_MIRRORED],
            },
            grid,
            sky,
        }
    }

    /// Sets what this piece's glass reflects, besides sky and ground.
    pub fn reflect(&mut self, boxes: &[MirroredBox]) {
        let count = boxes.len().min(MAX_MIRRORED);
        self.uniform.mirrored[..count].copy_from_slice(&boxes[..count]);
        self.uniform.mirrored_count = count as u32;
    }
}

impl Material for PieceMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// The shader discards pixels that look straight through a hole.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Mask(0.5)
    }

    fn enable_prepass() -> bool {
        // The camera has no prepass. Shadow maps are drawn either way.
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Draw the far side of the box, so each ray runs once and still works from inside it.
        descriptor.primitive.cull_mode = Some(bevy::render::render_resource::Face::Front);
        Ok(())
    }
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
pub fn sky_image() -> Image {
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

/// Packs a piece's grid into a 3D texture.
pub fn grid_image(piece: &Piece) -> Image {
    let data = piece
        .grid
        .iter()
        .flat_map(|&d| half::f16::from_f32(d).to_le_bytes())
        .collect();
    let mut image = Image::new(
        Extent3d {
            width: piece.dims.x,
            height: piece.dims.y,
            depth_or_array_layers: piece.dims.z,
        },
        TextureDimension::D3,
        data,
        TextureFormat::R16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}
