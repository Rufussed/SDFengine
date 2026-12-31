//! Shows what is on fire: hands the state of every burning piece to the graphics card, and lets water put fires out.
//! How fires spread is in the engine's `fire.rs`, and what they look like in `piece.wesl`.

use crate::{
    attached::Attachments,
    city::{self, Simulation},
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
use sdfengine_core::{fire::Burn, piece::Piece};
use std::sync::{Arc, Mutex, PoisonError};

pub struct FiresPlugin;

impl Plugin for FiresPlugin {
    fn build(&self, app: &mut App) {
        let uploads = Uploads::default();
        app.insert_resource(uploads.clone())
            .add_systems(FixedUpdate, burn.after(city::step).after(water_view::Flows));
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
fn burn(
    mut simulation: ResMut<Simulation>,
    mut attachments: ResMut<Attachments>,
    mut flood: ResMut<Flood>,
    mut ticks: Local<u32>,
) {
    let world = &mut simulation.0;
    if *ticks == world.fires.ticks {
        return;
    }
    *ticks = world.fires.ticks;
    let size = flood.cell_size();
    let mut is_wet = |at: Vec3, out: Vec3, cell: f32| {
        // The cells of water next to a wall can be too full of that to count, so this looks a little further out as
        // well.
        size.is_some_and(|size| {
            [0.3, 0.9, 1.4]
                .iter()
                .any(|far| flood.use_up(at + out * (0.5 * cell + far * size)))
        })
    };
    attachments.burn(world, &mut is_wet);
    if size.is_some() {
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
}

impl Uploads {
    pub fn push(&self, image: &Handle<Image>, burn: &Burn, piece: &Piece) {
        let upload = Upload {
            texels: burn.texels(piece),
            size: size_of(burn),
        };
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.insert(image.id(), upload);
    }
}

fn upload(uploads: Res<Uploads>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let mut waiting = uploads.0.lock().unwrap_or_else(PoisonError::into_inner);
    for (id, Upload { texels, size }) in waiting.drain() {
        // Otherwise it was only just made or is gone, and there will be more soon.
        let Some(image) = images.get(id) else {
            continue;
        };
        if image.texture.size() != size {
            continue;
        }
        let layout = TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * 2),
            rows_per_image: Some(size.height),
        };
        queue.write_texture(image.texture.as_image_copy(), &texels, layout, size);
    }
}

fn size_of(burn: &Burn) -> Extent3d {
    Extent3d {
        width: burn.dims.x,
        height: burn.dims.y,
        depth_or_array_layers: burn.dims.z,
    }
}

/// The texture that holds what a fire did to a piece.
pub fn burn_image(burn: &Burn, piece: &Piece) -> Image {
    let mut image = Image::new(
        size_of(burn),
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
