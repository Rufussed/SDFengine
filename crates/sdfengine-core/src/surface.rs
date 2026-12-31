//! The materials that come with a GLB file: colours, numbers and images. Nothing here unpacks the images,
//! which is up to the renderer.

use crate::{fire, level::Finish};
use glam::{Mat4, Vec2, Vec3};
use gltf::{image::Source, material::AlphaMode, texture::TextureTransform};

/// How many metres an image covers on something that doesn't say, because it has no texture mapping.
const IMAGE_SIZE: f32 = 2.0;
/// How much of the light a fully transmissive material still stops. Not even clean glass is invisible.
const LEAST_OPACITY: f32 = 0.2;

/// The parts of a Blender material that are used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// Linear red, green and blue. Multiplied with the image, if there is one.
    pub color: Vec3,
    /// 1 if nothing shows through it.
    pub opacity: f32,
    pub metallic: f32,
    pub roughness: f32,
    /// Light that it gives off, in linear red, green and blue.
    pub glow: Vec3,
    pub double_sided: bool,
    /// Where the image is less opaque than this, there is a hole. Only for what can't be carved.
    pub cutout: Option<f32>,
    /// What the material's name mentions, or glass if it lets most light through.
    pub finish: Finish,
    /// How fast something with it burns, if its name says so. See `fire.rs`.
    pub flammable: Option<f32>,
    /// Whether its name says that it is for leaves.
    pub is_leafy: bool,
    pub maps: Maps,
    /// How the images lie on what can't be carved.
    pub mapping: Mapping,
    /// How many metres an image covers on what can be carved, which loses its texture mapping.
    pub image_size: f32,
    /// The width and height of an image in metres, if the material says so in the custom property
    /// `tile_size`. Counts for more than `image_size`.
    pub tile: Option<Vec2>,
}

/// The images of a material, as numbers in [`Level::images`](crate::level::Level::images).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Maps {
    pub color: Option<usize>,
    /// Roughness in green and metalness in blue.
    pub roughness: Option<usize>,
    pub normal: Option<usize>,
    pub glow: Option<usize>,
    /// How strongly the normal map counts.
    pub bump: f32,
}

impl Maps {
    pub fn all(&self) -> [Option<usize>; 4] {
        [self.color, self.roughness, self.normal, self.glow]
    }
}

/// Moves, turns and scales the texture coordinates of a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mapping {
    pub offset: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
}

impl Default for Mapping {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }
}

impl From<TextureTransform<'_>> for Mapping {
    fn from(from: TextureTransform) -> Self {
        Self {
            offset: from.offset().into(),
            rotation: from.rotation(),
            scale: from.scale().into(),
        }
    }
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            opacity: 1.0,
            metallic: 0.0,
            roughness: 0.5,
            glow: Vec3::ZERO,
            double_sided: false,
            cutout: None,
            finish: Finish::Plain,
            flammable: None,
            is_leafy: false,
            maps: Maps::default(),
            mapping: Mapping::default(),
            image_size: IMAGE_SIZE,
            tile: None,
        }
    }
}

impl Surface {
    pub fn read(material: &gltf::Material) -> Self {
        let look = material.pbr_metallic_roughness();
        let [r, g, b, alpha] = look.base_color_factor();
        let (color, roughness) = (look.base_color_texture(), look.metallic_roughness_texture());
        let (normal, glow) = (material.normal_texture(), material.emissive_texture());
        // All images of a material nearly always lie the same way, so the first one speaks for them.
        let first = color.as_ref().or(roughness.as_ref()).or(glow.as_ref());
        let transmitted = material
            .transmission()
            .map_or(0.0, |t| t.transmission_factor());
        let blended = material.alpha_mode() == AlphaMode::Blend;
        let finish = match Finish::named(material.name().unwrap_or_default()) {
            Finish::Plain if transmitted > 0.5 => Finish::Glass,
            named => named,
        };
        let image = |texture: gltf::Texture| texture.source().index();
        Self {
            color: Vec3::new(r, g, b),
            opacity: if blended { alpha } else { 1.0 }
                * (1.0 - transmitted * (1.0 - LEAST_OPACITY)),
            metallic: look.metallic_factor(),
            roughness: look.roughness_factor(),
            glow: Vec3::from(material.emissive_factor())
                * material.emissive_strength().unwrap_or(1.0),
            double_sided: material.double_sided(),
            cutout: (material.alpha_mode() == AlphaMode::Mask)
                .then(|| material.alpha_cutoff().unwrap_or(0.5)),
            finish,
            flammable: fire::named(material.name().unwrap_or_default()),
            is_leafy: fire::is_leafy(material.name().unwrap_or_default()),
            mapping: first
                .and_then(|info| info.texture_transform())
                .map(Mapping::from)
                .unwrap_or_default(),
            maps: Maps {
                bump: normal.as_ref().map_or(0.0, |normal| normal.scale()),
                color: color.map(|info| image(info.texture())),
                roughness: roughness.map(|info| image(info.texture())),
                normal: normal.map(|normal| image(normal.texture())),
                glow: glow.map(|info| image(info.texture())),
            },
            image_size: IMAGE_SIZE,
            tile: tile_size(material.extras()),
        }
    }

    /// Whether it is drawn as the file says. Concrete, stone, wood and glass without images are up to the game.
    pub fn is_own(&self) -> bool {
        self.finish == Finish::Plain || self.maps.all().iter().any(Option::is_some)
    }

    /// Makes images cover as much as they do on a mesh, where one unit of its texture coordinates is
    /// this many metres long.
    pub fn fit(&mut self, metres: f32) {
        let repeats = self.mapping.scale.element_product().abs().sqrt();
        self.image_size = metres / repeats.max(1e-3);
    }
}

/// Reads the custom property `tile_size` of a material: a width and a height in metres.
fn tile_size(extras: &gltf::json::Extras) -> Option<Vec2> {
    let all: serde_json::Value = serde_json::from_str(extras.as_ref()?.get()).ok()?;
    let sides = all.get("tile_size")?.as_array()?;
    let mut sides = sides.iter().map(|side| side.as_f64().filter(|s| *s > 1e-3));
    let size = Vec2::new(sides.next()?? as f32, sides.next()?? as f32);
    size.is_finite().then_some(size)
}

/// How many metres one unit of a mesh's texture coordinates covers, on average.
pub fn mapped_size(positions: &[Vec3], uvs: &[Vec2], matrix: Mat4) -> Option<f32> {
    let (mut area, mut covered) = (0.0, 0.0);
    for (p, uv) in positions.chunks_exact(3).zip(uvs.chunks_exact(3)) {
        let [a, b] = [p[1] - p[0], p[2] - p[0]].map(|side| matrix.transform_vector3(side));
        area += a.cross(b).length();
        covered += (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs();
    }
    let size = (area / covered).sqrt();
    (size.is_finite() && size > 0.0).then_some(size)
}

/// The packed contents of the images that are used, in the order of the file. Images that can't be
/// found in it are empty.
pub fn read_images(document: &gltf::Document, blob: &[u8]) -> Vec<Vec<u8>> {
    let read = |image: gltf::Image| match image.source() {
        Source::View { view, .. } => {
            let bytes = blob.get(view.offset()..view.offset() + view.length());
            bytes.unwrap_or_default().to_vec()
        }
        Source::Uri { .. } => Vec::new(),
    };
    document.images().map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material(json: &str) -> Surface {
        let json = format!(
            r#"{{"asset": {{"version": "2.0"}}, "materials": [{json}],
            "images": [{{"uri": "a"}}, {{"uri": "b"}}], "textures": [{{"source": 0}}, {{"source": 1}}],
            "extensionsUsed": ["KHR_texture_transform", "KHR_materials_transmission"]}}"#
        );
        let file = gltf::Gltf::from_slice_without_validation(json.as_bytes()).unwrap();
        Surface::read(&file.materials().next().unwrap())
    }

    #[test]
    fn reads_what_blender_exports() {
        let brick = material(
            r#"{"name": "Old brick", "emissiveFactor": [0, 0, 1], "alphaMode": "BLEND",
            "normalTexture": {"index": 0, "scale": 0.5},
            "pbrMetallicRoughness": {"baseColorFactor": [1, 0.5, 0, 0.7], "metallicFactor": 0,
                "baseColorTexture": {"index": 1, "extensions": {"KHR_texture_transform": {"scale": [4, 4]}}}}}"#,
        );
        assert_eq!(
            (brick.color, brick.opacity),
            (Vec3::new(1.0, 0.5, 0.0), 0.7)
        );
        assert_eq!(
            (brick.glow, brick.metallic, brick.roughness),
            (Vec3::Z, 0.0, 1.0)
        );
        assert_eq!((brick.maps.color, brick.maps.normal), (Some(1), Some(0)));
        assert_eq!(
            (brick.maps.bump, brick.mapping.scale),
            (0.5, Vec2::splat(4.0))
        );
        assert!(brick.is_own());
    }

    #[test]
    fn the_name_only_decides_the_look_of_a_material_without_images() {
        assert!(!material(r#"{"name": "Concrete"}"#).is_own());
        assert!(material(r#"{"name": "Paint"}"#).is_own());
        let photo = material(
            r#"{"name": "Concrete", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}"#,
        );
        assert!(photo.is_own() && photo.finish == Finish::Concrete);
    }

    #[test]
    fn a_material_can_say_how_big_its_images_are() {
        let tile = |extras: &str| material(&format!(r#"{{"extras": {extras}}}"#)).tile;
        assert_eq!(
            tile(r#"{"tile_size": [2, 1.5]}"#),
            Some(Vec2::new(2.0, 1.5))
        );
        assert_eq!(tile(r#"{"tile_size": [2]}"#), None);
        assert_eq!(tile(r#"{"tile_size": [0, 1]}"#), None);
        assert_eq!(tile(r#"{"other": 1}"#), None);
    }

    #[test]
    fn what_lets_light_through_is_glass() {
        let clear = material(
            r#"{"name": "Bottle", "extensions": {"KHR_materials_transmission": {"transmissionFactor": 1}}}"#,
        );
        assert_eq!(clear.finish, Finish::Glass);
        assert!((clear.opacity - LEAST_OPACITY).abs() < 1e-5);
    }

    #[test]
    fn images_keep_their_size() {
        // A wall of 6 by 6 m that an image fits on twice each way.
        let positions = [Vec3::ZERO, Vec3::X, Vec3::X + Vec3::Y];
        let uvs = [Vec2::ZERO, Vec2::X, Vec2::ONE];
        let metres = mapped_size(&positions, &uvs, Mat4::from_scale(Vec3::splat(6.0))).unwrap();
        let mut surface = Surface::default();
        surface.mapping.scale = Vec2::splat(2.0);
        surface.fit(metres);
        assert!((surface.image_size - 3.0).abs() < 1e-5);
        assert_eq!(
            mapped_size(&positions, &[Vec2::ZERO; 3], Mat4::IDENTITY),
            None
        );
    }
}
