//! Turns the materials of a GLB file into something to draw with. What can be carved shares one stack of
//! images, see `surface.wesl`. Everything else gets ordinary Bevy materials.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    math::Affine2,
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{
        Extent3d, Face, ShaderType, TextureDimension, TextureFormat, TextureViewDescriptor,
        TextureViewDimension,
    },
};
use image::{RgbaImage, imageops};
use sdfengine_core::{level::Level, surface::Surface};

/// Longest side of an image, in pixels. Bigger ones are shrunk, or phones would run out of memory.
const BIGGEST: u32 = 1024;
/// With more images than this in the stack, they are shrunk to half of that.
const MANY: usize = 12;

/// What the shader has to know about a [`Surface`].
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub struct SurfaceUniform {
    /// Linear, with the opacity as the last part.
    pub color: Vec4,
    /// The light it gives off, and how strongly its normal map counts.
    glow: Vec4,
    /// Metalness, roughness, and how many metres wide and tall an image is.
    numbers: Vec4,
    /// Which images of the stack hold its colour, its normals with roughness and metalness, and its glow.
    /// -1 for none. The last part is 1, or 0 if the game has a look of its own for this.
    layers: Vec4,
}

impl SurfaceUniform {
    /// Stands for something that the game has a look of its own for.
    pub const NONE: Self = Self {
        color: Vec4::ONE,
        glow: Vec4::ZERO,
        numbers: Vec4::ONE,
        layers: Vec4::new(-1.0, -1.0, -1.0, 0.0),
    };

    /// Whether it is so smooth that other things show in it. The shader has the same limit.
    pub fn is_shiny(&self) -> bool {
        self.is_own() && self.numbers.y < 0.4
    }

    pub fn is_own(&self) -> bool {
        self.layers.w > 0.0
    }

    pub fn is_see_through(&self) -> bool {
        self.is_own() && self.color.w < 1.0
    }
}

/// The unpacked images of a level.
pub struct Pictures {
    /// `None` for those that aren't used or can't be read.
    known: Vec<Option<RgbaImage>>,
    /// Those that are on the graphics chip on their own, by their number and whether they hold colours.
    handles: HashMap<(usize, bool), Handle<Image>>,
}

impl Pictures {
    /// For a scene without a file.
    pub fn none() -> Self {
        Self {
            known: Vec::new(),
            handles: HashMap::default(),
        }
    }

    /// Unpacks what is used, and adds what can't be read to the level's problems.
    pub fn of(level: &mut Level) -> Self {
        let visuals = level.visuals.iter().map(|visual| visual.surface);
        let carvables = level.carvables.iter();
        let carvables = carvables
            .flat_map(|c| [Some(c.surface), c.inside])
            .flatten();
        let mut used = vec![false; level.images.len()];
        for surface in visuals.chain(carvables) {
            for image in surface.maps.all().into_iter().flatten() {
                used[image] = true;
            }
        }
        let mut known = Vec::new();
        for (number, bytes) in level.images.iter().enumerate() {
            let picture = used[number].then(|| image::load_from_memory(bytes));
            if let Some(Err(_)) = picture {
                level.problems.push(format!(
                    "Image {} can't be read. It has to be a PNG or JPEG inside the GLB",
                    number + 1
                ));
            }
            known.push(picture.and_then(Result::ok).map(|picture| {
                if picture.width().max(picture.height()) > BIGGEST {
                    picture.thumbnail(BIGGEST, BIGGEST).into_rgba8()
                } else {
                    picture.into_rgba8()
                }
            }));
        }
        Self {
            known,
            handles: HashMap::default(),
        }
    }

    fn get(&self, number: Option<usize>) -> Option<&RgbaImage> {
        self.known[number?].as_ref()
    }

    /// Puts an image on the graphics chip, once.
    fn handle(
        &mut self,
        number: Option<usize>,
        color: bool,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        let picture = self.get(number)?;
        let key = (number?, color);
        if let Some(handle) = self.handles.get(&key) {
            return Some(handle.clone());
        }
        let format = if color {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        };
        let handle = images.add(texture(std::slice::from_ref(picture), format));
        self.handles.insert(key, handle.clone());
        Some(handle)
    }

    /// The material of something that is drawn as it was modelled.
    pub fn material(&mut self, surface: &Surface, images: &mut Assets<Image>) -> StandardMaterial {
        let maps = surface.maps;
        let [r, g, b] = surface.color.to_array();
        let glow = surface.glow;
        let mapping = surface.mapping;
        StandardMaterial {
            base_color: Color::linear_rgba(r, g, b, surface.opacity),
            base_color_texture: self.handle(maps.color, true, images),
            metallic: surface.metallic,
            perceptual_roughness: surface.roughness,
            metallic_roughness_texture: self.handle(maps.roughness, false, images),
            normal_map_texture: self.handle(maps.normal, false, images),
            emissive: LinearRgba::rgb(glow.x, glow.y, glow.z),
            emissive_texture: self.handle(maps.glow, true, images),
            uv_transform: Affine2::from_scale_angle_translation(
                mapping.scale,
                -mapping.rotation,
                mapping.offset,
            ),
            alpha_mode: match surface.cutout {
                Some(share) => AlphaMode::Mask(share),
                None if surface.opacity < 1.0 => AlphaMode::Blend,
                None => AlphaMode::Opaque,
            },
            double_sided: surface.double_sided,
            cull_mode: (!surface.double_sided).then_some(Face::Back),
            ..default()
        }
    }
}

/// The images of everything that can be carved. They all have the same size, so that the graphics chip
/// can hold them as one.
pub struct Stack<'a> {
    pictures: &'a Pictures,
    /// What each layer is made of.
    layers: Vec<Layer>,
}

/// The images that a layer of the stack is made of, as numbers in [`Pictures`].
#[derive(Clone, Copy, PartialEq)]
enum Layer {
    /// Colour or glow, as it is in the file.
    Color(usize),
    /// Red and green of the normal map, roughness and metalness.
    Detail(Option<usize>, Option<usize>),
}

impl<'a> Stack<'a> {
    pub fn new(pictures: &'a Pictures) -> Self {
        Self {
            pictures,
            layers: Vec::new(),
        }
    }

    /// The number of a layer, which is added if it is new.
    fn layer(&mut self, layer: Layer) -> f32 {
        let known = self.layers.iter().position(|&other| other == layer);
        known.unwrap_or_else(|| {
            self.layers.push(layer);
            self.layers.len() - 1
        }) as f32
    }

    /// Adds the images of a surface.
    pub fn add(&mut self, surface: &Surface) -> SurfaceUniform {
        if !surface.is_own() {
            return SurfaceUniform::NONE;
        }
        let maps = surface.maps;
        let pictures = self.pictures;
        let usable = |number: Option<usize>| number.filter(|_| pictures.get(number).is_some());
        let [color, roughness, normal, glow] = maps.all().map(usable);
        let detail = normal.or(roughness).is_some();
        // Images are laid on in their own proportions.
        let first = pictures.get(color.or(normal).or(roughness).or(glow));
        let aspect = first.map_or(1.0, |p| p.width() as f32 / p.height() as f32);
        let size = surface.tile.unwrap_or_else(|| {
            Vec2::new(aspect.sqrt(), aspect.sqrt().recip()) * surface.image_size
        });
        SurfaceUniform {
            color: surface.color.extend(surface.opacity),
            glow: surface.glow.extend(maps.bump),
            numbers: Vec4::new(surface.metallic, surface.roughness, size.x, size.y),
            layers: Vec4::new(
                color.map_or(-1.0, |number| self.layer(Layer::Color(number))),
                if detail {
                    self.layer(Layer::Detail(normal, roughness))
                } else {
                    -1.0
                },
                glow.map_or(-1.0, |number| self.layer(Layer::Color(number))),
                1.0,
            ),
        }
    }

    /// The colour that a surface has from far away, in linear red, green and blue.
    pub fn average(&self, surface: &Surface) -> Vec3 {
        let Some(picture) = self.pictures.get(surface.maps.color) else {
            return surface.color;
        };
        let pixels = picture.pixels().step_by(97);
        let count = pixels.len().max(1) as f32;
        let sum: Vec3 = pixels
            .map(|pixel| {
                let [r, g, b, _] = pixel.0;
                Color::srgb_u8(r, g, b).to_linear().to_vec3()
            })
            .sum();
        surface.color * sum / count
    }

    /// Everything that was added, as one image.
    pub fn image(&self) -> Image {
        let used = self.layers.iter().flat_map(|layer| match *layer {
            Layer::Color(number) => [Some(number), None],
            Layer::Detail(normal, roughness) => [normal, roughness],
        });
        let sides = used.filter_map(|number| self.pictures.get(number));
        let side = sides.map(|p| p.width().max(p.height())).max().unwrap_or(1);
        let most = if self.layers.len() > MANY {
            BIGGEST / 2
        } else {
            BIGGEST
        };
        let side = side.next_power_of_two().min(most);
        let sized = |number: Option<usize>| {
            let picture = self.pictures.get(number)?;
            Some(if picture.dimensions() == (side, side) {
                picture.clone()
            } else {
                imageops::resize(picture, side, side, imageops::FilterType::Triangle)
            })
        };
        let mut layers: Vec<RgbaImage> = self
            .layers
            .iter()
            .map(|layer| match *layer {
                Layer::Color(number) => sized(Some(number)).unwrap_or_default(),
                Layer::Detail(normal, roughness) => {
                    let (normal, roughness) = (sized(normal), sized(roughness));
                    RgbaImage::from_fn(side, side, |x, y| {
                        let [nx, ny, ..] =
                            normal.as_ref().map_or([128; 4], |p| p.get_pixel(x, y).0);
                        let rough = roughness.as_ref().map_or([255; 4], |p| p.get_pixel(x, y).0);
                        image::Rgba([nx, ny, rough[1], rough[2]])
                    })
                }
            })
            .collect();
        if layers.is_empty() {
            // The shader needs something, even if it never looks at it.
            layers.push(RgbaImage::new(1, 1));
        }
        // The shader makes the colours linear, since only some layers hold colours.
        let mut image = texture(&layers, TextureFormat::Rgba8Unorm);
        image.texture_view_descriptor = Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..default()
        });
        image
    }
}

/// Packs images of the same size, each with ever smaller versions of itself for far away.
fn texture(layers: &[RgbaImage], format: TextureFormat) -> Image {
    let (width, height) = layers[0].dimensions();
    let sizes = width.max(height).ilog2() + 1;
    let mut data = Vec::new();
    for layer in layers {
        data.extend_from_slice(layer);
        let mut last = layer.clone();
        for _ in 1..sizes {
            last = halve(&last);
            data.extend_from_slice(&last);
        }
    }
    let mut image = Image::new_uninit(
        Extent3d {
            width,
            height,
            depth_or_array_layers: layers.len() as u32,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = sizes;
    image.data = Some(data);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 4,
        ..default()
    });
    image
}

/// Averages every two by two pixels.
fn halve(from: &RgbaImage) -> RgbaImage {
    let (width, height) = from.dimensions();
    RgbaImage::from_fn((width / 2).max(1), (height / 2).max(1), |x, y| {
        let corner = |dx: u32, dy: u32| {
            from.get_pixel((x * 2 + dx).min(width - 1), (y * 2 + dy).min(height - 1))
                .0
        };
        let four = [corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1)];
        image::Rgba(std::array::from_fn(|n| {
            (four.iter().map(|pixel| pixel[n] as u32).sum::<u32>() / 4) as u8
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::surface::Maps;

    fn pictures() -> Pictures {
        let filled = |w, h, color| Some(RgbaImage::from_pixel(w, h, image::Rgba(color)));
        Pictures {
            known: vec![
                filled(64, 32, [255, 0, 0, 255]),
                filled(16, 16, [128, 200, 255, 255]),
                filled(8, 8, [0, 50, 100, 255]),
                None,
            ],
            handles: HashMap::default(),
        }
    }

    fn surface(color: usize) -> Surface {
        Surface {
            image_size: 2.0,
            maps: Maps {
                color: Some(color),
                normal: Some(1),
                roughness: Some(2),
                ..default()
            },
            ..default()
        }
    }

    #[test]
    fn surfaces_share_their_images() {
        let pictures = pictures();
        let mut stack = Stack::new(&pictures);
        let first = stack.add(&surface(0));
        assert_eq!(first.layers, Vec4::new(0.0, 1.0, -1.0, 1.0));
        // Twice as wide as it is tall, and as big as a square of 2 m.
        assert!((first.numbers.z / first.numbers.w - 2.0).abs() < 1e-5);
        assert!((first.numbers.z * first.numbers.w - 4.0).abs() < 1e-5);
        assert_eq!(stack.add(&surface(0)), first);
        // This one's colours can't be read.
        assert_eq!(
            stack.add(&surface(3)).layers,
            Vec4::new(-1.0, 1.0, -1.0, 1.0)
        );
        assert_eq!(stack.average(&surface(0)), Vec3::X);
        let image = stack.image();
        let size = image.texture_descriptor.size;
        assert_eq!(
            (size.width, size.height, size.depth_or_array_layers),
            (64, 64, 2)
        );
        let data = image.data.unwrap();
        // All the smaller versions together are a third of the first.
        let one = (0..7).map(|n| 4 << (2 * n)).sum::<usize>();
        assert_eq!(data.len(), 2 * one);
        assert_eq!(data[one..one + 4], [128, 200, 50, 100]);
    }

    #[test]
    fn a_scene_without_images_gets_a_stack_all_the_same() {
        let pictures = pictures();
        let mut stack = Stack::new(&pictures);
        let plain = stack.add(&Surface::default());
        assert_eq!(plain.layers, Vec4::new(-1.0, -1.0, -1.0, 1.0));
        assert_eq!(stack.image().texture_descriptor.size.width, 1);
    }
}
