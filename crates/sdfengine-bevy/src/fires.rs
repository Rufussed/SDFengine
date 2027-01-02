//! Shows what is on fire: hands the state of every burning piece to the graphics card, and lets water put fires out.
//! How fires spread is in the engine's `fire.rs`, and what they look like in `piece.wesl`.

use crate::{
    attached::Attachments,
    render::grid_texels,
    simulation::{self, Simulation},
    water_view::{self, Flood},
};
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    platform::collections::HashMap,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, TexelCopyBufferLayout, TextureDimension, TextureFormat, TextureUsages,
        },
        renderer::RenderQueue,
        texture::GpuImage,
    },
};
use sdfengine_core::{fire::Burn, piece::Piece, timing};
use std::sync::{Arc, Mutex, PoisonError};

pub struct FiresPlugin;

impl Plugin for FiresPlugin {
    fn build(&self, app: &mut App) {
        let uploads = Uploads::default();
        app.insert_resource(uploads.clone()).add_systems(
            FixedUpdate,
            burn.after(simulation::step).after(water_view::Flows),
        );
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.insert_resource(uploads).add_systems(
                Render,
                upload
                    .in_set(RenderSystems::PrepareResources)
                    .after(RenderSystems::PrepareAssets),
            );
        }
    }
}

/// Lets leaves and the like burn along with the rest, and water put it all out.
pub fn burn(
    mut simulation: ResMut<Simulation>,
    mut attachments: ResMut<Attachments>,
    mut flood: ResMut<Flood>,
    mut ticks: Local<u32>,
) {
    let _time = timing::span("fire: putting it out");
    let world = &mut simulation.0;
    if *ticks == world.fires.ticks {
        return;
    }
    *ticks = world.fires.ticks;
    let any = flood.is_wet();
    let mut is_wet =
        |at: Vec3, out: Vec3, cell: f32| any && flood.use_up_beside(at, out, 0.5 * cell);
    attachments.burn(world, &mut is_wet);
    if any {
        world.douse(is_wet);
    }
}

/// New states for textures that are on the graphics card already. They change several times a second, and with
/// a new texture each time, everything that uses it would have to be set up again.
#[derive(Resource, Clone, Default)]
pub struct Uploads(Arc<Mutex<HashMap<AssetId<Image>, Upload>>>);

struct Upload {
    texels: Vec<u8>,
    size: Extent3d,
    /// How many more frames it waits for its texture to be made.
    patience: u8,
}

/// How long that is at first.
const PATIENCE: u8 = 30;

impl Uploads {
    /// What a fire did to a piece.
    pub fn push(&self, image: &Handle<Image>, burn: &Burn, piece: &Piece) {
        let upload = Upload {
            texels: burn.texels(piece),
            size: size_of(burn.dims),
            patience: PATIENCE,
        };
        self.add(image, upload);
    }

    /// The shape of a piece that was cut, but still has a grid of the same size. Nothing else may use the texture.
    pub fn push_grid(&self, image: &Handle<Image>, piece: &Piece) {
        let upload = Upload {
            texels: grid_texels(&piece.grid),
            size: size_of(piece.dims),
            patience: PATIENCE,
        };
        self.add(image, upload);
    }

    fn add(&self, image: &Handle<Image>, upload: Upload) {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.insert(image.id(), upload);
    }
}

fn upload(uploads: Res<Uploads>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let _time = timing::span("fire: new textures");
    let mut waiting = uploads.0.lock().unwrap_or_else(PoisonError::into_inner);
    waiting.retain(|&id, upload| {
        // Otherwise it was only just made or is gone.
        let Some(image) = images.get(id) else {
            upload.patience -= 1;
            return upload.patience > 0;
        };
        let size = upload.size;
        if image.texture.size() != size {
            return false;
        }
        // Both kinds take two bytes.
        let layout = TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * 2),
            rows_per_image: Some(size.height),
        };
        let to = image.texture.as_image_copy();
        queue.write_texture(to, &upload.texels, layout, size);
        false
    });
}

fn size_of(dims: UVec3) -> Extent3d {
    Extent3d {
        width: dims.x,
        height: dims.y,
        depth_or_array_layers: dims.z,
    }
}

/// The texture that holds what a fire did to a piece.
pub fn burn_image(burn: &Burn, piece: &Piece) -> Image {
    let mut image = Image::new(
        size_of(burn.dims),
        TextureDimension::D3,
        burn.texels(piece),
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |= TextureUsages::COPY_DST;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}
