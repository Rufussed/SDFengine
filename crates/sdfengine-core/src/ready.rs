//! Ready-made substances, which an object can be swapped to as a whole: how it behaves, and the look that goes with
//! that. SDFify has the same ones with the same numbers, in `tools/sdfify/ready_made.py`.
//!
//! To add one, write an entry into [`READY`]. Editors list them in that order.

use crate::{level::Finish, substance::Substance, surface::Surface};
use glam::Vec3;

pub struct Ready {
    /// What it is called when it is saved, so a new name loses that.
    pub name: &'static str,
    pub breaks_like: Substance,
    /// What is different from what it breaks like, by the names in [`TRAITS`](crate::behaviour::TRAITS).
    pub values: &'static [(&'static str, f32)],
    /// Linear red, green and blue.
    color: [f32; 3],
    /// The pattern that it is drawn with.
    finish: Finish,
    roughness: f32,
}

/// One that the engine has a pattern for, which is all that is different about it.
const fn own(name: &'static str, like: Substance, color: [f32; 3], finish: Finish) -> Ready {
    Ready {
        name,
        breaks_like: like,
        values: &[],
        color,
        finish,
        roughness: 0.9,
    }
}

pub const READY: &[Ready] = &[
    own(
        "concrete",
        Substance::Concrete,
        [0.42, 0.41, 0.39],
        Finish::Concrete,
    ),
    own(
        "stone",
        Substance::Concrete,
        [0.50, 0.46, 0.38],
        Finish::Stone,
    ),
    own("glass", Substance::Glass, [0.42, 0.66, 0.80], Finish::Glass),
    own("wood", Substance::Wood, [0.23, 0.13, 0.065], Finish::Wood),
    own("iron", Substance::Iron, [0.085, 0.088, 0.095], Finish::Iron),
    own("snow", Substance::Snow, [0.80, 0.88, 1.0], Finish::Snow),
    own("sand", Substance::Sand, [0.50, 0.36, 0.20], Finish::Sand),
    Ready {
        name: "straw",
        breaks_like: Substance::Wood,
        values: &[
            ("strength", 300.0),
            ("crumble", 0.9),
            ("density", 0.1),
            ("flammable", 4.0),
        ],
        color: [0.62, 0.45, 0.16],
        finish: Finish::Plain,
        roughness: 1.0,
    },
    Ready {
        name: "ice",
        breaks_like: Substance::Glass,
        values: &[
            ("strength", 1000.0),
            ("crumble", 0.6),
            ("density", 0.92),
            ("surface_friction", 0.05),
        ],
        color: [0.55, 0.74, 0.84],
        finish: Finish::Plain,
        roughness: 0.08,
    },
    Ready {
        name: "jelly",
        breaks_like: Substance::Concrete,
        values: &[
            ("density", 1.0),
            ("flex", 0.3),
            ("elastic", 30.0),
            ("tears_at", 2.2),
        ],
        color: [0.16, 0.62, 0.10],
        finish: Finish::Plain,
        roughness: 0.2,
    },
    Ready {
        name: "rubber",
        breaks_like: Substance::Concrete,
        values: &[
            ("density", 1.1),
            ("flex", 0.2),
            ("elastic", 1000.0),
            ("tears_at", 4.0),
        ],
        color: [0.05, 0.05, 0.055],
        finish: Finish::Plain,
        roughness: 0.6,
    },
];

impl Ready {
    /// The place in [`READY`] of the one with this name.
    pub fn named(name: &str) -> Option<usize> {
        READY.iter().position(|ready| ready.name == name)
    }

    pub fn is_soft(&self) -> bool {
        self.says("flex")
    }

    /// Whether it has a value of its own for one of the traits.
    pub(crate) fn says(&self, name: &str) -> bool {
        self.values.iter().any(|(own, _)| *own == name)
    }

    /// What it looks like on the outside.
    pub fn surface(&self) -> Surface {
        Surface {
            color: Vec3::from(self.color),
            finish: self.finish,
            roughness: self.roughness,
            ..Surface::default()
        }
    }

    /// The same where it is cut, or `None` if the engine has a pattern for that.
    pub fn inside(&self) -> Option<Surface> {
        (self.finish == Finish::Plain).then(|| self.surface())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behaviour::TRAITS;

    #[test]
    fn all_values_are_traits_within_their_limits() {
        for ready in READY {
            for (name, value) in ready.values {
                let of = TRAITS.iter().find(|of| of.name == *name);
                let of = of.unwrap_or_else(|| panic!("{} has no {name}", ready.name));
                assert!(
                    (of.least..=of.most).contains(value),
                    "{} {name}",
                    ready.name
                );
            }
            let same = READY.iter().filter(|other| other.name == ready.name);
            assert_eq!(same.count(), 1, "{}", ready.name);
        }
    }
}
