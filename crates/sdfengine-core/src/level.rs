//! Reads a level out of a GLB file: which objects are carvable, which are colliders, and what they
//! look like. The names decide, as described in `names.rs`. Nothing here depends on the renderer.

use crate::{
    bonds::Bonds,
    fluid::Fluid,
    hinges::Side,
    mesh::{self, Copies},
    names::{Role, Shape, role},
    piece::{CELL, Piece},
    properties::Properties,
    solid::Solid,
    substance::Substance,
};
use glam::{Mat3, Mat4, Quat, Vec3};
use std::{f32::consts::FRAC_PI_4, sync::Arc};

/// Longest side of a carvable shape, in metres. Longer ones would take too much memory.
const MAX_SIDE: f32 = 500.0;
/// Size of the cells of water that doesn't ask for another, in metres.
const WATER_CELL: f32 = 1.0;
/// No carvable shape gets more grid nodes than this for asking for small cells.
const MAX_NODES: f32 = 4_000_000.0;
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

/// What the surface of a carvable object looks like. The name of its material says so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finish {
    /// The colour of the material and nothing else.
    Plain,
    Concrete,
    Stone,
    Glass,
    Wood,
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
        let found = known.into_iter().find(|(word, _)| name.contains(word));
        found.map_or(Self::Plain, |(_, finish)| finish)
    }
}

/// What shows where something is cut or broken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inside {
    /// Linear red, green and blue.
    pub color: Vec3,
    pub finish: Finish,
}

/// A carvable box, cylinder or mesh.
pub struct Carvable {
    /// For a mesh, the box around it.
    pub shape: BoxShape,
    /// The solid mesh, with the middle of that box as its origin.
    pub mesh: Option<Arc<Piece>>,
    pub visible: bool,
    /// Linear red, green and blue.
    pub color: Vec3,
    /// What it looks like on the outside. Boxes and cylinders are never plain.
    pub finish: Finish,
    /// What it looks like on the inside, if that isn't up to its substance.
    pub inside: Option<Inside>,
    /// Distance between the nodes of its carving grid, in metres.
    pub cell: f32,
    /// What it can carry and how it breaks, if that isn't up to its substance. See `Properties`.
    pub strength: Option<f32>,
    pub crumble: Option<f32>,
    /// How much it resists sliding, if it is a block of a dry-stacked wall.
    pub friction: Option<f32>,
    /// Which of its sides are fused to what they touch.
    pub bonds: Bonds,
    /// Whether it is set into what it overlaps, which makes room for it.
    pub inset: bool,
    /// The side that it hangs on, if it is a door. See `hinges.rs`.
    pub hinge: Option<Side>,
}

impl Carvable {
    /// Whether it behaves as concrete does, or else as glass.
    pub fn is_concrete(&self) -> bool {
        self.finish != Finish::Glass
    }

    /// What it is made of, as far as the physics is concerned.
    pub fn substance(&self) -> Substance {
        match self.finish {
            Finish::Glass => Substance::Glass,
            Finish::Wood => Substance::Wood,
            _ => Substance::Concrete,
        }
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
    /// What the material's name mentions.
    pub finish: Finish,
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
        let mut copies = Copies::default();
        for node in scene.nodes() {
            level.add_node(&node, Mat4::IDENTITY, &blob, &mut copies);
        }
        Ok(level)
    }

    /// Adds an object and everything parented to it.
    fn add_node(&mut self, node: &gltf::Node, parent: Mat4, blob: &[u8], copies: &mut Copies) {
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
            self.add_object(name, matrix, read_parts(&mesh, blob), properties, copies);
        }
        if node.camera().is_some() && self.start.is_none() {
            // Cameras look along their own -z.
            let ahead = matrix
                .transform_vector3(Vec3::NEG_Z)
                .normalize_or(Vec3::NEG_Z);
            self.start = Some((matrix.w_axis.truncate(), ahead));
        }
        for child in node.children() {
            self.add_node(&child, matrix, blob, copies);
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

    /// The cell size of a carvable object, whose box has this volume in cubic metres.
    fn choose_cell(&mut self, name: &str, volume: f32, properties: &Properties) -> f32 {
        let cell = properties.cell_size.unwrap_or(CELL);
        let finest = (volume / MAX_NODES).cbrt();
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
        copies: &mut Copies,
    ) {
        // Something carvable has one material on the outside, so take the one that covers most of it.
        let widest = parts.iter().max_by(|a, b| a.area().total_cmp(&b.area()));
        let Some(surface) = widest.map(|part| part.surface) else {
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
                        cell,
                        strength: properties.strength,
                        crumble: properties.crumble,
                        friction: properties.friction,
                        bonds,
                        inset,
                        hinge: properties.hinge,
                        shape: *shape,
                        mesh: None,
                        visible,
                        color: surface.color,
                        finish: match surface.finish {
                            Finish::Plain => Finish::Glass,
                            named => named,
                        },
                        inside: properties.inside,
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
                match solidify(&local, matrix, cell, copies) {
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
                let cell = self.choose_cell(name, bounds_volume(&local, matrix), &properties);
                match solidify(&local, matrix, cell, copies) {
                    Ok(made) => {
                        if made.has_gaps {
                            self.report(name, GAPS);
                        }
                        return self.carvables.push(Carvable {
                            cell,
                            strength: properties.strength,
                            crumble: properties.crumble,
                            friction: properties.friction,
                            bonds,
                            inset,
                            hinge: properties.hinge,
                            shape: made.shape,
                            mesh: Some(made.piece),
                            visible,
                            color: surface.color,
                            finish: surface.finish,
                            inside: properties.inside,
                        });
                    }
                    Err(problem) => {
                        self.report(name, &format!("can't be carved, because it {problem}"));
                        // Few meshes would do as colliders, so there's no point in trying.
                        Role::Visual
                    }
                }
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
                    finish: Finish::named(material.name().unwrap_or_default()),
                },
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
    copies.solidify(along, origin, rotation, cell)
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
                finish: Finish::Plain,
            },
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
            color: Vec3::X,
            finish: Finish::Stone,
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
            &mut Copies::default(),
        );
        assert_eq!(level.problems, Vec::<String>::new());
        let made = &level.carvables[0];
        assert_eq!((made.inside, made.finish), (Some(inside), Finish::Plain));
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
        let glb = include_bytes!("../../../assets/scenes/scene4.glb");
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
}
