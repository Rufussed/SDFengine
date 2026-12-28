//! Draws pieces by raymarching their distance grid inside an ordinary box mesh.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, Face, RenderPipelineDescriptor, ShaderType,
        SpecializedMeshPipelineError, TextureDimension, TextureFormat,
    },
    shader::{ShaderRef, load_shader_library},
};
use sdfengine_core::piece::Piece;

const SHADER: &str = "embedded://sdfengine/piece.wesl";

pub struct PieceRenderPlugin;

impl Plugin for PieceRenderPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "noise.wesl");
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

#[derive(Clone, Copy, ShaderType)]
pub struct PieceUniform {
    /// As for [`MirroredBox`], except that the plain colour is that of concrete. With 0.25 as the last
    /// part it really is plain.
    color: Vec4,
    half_size: Vec3,
    cell: f32,
    /// Position of the box's corner within its original tower.
    tower_corner: Vec3,
    mirrored_count: u32,
    /// Number of grid nodes along each axis.
    dims: Vec3,
    /// See [`PieceMaterial::new`].
    tube: Vec3,
    /// Direction from the scene towards the sun.
    sun: Vec3,
    mirrored: [MirroredBox; MAX_MIRRORED],
}

/// Picks the variant of the shader.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PieceKey {
    plain: bool,
}

impl From<&PieceMaterial> for PieceKey {
    fn from(material: &PieceMaterial) -> Self {
        Self {
            plain: material.plain,
        }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(PieceKey)]
pub struct PieceMaterial {
    #[uniform(0)]
    uniform: PieceUniform,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    grid: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    sky: Handle<Image>,
    /// Whether it can be drawn as an ordinary box, which is a lot faster. True if it is undamaged,
    /// and any openings it was built with are filled by other pieces.
    plain: bool,
}

impl PieceMaterial {
    /// `tube` is for round towers, and zero for others: the outer radius, the radius of the space
    /// inside, and the height at which that space starts. For stone blocks, it is the size they were cut to.
    pub fn new(
        piece: &Piece,
        grid: Handle<Image>,
        sky: Handle<Image>,
        color: Color,
        sun: Vec3,
        tube: Vec3,
        plain: bool,
    ) -> Self {
        Self {
            uniform: PieceUniform {
                color: color.to_linear().to_vec4(),
                half_size: piece.size() * 0.5,
                cell: piece.cell,
                tower_corner: piece.tower_corner,
                mirrored_count: 0,
                dims: piece.dims.as_vec3(),
                tube,
                sun,
                mirrored: [default(); MAX_MIRRORED],
            },
            grid,
            sky,
            plain,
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
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.plain {
            if let Some(fragment) = &mut descriptor.fragment {
                fragment.shader_defs.push("PLAIN".into());
            }
            descriptor.primitive.cull_mode = Some(Face::Back);
            return Ok(());
        }
        // Draw the far side of the box, so each ray runs once and still works from inside it.
        descriptor.primitive.cull_mode = Some(Face::Front);
        Ok(())
    }
}

/// Packs a piece's grid into a 3D texture.
pub fn grid_image(piece: &Piece) -> Image {
    if piece.is_whole() {
        // The shader measures in fractions of the texture, so one node does for all.
        return image_of(UVec3::ONE, &piece.grid[..1]);
    }
    image_of(piece.dims, &piece.grid)
}

fn image_of(dims: UVec3, grid: &[f32]) -> Image {
    let data = grid
        .iter()
        .flat_map(|&d| half::f16::from_f32(d).to_le_bytes())
        .collect();
    let mut image = Image::new(
        Extent3d {
            width: dims.x,
            height: dims.y,
            depth_or_array_layers: dims.z,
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
