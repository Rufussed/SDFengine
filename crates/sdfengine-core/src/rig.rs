//! The parts of a creature in a level, such as the spiderCreature that DungeonBuilder makes. A scene holds them as ordinary
//! carvable objects, whose names say what they are: `spider-femur-L1-mesh-sdf`. All of one creature hang on an object like
//! `spiderCreature`, and each part has its origin at the joint that it turns about.
//!
//! Which kinds there are is up to whoever reads the level, see [`Level::from_glb_with`](crate::level::Level::from_glb_with).
//! What moves them isn't known here.

use glam::{Mat4, Quat, Vec3};

/// The names of all of a creature hang on an object with the name of its kind and this.
const ROOT: &str = "creature";

/// An object of a level that is part of a creature.
#[derive(Clone, Debug)]
pub struct RigPart {
    /// The word that the names of its parts start with, such as `spider`.
    pub kind: &'static str,
    /// Which creature of the level it is part of. Those that hang on nothing are all one.
    pub creature: usize,
    /// `body`, `femur-L1`, `neck-3` and so on.
    pub name: String,
    /// Its number among the carvable objects.
    pub carvable: usize,
    /// Where its origin is in the level, and how it is turned.
    pub at: Vec3,
    pub turn: Quat,
}

/// The name of a part, without the marker and what comes after that, if this is one.
pub(crate) fn part_name(name: &str, kinds: &[&'static str]) -> Option<(&'static str, String)> {
    let words: Vec<&str> = name.split(['-', '.']).collect();
    let (first, rest) = words.split_first()?;
    let marker = rest
        .iter()
        .position(|w| w.eq_ignore_ascii_case("mesh") || w.eq_ignore_ascii_case("sdf"))?;
    let kind = kinds.iter().find(|kind| first.eq_ignore_ascii_case(kind))?;
    (marker > 0).then(|| (*kind, rest[..marker].join("-")))
}

/// Whether everything that hangs on an object of this name is one creature.
pub(crate) fn is_root(name: &str, kinds: &[&str]) -> bool {
    let name = name.to_lowercase();
    let is_of = |kind: &&str| {
        name.strip_prefix(*kind)
            .is_some_and(|rest| rest.starts_with(ROOT))
    };
    kinds.iter().any(is_of)
}

impl RigPart {
    pub(crate) fn new(
        kind: &'static str,
        creature: usize,
        name: String,
        carvable: usize,
        matrix: Mat4,
    ) -> Self {
        let (_, turn, at) = matrix.to_scale_rotation_translation();
        Self {
            kind,
            creature,
            name,
            carvable,
            at,
            turn,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_known_by_their_names() {
        let kinds = ["spider"];
        let of = |name| part_name(name, &kinds).map(|(_, part)| part);
        assert_eq!(of("spider-femur-L1-mesh-sdf").as_deref(), Some("femur-L1"));
        assert_eq!(
            of("spider-neck-10-mesh-sdf.001").as_deref(),
            Some("neck-10")
        );
        assert_eq!(
            of("spider-hourglass-mesh-sdf-inset").as_deref(),
            Some("hourglass")
        );
        assert_eq!(of("spider-web"), None);
        assert_eq!(of("wall-cuboid-sdf"), None);
        assert!(is_root("spiderCreature.002", &kinds) && !is_root("spider-body-mesh-sdf", &kinds));
    }
}
