//! The four ways a carvable object's surface can look, from smooth to faceted. Objects choose one with the
//! custom property `surface`.
//!
//! Two of them only change how the grid is drawn, which is up to the game. One changes the shape of cuts, see
//! `chisel.rs`.

/// A box or a cylinder that nothing has cut is drawn exactly, so its sides look the same in all of these.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum SurfaceStyle {
    /// Light rolls over the surface without edges.
    #[default]
    Smooth,
    /// Every cell of the grid is lit as if it were flat. The shape stays smooth, so outlines still do too.
    FlatShaded,
    /// The surface is made of flat triangles, about a cell in size, and so are its outlines and shadows.
    Faceted,
    /// Cuts and cracks have big flat sides, whatever the substance.
    Chiselled,
}

/// What they are called in the custom property.
const NAMES: [(&str, SurfaceStyle); 4] = [
    ("smooth", SurfaceStyle::Smooth),
    ("flat", SurfaceStyle::FlatShaded),
    ("faceted", SurfaceStyle::Faceted),
    ("chiselled", SurfaceStyle::Chiselled),
];

impl SurfaceStyle {
    pub fn named(name: &str) -> Option<Self> {
        let found = NAMES.iter().find(|(own, _)| own.eq_ignore_ascii_case(name));
        found.map(|(_, style)| *style)
    }

    /// All names, for a message.
    pub fn names() -> String {
        NAMES.map(|(name, _)| name).join(", ")
    }
}
