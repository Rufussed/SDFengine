//! Reads a level out of a GLB file: which objects are carvable, which are colliders, and what they
//! look like. The names decide, as described in `names.rs`. Nothing here depends on the renderer.

use crate::{
    behaviour,
    bonds::Bonds,
    elastic::Elasticity,
    fade::OwnFade,
    fluid::Fluid,
    hinges::Hanging,
    lights::{self, Light, LightKind},
    maths,
    mesh::{self, Copies},
    names::{self, Role, Shape, role},
    own_substances::OwnSubstances,
    patch_gun::{self, PatchLimits},
    piece::{CELL, Piece},
    properties::{
        Properties, read_fade, read_patch_limits, read_scene_cell, read_scene_water_cell,
    },
    rig::{self, Creature, RigPart},
    snow,
    solid::{Slab, Solid},
    springs::{Source, USUAL_FLOW},
    strings::{Plan, Silk},
    substance::Substance,
    surface::{self, Surface},
    surface_style::SurfaceStyles,
};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use std::{f32::consts::FRAC_PI_4, sync::Arc};

/// Longest side of a carvable shape, in metres. Longer ones would take too much memory.
const MAX_SIDE: f32 = 500.0;
/// Size of the cells of water that doesn't ask for another, in metres.
const WATER_CELL: f32 = 1.0;
/// The same in a scene with a water source, whose water would only drip with cells that big.
const SPRING_CELL: f32 = 0.1;
/// No carvable shape gets more grid nodes than this for asking for small cells.
const MAX_NODES: f32 = 4_000_000.0;
/// The same for all of a layer of snow. It only needs memory where somebody trod.
const MAX_SNOW_NODES: f32 = 40_000_000.0;
/// How far a mesh's volume may be from that of the shape it claims to be, as a fraction.
const VOLUME_TOLERANCE: f32 = 0.1;

/// What is said about a mesh that isn't closed.
const GAPS: &str = "has gaps in its mesh, so parts of it may be missing or filled in";

/// Everything in a level, in world space and in metres.
pub struct Level {
    pub carvables: Vec<Carvable>,
    /// Shapes that are cut out of every carvable one they overlap, unless that is set into others.
    pub cuts: Vec<Cut>,
    /// Spaces that are full of water when the level starts. Only where nothing else is, though.
    pub water: Vec<Solid>,
    /// Whether that is `water-simple`. There is one kind in a level, `water-complex` if none is named.
    pub simple_water: bool,
    /// Size of the cells that complex water is simulated in, in metres.
    pub water_cell: f32,
    /// What an object says that should be.
    asked_water_cell: Option<f32>,
    /// Where water keeps coming in, and the meshes that take it away where it touches them. Both are for
    /// complex water.
    pub sources: Vec<Source>,
    pub removers: Vec<Vec<[Vec3; 3]>>,
    /// What those spaces are full of, if an object says so. There is one fluid in a level.
    pub fluid: Option<Fluid>,
    /// Layers of snow and of sand.
    pub snow: Vec<snow::Plan>,
    /// Nets of stretchy threads, and what they look like.
    pub strings: Vec<(Plan, Surface)>,
    /// The parts of creatures among the carvable objects.
    pub rig_parts: Vec<RigPart>,
    /// Those creatures as a whole.
    pub creatures: Vec<Creature>,
    pub solids: Vec<Solid>,
    pub visuals: Vec<Visual>,
    /// The sun, if the level has one of its own.
    pub sun: Option<Light>,
    /// All other lights.
    pub lights: Vec<Light>,
    /// The images that surfaces refer to, as PNG or JPEG files. Those that weren't in the file are empty.
    pub images: Vec<Vec<u8>>,
    /// The substances that the scene defines.
    substances: OwnSubstances,
    /// Every material in the file, by its name.
    materials: Vec<(String, Surface)>,
    /// Objects that couldn't be used as their names ask, and why.
    pub problems: Vec<String>,
    /// Where the player starts, and the direction they look in, if the level has a camera.
    pub start: Option<(Vec3, Vec3)>,
    /// What the scene says about which debris fades.
    pub fade: OwnFade,
    /// How big patches of the patchGun can get.
    pub patch_limits: PatchLimits,
    /// The cell size of carvable objects that don't have their own.
    cell: f32,
    /// The cell size that most carvable objects have, as far as the file goes.
    pub own_cell: f32,
    /// What each of them has there, and how many times as big it is to be. See [`Level::from_glb_with`].
    asked_cells: Vec<f32>,
    cell_factor: f32,
    /// The kinds of creatures that it may have. See `rig.rs`.
    kinds: &'static [&'static str],
    /// Where the armatures in the file put the meshes that are bound to them, by the number of the skin.
    skins: Vec<Mat4>,
}

/// What an object is parented to, however far up.
#[derive(Clone, Copy, Default)]
struct Holder {
    /// The nearest carvable object.
    carvable: Option<usize>,
    /// The number of the creature that it is part of.
    creature: Option<usize>,
}

impl Default for Level {
    fn default() -> Self {
        Self {
            carvables: Vec::new(),
            cuts: Vec::new(),
            water: Vec::new(),
            simple_water: false,
            water_cell: WATER_CELL,
            asked_water_cell: None,
            sources: Vec::new(),
            removers: Vec::new(),
            fluid: None,
            snow: Vec::new(),
            strings: Vec::new(),
            rig_parts: Vec::new(),
            creatures: Vec::new(),
            solids: Vec::new(),
            visuals: Vec::new(),
            sun: None,
            lights: Vec::new(),
            images: Vec::new(),
            substances: OwnSubstances::default(),
            materials: Vec::new(),
            problems: Vec::new(),
            start: None,
            fade: OwnFade::default(),
            patch_limits: patch_gun::USUAL_LIMITS,
            cell: CELL,
            own_cell: CELL,
            asked_cells: Vec::new(),
            cell_factor: 1.0,
            kinds: &[],
            skins: Vec::new(),
        }
    }
}

/// The number that is in a list most often.
fn most_common(numbers: &[f32]) -> Option<f32> {
    let mut sorted = numbers.to_vec();
    sorted.sort_by(f32::total_cmp);
    let same = sorted.chunk_by(|a, b| a == b);
    same.max_by_key(|same| same.len()).map(|same| same[0])
}

/// What the surface of a carvable object looks like. The name of its material says so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finish {
    /// The colour of the material and nothing else.
    Plain,
    Concrete,
    Stone,
    Glass,
    Wood,
    Iron,
    Snow,
    Sand,
    /// Coarse spots from nearly black to pale, as if it was full of rubble.
    Noise,
}

impl Finish {
    /// The one that is mentioned in the name of a material.
    pub fn named(material: &str) -> Self {
        let name = material.to_lowercase();
        let known = [
            ("stone", Self::Stone),
            ("concrete", Self::Concrete),
            ("glass", Self::Glass),
            ("wood", Self::Wood),
        ];
        // As words of their own, or iron would be in "environment" too.
        let words = [
            ("iron", Self::Iron),
            ("noise", Self::Noise),
            ("snow", Self::Snow),
            ("sand", Self::Sand),
        ];
        for (word, finish) in words {
            if name.split(|c: char| !c.is_alphabetic()).any(|w| w == word) {
                return finish;
            }
        }
        let found = known.into_iter().find(|(word, _)| name.contains(word));
        found.map_or(Self::Plain, |(_, finish)| finish)
    }

    /// What something that looks like this is made of, as far as the physics is concerned.
    fn substance(self) -> Substance {
        match self {
            Self::Glass => Substance::Glass,
            Self::Wood => Substance::Wood,
            Self::Iron => Substance::Iron,
            Self::Snow => Substance::Snow,
            Self::Sand => Substance::Sand,
            _ => Substance::Concrete,
        }
    }
}

/// What an object says about where it is cut or broken.
#[derive(Clone, Debug, PartialEq)]
pub struct Inside {
    /// The name of a material. If the file has one of that name, that is what shows.
    pub material: String,
    /// If it hasn't, this is its colour, in linear red, green and blue.
    pub color: Vec3,
}

/// A carvable box, cylinder or mesh.
pub struct Carvable {
    /// What objects that are changed together have in common. See `behaviour.rs`.
    pub kind: String,
    /// For a mesh, the box around it.
    pub shape: BoxShape,
    /// The solid mesh, with the middle of that box as its origin.
    pub mesh: Option<Arc<Piece>>,
    pub visible: bool,
    /// Linear red, green and blue.
    pub color: Vec3,
    /// What it looks like on the outside. Also says what it is made of, unless `breaks_like` does.
    pub finish: Finish,
    /// The whole material on the outside.
    pub surface: Surface,
    /// The one on the inside, if that isn't up to its substance.
    pub inside: Option<Surface>,
    /// Whether its surface is smooth or faceted.
    pub style: SurfaceStyles,
    /// Distance between the nodes of its carving grid, in metres.
    pub cell: f32,
    /// What it is made of, and the mass of a cubic metre, if that isn't up to its material.
    pub breaks_like: Option<Substance>,
    pub density: Option<f32>,
    /// What it can carry and how it breaks, if that isn't up to its substance. See `Properties`.
    pub strength: Option<f32>,
    pub crumble: Option<f32>,
    /// How fast it burns, where wood has 1. See `fire.rs`.
    pub flammable: f32,
    /// How much it resists sliding, if it is a block of a dry-stacked wall.
    pub friction: Option<f32>,
    /// How slippery its surface is, if that isn't as usual. See `Properties`.
    pub surface_friction: Option<f32>,
    /// How well it takes prints, if that isn't up to its substance. See `imprint.rs`.
    pub imprint: Option<f32>,
    /// Which of its sides are fused to what they touch.
    pub bonds: Bonds,
    /// Whether it is set into what it overlaps, which makes room for it.
    pub inset: bool,
    /// How it hangs, if it is a door. See `hinges.rs`.
    pub hinge: Option<Hanging>,
    /// Whether nothing can cut or break it.
    pub unbreakable: bool,
    /// What it is attached to, by its number in the same list, if it is a `-colvis` that is parented to something
    /// carvable. It moves along with that.
    pub attached_to: Option<usize>,
    /// How it stretches, if it is elastic. See `elastic.rs`.
    pub elastic: Option<Elasticity>,
}

impl Carvable {
    /// Whether it behaves as concrete does, or else as glass.
    pub fn is_concrete(&self) -> bool {
        self.substance() != Substance::Glass
    }

    /// What it is made of, as far as the physics is concerned.
    pub fn substance(&self) -> Substance {
        if let Some(substance) = self.breaks_like {
            return substance;
        }
        self.finish.substance()
    }

    /// How well it takes prints. See `imprint.rs`.
    pub fn imprint(&self) -> f32 {
        self.imprint.unwrap_or_else(|| self.substance().imprint())
    }
}

/// A space that is left empty.
#[derive(Clone)]
pub struct Cut {
    /// For a mesh, the box around it.
    pub shape: BoxShape,
    /// The solid mesh, with the middle of that box as its origin.
    pub mesh: Option<Arc<Piece>>,
}

/// A box, or the upright cylinder that fits in it.
#[derive(Clone, Copy, Debug)]
pub struct BoxShape {
    pub centre: Vec3,
    pub size: Vec3,
    pub rotation: Quat,
    /// Whether it is a cylinder along its own y axis.
    pub round: bool,
}

/// A mesh that is drawn as it was modelled.
pub struct Visual {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// Where each corner lies on the images of the surface. Empty if the mesh doesn't say.
    pub uvs: Vec<Vec2>,
    pub surface: Surface,
    /// Set if the mesh is a plain box that belongs in the reflections on the glass.
    pub mirrored: Option<BoxShape>,
    /// Set if it is solid as well, with a level top and upright sides.
    pub slab: Option<Slab>,
    /// The carvable object that it is parented to, directly or through others, by its number in
    /// [`Level::carvables`]. It goes wherever that goes. See `attached.rs`.
    pub attached_to: Option<usize>,
    /// How fast it burns if it is attached to something, where wood has 1. See `fire.rs`.
    pub flammable: f32,
}

/// The triangles of one mesh that share a material. Every three corners make a triangle.
struct Part {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    /// Where each corner lies on the images of the material. Empty if the mesh doesn't say.
    uvs: Vec<Vec2>,
    surface: Surface,
    /// The name of that material.
    material: String,
}

/// Finds where each skin puts its mesh: its first bone is somewhere in the scene, and the skin says where that is as seen
/// by the mesh. Bones don't bend anything here, so any of them would do.
fn place_skins(
    document: &gltf::Document,
    node: &gltf::Node,
    parent: Mat4,
    blob: &[u8],
    skins: &mut [Mat4],
) {
    let matrix = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    for skin in document.skins() {
        if skin.joints().next().map(|joint| joint.index()) == Some(node.index()) {
            let reader = skin.reader(|_| Some(blob));
            let first = reader
                .read_inverse_bind_matrices()
                .and_then(|mut m| m.next());
            let seen = first.map_or(Mat4::IDENTITY, |m| Mat4::from_cols_array_2d(&m));
            skins[skin.index()] = matrix * seen;
        }
    }
    for child in node.children() {
        place_skins(document, &child, matrix, blob, skins);
    }
}

impl Level {
    /// Reads the contents of a GLB file. Fails only if the file itself is unusable.
    pub fn from_glb(bytes: &[u8]) -> Result<Self, String> {
        Self::from_glb_with(bytes, 1.0, &[])
    }

    /// The same, but with the cells of all carvable objects this many times as big as the file says. Those of
    /// water stay as they are. `creatures` are the kinds of creatures that it may have, such as `spider`: their parts end up
    /// in [`Level::rig_parts`], and whole ones in [`Level::creatures`].
    pub fn from_glb_with(
        bytes: &[u8],
        cell_factor: f32,
        creatures: &'static [&'static str],
    ) -> Result<Self, String> {
        let gltf::Gltf { document, blob } =
            gltf::Gltf::from_slice(bytes).map_err(|e| e.to_string())?;
        let blob = blob.ok_or("the file has no data in it. Export it as GLB")?;
        let mut skins = vec![Mat4::IDENTITY; document.skins().len()];
        let scene = document
            .default_scene()
            .or_else(|| document.scenes().next())
            .ok_or("the file has no scene")?;
        let named = |material: gltf::Material| {
            let name = material.name().unwrap_or_default().to_owned();
            (name, Surface::read(&material))
        };
        let mut level = Self {
            images: surface::read_images(&document, &blob),
            materials: document.materials().map(named).collect(),
            kinds: creatures,
            ..Default::default()
        };
        level.fade = read_fade(scene.extras()).unwrap_or_else(|problem| {
            level.report("The scene", &problem);
            OwnFade::default()
        });
        match read_patch_limits(scene.extras()) {
            Ok(limits) => level.patch_limits = limits,
            Err(problem) => level.report("The scene", &problem),
        }
        match read_scene_cell(scene.extras()) {
            Ok(cell) => level.cell = cell.unwrap_or(CELL),
            Err(problem) => level.report("The scene", &problem),
        }
        level.cell_factor = cell_factor;
        let mut problems = Vec::new();
        level.substances = OwnSubstances::read(scene.extras(), |name, problem| {
            problems.push(format!("{name} {problem}"));
        });
        level.problems.append(&mut problems);
        for node in scene.nodes() {
            place_skins(&document, &node, Mat4::IDENTITY, &blob, &mut skins);
        }
        level.skins = skins;
        let mut copies = Copies::default();
        for node in scene.nodes() {
            level.add_node(&node, Mat4::IDENTITY, Holder::default(), &blob, &mut copies);
        }
        lights::share_shadows(&mut level.lights);
        let scene_water_cell = read_scene_water_cell(scene.extras()).unwrap_or_else(|problem| {
            level.report("The scene", &problem);
            None
        });
        let usual = if level.sources.is_empty() {
            WATER_CELL
        } else {
            SPRING_CELL
        };
        let asked = level.asked_water_cell.or(scene_water_cell);
        level.water_cell = asked.unwrap_or(usual);
        if level.simple_water && !level.sources.is_empty() {
            level.report("Simple water", "can't have water sources");
        }
        level.own_cell = most_common(&level.asked_cells).unwrap_or(level.cell);
        Ok(level)
    }

    /// Adds an object and everything parented to it.
    fn add_node(
        &mut self,
        node: &gltf::Node,
        parent: Mat4,
        held_by: Holder,
        blob: &[u8],
        copies: &mut Copies,
    ) {
        let mut below = held_by;
        let held_by = held_by.carvable;
        let matrix = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        let name = node.name().unwrap_or_default();
        if let Some(n) = below.creature {
            if node.mesh().is_none() {
                let at = matrix.w_axis.truncate();
                self.creatures[n - 1].joints.push((name.to_owned(), at));
            }
        } else if let Some(kind) = rig::root_kind(name, self.kinds) {
            self.creatures.push(Creature {
                kind,
                name: name.to_owned(),
                carvables: Vec::new(),
                words: vec![name.to_lowercase()],
                joints: Vec::new(),
            });
            below.creature = Some(self.creatures.len());
        }
        if let Some(mesh) = node.mesh() {
            // A mesh that is bound to an armature is where its bones are, wherever its object is.
            let skin = node.skin().map(|skin| self.skins[skin.index()]);
            let matrix = skin.unwrap_or(matrix);
            let name = node.name().unwrap_or("an object without a name");
            let is_space = matches!(
                role(name),
                Ok(Role::Fluid { .. } | Role::Source | Role::Remover | Role::Snow)
            );
            let properties = if is_space {
                // Substances are for what can be carved.
                Properties::read(node.extras())
            } else {
                let (all, problem) = self.substances.complete(node.extras());
                if let Some(problem) = problem {
                    self.report(name, &problem);
                }
                Properties::from_json(&all)
            };
            let properties = properties.unwrap_or_else(|problem| {
                self.report(name, &problem);
                Properties::default()
            });
            if role(name) == Ok(Role::Strings) {
                self.add_strings(name, matrix, &mesh, blob, &properties);
            }
            let parts = read_parts(&mesh, blob);
            let source = read_source(name, matrix, &parts, &properties);
            let before = self.carvables.len();
            let (visuals, solids) = (self.visuals.len(), self.solids.len());
            self.add_object(name, matrix, parts, properties, held_by, copies);
            if self.carvables.len() > before {
                below.carvable = Some(before);
                if let Some(n) = below.creature {
                    let creature = &mut self.creatures[n - 1];
                    creature.carvables.push(before);
                    creature.words.push(name.to_lowercase());
                }
                if let Some((kind, part)) = rig::part_name(name, self.kinds) {
                    let creature = below.creature.unwrap_or_default();
                    self.rig_parts
                        .push(RigPart::new(kind, creature, part, before, matrix));
                }
            }
            // Colliders never move, and neither does what they look like.
            if held_by.is_some() && self.solids.len() == solids {
                for visual in &mut self.visuals[visuals..] {
                    // A `-colvis` is on its own collider, which is attached in turn.
                    visual.attached_to = below.carvable;
                    // Reflections only know where it was at first.
                    visual.mirrored = None;
                    visual.slab = None;
                }
            }
            self.sources.extend(source.map(|source| Source {
                carvable: self.carvables.len() > before,
                ..source
            }));
        }
        if node.camera().is_some() && self.start.is_none() {
            // Cameras look along their own -z.
            let ahead = matrix
                .transform_vector3(Vec3::NEG_Z)
                .normalize_or(Vec3::NEG_Z);
            self.start = Some((matrix.w_axis.truncate(), ahead));
        }
        if let Some(light) = node.light() {
            self.add_light(node, &light, matrix);
        }
        for child in node.children() {
            self.add_node(&child, matrix, below, blob, copies);
        }
    }

    fn add_light(
        &mut self,
        node: &gltf::Node,
        light: &gltf::khr_lights_punctual::Light,
        matrix: Mat4,
    ) {
        let name = node.name().unwrap_or("a light without a name");
        let mut light = Light::read(light, matrix);
        if let Err(problem) = light.read_properties(node.extras()) {
            self.report(name, &problem);
        }
        if light.kind != LightKind::Sun {
            self.lights.push(light);
        } else if self.sun.is_none() {
            self.sun = Some(light);
        } else {
            self.report(name, "is another sun, but a scene can have only one");
        }
    }

    /// Takes out what is drawn as it was modelled, but moves along with something carvable.
    pub fn take_attached(&mut self) -> Vec<Visual> {
        let visuals = std::mem::take(&mut self.visuals);
        let (attached, fixed) = (visuals.into_iter()).partition(|v| v.attached_to.is_some());
        self.visuals = fixed;
        attached
    }

    fn report(&mut self, name: &str, problem: &str) {
        self.problems.push(format!("{name} {problem}"));
    }

    /// Takes note of the fluid that an object asks for, and says what won't come of it.
    fn fill_with(&mut self, name: &str, fluid: Fluid) {
        if *self.fluid.get_or_insert(fluid) != fluid {
            self.report(
                name,
                "asks for a second fluid, but a scene can have only one",
            );
        } else if fluid != Fluid::WATER {
            self.report(
                name,
                "asks for another fluid, but all of them flow like water so far",
            );
        }
    }

    /// Adds a space that is full of a fluid.
    fn add_fluid(&mut self, name: &str, space: Solid, simple: bool, properties: &Properties) {
        if self.water.is_empty() {
            self.simple_water = simple;
        } else if self.simple_water != simple {
            self.report(
                name,
                "is another kind of water than the first, but a scene can have only one",
            );
        }
        self.water.push(space);
        if let Some(size) = properties.cell_size {
            if self.simple_water && size != WATER_CELL {
                self.report(
                    name,
                    "can't have a cell_size: simple water has cells of 1 m",
                );
            }
            self.asked_water_cell = Some(size);
        }
        if let Some(fluid) = properties.fluid {
            self.fill_with(name, fluid);
        }
    }

    /// Adds a layer of snow or sand, with finer or coarser cells than usual if it asks for that.
    fn add_snow(
        &mut self,
        name: &str,
        kind: String,
        shape: BoxShape,
        surface: &Surface,
        properties: &Properties,
    ) {
        let asked = properties.cell_size.unwrap_or(snow::USUAL_CELL);
        // All of it could be trodden on.
        let nodes = |cell: f32| shape.size.element_product() / maths::powi(cell, 3);
        let finest = maths::cbrt(shape.size.element_product() / MAX_SNOW_NODES);
        if nodes(asked) > MAX_SNOW_NODES {
            self.report(
                name,
                &format!(
                    "would need too much memory with cells that small, so it gets {finest:.3} m"
                ),
            );
        }
        // What it is called decides, unless it has a substance.
        let usual = if names::is_sand(name) {
            Substance::Sand
        } else {
            Substance::Snow
        };
        let substance = (properties.breaks_like)
            .filter(|s| s.imprint() > 0.0)
            .unwrap_or(usual);
        self.snow.push(snow::Plan {
            kind,
            shape,
            cell: asked.clamp(finest.max(0.01), 0.5),
            color: surface.color,
            substance,
            imprint: properties.imprint.unwrap_or(substance.imprint()),
        });
    }

    /// Adds a net, with a thread for each edge of a mesh that has no faces.
    fn add_strings(
        &mut self,
        name: &str,
        matrix: Mat4,
        mesh: &gltf::Mesh,
        blob: &[u8],
        properties: &Properties,
    ) {
        let mut ends = Vec::new();
        for primitive in mesh.primitives() {
            ends.extend(read_edges(&primitive, blob));
        }
        if ends.is_empty() {
            return self.report(
                name,
                "needs edges without faces to be strings. Tick Loose Edges when exporting",
            );
        }
        for p in ends.iter_mut().flatten() {
            *p = matrix.transform_point3(*p);
        }
        let usual = Silk::default();
        let elastic = properties.elastic;
        let silk = Silk {
            stiffness: elastic.map_or(usual.stiffness, |e| e.stiffness),
            tears_at: elastic.map_or(usual.tears_at, |e| e.tears_at),
            density: properties.density.unwrap_or(usual.density),
            thickness: properties.string_diameter.unwrap_or(usual.thickness),
            slack: properties.string_slack.unwrap_or(usual.slack),
            section: properties.cell_size.unwrap_or(usual.section).max(0.02),
            stickiness: properties.stickiness.unwrap_or(usual.stickiness),
        };
        let first = mesh.primitives().next();
        let surface = first.map_or_else(Surface::default, |p| Surface::read(&p.material()));
        let mut plan = Plan::new(&ends, silk);
        // Whatever meets is bound together, so it is one net, which looks like the first object of those.
        let mut surface = surface;
        for (other, look) in std::mem::take(&mut self.strings) {
            if other.meets(&plan) {
                let newer = std::mem::replace(&mut plan, other);
                plan.bind(&newer);
                surface = look;
            } else {
                self.strings.push((other, look));
            }
        }
        self.strings.push((plan, surface));
    }

    /// Finds the material that an object asks for on its inside, or makes a plain one.
    fn inside(&self, inside: &Inside) -> Surface {
        let mut known = self.materials.iter();
        let found = known.find(|(name, _)| !name.is_empty() && *name == inside.material);
        found.map_or(
            Surface {
                color: inside.color,
                finish: Finish::named(&inside.material),
                roughness: 1.0,
                ..Default::default()
            },
            |(_, surface)| *surface,
        )
    }

    /// The cell size of a carvable object, whose box has this volume in cubic metres.
    fn choose_cell(&mut self, name: &str, volume: f32, properties: &Properties) -> f32 {
        let asked = properties.cell_size.unwrap_or(self.cell);
        self.asked_cells.push(asked);
        let cell = (asked * self.cell_factor).clamp(0.01, 2.0);
        let finest = maths::cbrt(volume / MAX_NODES);
        if cell >= finest.min(CELL) {
            return cell;
        }
        self.report(
            name,
            &format!("would need too much memory with cells that small, so it gets {finest:.2} m"),
        );
        finest
    }

    fn add_object(
        &mut self,
        name: &str,
        matrix: Mat4,
        parts: Vec<Part>,
        properties: Properties,
        held_by: Option<usize>,
        copies: &mut Copies,
    ) {
        // Something carvable has one material on the outside, so take the one that covers most of it.
        if role(name) == Ok(Role::Strings) {
            return;
        }
        let widest = parts.iter().max_by(|a, b| a.area().total_cmp(&b.area()));
        let Some(widest) = widest else {
            return self.report(name, "has no faces");
        };
        let metres = properties
            .texture_size
            .or_else(|| surface::mapped_size(&widest.positions, &widest.uvs, matrix));
        let mut surface = widest.surface;
        // Something without either is called after what it breaks like.
        let named = [properties.substance.as_deref(), Some(&*widest.material)];
        let named = named.into_iter().flatten().map(behaviour::kind_of);
        let kind = named.into_iter().find(|name| !name.is_empty());
        let kind = kind.unwrap_or_else(|| "plain".into());
        let mut inside = properties.inside.as_ref().map(|inside| self.inside(inside));
        for surface in [Some(&mut surface), inside.as_mut()].into_iter().flatten() {
            if let Some(metres) = metres {
                surface.fit(metres);
            }
            // What the object says counts for more than what its material does.
            if properties.texture_size.is_some() {
                surface.tile = None;
            }
        }
        let local: Vec<Vec3> = parts.iter().flat_map(|p| p.positions.clone()).collect();
        let normals: Vec<Vec3> = parts.iter().flat_map(|p| p.normals.clone()).collect();
        let flammable = how_flammable(&properties, &surface);
        let mut role = role(name);
        // A collider that can't move is a list of triangles. One that hangs on a hinge moves, so it is a
        // grid like anything carvable, except that nothing carves it.
        // So does one that is parented to something carvable. That still looks as it was modelled.
        let hinged = matches!(role, Ok(Role::Collider { .. })) && properties.hinge.is_some();
        let attached_to =
            held_by.filter(|_| !hinged && role == Ok(Role::Collider { visible: true }));
        let unbreakable = hinged || attached_to.is_some();
        if let (true, Ok(Role::Collider { visible })) = (unbreakable, &role) {
            role = Ok(Role::Carvable {
                shape: Shape::Mesh,
                visible: *visible && hinged,
                inset: true,
            });
        }
        let round = matches!(
            role,
            Ok(Role::Carvable {
                shape: Shape::Cylinder,
                ..
            } | Role::Subtracted(Shape::Cylinder))
        );
        let shape = if round {
            measure_cylinder(&local, matrix)
        } else {
            measure_box(&local, matrix)
        };

        let bonds = if matrix.determinant() < 0.0 {
            properties.bonds.mirrored()
        } else {
            properties.bonds
        };
        // Anything that can't be carved as asked becomes a plain collider, so it's still there.
        let visible = !matches!(role, Ok(Role::Carvable { visible: false, .. }));
        let inset = matches!(role, Ok(Role::Carvable { inset: true, .. }));
        let instead = Role::Collider { visible };
        let role = match role {
            Ok(Role::Carvable {
                shape: Shape::Cuboid | Shape::Cylinder,
                ..
            }) => match &shape {
                Ok(shape) if shape.size.max_element() > MAX_SIDE => {
                    self.report(name, "can't be carved, because it is longer than 500 m");
                    instead
                }
                Ok(shape) => {
                    let volume = shape.size.element_product();
                    let cell = self.choose_cell(name, volume, &properties);
                    return self.carvables.push(Carvable {
                        kind,
                        style: properties.style,
                        cell,
                        breaks_like: properties.breaks_like,
                        density: properties.density,
                        strength: properties.strength,
                        crumble: properties.crumble,
                        flammable,
                        friction: properties.friction,
                        surface_friction: properties.surface_friction,
                        imprint: properties.imprint,
                        bonds,
                        inset,
                        hinge: properties.hinge,
                        unbreakable,
                        attached_to: None,
                        elastic: properties.elastic,
                        shape: *shape,
                        mesh: None,
                        visible,
                        color: surface.color,
                        finish: surface.finish,
                        surface,
                        inside,
                    });
                }
                Err(problem) => {
                    self.report(name, &format!("can't be carved, because it {problem}"));
                    instead
                }
            },
            Ok(Role::Subtracted(Shape::Cuboid | Shape::Cylinder)) => {
                // Nothing to show if it fails, because this is a hole.
                match shape {
                    Ok(shape) => self.cuts.push(Cut { shape, mesh: None }),
                    Err(problem) => {
                        self.report(name, &format!("can't be subtracted, because it {problem}"));
                    }
                }
                return;
            }
            Ok(Role::Subtracted(_)) => {
                let cell = self.choose_cell(name, bounds_volume(&local, matrix), &properties);
                match solidify(&local, &normals, matrix, cell, copies) {
                    Ok(made) => {
                        if made.has_gaps {
                            self.report(name, GAPS);
                        }
                        self.cuts.push(Cut {
                            shape: made.shape,
                            mesh: Some(made.piece),
                        });
                    }
                    Err(problem) => {
                        self.report(name, &format!("can't be subtracted, because it {problem}"));
                    }
                }
                return;
            }
            Ok(Role::Carvable { .. }) => {
                let cell = if attached_to.is_some() {
                    collider_cell(&local, matrix, properties.cell_size.unwrap_or(self.cell))
                } else {
                    self.choose_cell(name, bounds_volume(&local, matrix), &properties)
                };
                match solidify(&local, &normals, matrix, cell, copies) {
                    Ok(made) => {
                        if made.has_gaps {
                            self.report(name, GAPS);
                        }
                        self.carvables.push(Carvable {
                            kind,
                            style: properties.style,
                            cell,
                            breaks_like: properties.breaks_like,
                            density: properties.density,
                            strength: properties.strength,
                            crumble: properties.crumble,
                            flammable,
                            friction: properties.friction,
                            surface_friction: properties.surface_friction,
                            imprint: properties.imprint,
                            bonds,
                            inset,
                            hinge: properties.hinge,
                            unbreakable,
                            attached_to,
                            elastic: properties.elastic.filter(|_| !unbreakable),
                            shape: made.shape,
                            mesh: Some(made.piece),
                            visible,
                            color: surface.color,
                            finish: surface.finish,
                            surface,
                            inside,
                        });
                        if attached_to.is_none() {
                            return;
                        }
                    }
                    Err(problem) => {
                        let cant = if attached_to.is_some() {
                            "can't be solid and move along with what it is on"
                        } else {
                            "can't be carved"
                        };
                        self.report(name, &format!("{cant}, because it {problem}"));
                        // Few meshes would do as colliders, so there's no point in trying.
                    }
                }
                Role::Visual
            }
            Ok(Role::Fluid { simple }) => {
                match Solid::from_triangles(&triangles(&local, matrix)) {
                    Ok(space) => self.add_fluid(name, space, simple, &properties),
                    Err(problem) => self.report(name, &format!("can't hold a fluid: it {problem}")),
                }
                return;
            }
            Ok(Role::Source) => {
                self.asked_water_cell = properties.cell_size.or(self.asked_water_cell);
                return;
            }
            Ok(Role::Snow) => {
                match shape {
                    Ok(shape) => self.add_snow(name, kind, shape, &surface, &properties),
                    Err(problem) => self.report(
                        name,
                        &format!("can't be a layer of snow or sand, because it {problem}"),
                    ),
                }
                return;
            }
            Ok(Role::Strings) => return,
            Ok(Role::Remover) => return self.removers.push(triangles(&local, matrix)),
            Ok(role) => role,
            Err(problem) => {
                self.report(name, &problem);
                instead
            }
        };

        let mut slab = None;
        if let Role::Collider { .. } = role {
            match Solid::from_triangles(&triangles(&local, matrix)) {
                Ok(solid) => {
                    slab = solid.slab().filter(|_| parts.len() == 1);
                    self.solids.push(solid);
                }
                Err(problem) => self.report(name, &format!("can't be solid: it {problem}")),
            }
        }
        if role != (Role::Collider { visible: false }) {
            let mirrored = shape.ok().filter(|_| parts.len() == 1);
            for part in parts {
                let mut visual = place(part, matrix, mirrored);
                visual.flammable = how_flammable(&properties, &visual.surface);
                visual.slab = slab.clone();
                self.visuals.push(visual);
            }
        }
    }
}

/// The water source that an object is, if it is one. Whether it is carvable isn't known here.
fn read_source(
    name: &str,
    matrix: Mat4,
    parts: &[Part],
    properties: &Properties,
) -> Option<Source> {
    let is_only_that = role(name) == Ok(Role::Source);
    let usual = is_only_that.then_some(USUAL_FLOW);
    let litres_per_minute = properties.water_source.or(usual)?;
    // The way that a side faces if the object is stretched or skewed.
    let turn = Mat3::from_mat4(matrix).inverse().transpose();
    let local: Vec<Vec3> = parts.iter().flat_map(|p| p.positions.clone()).collect();
    Some(Source {
        triangles: triangles(&local, matrix),
        side: (properties.water_side).map(|side| (turn * side).normalize_or(Vec3::Y)),
        litres_per_minute,
        speed: properties.water_speed,
        carvable: false,
    })
}

/// The ends of the edges of a mesh that aren't part of any face.
fn read_edges(primitive: &gltf::Primitive, blob: &[u8]) -> Vec<[Vec3; 2]> {
    use gltf::mesh::Mode;
    let reader = primitive.reader(|buffer| (buffer.index() == 0).then_some(blob));
    let Some(corners) = reader.read_positions() else {
        return Vec::new();
    };
    let corners: Vec<Vec3> = corners.map(Vec3::from).collect();
    let order: Vec<usize> = match reader.read_indices() {
        Some(indices) => indices.into_u32().map(|i| i as usize).collect(),
        None => (0..corners.len()).collect(),
    };
    let mut pairs: Vec<[usize; 2]> = match primitive.mode() {
        Mode::Lines => order.chunks_exact(2).map(|p| [p[0], p[1]]).collect(),
        Mode::LineStrip | Mode::LineLoop => order.windows(2).map(|p| [p[0], p[1]]).collect(),
        _ => Vec::new(),
    };
    if primitive.mode() == Mode::LineLoop
        && let (Some(&first), Some(&last)) = (order.first(), order.last())
    {
        pairs.push([last, first]);
    }
    let ends = |[a, b]: [usize; 2]| Some([*corners.get(a)?, *corners.get(b)?]);
    pairs.into_iter().filter_map(ends).collect()
}

/// Unpacks the triangles of a mesh.
fn read_parts(mesh: &gltf::Mesh, blob: &[u8]) -> Vec<Part> {
    mesh.primitives()
        .filter(|p| p.mode() == gltf::mesh::Mode::Triangles)
        .filter_map(|primitive| {
            // A GLB keeps all its data in one buffer.
            let reader = primitive.reader(|buffer| (buffer.index() == 0).then_some(blob));
            let corners: Vec<Vec3> = reader.read_positions()?.map(Vec3::from).collect();
            let order: Vec<usize> = match reader.read_indices() {
                Some(indices) => indices.into_u32().map(|i| i as usize).collect(),
                None => (0..corners.len()).collect(),
            };
            let pick = |from: &[Vec3]| -> Option<Vec<Vec3>> {
                order.iter().map(|&i| from.get(i).copied()).collect()
            };
            let mut positions = pick(&corners)?;
            positions.truncate(positions.len() / 3 * 3);
            let normals = reader
                .read_normals()
                .and_then(|normals| pick(&normals.map(Vec3::from).collect::<Vec<_>>()))
                .unwrap_or_else(|| flat_normals(&positions));
            // Which of several sets of coordinates an image uses hardly ever matters.
            let uvs = reader.read_tex_coords(0).and_then(|uvs| {
                let uvs: Vec<Vec2> = uvs.into_f32().map(Vec2::from).collect();
                order.iter().map(|&i| uvs.get(i).copied()).collect()
            });
            let mut uvs: Vec<Vec2> = uvs.unwrap_or_default();
            uvs.truncate(positions.len());
            (!positions.is_empty()).then(|| Part {
                normals: normals[..positions.len()].to_vec(),
                positions,
                uvs,
                surface: Surface::read(&primitive.material()),
                material: primitive.material().name().unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

impl Part {
    fn area(&self) -> f32 {
        let twice = |t: &[Vec3]| (t[1] - t[0]).cross(t[2] - t[0]).length();
        self.positions.chunks_exact(3).map(twice).sum::<f32>() * 0.5
    }
}

fn flat_normals(positions: &[Vec3]) -> Vec<Vec3> {
    positions
        .chunks_exact(3)
        .flat_map(|t| [(t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Y); 3])
        .collect()
}

/// The triangles in world space. Mirroring an object turns them inside out, so that is undone.
fn triangles(local: &[Vec3], matrix: Mat4) -> Vec<[Vec3; 3]> {
    let mirrored = matrix.determinant() < 0.0;
    local
        .chunks_exact(3)
        .map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|p| matrix.transform_point3(p));
            if mirrored { [a, c, b] } else { [a, b, c] }
        })
        .collect()
}

/// The cell size for a collider that moves: no more than the scene has, and fine enough for thin ones.
fn collider_cell(local: &[Vec3], matrix: Mat4, usual: f32) -> f32 {
    let (scale, _, _) = matrix.to_scale_rotation_translation();
    let (lo, hi) = (local.iter()).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &p| {
        (lo.min(p), hi.max(p))
    });
    let size = (hi - lo) * scale.abs();
    let finest = maths::cbrt(size.element_product() / MAX_NODES).max(0.01);
    (size.min_element() / 4.0).min(usual).max(finest)
}

/// The volume of the box around a mesh in cubic metres, along the object's own axes.
fn bounds_volume(local: &[Vec3], matrix: Mat4) -> f32 {
    let axes = Mat3::from_mat4(matrix);
    let first = local.first().copied().unwrap_or_default();
    let (min, max) = local
        .iter()
        .fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p)));
    (max - min).element_product() * axes.determinant().abs()
}

/// Fills any mesh, on a grid that follows the object's own axes.
fn solidify(
    local: &[Vec3],
    normals: &[Vec3],
    matrix: Mat4,
    cell: f32,
    copies: &mut Copies,
) -> Result<mesh::Solidified, &'static str> {
    // A parent can skew the object. Its shape is right anyway, because the triangles are in world space.
    let axes = Mat3::from_mat4(matrix);
    let x = axes.x_axis.normalize_or(Vec3::X);
    let y = axes.y_axis.reject_from_normalized(x);
    let y = y.normalize_or(x.any_orthonormal_vector());
    // Mirrored objects are turned the same way as in `measure_bounds`.
    let mirrored = axes.determinant() < 0.0;
    let x = if mirrored { -x } else { x };
    let rotation = Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))).normalize();
    let (triangles, origin) = (triangles(local, matrix), matrix.w_axis.truncate());
    let far = |t: &[Vec3; 3]| t.iter().any(|p| !p.is_finite());
    if triangles.is_empty() || triangles.iter().any(far) {
        return Err("has no faces that can be used");
    }
    let along = mesh::to_object(&triangles, origin, rotation);
    if mesh::Fit::around(&along, cell)
        .cells()
        .as_vec3()
        .max_element()
        * cell
        > MAX_SIDE + 2.0 * cell
    {
        return Err("is longer than 500 m");
    }
    let back = rotation.inverse();
    let normals = world_normals(normals, matrix).into_iter();
    let normals = normals.map(|n| back * n).collect();
    copies.solidify(along, normals, origin, rotation, cell)
}

/// The normals of the corners of [`triangles`], in world space as well.
fn world_normals(local: &[Vec3], matrix: Mat4) -> Vec<Vec3> {
    let turn = Mat3::from_mat4(matrix).inverse().transpose();
    let mut normals: Vec<Vec3> = local
        .iter()
        .map(|&n| (turn * n).normalize_or(Vec3::Y))
        .collect();
    if matrix.determinant() < 0.0 {
        // The corners swap places in `triangles`, and what belongs to them has to follow.
        for corners in normals.chunks_exact_mut(3) {
            corners.swap(1, 2);
        }
    }
    normals
}

/// Moves a part to where its object stands.
fn place(part: Part, matrix: Mat4, mirrored: Option<BoxShape>) -> Visual {
    let normals = world_normals(&part.normals, matrix);
    let mut uvs = part.uvs;
    if matrix.determinant() < 0.0 {
        for corners in uvs.chunks_exact_mut(3) {
            corners.swap(1, 2);
        }
    }
    Visual {
        positions: triangles(&part.positions, matrix).concat(),
        normals,
        uvs,
        surface: part.surface,
        mirrored,
        slab: None,
        attached_to: None,
        flammable: 0.0,
    }
}

/// How fast something burns. What the object says counts for the most, then the name of its material, and then
/// what it breaks like.
fn how_flammable(properties: &Properties, surface: &Surface) -> f32 {
    let named = properties.flammable.or(surface.flammable);
    let substance = || properties.breaks_like.unwrap_or(surface.finish.substance());
    named.unwrap_or_else(|| substance().flammable())
}

/// Works out the box that a mesh fills, or why it isn't one.
fn measure_box(local: &[Vec3], matrix: Mat4) -> Result<BoxShape, &'static str> {
    let (shape, share) = measure_bounds(local, matrix)?;
    if (share - 1.0).abs() > VOLUME_TOLERANCE {
        return Err("isn't a plain box, or its rotation was applied");
    }
    Ok(shape)
}

/// The same for a cylinder, which has to run along the object's own y axis (z in Blender).
fn measure_cylinder(local: &[Vec3], matrix: Mat4) -> Result<BoxShape, &'static str> {
    let (shape, share) = measure_bounds(local, matrix)?;
    // The mesh only approaches a circle, so it is a little smaller.
    if (share / FRAC_PI_4 - 1.0).abs() > VOLUME_TOLERANCE {
        return Err("isn't a plain cylinder, or its rotation was applied");
    }
    if (shape.size.x / shape.size.z - 1.0).abs() > 0.03 {
        return Err("is oval instead of round");
    }
    Ok(BoxShape {
        round: true,
        ..shape
    })
}

/// The box around a mesh, along the object's own axes, and how much of it the mesh fills.
fn measure_bounds(local: &[Vec3], matrix: Mat4) -> Result<(BoxShape, f32), &'static str> {
    let Some(&first) = local.first() else {
        return Err("has no faces");
    };
    let (min, max) = local
        .iter()
        .fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p)));
    let axes = Mat3::from_mat4(matrix);
    let [x, y, z] = [axes.x_axis, axes.y_axis, axes.z_axis].map(|a| a.normalize_or_zero());
    if [x.dot(y), y.dot(z), z.dot(x)]
        .iter()
        .any(|d| d.abs() > 1e-3)
    {
        return Err("is skewed by the uneven scale of its parent");
    }
    let scale = Vec3::new(
        axes.x_axis.length(),
        axes.y_axis.length(),
        axes.z_axis.length(),
    );

    let whole = (max - min).element_product();
    let filled: f32 = local
        .chunks_exact(3)
        .map(|t| (t[0] - min).dot((t[1] - min).cross(t[2] - min)) / 6.0)
        .sum();
    if whole * scale.element_product() < 1e-6 {
        return Err("is flat");
    }
    // A box looks the same mirrored, but a rotation can't mirror.
    let x = if x.cross(y).dot(z) < 0.0 { -x } else { x };
    let shape = BoxShape {
        centre: matrix.transform_point3((min + max) * 0.5),
        size: (max - min) * scale,
        rotation: Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize(),
        round: false,
    };
    Ok((shape, filled.abs() / whole))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::tests::box_triangles;

    fn unit_box() -> Vec<Vec3> {
        box_triangles(Vec3::ZERO, Vec3::ONE).concat()
    }

    fn part(positions: Vec<Vec3>) -> Part {
        Part {
            normals: flat_normals(&positions),
            positions,
            uvs: Vec::new(),
            surface: Surface::default(),
            material: String::new(),
        }
    }

    /// Adds one object and returns how many cuboids, solids, visuals and problems that made.
    fn counts(name: &str, matrix: Mat4, positions: Vec<Vec3>) -> [usize; 4] {
        let mut level = Level::default();
        level.add_object(
            name,
            matrix,
            vec![part(positions)],
            Properties::default(),
            None,
            &mut Copies::default(),
        );
        [
            level.carvables.len(),
            level.solids.len(),
            level.visuals.len(),
            level.problems.len(),
        ]
    }

    #[test]
    fn the_name_decides_what_an_object_becomes() {
        let made = |name| counts(name, Mat4::IDENTITY, unit_box());
        assert_eq!(made("tree"), [0, 0, 1, 0]);
        assert_eq!(made("tree-col"), [0, 1, 0, 0]);
        assert_eq!(made("tree-colvis"), [0, 1, 1, 0]);
        assert_eq!(made("tower-cuboid-sdf"), [1, 0, 0, 0]);
        assert_eq!(made("shaft-cuboid-sdf-sub"), [0, 0, 0, 0]);
        assert_eq!(made("shaft-cone-sdf-sub"), [0, 0, 0, 0]);
        assert_eq!(made("tank-water"), [0, 0, 0, 0]);
        // A box isn't a cylinder.
        assert_eq!(made("hill-cylinder-sdf"), [0, 1, 1, 1]);
        // These can't be carved, but they are still there, and they are reported.
        assert_eq!(made("hill-coone-sdf"), [0, 1, 1, 1]);
        assert_eq!(made("tip-coone-sdf-col"), [0, 1, 1, 1]);
        // Any closed mesh is fine for these.
        for name in ["rock-mesh-sdf", "hill-cone-sdf", "wedge-prism-sdf"] {
            assert_eq!(made(name), [1, 0, 0, 0], "{name}");
        }
    }

    #[test]
    fn a_collider_on_a_hinge_is_a_door_that_nothing_breaks() {
        let mut level = Level::default();
        let properties = Properties {
            hinge: Some(Hanging::by(crate::hinges::Side::Left)),
            ..Default::default()
        };
        let door = vec![part(unit_box())];
        let copies = &mut Copies::default();
        level.add_object(
            "door-colvis",
            Mat4::IDENTITY,
            door,
            properties,
            None,
            copies,
        );
        assert!(level.solids.is_empty() && level.visuals.is_empty());
        assert!(level.carvables[0].unbreakable && level.carvables[0].inset);
    }

    #[test]
    fn iron_has_to_be_a_word_of_its_own() {
        assert_eq!(Finish::named("Old Iron.001"), Finish::Iron);
        assert_eq!(Finish::named("iron2"), Finish::Iron);
        assert_eq!(Finish::named("environment"), Finish::Plain);
    }

    #[test]
    fn a_level_has_one_fluid() {
        let mut level = Level::default();
        let mut add = |fluid| {
            let properties = Properties {
                fluid,
                ..Default::default()
            };
            let box_of_it = vec![part(unit_box())];
            level.add_object(
                "tank-fluid",
                Mat4::IDENTITY,
                box_of_it,
                properties,
                None,
                &mut Copies::default(),
            );
            (level.fluid, level.problems.len())
        };
        let honey = Fluid::named("honey");
        assert_eq!(add(None), (None, 0));
        assert_eq!(add(honey), (honey, 1));
        assert_eq!(add(Fluid::named("oil")), (honey, 2));
        assert_eq!(level.water.len(), 3);
    }

    #[test]
    fn objects_without_a_cell_size_get_that_of_the_scene() {
        let mut level = Level {
            cell: 0.25,
            ..Default::default()
        };
        for (name, cell_size) in [
            ("a-cuboid-sdf", None),
            ("b-cuboid-sdf", Some(0.1)),
            ("c-tank-water", None),
        ] {
            let properties = Properties {
                cell_size,
                ..Default::default()
            };
            let parts = vec![part(unit_box())];
            level.add_object(
                name,
                Mat4::IDENTITY,
                parts,
                properties,
                None,
                &mut Copies::default(),
            );
        }
        let cells: Vec<_> = level.carvables.iter().map(|one| one.cell).collect();
        assert_eq!(cells, [0.25, 0.1]);
        // Water is a simulation, with a default of its own.
        assert_eq!((level.water.len(), level.water_cell), (1, WATER_CELL));
    }

    #[test]
    fn a_level_can_be_read_with_other_cells() {
        let tower = include_bytes!("../tests/data/skyscraper.glb");
        let cells = |factor| {
            let level = Level::from_glb_with(tower, factor, &[]).unwrap();
            assert_eq!(level.own_cell, CELL);
            let cells = level.carvables.iter().map(|one| one.cell);
            cells.collect::<Vec<_>>()
        };
        for (new, old) in cells(2.0).iter().zip(&cells(1.0)) {
            assert!((new / old - 2.0).abs() < 1e-3, "{new} {old}");
        }
        assert_eq!(most_common(&[0.5, 0.25, 0.1, 0.25]), Some(0.25));
    }

    #[test]
    fn a_level_has_one_kind_of_water() {
        let mut level = Level::default();
        let mut add = |name, cell_size| {
            let properties = Properties {
                cell_size,
                ..Default::default()
            };
            level.add_object(
                name,
                Mat4::IDENTITY,
                vec![part(unit_box())],
                properties,
                None,
                &mut Copies::default(),
            );
            (level.simple_water, level.problems.len())
        };
        assert_eq!(add("tank-water-simple", None), (true, 0));
        assert_eq!(add("tank-water-simple.001", Some(0.5)), (true, 1));
        assert_eq!(add("tank-water", None), (true, 2));
        assert_eq!(level.water.len(), 3);
    }

    #[test]
    fn a_carvable_cuboid_can_be_invisible() {
        for (name, visible) in [("cuboid-sdf", true), ("cuboid-sdf-col", false)] {
            let mut level = Level::default();
            level.add_object(
                name,
                Mat4::IDENTITY,
                vec![part(unit_box())],
                Properties::default(),
                None,
                &mut Copies::default(),
            );
            assert_eq!(level.carvables[0].visible, visible, "{name}");
        }
    }

    #[test]
    fn boxes_are_measured_whatever_moves_turns_mirrors_or_scales_them() {
        let turn = Quat::from_rotation_y(0.4);
        for mirror in [1.0, -1.0] {
            let scale = Vec3::new(4.0 * mirror, 30.0, 6.0);
            let matrix = Mat4::from_scale_rotation_translation(scale, turn, Vec3::X * 9.0);
            let shape = measure_box(&unit_box(), matrix).unwrap();
            assert!(shape.size.distance(Vec3::new(4.0, 30.0, 6.0)) < 1e-4);
            let centre = Vec3::X * 9.0 + turn * (scale * 0.5);
            assert!(shape.centre.distance(centre) < 1e-4);
            // Every corner of the mesh is a corner of the box.
            for p in unit_box() {
                let p = matrix.transform_point3(p) - shape.centre;
                let corner = (shape.rotation.inverse() * p).abs();
                assert!(corner.distance(shape.size * 0.5) < 1e-3, "{corner}");
            }
            assert_eq!(counts("wall-colvis", matrix, unit_box()), [0, 1, 1, 0]);
        }
    }

    #[test]
    fn shapes_that_are_not_boxes_are_refused() {
        let turned: Vec<Vec3> = unit_box()
            .iter()
            .map(|&p| Quat::from_rotation_y(0.5) * p)
            .collect();
        assert_eq!(counts("cuboid-sdf", Mat4::IDENTITY, turned), [0, 1, 1, 1]);
        let skewed = Mat4::from_scale(Vec3::new(1.0, 5.0, 1.0)) * Mat4::from_rotation_x(0.5);
        assert!(measure_box(&unit_box(), skewed).is_err());
        let long = Mat4::from_scale(Vec3::new(1.0, 600.0, 1.0));
        assert_eq!(counts("cuboid-sdf", long, unit_box()), [0, 1, 1, 1]);
    }

    #[test]
    fn a_mesh_keeps_its_place_and_its_inside() {
        let matrix = Mat4::from_scale_rotation_translation(
            Vec3::new(-2.0, 1.0, 1.0),
            Quat::from_rotation_y(0.4),
            Vec3::new(5.0, 2.0, -3.0),
        );
        let inside = Inside {
            material: "red stone".into(),
            color: Vec3::X,
        };
        let properties = Properties {
            inside: Some(inside),
            cell_size: Some(0.25),
            ..Default::default()
        };
        let mut level = Level::default();
        let ring = crate::mesh::tests::ring(3.0, 1.0).concat();
        level.add_object(
            "ring-mesh-sdf",
            matrix,
            vec![part(ring)],
            properties,
            None,
            &mut Copies::default(),
        );
        assert_eq!(level.problems, Vec::<String>::new());
        let made = &level.carvables[0];
        let inside = made.inside.unwrap();
        assert_eq!((inside.color, inside.finish), (Vec3::X, Finish::Stone));
        assert_eq!(made.finish, Finish::Plain);
        let centre = made.shape.centre;
        assert!(
            centre.distance(Vec3::new(5.0, 2.0, -3.0)) < 1e-3,
            "{centre}"
        );
        assert!(made.shape.size.distance(Vec3::new(16.0, 2.0, 8.0)) < 1e-3);
        let piece = made.mesh.as_ref().unwrap();
        // The hole in the middle, and the thick end of the stretched side.
        assert!(piece.distance(Vec3::ZERO) > 1.0);
        assert!(piece.distance(Vec3::X * 6.0) < -0.9);
    }

    #[test]
    fn the_sample_scene_has_ground_a_block_and_a_tower() {
        let glb = include_bytes!("../tests/data/naming-sample.glb");
        let level = Level::from_glb(glb).unwrap();
        assert_eq!(level.problems, Vec::<String>::new());
        assert_eq!((level.solids.len(), level.visuals.len()), (2, 2));
        let [tower] = &level.carvables[..] else {
            panic!("{} cuboids", level.carvables.len());
        };
        assert!(tower.shape.size.distance(Vec3::new(14.0, 56.0, 14.0)) < 1e-3);
        assert!(tower.shape.centre.distance(Vec3::new(14.0, 28.0, 0.0)) < 1e-3);
        assert!(tower.color.y > 10.0 * tower.color.x, "it should be green");
        // Only the block belongs in the reflections, which have ground of their own.
        assert_eq!(
            level
                .visuals
                .iter()
                .filter(|v| v.mirrored.is_some())
                .count(),
            1
        );
    }

    #[test]
    fn the_skyscraper_has_a_hollow_core_floors_and_glass() {
        let level = Level::from_glb(include_bytes!("../tests/data/tower.glb")).unwrap();
        assert_eq!(level.problems, Vec::<String>::new());
        let concrete = level.carvables.iter().filter(|c| c.is_concrete()).count();
        assert_eq!((concrete, level.carvables.len()), (72, 76));
        assert_eq!((level.cuts.len(), level.solids.len()), (1, 1));
        assert!(
            level.cuts[0]
                .shape
                .size
                .distance(Vec3::new(26.0, 346.0, 26.0))
                < 1e-2
        );
        let (from, ahead) = level.start.unwrap();
        assert!(from.distance(Vec3::new(-190.0, 70.0, 300.0)) < 1e-2);
        assert!(ahead.z < 0.0 && ahead.x > 0.0 && ahead.y > 0.0);
    }

    #[test]
    fn the_tanks_are_round_and_full() {
        let glb = include_bytes!("../tests/data/roof-tanks.glb");
        let level = Level::from_glb(glb).unwrap();
        assert_eq!(level.problems, Vec::<String>::new());
        assert_eq!((level.water.len(), level.simple_water), (3, true));
        let tanks: Vec<_> = level.carvables.iter().filter(|c| c.shape.round).collect();
        assert_eq!(tanks.len(), 3);
        for tank in tanks {
            assert!(tank.is_concrete());
            let width = tank.shape.size.x;
            assert!((width - 30.0).abs() < 1e-3 || (width - 18.0).abs() < 1e-3);
        }
        assert_eq!(level.cuts.iter().filter(|c| c.shape.round).count(), 3);
    }

    #[test]
    fn a_broken_file_is_an_error() {
        assert!(Level::from_glb(b"not a glb").is_err());
    }

    #[test]
    fn noise_has_to_be_a_word_of_its_own() {
        assert_eq!(Finish::named("Coarse noise.001"), Finish::Noise);
        assert_eq!(Finish::named("noiseless"), Finish::Plain);
    }

    /// Its substance decides what an object is made of, whatever it looks like.
    #[test]
    fn a_substance_counts_for_more_than_the_name_of_the_material() {
        let mut level = Level::default();
        let mut glass = part(unit_box());
        glass.surface.finish = Finish::Glass;
        let all = serde_json::json!({"breaks_like": "iron", "density": 1.0, "strength": 9.0});
        let properties = Properties::from_json(&all).unwrap();
        let matrix = Mat4::from_scale(Vec3::splat(8.0));
        let copies = &mut Copies::default();
        level.add_object(
            "a-cuboid-sdf",
            matrix,
            vec![glass],
            properties,
            None,
            copies,
        );
        let made = &level.carvables[0];
        assert_eq!(
            (made.finish, made.substance()),
            (Finish::Glass, Substance::Iron)
        );
        let world = crate::physics::World::from_level(&mut level);
        let body = &world.bodies[0];
        assert_eq!(
            (body.piece.substance, body.strength()),
            (Substance::Iron, 9.0)
        );
        // As heavy as water.
        assert!((body.piece.mass / (512.0 * 0.42) - 1.0).abs() < 0.01);
    }

    /// The simple skyscrapers are glass that is filled with coarse noise, and stand by themselves.
    #[test]
    fn the_towers_of_the_first_scene_stand() {
        let bytes = include_bytes!("../tests/data/glass-towers.glb");
        let mut level = Level::from_glb(bytes).unwrap();
        assert_eq!(level.problems, [""; 0]);
        assert_eq!(level.carvables.len(), 8);
        for tower in &level.carvables {
            assert_eq!(tower.substance(), Substance::Glass);
            assert_eq!(
                tower.inside.map(|inside| inside.finish),
                Some(Finish::Noise)
            );
        }
        let mut world = crate::physics::World::from_level(&mut level);
        let before: Vec<Vec3> = world.bodies.iter().map(|body| body.position).collect();
        assert_eq!(before.len(), 8);
        for _ in 0..180 {
            world.step(1.0 / 60.0);
        }
        assert_eq!(world.bodies.len(), 8);
        for (body, before) in world.bodies.iter().zip(before) {
            assert!(body.position.distance(before) < 0.01);
        }
    }
}
