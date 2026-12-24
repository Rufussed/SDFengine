//! Draws pieces by raymarching their distance grid inside an ordinary box mesh.

use crate::{
    holes::{self, MAX_HOLES},
    piece::{CELL, Piece},
};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
        TextureDimension, TextureFormat,
    },
    shader::ShaderRef,
};

const SHADER: &str = "embedded://sdfengine/piece.wesl";

pub struct PieceRenderPlugin;

impl Plugin for PieceRenderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "piece.wesl");
        app.add_plugins(MaterialPlugin::<PieceMaterial>::default());
    }
}

/// How many towers and fragments can show up in reflections, biggest first.
pub const MAX_MIRRORED: usize = 24;

/// A plain box, as seen in the mirrors of other pieces. Holes are left out. The last part of the
/// colour is 1 for mirror glass and 0 for a plain colour.
#[derive(Clone, Copy, Default, ShaderType)]
pub struct MirroredBox {
    pub centre: Vec4,
    pub half_size: Vec4,
    pub rotation: Vec4,
    pub color: Vec4,
}

/// A hole from a rifle round, relative to the middle of the box.
#[derive(Clone, Copy, Default, ShaderType)]
pub struct NarrowHole {
    start: Vec4,
    dir: Vec4,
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
    hole_count: u32,
    /// Direction from the scene towards the sun.
    sun: Vec3,
    /// What every narrow hole looks like: its radius, its length, and the length of the cone at
    /// its end.
    hole_shape: Vec3,
    mirrored: [MirroredBox; MAX_MIRRORED],
    holes: [NarrowHole; MAX_HOLES],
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
        let mut narrow = [NarrowHole::default(); MAX_HOLES];
        for (slot, hole) in narrow.iter_mut().zip(piece.holes()) {
            *slot = NarrowHole {
                start: (hole.start - piece.box_centre()).extend(0.0),
                dir: hole.dir.extend(0.0),
            };
        }
        Self {
            uniform: PieceUniform {
                color: color.to_linear().to_vec4(),
                half_size: piece.size() * 0.5,
                cell: CELL,
                tower_corner: piece.tower_corner,
                mirrored_count: 0,
                dims: piece.dims.as_vec3(),
                hole_count: piece.holes().count() as u32,
                sun,
                hole_shape: Vec3::new(holes::RADIUS, holes::LENGTH, holes::CONE_LENGTH),
                mirrored: [default(); MAX_MIRRORED],
                holes: narrow,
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
