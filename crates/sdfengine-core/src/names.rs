//! What the names of objects in a GLB mean. `docs/blender-naming.md` explains this for modellers.

/// The shapes that can be marked as carvable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Cuboid,
    Cylinder,
    Cone,
    Prism,
    /// Anything else, as long as it is closed.
    Mesh,
}

/// What an object is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    /// No marker: drawn, but nothing collides with it.
    Visual,
    /// `-col` is an invisible collider and `-colvis` a visible one. Neither can be destroyed.
    Collider { visible: bool },
    /// `cuboid-sdf` and so on: collides and can be carved. Drawn, unless it is also a `-col`. With
    /// `-inset` it is set into others: they make room for it, whatever their size.
    Carvable {
        shape: Shape,
        visible: bool,
        inset: bool,
    },
    /// `cuboid-sdf-sub` and so on: the space is left empty in every carvable shape it overlaps,
    /// except in those that are `-inset`.
    Subtracted(Shape),
    /// `-water` or `-fluid`: a space that is full of water, or of the fluid that its custom properties
    /// name, when the scene starts. `simple` and `complex` say how it moves.
    Fluid { simple: bool },
    /// `-water-source`: water keeps coming out of it. It isn't there itself. Anything else can be a source too,
    /// with the custom property `water_source`.
    Source,
    /// `-snow` or `-sand`: a soft layer that everything sinks into. See `snow.rs`.
    Snow,
    /// `-string`: its edges are stretchy threads. See `strings.rs`.
    Strings,
    /// `-water-remover`: complex water that touches it is gone. It isn't drawn either.
    Remover,
}

/// Whether a layer is called sand, and not snow.
pub fn is_sand(name: &str) -> bool {
    let mut words = name.split(|c: char| !c.is_alphanumeric());
    words.any(|word| word.eq_ignore_ascii_case("sand"))
}

/// Reads the markers in an object's name. They are whole words, so `column` isn't a `col`.
pub fn role(name: &str) -> Result<Role, String> {
    // Splitting at the dot also sets the `.001` of Blender's copies apart.
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let has = |marker: &str| words.iter().any(|word| word == marker);

    let mut sdf = (0..words.len()).filter(|&i| words[i] == "sdf");
    if let Some(at) = sdf.next() {
        if sdf.next().is_some() {
            return Err("has more than one sdf marker".into());
        }
        let before = at.checked_sub(1).map_or("", |i| &words[i]);
        let shape = match before {
            "cuboid" => Shape::Cuboid,
            "cylinder" => Shape::Cylinder,
            "cone" => Shape::Cone,
            "prism" => Shape::Prism,
            "mesh" => Shape::Mesh,
            _ => return Err("needs cuboid, cylinder, cone, prism or mesh right before sdf".into()),
        };
        if has("sub") && has("inset") {
            return Err("can't be both sub and inset".into());
        }
        return Ok(if has("sub") {
            Role::Subtracted(shape)
        } else {
            Role::Carvable {
                shape,
                visible: has("colvis") || !has("col"),
                inset: has("inset"),
            }
        });
    }
    Ok(if has("water") || has("fluid") {
        match (has("source"), has("remover")) {
            (true, true) => return Err("can't be both a source and a remover".into()),
            (true, false) => return Ok(Role::Source),
            (false, true) => return Ok(Role::Remover),
            (false, false) => {}
        }
        if has("simple") && has("complex") {
            return Err("can't be both simple and complex".into());
        }
        Role::Fluid {
            simple: has("simple"),
        }
    } else if has("snow") || has("sand") {
        Role::Snow
    } else if has("string") {
        Role::Strings
    } else if has("colvis") {
        Role::Collider { visible: true }
    } else if has("col") {
        Role::Collider { visible: false }
    } else {
        Role::Visual
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_can_sit_anywhere_in_a_name() {
        let cuboid = Ok(Role::Carvable {
            shape: Shape::Cuboid,
            visible: true,
            inset: false,
        });
        for name in [
            "cuboid-sdf",
            "tower-cuboid-sdf.001",
            "Cuboid_SDF north",
            "cone-hill-cuboid-sdf",
        ] {
            assert_eq!(role(name), cuboid, "{name}");
        }
        let hole = Ok(Role::Subtracted(Shape::Cuboid));
        assert_eq!(role("shaft-cuboid-sdf-sub.002"), hole);
        for name in ["tank-water.002", "honey-fluid", "tank-water-complex"] {
            assert_eq!(role(name), Ok(Role::Fluid { simple: false }), "{name}");
        }
        let simple = Ok(Role::Fluid { simple: true });
        assert_eq!(role("tank-water-simple.001"), simple);
        assert!(role("water-simple-complex").is_err());
        assert_eq!(role("spring-water-source.001"), Ok(Role::Source));
        assert_eq!(role("pit-water-remover"), Ok(Role::Remover));
        assert!(role("water-source-remover").is_err());
        assert_eq!(role("garden-snow.002"), Ok(Role::Snow));
        assert_eq!(role("beach-sand"), Ok(Role::Snow));
        assert!(is_sand("beach-sand.001") && !is_sand("garden-snow"));
        assert_eq!(role("snowman"), Ok(Role::Visual));
        assert_eq!(role("sandbox"), Ok(Role::Visual));
        assert_eq!(role("spider-web-string.001"), Ok(Role::Strings));
        assert_eq!(role("stringy"), Ok(Role::Visual));
        // Without water, those are ordinary words.
        assert_eq!(role("light-source"), Ok(Role::Visual));
        assert_eq!(role("ground-colvis"), Ok(Role::Collider { visible: true }));
        assert_eq!(role("wall-col.012"), Ok(Role::Collider { visible: false }));
    }

    #[test]
    fn col_makes_a_carvable_shape_invisible() {
        let cone = |visible| {
            Ok(Role::Carvable {
                shape: Shape::Cone,
                visible,
                inset: false,
            })
        };
        assert_eq!(role("cone-sdf-col"), cone(false));
        assert_eq!(role("tip-col-cone-sdf.002"), cone(false));
        assert_eq!(role("cone-sdf-colvis"), cone(true));
        let mesh = Role::Carvable {
            shape: Shape::Mesh,
            visible: true,
            inset: false,
        };
        assert_eq!(role("statue-mesh-sdf.001"), Ok(mesh));
        assert_eq!(role("column-cone-sdf"), cone(true));
    }

    #[test]
    fn a_shape_can_be_set_into_others_or_cut_out_of_them() {
        let window = Role::Carvable {
            shape: Shape::Cuboid,
            visible: true,
            inset: true,
        };
        assert_eq!(role("window-cuboid-sdf-inset.001"), Ok(window));
        let hole = Ok(Role::Subtracted(Shape::Mesh));
        assert_eq!(role("arch-mesh-sdf-sub"), hole);
        assert!(role("arch-mesh-sdf-sub-inset").is_err());
        assert_eq!(role("inset"), Ok(Role::Visual));
    }

    #[test]
    fn names_without_a_marker_are_visual_only() {
        for name in [
            "",
            "Cube.001",
            "column",
            "collie",
            "tower-cuboid",
            "sdfish",
            "a-sub",
            "simple",
        ] {
            assert_eq!(role(name), Ok(Role::Visual), "{name}");
        }
    }

    #[test]
    fn unclear_sdf_markers_are_errors() {
        for name in ["sdf", "cilinder-sdf", "sdf-cuboid", "cuboid-sdf-cone-sdf"] {
            assert!(role(name).is_err(), "{name}");
        }
    }
}
