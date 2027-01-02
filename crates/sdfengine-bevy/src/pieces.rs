//! Shows everything carvable, and knows what each of it looks like.

use crate::{
    fires::{Uploads, burn_image},
    growing::Growing,
    render::{
        DrawnAs, Look, MAX_MIRRORED, MirroredBox, MirroredGround, Mirrors, PieceMaterial,
        grid_image, leaf_tag, mesh_of, skin_image,
    },
    simulation::{Draws, SceneObject, Simulation},
    sky_image::SkyImage,
    surfaces::SurfaceUniform,
};
use bevy::{
    light::NotShadowCaster,
    mesh::MeshTag,
    platform::collections::{HashMap, HashSet},
    prelude::*,
    render::renderer::RenderQueue,
};
use sdfengine_core::{
    chunks::Makeup,
    patch_gun,
    physics::Body,
    piece::Skin,
    props, scoops,
    structure::Part,
    substance::Substance,
    surface::Surface,
    surface_style::{SurfaceStyle, SurfaceStyles},
    timing,
};
use std::sync::Arc;

pub struct PiecesPlugin;

impl Plugin for PiecesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SceneLook>()
            .init_resource::<OnScreen>()
            .init_resource::<PlacedBetween>()
            .add_systems(Update, draw_pieces.in_set(Draws));
    }
}

/// The colour of scoops and patches. The alpha tells the shader that this is a plain colour.
pub const ICE_CREAM: Color = Color::linear_rgba(0.62, 0.62, 0.62, 0.25);

/// Crates are made of planks.
const CRATE_WOOD: Color = Color::linear_rgba(0.45, 0.24, 0.09, WOOD_ALPHA);

/// The alpha that tells the shader to draw cut stone.
pub const STONE_ALPHA: f32 = 0.05;
/// The alpha that tells the shader to draw wooden planks.
pub const WOOD_ALPHA: f32 = 0.15;
/// The alpha that tells the shader to draw riveted iron plates.
pub const IRON_ALPHA: f32 = 0.2;
/// The alpha that tells the shader to draw coarse noise.
pub const NOISE_ALPHA: f32 = 0.3;
/// The alpha that tells the shader to draw flesh, which has colours of its own. The colour is that of its dust.
pub const FLESH_ALPHA: f32 = 0.35;
/// The same for snow and for sand.
pub const SNOW_ALPHA: f32 = 0.40;
pub const SAND_ALPHA: f32 = 0.45;
/// The alpha that tells the shader to draw nothing but the colour.
pub const PLAIN_ALPHA: f32 = 0.25;

/// What something looks like that is in no level, such as a ragdoll.
#[derive(Clone, Copy, PartialEq)]
pub struct OwnLook {
    /// As in [`SceneLook::tints`].
    pub tint: Color,
    /// As in [`SceneLook::insides`].
    pub inside: Option<Color>,
    /// As in [`SceneLook::surfaces`].
    pub surfaces: [SurfaceUniform; 2],
    /// What the chunks that fly off it are like, if it gives off any.
    pub makeup: Option<Makeup>,
}

/// How the current scene looks, as far as the pieces need to know.
#[derive(Resource, Default)]
pub struct SceneLook {
    /// Tints of the mirror glass, one for each tower. `None` makes a tower invisible.
    /// With an alpha of 0 it is the colour of concrete instead, and with `STONE_ALPHA`, `WOOD_ALPHA`,
    /// `IRON_ALPHA` or `NOISE_ALPHA` that of stone, wood, iron or coarse noise.
    pub tints: Vec<Option<Color>>,
    /// What each tower looks like where it is cut or broken, if that isn't up to its tint. In the same
    /// way, but with `PLAIN_ALPHA` for a plain colour.
    pub insides: Vec<Option<Color>>,
    /// The shape of each round tower, or the size of each stone block, as for [`PieceMaterial::new`].
    pub tubes: Vec<Vec3>,
    /// The side of each pane that faces out of its building, or zero. See `facades.rs`.
    pub outward: Vec<Vec3>,
    /// The material from the scene's file on the outside of each tower, and where it is cut or broken. See
    /// [`Look::outside`].
    pub surfaces: Vec<[SurfaceUniform; 2]>,
    /// The images of those materials.
    pub images: Handle<Image>,
    /// What the chunks that fly off each tower are like. See `debris.rs`.
    pub makeups: Vec<Option<Makeup>>,
    /// Indestructible boxes that show up in reflections.
    pub mirrored: Vec<MirroredBox>,
    /// The ground, which they show too.
    pub ground: MirroredGround,
    /// The materials of the strings in the scene, by the number that each net of them has in the level.
    pub strings: Vec<Surface>,
    /// What the game adds to any scene, by the number that its bodies have as their tower.
    pub own: HashMap<u32, OwnLook>,
}

impl SceneLook {
    /// The glass tint of a tower, by its number, or `None` if it is invisible.
    pub fn glass_tint(&self, tower: u32) -> Option<Color> {
        if let Some(own) = self.own.get(&tower) {
            return Some(own.tint);
        }
        if tower == scoops::TOWER || patch_gun::is_patch(tower) {
            return Some(ICE_CREAM);
        }
        if [props::CRATE, props::SOFT_CRATE].contains(&tower) {
            return Some(CRATE_WOOD);
        }
        self.tints.get(tower as usize).copied().flatten()
    }

    /// The colour of the dust that a broken tower gives off: that of its inside, as far as it has one.
    pub fn dust_color(&self, tower: u32) -> Option<Vec3> {
        let outside = self.glass_tint(tower)?;
        let inside = self.inside(tower);
        Some(inside.unwrap_or(outside).to_linear().to_vec3())
    }

    /// What the chunks that fly off a tower are like, or `None` if it gives off none.
    pub fn makeup(&self, tower: u32) -> Option<Makeup> {
        let of = |substance| Makeup {
            substance,
            style: SurfaceStyle::Smooth,
        };
        if let Some(own) = self.own.get(&tower) {
            return own.makeup;
        }
        match tower {
            props::CRATE => Some(of(Substance::Wood)),
            _ if tower == scoops::TOWER || patch_gun::is_patch(tower) => {
                Some(of(Substance::Concrete))
            }
            _ => self.makeups.get(tower as usize).copied().flatten(),
        }
    }

    /// What it looks like inside a tower, if that shows.
    pub fn look_of_chunks(&self, tower: u32) -> Option<Look> {
        let mut look = Look::of(self.glass_tint(tower)?, self.images.clone());
        look.inside = self.inside(tower);
        [look.outside, look.within] = self.surfaces(tower);
        Some(look)
    }

    /// What a tower looks like where it is cut or broken, if that isn't up to its tint.
    fn inside(&self, tower: u32) -> Option<Color> {
        if let Some(own) = self.own.get(&tower) {
            return own.inside;
        }
        self.insides.get(tower as usize).copied().flatten()
    }

    /// The materials of a tower from the scene's file, outside and inside.
    fn surfaces(&self, tower: u32) -> [SurfaceUniform; 2] {
        if let Some(own) = self.own.get(&tower) {
            return own.surfaces;
        }
        let known = self.surfaces.get(tower as usize).copied();
        known.unwrap_or([SurfaceUniform::NONE; 2])
    }

    /// The shape of a round tower, or zero if it isn't round.
    fn tube(&self, tower: u32) -> Vec3 {
        self.tubes
            .get(tower as usize)
            .copied()
            .unwrap_or(Vec3::ZERO)
    }
}

/// The physics bodies that are on screen, by their id.
#[derive(Resource, Default)]
pub struct OnScreen(pub HashMap<u32, Drawn>);

/// Bodies that are drawn in another place than where they are, by their id: that, and how they are turned. A game can use it for
/// what has to fit to something that it draws between two steps of the physics.
#[derive(Resource, Default)]
pub struct PlacedBetween(pub HashMap<u32, (Vec3, Quat)>);

/// What is on screen for one physics body.
pub struct Drawn {
    entity: Entity,
    version: u32,
    /// The distance between grid nodes at its full size. Fading debris has less than that by now.
    cell: f32,
    drawn_as: DrawnAs,
    style: SurfaceStyles,
    /// Whether it is a floor with the hole in it filled by a column.
    filled: bool,
    /// Where its box starts within its tower.
    corner: Vec3,
    /// See [`SceneLook::tubes`] and [`SceneLook::outward`].
    tube: Vec3,
    outward: Vec3,
    /// What it is tinted with. See [`SceneLook::tints`].
    tint: Color,
    /// See [`SceneLook::surfaces`].
    surfaces: [SurfaceUniform; 2],
    /// The same for its inside.
    inside: Option<Color>,
    transform: Transform,
    mesh: Handle<Mesh>,
    pub material: Handle<PieceMaterial>,
    /// The grid on the graphics card, and the one it was made from. Copies of a piece share both.
    image: Handle<Image>,
    grid: Arc<Vec<f32>>,
    dims: UVec3,
    /// The same for the grid it had at first, if it remembers that. All that is left of a piece shares
    /// these.
    skin: Option<(Arc<Skin>, Handle<Image>)>,
    /// What a fire did to it, with the size and the version of that.
    burn: Option<(Handle<Image>, UVec3, u32)>,
    /// The same for a leaf, which burns as a whole. See [`leaf_tag`].
    leaf: Option<u32>,
}

/// Fire eats away at a piece several times a second. As long as its grid keeps its size, only what is in the texture
/// has to change then, instead of the mesh, the material and all that the graphics card needs for those. Returns
/// whether that was so.
fn keep_texture(on_screen: &mut HashMap<u32, Drawn>, body: &Body, uploads: &Uploads) -> bool {
    let Some(old) = on_screen.get(&body.id) else {
        return false;
    };
    if old.version == body.version || old.drawn_as != DrawnAs::Grid {
        return false;
    }
    let piece = body.full_size();
    let is_alike = old.dims == piece.dims
        && old.cell == piece.cell
        && old.corner == piece.tower_corner
        && old.style == piece.style
        && !piece.is_whole()
        && piece.model().is_none()
        && match (&old.skin, &piece.skin) {
            (Some((old, _)), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
    if !is_alike {
        return false;
    }
    // Copies can share it, and so can what remembers it as its old outside.
    let image = &old.image;
    let uses = on_screen.values().map(|drawn| {
        let as_skin = drawn.skin.as_ref().is_some_and(|(_, skin)| skin == image);
        usize::from(drawn.image == *image) + usize::from(as_skin)
    });
    if uses.sum::<usize>() != 1 {
        return false;
    }
    let Some(drawn) = on_screen.get_mut(&body.id) else {
        return false;
    };
    uploads.push_grid(&drawn.image, &piece);
    drawn.version = body.version;
    drawn.grid = piece.grid.clone();
    true
}

/// Keeps one entity per physics body, re-uploading its grid only when it has been cut.
pub fn draw_pieces(
    sky: Res<SkyImage>,
    mut on_screen: ResMut<OnScreen>,
    look: Res<SceneLook>,
    simulation: Res<Simulation>,
    growing: Res<Growing>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
    mut mirrors: ResMut<Mirrors>,
    queue: Res<RenderQueue>,
    uploads: Res<Uploads>,
    between: Res<PlacedBetween>,
) {
    let _time = timing::span("picture: carvable pieces");
    let bodies = &simulation.0.bodies;
    let drawn = &mut on_screen.0;
    let mut changed = false;
    let living: HashSet<u32> = bodies.iter().map(|b| b.id).collect();
    drawn.retain(|id, drawn| {
        let alive = living.contains(id);
        if !alive {
            commands.entity(drawn.entity).despawn();
            changed = true;
        }
        alive
    });
    // Trebuchet stones are ordinary meshes, see `trebuchet.rs`.
    for body in bodies.iter().filter(|body| !body.is_stone()) {
        let Some(tint) = look.glass_tint(body.tower) else {
            continue;
        };
        let place = between.0.get(&body.id).copied();
        let (at, turn) = place.unwrap_or((body.position, body.rotation));
        let centre = at + turn * body.piece.box_centre();
        let mut transform = Transform::from_translation(centre).with_rotation(turn);
        let tube = look.tube(body.tower);
        let floor = body.part == Some(Part::Slab) && !body.has_opening;
        // The column through a floor fills the hole for it, for as long as the floor hangs on that.
        let filled = body.version == 0 && floor && body.cluster != body.id;
        let leaf = leaf_tag(body.id, body.foliage);
        if leaf.is_none() && keep_texture(drawn, body, &uploads) {
            changed = true;
        }
        if let Some(drawn) = drawn.get_mut(&body.id)
            && drawn.version == body.version
            && drawn.filled == filled
            && drawn.tint == tint
            && drawn.surfaces == look.surfaces(body.tower)
            && drawn.burn.is_some() == body.burn.is_some()
            && drawn.leaf.is_some() == leaf.is_some()
        {
            if let Some(tag) = leaf.filter(|_| drawn.leaf != leaf) {
                drawn.leaf = leaf;
                commands.entity(drawn.entity).insert(MeshTag::new(tag));
            }
            if let (Some((image, dims, version)), Some(burn)) = (&mut drawn.burn, &body.burn)
                && *version != burn.version
                && *dims == burn.dims
            {
                *version = burn.version;
                uploads.push(image, burn, &body.piece);
            }
            // Debris that fades is drawn from the same grid, only smaller.
            transform.scale = Vec3::splat(body.piece.cell / drawn.cell);
            growing.shrink(body, &mut transform);
            if drawn.transform != transform {
                drawn.transform = transform;
                commands.entity(drawn.entity).insert(transform);
                changed = true;
            }
            continue;
        }

        changed = true;
        // Debris that is cut while it fades is uploaded at its full size.
        let piece = body.full_size();
        transform.scale = Vec3::splat(body.scale);
        growing.shrink(body, &mut transform);
        let same = drawn
            .values()
            .find(|drawn| Arc::ptr_eq(&drawn.grid, &piece.grid));
        let whole = piece.is_whole();
        let image = same.map_or_else(|| images.add(grid_image(&piece)), |same| same.image.clone());
        let skin = piece.skin.as_ref().map(|skin| {
            let mut known = drawn.values().filter_map(|drawn| drawn.skin.as_ref());
            let same = known.find(|(other, _)| Arc::ptr_eq(&other.grid, &skin.grid));
            let skin_image = match same {
                Some((_, image)) => image.clone(),
                // Nothing was cut from it yet.
                None if Arc::ptr_eq(&skin.grid, &piece.grid) => image.clone(),
                None => images.add(skin_image(skin)),
            };
            (skin.clone(), skin_image)
        });
        let drawn_as = if filled || whole {
            DrawnAs::Box
        } else if piece.model().is_some() {
            DrawnAs::Model
        } else {
            DrawnAs::Grid
        };
        // Copies that were never cut look alike, and the graphics card can draw them all at once if they
        // also share their mesh and material.
        let surfaces = look.surfaces(body.tower);
        let inside = look.inside(body.tower);
        let outward = look.outward.get(body.tower as usize).copied();
        let outward = outward.unwrap_or(Vec3::ZERO);
        let corner = piece.tower_corner;
        let same_skin = |other: &Option<(Arc<Skin>, _)>| match (other, &piece.skin) {
            (Some((a, _)), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        let twin = drawn.values().find(|drawn| {
            // No two things burn alike, except for leaves.
            body.burn.is_none()
                && drawn.leaf.is_some() == leaf.is_some()
                && drawn.burn.is_none()
                && Arc::ptr_eq(&drawn.grid, &piece.grid)
                && drawn.cell == piece.cell
                && same_skin(&drawn.skin)
                && drawn.drawn_as == drawn_as
                && (drawn.tint, drawn.inside) == (tint, inside)
                && drawn.style == piece.style
                && drawn.surfaces == surfaces
                && (drawn.tube, drawn.outward, drawn.corner) == (tube, outward, corner)
        });
        let old_burn = drawn.get(&body.id).and_then(|drawn| drawn.burn.as_ref());
        let burn = body.burn.as_ref().map(|burn| {
            let image = match old_burn {
                Some((image, dims, _)) if *dims == burn.dims => {
                    uploads.push(image, burn, &piece);
                    image.clone()
                }
                _ => images.add(burn_image(burn, &piece)),
            };
            (image, burn.dims, burn.version)
        });
        let (mesh, material) = twin.map_or_else(
            || {
                let mut material = PieceMaterial::new(
                    &piece,
                    image.clone(),
                    sky.0.clone(),
                    skin.as_ref().map(|(_, image)| image.clone()),
                    Look {
                        color: tint,
                        inside,
                        tube,
                        outward,
                        outside: surfaces[0],
                        within: surfaces[1],
                        images: look.images.clone(),
                    },
                    drawn_as,
                    &mirrors,
                );
                // Something can look like glass without breaking like it.
                if piece.substance == Substance::Glass
                    || tint.alpha() == 1.0
                    || surfaces.iter().any(SurfaceUniform::is_shiny)
                {
                    material = material.with_mirrors();
                }
                if let Some((image, ..)) = &burn {
                    material = material.burnt(image.clone());
                } else if leaf.is_some() {
                    material = material.burnt_whole();
                }
                let mesh = mesh_of(&piece, drawn_as);
                (meshes.add(mesh), materials.add(material))
            },
            |twin| (twin.mesh.clone(), twin.material.clone()),
        );
        let entity = drawn
            .get(&body.id)
            .map_or_else(|| commands.spawn_empty().id(), |drawn| drawn.entity);
        commands.entity(entity).insert((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            transform,
            SceneObject,
        ));
        if let Some(tag) = leaf {
            commands.entity(entity).insert(MeshTag::new(tag));
        }
        // Undamaged floors are in the shade of the glass around them. Leaving them out of the
        // shadow map, where they would all be drawn on top of each other, saves a lot of time.
        if body.anchored && floor && body.version == 0 {
            commands.entity(entity).insert(NotShadowCaster);
        } else {
            commands.entity(entity).remove::<NotShadowCaster>();
        }
        drawn.insert(
            body.id,
            Drawn {
                entity,
                version: body.version,
                cell: piece.cell,
                drawn_as,
                filled,
                corner,
                tube,
                outward,
                style: piece.style,
                tint,
                surfaces,
                inside,
                transform,
                mesh,
                material,
                image,
                grid: piece.grid.clone(),
                dims: piece.dims,
                skin,
                burn,
                leaf,
            },
        );
    }

    // The towers mirror each other, so when one moves the others show it.
    if changed {
        // What is inside a building doesn't show, and a building that stands can't see itself. So
        // its glass only matters if there are others.
        let standing = || bodies.iter().filter(|body| body.anchored);
        let first = standing().next().map(|body| body.cluster);
        let several = standing().any(|body| Some(body.cluster) != first);
        let shows = |body: &&Body| match body.part {
            // Boxes don't look like scoops, nor like bits of them.
            _ if body.tower == scoops::TOWER => false,
            None => true,
            Some(Part::Cladding) => several || !body.anchored,
            Some(Part::Column) if !body.is_concrete() => true,
            Some(_) => !body.anchored && body.cluster == body.id,
        };
        let mut biggest: Vec<_> = bodies.iter().filter(shows).collect();
        biggest.sort_by(|a, b| b.piece.mass.total_cmp(&a.piece.mass));
        let pieces = biggest.into_iter().filter_map(|body| {
            Some(MirroredBox {
                centre: drawn.get(&body.id)?.transform.translation.extend(0.0),
                half_size: (body.piece.size() * 0.5).extend(0.0),
                rotation: Vec4::from(body.rotation),
                color: look.glass_tint(body.tower)?.to_linear().to_vec4(),
            })
        });
        let boxes: Vec<_> = look
            .mirrored
            .iter()
            .copied()
            .chain(pieces)
            .take(MAX_MIRRORED)
            .collect();
        mirrors.show(&boxes, look.ground, &queue);
    }
}
