//! Reads a level out of a GLB file: which objects are carvable, which are colliders, and what they
//! look like. The names decide, as described in `names.rs`. Nothing here depends on the renderer.

use crate::{
    bonds::Bonds,
    fluid::Fluid,
    names::{Role, Shape, role},
    piece::CELL,
    properties::Properties,
    solid::Solid,
};
use glam::{Mat3, Mat4, Quat, Vec3};
use std::f32::consts::FRAC_PI_4;

/// Longest side of a carvable shape, in metres. Longer ones would take too much memory.
const MAX_SIDE: f32 = 500.0;
/// Size of the cells of water that doesn't ask for another, in metres.
const WATER_CELL: f32 = 1.0;
/// No carvable shape gets more grid nodes than this for asking for small cells.
const MAX_NODES: f32 = 4_000_000.0;
/// How far a mesh's volume may be from that of the shape it claims to be, as a fraction.
const VOLUME_TOLERANCE: f32 = 0.1;

/// Everything in a level, in world space and in metres.
pub struct Level {
    pub carvables: Vec<Carvable>,
    /// Shapes that are cut out of every carvable one they overlap.
    pub cuts: Vec<BoxShape>,
    /// Spaces that are full of water when the level starts. Only where nothing else is, though.
    pub water: Vec<Solid>,
    /// Whether that is `water-simple`. There is one kind in a level, `water-complex` if none is named.
    pub simple_water: bool,
    /// Size of the cells that complex water is simulated in, in metres.
    pub water_cell: f32,
    /// What those spaces are full of, if an object says so. There is one fluid in a level.
    pub fluid: Option<Fluid>,
    pub solids: Vec<Solid>,
    pub visuals: Vec<Visual>,
    /// Objects that couldn't be used as their names ask, and why.
    pub problems: Vec<String>,
    /// Where the player starts, and the direction they look in, if the level has a camera.
    pub start: Option<(Vec3, Vec3)>,
}

impl Default for Level {
    fn default() -> Self {
        Self {
            carvables: Vec::new(),
            cuts: Vec::new(),
            water: Vec::new(),
            simple_water: false,
            water_cell: WATER_CELL,
            fluid: None,
            solids: Vec::new(),
            visuals: Vec::new(),
            problems: Vec::new(),
            start: None,
        }
    }
}

/// A carvable box or cylinder.
pub struct Carvable {
    pub shape: BoxShape,
    pub visible: bool,
    /// Linear red, green and blue.
    pub color: Vec3,
    /// Concrete, or else mirror glass.
    pub concrete: bool,
    /// Distance between the nodes of its carving grid, in metres.
    pub cell: f32,
    /// What it can carry and how it breaks, if that isn't up to its substance. See `Properties`.
    pub strength: Option<f32>,
    pub crumble: Option<f32>,
    /// How much it resists sliding, if it is a block of a dry-stacked wall.
    pub friction: Option<f32>,
    /// Which of its sides are fused to what they touch.
    pub bonds: Bonds,
    /// Whether it looks like cut stone. That is concrete as well, in all other ways.
    pub stone: bool,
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
    pub surface: Surface,
    /// Set if the mesh is a plain box that belongs in the reflections on the glass.
    pub mirrored: Option<BoxShape>,
}

/// The parts of a Blender material that are used.
#[derive(Clone, Copy)]
pub struct Surface {
    /// Linear red, green and blue.
    pub color: Vec3,
    pub metallic: f32,
    pub roughness: f32,
    pub double_sided: bool,
    /// Whether the material's name has "concrete" or "stone" in it.
    pub concrete: bool,
    /// Whether it has "stone" in it.
    pub stone: bool,
}

/// The triangles of one mesh that share a material. Every three corners make a triangle.
struct Part {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    surface: Surface,
}

impl Level {
    /// Reads the contents of a GLB file. Fails only if the file itself is unusable.
    pub fn from_glb(bytes: &[u8]) -> Result<Self, String> {
        let gltf::Gltf { document, blob } =
            gltf::Gltf::from_slice(bytes).map_err(|e| e.to_string())?;
        let blob = blob.ok_or("the file has no data in it. Export it as GLB")?;
        let scene = document
            .default_scene()
            .or_else(|| document.scenes().next())
            .ok_or("the file has no scene")?;
        let mut level = Self::default();
        for node in scene.nodes() {
            level.add_node(&node, Mat4::IDENTITY, &blob);
        }
        Ok(level)
    }

    /// Adds an object and everything parented to it.
    fn add_node(&mut self, node: &gltf::Node, parent: Mat4, blob: &[u8]) {
        let matrix = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if let Some(mesh) = node.mesh() {
            let name = node.name().unwrap_or("an object without a name");
            if mesh.primitives().any(|p| {
                p.material()
                    .pbr_metallic_roughness()
                    .base_color_texture()
                    .is_some()
            }) {
                self.report(
                    name,
                    "uses an image texture, but only plain colours work so far",
                );
            }
            let properties = Properties::read(node.extras()).unwrap_or_else(|problem| {
                self.report(name, &problem);
                Properties::default()
            });
            self.add_object(name, matrix, read_parts(&mesh, blob), properties);
        }
        if node.camera().is_some() && self.start.is_none() {
            // Cameras look along their own -z.
            let ahead = matrix
                .transform_vector3(Vec3::NEG_Z)
                .normalize_or(Vec3::NEG_Z);
            self.start = Some((matrix.w_axis.truncate(), ahead));
        }
        for child in node.children() {
            self.add_node(&child, matrix, blob);
        }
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
            self.water_cell = size;
        }
        if let Some(fluid) = properties.fluid {
            self.fill_with(name, fluid);
        }
    }

    fn add_object(&mut self, name: &str, matrix: Mat4, parts: Vec<Part>, properties: Properties) {
        let Some(surface) = parts.first().map(|part| part.surface) else {
            return self.report(name, "has no faces");
        };
        let local: Vec<Vec3> = parts.iter().flat_map(|p| p.positions.clone()).collect();
        let role = role(name);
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

        // Anything that can't be carved as asked becomes a plain collider, so it's still there.
        let visible = !matches!(role, Ok(Role::Carvable { visible: false, .. }));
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
                    let mut cell = properties.cell_size.unwrap_or(CELL);
                    let finest = (shape.size.element_product() / MAX_NODES).cbrt();
                    if cell < finest.min(CELL) {
                        self.report(name, &format!("would need too much memory with cells that small, so it gets {finest:.2} m"));
                        cell = finest;
                    }
                    return self.carvables.push(Carvable {
                        cell,
                        strength: properties.strength,
                        crumble: properties.crumble,
                        friction: properties.friction,
                        bonds: if matrix.determinant() < 0.0 {
                            properties.bonds.mirrored()
                        } else {
                            properties.bonds
                        },
                        stone: surface.stone,
                        shape: *shape,
                        visible,
                        color: surface.color,
                        concrete: surface.concrete,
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
                    Ok(shape) => self.cuts.push(shape),
                    Err(problem) => {
                        self.report(name, &format!("can't be subtracted, because it {problem}"));
                    }
                }
                return;
            }
            Ok(Role::Subtracted(_)) => {
                return self.report(
                    name,
                    "can't be subtracted yet: only cuboids and cylinders can so far",
                );
            }
            Ok(Role::Carvable { shape: other, .. }) => {
                let shape = format!("{other:?}").to_lowercase();
                self.report(
                    name,
                    &format!("can't be carved yet: no {shape} support so far"),
                );
                instead
            }
            Ok(Role::Fluid { simple }) => {
                match Solid::from_triangles(&triangles(&local, matrix)) {
                    Ok(space) => self.add_fluid(name, space, simple, &properties),
                    Err(problem) => self.report(name, &format!("can't hold a fluid: it {problem}")),
                }
                return;
            }
            Ok(role) => role,
            Err(problem) => {
                self.report(name, &problem);
                instead
            }
        };

        if let Role::Collider { .. } = role {
            match Solid::from_triangles(&triangles(&local, matrix)) {
                Ok(solid) => self.solids.push(solid),
                Err(problem) => self.report(name, &format!("can't be solid: it {problem}")),
            }
        }
        if role != (Role::Collider { visible: false }) {
            let mirrored = shape.ok().filter(|_| parts.len() == 1);
            for part in parts {
                self.visuals.push(place(part, matrix, mirrored));
            }
        }
    }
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
            let material = primitive.material();
            let named = |word| {
                let name = material.name();
                name.is_some_and(|name| name.to_lowercase().contains(word))
            };
            let look = material.pbr_metallic_roughness();
            let [r, g, b, _] = look.base_color_factor();
            (!positions.is_empty()).then(|| Part {
                normals: normals[..positions.len()].to_vec(),
                positions,
                surface: Surface {
                    color: Vec3::new(r, g, b),
                    metallic: look.metallic_factor(),
                    roughness: look.roughness_factor(),
                    double_sided: material.double_sided(),
                    concrete: named("concrete") || named("stone"),
                    stone: named("stone"),
                },
            })
        })
        .collect()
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

/// Moves a part to where its object stands.
fn place(part: Part, matrix: Mat4, mirrored: Option<BoxShape>) -> Visual {
    let turn = Mat3::from_mat4(matrix).inverse().transpose();
    let mut normals: Vec<Vec3> = part
        .normals
        .iter()
        .map(|&n| (turn * n).normalize_or(Vec3::Y))
        .collect();
    if matrix.determinant() < 0.0 {
        // The corners swap places in `triangles`, and their normals have to follow.
        for corners in normals.chunks_exact_mut(3) {
            corners.swap(1, 2);
        }
    }
    Visual {
        positions: triangles(&part.positions, matrix).concat(),
        normals,
        surface: part.surface,
        mirrored,
    }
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
            surface: Surface {
                color: Vec3::ONE,
                metallic: 0.0,
                roughness: 0.5,
                double_sided: false,
                concrete: false,
                stone: false,
            },
        }
    }

    /// Adds one object and returns how many cuboids, solids, visuals and problems that made.
    fn counts(name: &str, matrix: Mat4, positions: Vec<Vec3>) -> [usize; 4] {
        let mut level = Level::default();
        level.add_object(name, matrix, vec![part(positions)], Properties::default());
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
        assert_eq!(made("shaft-cone-sdf-sub"), [0, 0, 0, 1]);
        assert_eq!(made("tank-water"), [0, 0, 0, 0]);
        // A box isn't a cylinder.
        assert_eq!(made("hill-cylinder-sdf"), [0, 1, 1, 1]);
        // These can't be carved, but they are still there, and they are reported.
        assert_eq!(made("hill-cone-sdf"), [0, 1, 1, 1]);
        assert_eq!(made("hill-coone-sdf"), [0, 1, 1, 1]);
        assert_eq!(made("tip-cone-sdf-col"), [0, 1, 0, 1]);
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
            level.add_object("tank-fluid", Mat4::IDENTITY, box_of_it, properties);
            (level.fluid, level.problems.len())
        };
        let honey = Fluid::named("honey");
        assert_eq!(add(None), (None, 0));
        assert_eq!(add(honey), (honey, 1));
        assert_eq!(add(Fluid::named("oil")), (honey, 2));
        assert_eq!(level.water.len(), 3);
    }

    #[test]
    fn a_level_has_one_kind_of_water() {
        let mut level = Level::default();
        let mut add = |name, cell_size| {
            let properties = Properties {
                cell_size,
                ..Default::default()
            };
            level.add_object(name, Mat4::IDENTITY, vec![part(unit_box())], properties);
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
    fn the_sample_scene_has_ground_a_block_and_a_tower() {
        let glb = include_bytes!("../../../assets/scenes/scene2.glb");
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
        let concrete = level.carvables.iter().filter(|c| c.concrete).count();
        assert_eq!((concrete, level.carvables.len()), (72, 76));
        assert_eq!((level.cuts.len(), level.solids.len()), (1, 1));
        assert!(level.cuts[0].size.distance(Vec3::new(26.0, 346.0, 26.0)) < 1e-2);
        let (from, ahead) = level.start.unwrap();
        assert!(from.distance(Vec3::new(-190.0, 70.0, 300.0)) < 1e-2);
        assert!(ahead.z < 0.0 && ahead.x > 0.0 && ahead.y > 0.0);
    }

    #[test]
    fn the_tanks_are_round_and_full() {
        let glb = include_bytes!("../../../assets/scenes/scene4.glb");
        let level = Level::from_glb(glb).unwrap();
        assert_eq!(level.problems, Vec::<String>::new());
        assert_eq!((level.water.len(), level.simple_water), (3, true));
        let tanks: Vec<_> = level.carvables.iter().filter(|c| c.shape.round).collect();
        assert_eq!(tanks.len(), 3);
        for tank in tanks {
            assert!(tank.concrete);
            let width = tank.shape.size.x;
            assert!((width - 30.0).abs() < 1e-3 || (width - 18.0).abs() < 1e-3);
        }
        assert_eq!(level.cuts.iter().filter(|c| c.round).count(), 3);
    }

    #[test]
    fn a_broken_file_is_an_error() {
        assert!(Level::from_glb(b"not a glb").is_err());
    }
}
