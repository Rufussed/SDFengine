//! The parts of a creature that DungeonBuilder made, such as the spiderCreature. A scene holds them as ordinary carvable
//! objects, whose names say what they are: `spider-femur-L1-mesh-sdf`. Each has its origin at the joint that it
//! turns about. This only remembers which body is which part. What moves them is in `rapier/spider.rs`.

use crate::{
    collections::{HashMap, HashSet},
    physics::World,
};
use glam::{Mat4, Quat, Vec3};

/// The word that the names of her parts start with, and the name of the object that all of one hang on.
const PREFIX: &str = "spider";
const ROOT: &str = "spidercreature";

/// An object of a level that is part of a creature.
#[derive(Clone, Debug)]
pub struct RigPart {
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

/// What a body is of a creature. All that is left of a part that was cut has the same segment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bone {
    pub creature: usize,
    /// The number of the segment of its rig, all of which moves as one.
    pub segment: usize,
    /// Where the body is, as that segment sees it.
    pub at: Vec3,
    pub turn: Quat,
}

/// Every body that is a part of a creature which moves.
#[derive(Default)]
pub(crate) struct Bones {
    pub of: HashMap<u32, Bone>,
    /// The bodies of the creatures that hold themselves up now, without what came off: that is rubble like any other.
    /// Buildings and the ground don't get in the way of their limbs, as they know where they put them.
    pub held: HashSet<u32>,
}

impl Bones {
    /// Whether a body is part of a creature that holds itself up, and still hangs on it.
    pub fn is_held(&self, id: u32) -> bool {
        self.held.contains(&id)
    }
}

/// The name of a part, without the marker and what comes after that, if this is one.
pub(crate) fn part_name(name: &str) -> Option<String> {
    let words: Vec<&str> = name.split(['-', '.']).collect();
    let (first, rest) = words.split_first()?;
    let marker = rest
        .iter()
        .position(|w| w.eq_ignore_ascii_case("mesh") || w.eq_ignore_ascii_case("sdf"))?;
    let is_part = first.eq_ignore_ascii_case(PREFIX) && marker > 0;
    is_part.then(|| rest[..marker].join("-"))
}

/// Whether everything that hangs on an object of this name is one creature.
pub(crate) fn is_root(name: &str) -> bool {
    name.to_lowercase().starts_with(ROOT)
}

impl RigPart {
    pub(crate) fn new(creature: usize, name: String, carvable: usize, matrix: Mat4) -> Self {
        let (_, turn, at) = matrix.to_scale_rotation_translation();
        Self {
            creature,
            name,
            carvable,
            at,
            turn,
        }
    }
}

impl World {
    /// Tells what broke off a part which part that is.
    pub(crate) fn pass_on_bones(&mut self, old: u32, chunks: &[(u32, Vec3)]) {
        if let Some(bone) = self.bones.of.remove(&old) {
            for &(id, shift) in chunks {
                let at = bone.at + bone.turn * shift;
                self.bones.of.insert(id, Bone { at, ..bone });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_known_by_their_names() {
        let of = |name| part_name(name);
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
        assert!(is_root("spiderCreature.002") && !is_root("spider-body-mesh-sdf"));
    }
}
