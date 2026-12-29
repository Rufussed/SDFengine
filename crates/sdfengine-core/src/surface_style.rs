//! The five ways a carvable object's surface can look, from smooth to faceted. Objects choose one with the
//! custom property `surface`, and can have another where they are cut or broken, with `inside_surface`.
//!
//! Two of them only change how the grid is drawn, which is up to the game. Two change the shape of cuts, see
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
    /// Cuts and cracks have pointed teeth like those of glass, whatever the substance.
    Jagged,
}

/// What they are called in the custom property.
const NAMES: [(&str, SurfaceStyle); 5] = [
    ("smooth", SurfaceStyle::Smooth),
    ("flat", SurfaceStyle::FlatShaded),
    ("faceted", SurfaceStyle::Faceted),
    ("chiselled", SurfaceStyle::Chiselled),
    ("jagged", SurfaceStyle::Jagged),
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

/// The styles of one object.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct SurfaceStyles {
    /// That of the surface it had at first. Never one that is only about cuts.
    pub outside: SurfaceStyle,
    /// That of what a cut or a break lays open, and of the shape of those.
    pub inside: SurfaceStyle,
}

impl SurfaceStyles {
    /// From what an object asks for. The inside is like the outside unless it says otherwise.
    pub fn new(surface: SurfaceStyle, inside: Option<SurfaceStyle>) -> Self {
        Self {
            outside: match surface {
                SurfaceStyle::Chiselled | SurfaceStyle::Jagged => SurfaceStyle::Smooth,
                drawn => drawn,
            },
            inside: inside.unwrap_or(surface),
        }
    }

    pub fn differ(self) -> bool {
        self.outside != self.inside
    }
}
