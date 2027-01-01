//! Draws pieces by raymarching their distance grid inside an ordinary box mesh.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Buffer, BufferDescriptor, BufferUsages, Extent3d, Face,
        RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension,
        TextureFormat, TextureUsages, encase::StorageBuffer,
    },
    render::renderer::{RenderDevice, RenderQueue},
    shader::{ShaderRef, load_shader_library},
};
use sdfengine_core::{
    foliage::Foliage,
    nets::Net,
    piece::{CELL, Piece, Skin},
    solid::Slab,
    surface_style::{SurfaceStyle, SurfaceStyles},
};

use crate::surfaces::SurfaceUniform;

const SHADER: &str = "embedded://sdfengine_bevy/piece.wesl";

pub struct PieceRenderPlugin;

impl Plugin for PieceRenderPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "noise.wesl");
        load_shader_library!(app, "surface.wesl");
        embedded_asset!(app, "piece.wesl");
        app.add_plugins(MaterialPlugin::<PieceMaterial>::default())
            .add_systems(PreStartup, prepare_mirrors);
    }
}

/// How many towers and fragments can show up in reflections, biggest first.
pub const MAX_MIRRORED: usize = 24;

/// A plain box, as seen in the mirrors of other pieces. Holes are left out. The last part of the
/// colour is 1 for mirror glass and 0 for a plain colour.
#[derive(Clone, Copy, Default, PartialEq, ShaderType)]
pub struct MirroredBox {
    pub centre: Vec4,
    pub half_size: Vec4,
    pub rotation: Vec4,
    pub color: Vec4,
}

/// How many sides the ground can have.
const MAX_SIDES: usize = 8;

/// The platform that a scene stands on, as seen in the mirrors: a level top with straight edges.
#[derive(Clone, Copy, Default, PartialEq, ShaderType)]
pub struct MirroredGround {
    /// Linear, with the height of the top as the last part.
    color: Vec4,
    /// Which way each side faces, as x and z, and how far it is from the origin that way.
    sides: [Vec4; MAX_SIDES],
    /// How many sides there are, or 0 if there is no ground.
    count: u32,
}

impl MirroredGround {
    /// With more sides than there is room for, the rest is left out, so it goes on for longer there.
    pub fn of(slab: &Slab, color: Vec3) -> Self {
        let mut ground = Self {
            color: color.extend(slab.top),
            count: slab.sides.len().min(MAX_SIDES) as u32,
            ..default()
        };
        for (to, from) in ground.sides.iter_mut().zip(&slab.sides) {
            *to = from.extend(0.0);
        }
        ground
    }
}

/// What the shader reads for [`Mirrors`].
#[derive(Clone, PartialEq, ShaderType)]
struct MirroredBoxes {
    count: u32,
    boxes: [MirroredBox; MAX_MIRRORED],
    ground: MirroredGround,
}

impl MirroredBoxes {
    /// The first of these, as far as there is room.
    fn of(boxes: &[MirroredBox], ground: MirroredGround) -> Self {
        let count = boxes.len().min(MAX_MIRRORED);
        let mut all = [default(); MAX_MIRRORED];
        all[..count].copy_from_slice(&boxes[..count]);
        Self {
            count: count as u32,
            boxes: all,
            ground,
        }
    }
}

/// What all mirrors show, besides sky and ground, in memory of the graphics card that every piece shares.
///
/// It changes in every frame in which something moves. If it were part of each piece's material, Bevy would
/// make a new buffer and a new bind group for every piece of glass each time, and with a few hundred of
/// those, browsers can't keep up.
#[derive(Resource)]
pub struct Mirrors {
    pub buffer: Buffer,
    /// What it holds now.
    boxes: MirroredBoxes,
}

impl Mirrors {
    /// Sets what mirrors show from the next frame on.
    pub fn show(&mut self, boxes: &[MirroredBox], ground: MirroredGround, queue: &RenderQueue) {
        let boxes = MirroredBoxes::of(boxes, ground);
        if self.boxes != boxes {
            queue.write_buffer(&self.buffer, 0, &bytes_of(&boxes));
            self.boxes = boxes;
        }
    }
}

fn bytes_of(boxes: &MirroredBoxes) -> Vec<u8> {
    let mut bytes = StorageBuffer::new(Vec::new());
    bytes.write(boxes).expect("a vector has room for it");
    bytes.into_inner()
}

/// The new buffer is full of zeros, so it says that there are no boxes and no ground.
fn prepare_mirrors(mut commands: Commands, device: Res<RenderDevice>) {
    let boxes = MirroredBoxes::of(&[], default());
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some("mirrored boxes"),
        size: bytes_of(&boxes).len() as u64,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    commands.insert_resource(Mirrors { buffer, boxes });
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
    /// 1 if it can show what is in [`Mirrors`], and 0 if it only ever shows sky and ground.
    mirrors: u32,
    /// Number of grid nodes along each axis.
    dims: Vec3,
    /// See [`PieceMaterial::new`].
    tube: Vec3,
    /// See [`Look::inside`]. The last part is negative if there is none.
    inside: Vec4,
    /// Number of nodes in the skin, and where it starts within the original tower. See
    /// [`sdfengine_core::piece::Skin`].
    skin_dims: Vec3,
    skin_corner: Vec3,
    /// See [`Look::outward`].
    outward: Vec3,
    /// See [`Look::outside`] and [`Look::within`].
    outside: SurfaceUniform,
    within: SurfaceUniform,
}

/// What the graphics card gets to draw for a piece.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum DrawnAs {
    /// A box, in which every ray looks for the surface in the grid. Works for everything.
    Grid,
    /// The same box and nothing else, which is a lot faster. For what is undamaged, if any openings it was
    /// built with are filled by other pieces.
    Box,
    /// The mesh that the grid was made from, which is a lot faster too. For what is undamaged. See
    /// [`Piece::model`].
    Model,
    /// Chunks that flew off it, all in one mesh. See `debris.rs`.
    Loose,
}

/// What there is to show of a fire.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Burnt {
    #[default]
    No,
    /// It is or was on fire cell by cell, as the texture says.
    Cells,
    /// It burns as a whole, as leaves do. How far that is comes with each thing drawn, as [`leaf_tag`], so all of
    /// them can share a material.
    Whole,
}

/// What the shader has to know about the fire on a leaf, as a `MeshTag`. Nothing if there never was one. It changes in
/// small steps, because each change means a little work.
pub fn leaf_tag(id: u32, leaf: Option<Foliage>) -> Option<u32> {
    let leaf = leaf.filter(|leaf| leaf.is_black)?;
    // The last part makes every leaf look a little different.
    Some((leaf.stage * 8.0) as u32 | (id & 0xfff) << 8)
}

/// See [`PieceMaterial::variant`].
pub type Variant = (PieceKey, bool);

/// Picks the variant of the shader.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PieceKey {
    drawn: DrawnAs,
    burnt: Burnt,
    /// Whether any of its materials come from a file. Everything else is drawn faster without those.
    own: bool,
    /// Whether its surface is smooth or faceted.
    style: SurfaceStyles,
}

impl From<&PieceMaterial> for PieceKey {
    fn from(material: &PieceMaterial) -> Self {
        Self {
            drawn: material.drawn,
            burnt: material.burnt,
            own: material.surfaces().iter().any(SurfaceUniform::is_own),
            style: material.style,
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
    /// The grid it had at first, or any other if it has no skin.
    #[texture(5, dimension = "3d")]
    skin: Handle<Image>,
    /// See [`Look::images`].
    #[texture(6, dimension = "2d_array")]
    #[sampler(7)]
    images: Handle<Image>,
    /// See [`Mirrors`].
    #[storage(8, read_only, buffer, visibility(fragment))]
    mirrored: Buffer,
    /// What a fire did to it, or any other image if there was none. See `fires.rs`.
    #[texture(9, dimension = "3d")]
    burn: Handle<Image>,
    burnt: Burnt,
    drawn: DrawnAs,
    style: SurfaceStyles,
}

/// What decides how a piece is drawn, besides its shape.
#[derive(Clone)]
pub struct Look {
    /// As for [`PieceUniform`].
    pub color: Color,
    /// The same for where it is cut or broken, if that has a colour of its own.
    pub inside: Option<Color>,
    /// For round towers, and zero for others: the outer radius, the radius of the space inside, and
    /// the height at which that space starts. For stone blocks, it is the size they were cut to.
    pub tube: Vec3,
    /// The direction out of the building for a pane of glass, along its own axes. Zero for anything else.
    pub outward: Vec3,
    /// The material from the scene's file on the outside, and where it is cut or broken. They count
    /// for more than the colours, unless they are [`SurfaceUniform::NONE`].
    pub outside: SurfaceUniform,
    pub within: SurfaceUniform,
    /// The images of all materials in the scene.
    pub images: Handle<Image>,
}

impl Look {
    /// Whether the insides look the same.
    pub fn is_same(&self, other: &Self) -> bool {
        (self.color, self.inside, self.outside, self.within)
            == (other.color, other.inside, other.outside, other.within)
    }

    /// The same colour all over, of something that isn't round.
    pub fn of(color: Color, images: Handle<Image>) -> Self {
        Self {
            color,
            inside: None,
            tube: Vec3::ZERO,
            outward: Vec3::ZERO,
            outside: SurfaceUniform::NONE,
            within: SurfaceUniform::NONE,
            images,
        }
    }
}

impl PieceMaterial {
    /// `skin` is the texture of the piece's [`Skin`](sdfengine_core::piece::Skin), if it has one.
    pub fn new(
        piece: &Piece,
        grid: Handle<Image>,
        sky: Handle<Image>,
        skin: Option<Handle<Image>>,
        look: Look,
        drawn: DrawnAs,
        mirrors: &Mirrors,
    ) -> Self {
        let first = piece.skin.as_ref();
        let inside = look.inside.map(|color| color.to_linear().to_vec4());
        Self {
            uniform: PieceUniform {
                color: look.color.to_linear().to_vec4(),
                half_size: piece.size() * 0.5,
                cell: piece.cell,
                tower_corner: piece.tower_corner,
                mirrors: 0,
                dims: piece.dims.as_vec3(),
                tube: look.tube,
                inside: inside.unwrap_or(Vec4::NEG_ONE),
                skin_dims: first.map_or(Vec3::ZERO, |skin| skin.dims.as_vec3()),
                skin_corner: first.map_or(Vec3::ZERO, |skin| skin.corner),
                outward: look.outward,
                outside: look.outside,
                within: look.within,
            },
            skin: skin.unwrap_or_else(|| grid.clone()),
            burn: grid.clone(),
            burnt: Burnt::No,
            grid,
            sky,
            images: look.images,
            mirrored: mirrors.buffer.clone(),
            drawn,
            style: piece.style,
        }
    }

    /// For chunks that are made of the inside of something with this look. `blank` is any 3D image.
    pub fn of_chunks(
        look: Look,
        blank: Handle<Image>,
        sky: Handle<Image>,
        mirrors: &Mirrors,
    ) -> Self {
        let inside = look.inside.map(|color| color.to_linear().to_vec4());
        Self {
            uniform: PieceUniform {
                color: look.color.to_linear().to_vec4(),
                half_size: Vec3::ONE,
                cell: CELL,
                tower_corner: Vec3::ZERO,
                mirrors: 0,
                dims: Vec3::ONE,
                tube: Vec3::ZERO,
                inside: inside.unwrap_or(Vec4::NEG_ONE),
                // As for something with an uneven shape.
                skin_dims: Vec3::ONE,
                skin_corner: Vec3::ZERO,
                outward: Vec3::ZERO,
                outside: look.outside,
                within: look.within,
            },
            skin: blank.clone(),
            burn: blank.clone(),
            burnt: Burnt::No,
            grid: blank,
            sky,
            images: look.images,
            mirrored: mirrors.buffer.clone(),
            drawn: DrawnAs::Loose,
            style: SurfaceStyles::default(),
        }
    }

    /// The same, but drawn in another way.
    pub fn drawn_as(&self, drawn: DrawnAs) -> Self {
        Self {
            drawn,
            ..self.clone()
        }
    }

    /// The same with what a fire did to it.
    pub fn burnt(&self, burn: Handle<Image>) -> Self {
        Self {
            burn,
            burnt: Burnt::Cells,
            ..self.clone()
        }
    }

    /// The same for something that burns as a whole.
    pub fn burnt_whole(&self) -> Self {
        Self {
            burnt: Burnt::Whole,
            ..self.clone()
        }
    }

    /// Two materials for which this is the same can be drawn by the same program on the graphics card.
    pub fn variant(&self) -> Variant {
        (PieceKey::from(self), self.is_see_through())
    }

    /// Its materials outside and inside, if they come from a file.
    fn surfaces(&self) -> [SurfaceUniform; 2] {
        [self.uniform.outside, self.uniform.within]
    }

    /// Whether any light can get through it. Glass that is filled with something else is only a pane in
    /// front of that. The shader has the same rule.
    fn is_see_through(&self) -> bool {
        if self.drawn == DrawnAs::Loose {
            // Only the inside shows, and broken glass is opaque there.
            let has_inside = self.uniform.inside.w >= 0.0;
            return self.surfaces()[usize::from(has_inside)].is_see_through();
        }
        let filled = (0.0..0.5).contains(&self.uniform.inside.w);
        let own = self.surfaces().iter().any(SurfaceUniform::is_see_through);
        own || (self.uniform.color.w >= 0.5 && !filled)
    }

    /// The same, but it also shows what is in [`Mirrors`], besides sky and ground.
    pub fn with_mirrors(mut self) -> Self {
        self.uniform.mirrors = 1;
        self
    }
}

impl Material for PieceMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// The shader discards pixels that look straight through a hole. Glass lets some light through as
    /// well, so it is drawn after everything else, from back to front.
    fn alpha_mode(&self) -> AlphaMode {
        if self.is_see_through() {
            AlphaMode::Premultiplied
        } else if matches!(self.drawn, DrawnAs::Model | DrawnAs::Loose) {
            // It has no holes that don't show in the mesh.
            AlphaMode::Opaque
        } else {
            AlphaMode::Mask(0.5)
        }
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
        if key.bind_group_data.own
            && let Some(fragment) = &mut descriptor.fragment
        {
            fragment.shader_defs.push("OWN_LOOK".into());
        }
        if let Some(fragment) = &mut descriptor.fragment {
            match key.bind_group_data.burnt {
                Burnt::No => {}
                Burnt::Cells => fragment.shader_defs.push("BURNT".into()),
                Burnt::Whole => {
                    let defs = ["BURNT", "BURNT_WHOLE"].map(Into::into);
                    fragment.shader_defs.extend(defs);
                }
            }
        }
        let drawn = key.bind_group_data.drawn;
        if drawn == DrawnAs::Loose {
            if let Some(fragment) = &mut descriptor.fragment {
                fragment.shader_defs.push("MODEL".into());
                fragment.shader_defs.push("LOOSE".into());
            }
            descriptor.primitive.cull_mode = Some(Face::Back);
            return Ok(());
        }
        if drawn == DrawnAs::Box {
            if let Some(fragment) = &mut descriptor.fragment {
                fragment.shader_defs.push("PLAIN".into());
            }
            descriptor.primitive.cull_mode = Some(Face::Back);
            return Ok(());
        }
        // Chiselled and jagged pieces got their shape when they were cut.
        let style = key.bind_group_data.style;
        let defs = [
            (style.outside, "OUTSIDE_FLAT", "OUTSIDE_FACETED"),
            (style.inside, "INSIDE_FLAT", "INSIDE_FACETED"),
        ]
        .into_iter()
        .filter_map(|(style, flat, faceted)| match style {
            SurfaceStyle::Smooth | SurfaceStyle::Chiselled | SurfaceStyle::Jagged => None,
            SurfaceStyle::FlatShaded => Some(flat),
            SurfaceStyle::Faceted => Some(faceted),
        });
        if let Some(fragment) = &mut descriptor.fragment {
            fragment.shader_defs.extend(defs.map(Into::into));
        }
        if drawn == DrawnAs::Model {
            if let Some(fragment) = &mut descriptor.fragment {
                fragment.shader_defs.push("MODEL".into());
            }
            descriptor.primitive.cull_mode = Some(Face::Back);
            return Ok(());
        }
        // Draw the far side of the box, so each ray runs once and still works from inside it.
        descriptor.primitive.cull_mode = Some(Face::Front);
        Ok(())
    }
}

/// What to draw a piece on.
pub fn mesh_of(piece: &Piece, drawn: DrawnAs) -> Mesh {
    let model = piece.model().filter(|_| drawn == DrawnAs::Model);
    let Some(model) = model else {
        return Cuboid::from_size(piece.size()).into();
    };
    let list = |corners: &[Vec3]| corners.iter().map(Vec3::to_array).collect::<Vec<_>>();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, list(&model.positions))
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, list(&model.normals))
}

/// Hands over a mesh that the engine made from distances.
pub fn net_mesh(net: Net) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, net.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, net.normals)
    .with_inserted_indices(Indices::U32(net.indices))
}

/// Packs a piece's grid into a 3D texture.
pub fn grid_image(piece: &Piece) -> Image {
    if piece.is_whole() {
        // The shader measures in fractions of the texture, so one node does for all.
        return image_of(UVec3::ONE, &piece.grid[..1]);
    }
    image_of(piece.dims, &piece.grid)
}

/// The same for the grid it had at first.
pub fn skin_image(skin: &Skin) -> Image {
    image_of(skin.dims, &skin.grid)
}

/// A grid for what isn't drawn from one.
pub fn blank_grid() -> Image {
    image_of(UVec3::ONE, &[0.0])
}

/// Distances as the texture holds them.
pub fn grid_texels(grid: &[f32]) -> Vec<u8> {
    grid.iter()
        .flat_map(|&d| half::f16::from_f32(d).to_le_bytes())
        .collect()
}

fn image_of(dims: UVec3, grid: &[f32]) -> Image {
    let data = grid_texels(grid);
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
    // For `Uploads` in fires.rs.
    image.texture_descriptor.usage |= TextureUsages::COPY_DST;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_have_the_layout_of_the_shader() {
        let size = MirroredBoxes::min_size().get() as usize;
        assert_eq!(size, 16 + MAX_MIRRORED * 64 + 16 + MAX_SIDES * 16 + 16);
        // An empty buffer has to mean the same as no boxes.
        assert_eq!(bytes_of(&MirroredBoxes::of(&[], default())), vec![0; size]);
        let red = MirroredBox {
            color: Vec4::X,
            ..default()
        };
        let many = MirroredBoxes::of(&[red; MAX_MIRRORED + 3], default());
        assert_eq!(many.count as usize, MAX_MIRRORED);
        let bytes = bytes_of(&MirroredBoxes::of(&[red], default()));
        assert_eq!(bytes[..4], 1u32.to_le_bytes());
        assert_eq!(bytes[16 + 48..16 + 52], 1f32.to_le_bytes());
    }
}
