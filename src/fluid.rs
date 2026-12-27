//! The fluids that a space can be full of. Objects name one with the custom property `fluid`, and can
//! differ from it with `viscosity` and `density`. See `properties.rs`.
//!
//! So far this is only read from scenes: whatever is asked for, it flows and looks like water.

/// How a fluid flows. Both numbers are relative to water, which makes that 1 and 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fluid {
    /// How many times thicker than water it is. Water's own viscosity is about 1 mPa·s, so this is
    /// also the number found in tables.
    pub viscosity: f32,
    /// How many times heavier than water it is.
    pub density: f32,
}

impl Default for Fluid {
    fn default() -> Self {
        Self::WATER
    }
}

impl Fluid {
    pub const WATER: Self = Self {
        viscosity: 1.0,
        density: 1.0,
    };

    /// The fluids that have a name. A new one only needs a line here, and one in
    /// `docs/blender-naming.md`. Real ones vary a lot, with temperature above all.
    const NAMED: [(&str, Self); 4] = [
        ("water", Self::WATER),
        (
            "oil",
            Self {
                viscosity: 100.0,
                density: 0.9,
            },
        ),
        (
            "honey",
            Self {
                viscosity: 5_000.0,
                density: 1.4,
            },
        ),
        (
            "lava",
            Self {
                viscosity: 100_000.0,
                density: 2.7,
            },
        ),
    ];

    /// Finds a fluid by its name. Capitals don't matter.
    pub fn named(name: &str) -> Option<Self> {
        let same = |(known, _): &&(&str, Self)| known.eq_ignore_ascii_case(name.trim());
        Self::NAMED.iter().find(same).map(|(_, fluid)| *fluid)
    }

    /// The names of all of them, for telling modellers.
    pub fn names() -> String {
        Self::NAMED.map(|(name, _)| name).join(", ")
    }
}
