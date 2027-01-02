//! Custom properties that objects have been given in Blender. They are exported along with the
//! object if Custom Properties is ticked. `docs/blender-naming.md` lists them for modellers.

use crate::{
    bonds::{self, Bonds, SIDES},
    elastic::Elasticity,
    fade::OwnFade,
    flip,
    fluid::Fluid,
    hinges::{Hanging, Side},
    level::Inside,
    patch_gun::{PatchLimits, USUAL_LIMITS},
    substance::Substance,
    surface_style::{SurfaceStyle, SurfaceStyles},
};
use glam::Vec3;
use serde_json::Value;

/// Strengths have to be in this range, in metres.
const STRENGTHS: std::ops::RangeInclusive<f64> = 1.0..=1e6;
const CRUMBLES: std::ops::RangeInclusive<f64> = 0.0..=1.0;
/// Images can't be smaller or bigger than this, in metres.
const TEXTURE_SIZES: std::ops::RangeInclusive<f64> = 0.01..=1000.0;
const FRICTIONS: std::ops::RangeInclusive<f64> = 0.0..=5.0;
/// Cells can't be smaller or bigger than this, in metres.
const CELL_SIZES: std::ops::RangeInclusive<f64> = 0.01..=2.0;
/// Limits for debris that fades, in cubic metres, and how long that can take, in seconds.
const FADE_VOLUMES: std::ops::RangeInclusive<f64> = 0.0..=1e6;
const FADE_SECONDS: std::ops::RangeInclusive<f64> = 0.1..=3600.0;
/// How big patches may be asked to get, in metres.
const PATCH_SIZES: std::ops::RangeInclusive<f64> = 0.5..=20.0;
/// How hard elastic things are to stretch, in kilopascals, and how far they go before they tear.
const STIFFNESSES: std::ops::RangeInclusive<f64> = 5.0..=5000.0;
const STRETCHES: std::ops::RangeInclusive<f64> = 1.1..=10.0;
/// How thick strings can be, in metres.
const DIAMETERS: std::ops::RangeInclusive<f64> = 0.002..=1.0;
/// How much longer, or shorter, than the way between their ends they can be, as a share of that.
const SLACKS: std::ops::RangeInclusive<f64> = -0.5..=3.0;
/// How sticky strings can be, in newtons for each metre.
const STICKINESSES: std::ops::RangeInclusive<f64> = 0.0..=100_000.0;
const IMPRINTS: std::ops::RangeInclusive<f64> = 0.0..=1.0;
const HINGE_FRICTIONS: std::ops::RangeInclusive<f64> = 0.0..=1000.0;
/// Fluids can't be thinner or thicker, or lighter or heavier than this. Both are relative to water.
const VISCOSITIES: std::ops::RangeInclusive<f64> = 0.01..=1e9;
/// Litres per minute of a water source, and how fast they can come out, in metres per second.
const FLOWS: std::ops::RangeInclusive<f64> = 1.0..=1e7;
const WATER_SPEEDS: std::ops::RangeInclusive<f64> = 0.1..=30.0;
/// How many times as fast as wood something can burn.
const FLAMMABILITIES: std::ops::RangeInclusive<f64> = 0.0..=20.0;
const DENSITIES: std::ops::RangeInclusive<f64> = 0.01..=20.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    /// `substance`: the name of what it is made of. What that says is in the others already. See `own_substances.rs`.
    pub substance: Option<String>,
    /// `cell_size`: how fine the object's grid is, in metres. For water, that of the simulation.
    pub cell_size: Option<f32>,
    /// `strength`: how much it can carry, as the height in metres of a pillar of the same stuff that
    /// would crush its own base. See `substance.rs`.
    pub strength: Option<f32>,
    /// `crumble`: how it breaks, from 0 for one clean break to 1 for many small pieces.
    pub crumble: Option<f32>,
    /// `flammable`: how fast it burns, where wood has 1. It can't burn at 0. See `fire.rs`.
    pub flammable: Option<f32>,
    /// `breaks_like`: what it is made of as far as the physics is concerned, if that isn't up to the name of
    /// its material.
    pub breaks_like: Option<Substance>,
    /// `density`: mass of a cubic metre, where concrete has 1. In the file, water has 1.
    pub density: Option<f32>,
    /// `elastic`: makes it stretch and wobble, and says how hard that is, in kilopascals. `tears_at` is how many times
    /// its length it can be stretched to. See `elastic.rs`.
    pub elastic: Option<Elasticity>,
    /// `string_diameter`: how thick strings are, in metres. See `strings.rs`.
    pub string_diameter: Option<f32>,
    /// `string_slack`: how much longer they are than the way between their ends, as a share of that.
    pub string_slack: Option<f32>,
    /// `stickiness`: how hard something has to be pulled to come off a metre of string, in newtons.
    pub stickiness: Option<f32>,
    /// `friction`: makes it a block that is laid on others, and not fused to them. What it takes to
    /// slide it, as a share of what presses on it. See `masonry.rs`.
    pub friction: Option<f32>,
    /// `surface_friction`: how well things and feet hold on to its surface, without making it such a block. 0.6 is as
    /// usual, and ice has 0.05. Of two things that touch, the more slippery one counts.
    pub surface_friction: Option<f32>,
    /// `imprint`: how well it takes prints, from 0 for not at all to 1 for crisp ones. See `imprint.rs`.
    pub imprint: Option<f32>,
    /// `hinge`: makes it a door that hangs by its `left` or `right` side. `hinge_friction` says how hard it
    /// is to turn. See `hinges.rs`.
    pub hinge: Option<Hanging>,
    /// `surface` and `inside_surface`: whether it is smooth or faceted. See `surface_style.rs`.
    pub style: SurfaceStyles,
    /// `inside_material` and `inside_color`: what it looks like where it is cut or broken.
    pub inside: Option<Inside>,
    /// `texture_size`: how many metres an image covers on it, if that isn't up to its texture mapping.
    pub texture_size: Option<f32>,
    /// `bond_left`, `bond_right`, `bond_front`, `bond_back`, `bond_top` and `bond_bottom`: whether that
    /// side is fused to what it touches.
    pub bonds: Bonds,
    /// `fluid`, `viscosity` and `density`: what a space is full of. The first names one of the usual
    /// fluids, and the other two replace its numbers. `None` if none of them is there.
    pub fluid: Option<Fluid>,
    /// `water_source`: makes it a source of this many litres of water per minute. See `springs.rs`.
    pub water_source: Option<f32>,
    /// `water_speed`: how fast that comes out, in metres per second.
    pub water_speed: Option<f32>,
    /// `water_side`: the side that it comes out of, as a direction along the object's own axes.
    /// `None` if it is `all` of them.
    pub water_side: Option<Vec3>,
}

impl Properties {
    /// Reads the properties of an object in a GLB. Those that the game doesn't know are left alone.
    pub fn read(extras: &gltf::json::Extras) -> Result<Self, String> {
        let Some(raw) = extras else {
            return Ok(Self::default());
        };
        Self::from_json(&serde_json::from_str(raw.get()).map_err(|e| e.to_string())?)
    }

    /// Reads them from what is in the file, or from that and a substance. See `own_substances.rs`.
    pub fn from_json(all: &Value) -> Result<Self, String> {
        let mut properties = Self::default();
        properties.cell_size = cell_size(all)?;
        let substance = all.get("substance").and_then(Value::as_str);
        properties.substance = substance.map(str::to_owned);
        if let Some(like) = all.get("breaks_like") {
            let known = like.as_str().and_then(Substance::named);
            let names = Substance::names();
            let known = known.ok_or(format!("needs a breaks_like that is one of {names}"))?;
            properties.breaks_like = Some(known);
        }
        if let Some(strength) = all.get("strength") {
            let strength = strength.as_f64().filter(|s| STRENGTHS.contains(s));
            let strength = strength.ok_or("needs a strength between 1 and 1000000 metres")?;
            properties.strength = Some(strength as f32);
        }
        if let Some(crumble) = all.get("crumble") {
            let crumble = crumble.as_f64().filter(|c| CRUMBLES.contains(c));
            properties.crumble = Some(crumble.ok_or("needs a crumble between 0 and 1")? as f32);
        }
        if let Some(flammable) = all.get("flammable") {
            let flammable = flammable.as_f64().filter(|f| FLAMMABILITIES.contains(f));
            let flammable = flammable.ok_or("needs a flammable between 0 and 20")?;
            properties.flammable = Some(flammable as f32);
        }
        if let Some(stiffness) = all.get("elastic") {
            let stiffness = stiffness.as_f64().filter(|s| STIFFNESSES.contains(s));
            let stiffness = stiffness.ok_or("needs an elastic between 5 and 5000 kilopascals")?;
            let mut elastic = Elasticity {
                stiffness: stiffness as f32,
                ..Default::default()
            };
            if let Some(tears) = all.get("tears_at") {
                let tears = tears.as_f64().filter(|t| STRETCHES.contains(t));
                elastic.tears_at = tears.ok_or("needs a tears_at between 1.1 and 10")? as f32;
            }
            // It was called `softness` for a few hours.
            if let Some(flex) = all.get("flex").or_else(|| all.get("softness")) {
                let flex = flex.as_f64().filter(|s| (0.0..=1.0).contains(s));
                elastic.flex = flex.ok_or("needs a flex between 0 and 1")? as f32;
            }
            properties.elastic = Some(elastic);
        }
        if let Some(thread) = all.get("string_diameter") {
            let thread = thread.as_f64().filter(|t| DIAMETERS.contains(t));
            let thread = thread.ok_or("needs a string_diameter between 0.002 and 1 metres")?;
            properties.string_diameter = Some(thread as f32);
        }
        if let Some(slack) = all.get("string_slack") {
            let slack = slack.as_f64().filter(|s| SLACKS.contains(s));
            let slack = slack.ok_or("needs a string_slack between -0.5 and 3")?;
            properties.string_slack = Some(slack as f32);
        }
        if let Some(sticky) = all.get("stickiness") {
            let sticky = sticky.as_f64().filter(|s| STICKINESSES.contains(s));
            let sticky =
                sticky.ok_or("needs a stickiness between 0 and 100000 newtons per metre")?;
            properties.stickiness = Some(sticky as f32);
        }
        if let Some(friction) = all.get("friction") {
            let friction = friction.as_f64().filter(|f| FRICTIONS.contains(f));
            let friction = friction.ok_or("needs a friction between 0 and 5")?;
            properties.friction = Some(friction as f32);
        }
        if let Some(friction) = all.get("surface_friction") {
            let friction = friction.as_f64().filter(|f| FRICTIONS.contains(f));
            let friction = friction.ok_or("needs a surface_friction between 0 and 5")?;
            properties.surface_friction = Some(friction as f32);
        }
        if let Some(imprint) = all.get("imprint") {
            let imprint = imprint.as_f64().filter(|i| IMPRINTS.contains(i));
            let imprint = imprint.ok_or("needs an imprint between 0 and 1")?;
            properties.imprint = Some(imprint as f32);
        }
        if let Some(size) = all.get("texture_size") {
            let size = size.as_f64().filter(|size| TEXTURE_SIZES.contains(size));
            let size = size.ok_or("needs a texture_size between 0.01 and 1000 metres")?;
            properties.texture_size = Some(size as f32);
        }
        let surface = read_style(&all, "surface")?.unwrap_or_default();
        properties.style = SurfaceStyles::new(surface, read_style(&all, "inside_surface")?);
        if let Some(hinge) = all.get("hinge") {
            let side = hinge.as_str().and_then(Side::named);
            let mut hanging = Hanging::by(side.ok_or("needs a hinge that is left or right")?);
            if let Some(friction) = all.get("hinge_friction") {
                let friction = friction.as_f64().filter(|f| HINGE_FRICTIONS.contains(f));
                let friction = friction.ok_or("needs a hinge_friction between 0 and 1000")?;
                hanging.friction = friction as f32;
            }
            properties.hinge = Some(hanging);
        }
        properties.inside = read_inside(all)?;
        for (off, (key, ..)) in properties.bonds.off.iter_mut().zip(SIDES) {
            if let Some(value) = all.get(key) {
                *off = !read_switch(value)
                    .ok_or_else(|| format!("needs a {key} that is on or off"))?;
            }
        }
        properties.fluid = read_fluid(all)?;
        if let Some(flow) = all.get("water_source") {
            let flow = flow.as_f64().filter(|f| FLOWS.contains(f));
            let flow =
                flow.ok_or("needs a water_source between 1 and 10000000 litres per minute")?;
            properties.water_source = Some(flow as f32);
        }
        if let Some(speed) = all.get("water_speed") {
            let speed = speed.as_f64().filter(|s| WATER_SPEEDS.contains(s));
            let speed = speed.ok_or("needs a water_speed between 0.1 and 30 metres per second")?;
            properties.water_speed = Some(speed as f32);
        }
        if let Some(side) = all.get("water_side") {
            let problem = "needs a water_side that is all, top, bottom, left, right, front or back";
            properties.water_side = match side.as_str().ok_or(problem)? {
                "all" => None,
                side => Some(bonds::side(side).ok_or(problem)?),
            };
        }
        // The same property says how heavy a fluid is, which has checked it.
        if let Some(density) = all.get("density").and_then(Value::as_f64) {
            properties.density = Some(density as f32 * flip::DENSITY);
        }
        Ok(properties)
    }
}

fn cell_size(all: &Value) -> Result<Option<f32>, String> {
    read_cell(all, "cell_size")
}

fn read_cell(all: &Value, key: &str) -> Result<Option<f32>, String> {
    let Some(size) = all.get(key) else {
        return Ok(None);
    };
    let size = size.as_f64().filter(|size| CELL_SIZES.contains(size));
    let size = size.ok_or_else(|| format!("needs a {key} between 0.01 and 2 metres"))?;
    Ok(Some(size as f32))
}

/// Reads the `cell_size` of the scene itself, for carvable objects that have none of their own.
pub fn read_scene_cell(extras: &gltf::json::Extras) -> Result<Option<f32>, String> {
    let Some(raw) = extras else {
        return Ok(None);
    };
    cell_size(&serde_json::from_str(raw.get()).map_err(|e| e.to_string())?)
}

/// Reads the `water_cell_size` of the scene, for complex water that doesn't have its own.
pub fn read_scene_water_cell(extras: &gltf::json::Extras) -> Result<Option<f32>, String> {
    let Some(raw) = extras else {
        return Ok(None);
    };
    let all = serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
    read_cell(&all, "water_cell_size")
}

/// Reads the properties of the scene that are about debris: `fade_volume`, below which debris fades, and `fade_seconds`,
/// how long that takes. See `fade.rs`.
pub fn read_fade(extras: &gltf::json::Extras) -> Result<OwnFade, String> {
    let Some(raw) = extras else {
        return Ok(OwnFade::default());
    };
    let all: Value = serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
    let mut own = OwnFade::default();
    if let Some(volume) = all.get("fade_volume") {
        let volume = volume.as_f64().filter(|v| FADE_VOLUMES.contains(v));
        let volume = volume.ok_or("needs a fade_volume between 0 and 1000000 cubic metres")?;
        own.volume = Some(volume as f32);
    }
    if let Some(seconds) = all.get("fade_seconds") {
        let seconds = seconds.as_f64().filter(|s| FADE_SECONDS.contains(s));
        let seconds = seconds.ok_or("needs a fade_seconds between 0.1 and 3600")?;
        own.seconds = Some(seconds as f32);
    }
    Ok(own)
}

/// Reads two more properties of the scene itself, `patch_radius` and `patch_depth`: how big patches can get.
/// See `patch_gun.rs`.
pub fn read_patch_limits(extras: &gltf::json::Extras) -> Result<PatchLimits, String> {
    let mut limits = USUAL_LIMITS;
    let Some(raw) = extras else {
        return Ok(limits);
    };
    let all: Value = serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
    for (key, limit) in [
        ("patch_radius", &mut limits.radius),
        ("patch_depth", &mut limits.depth),
    ] {
        if let Some(value) = all.get(key) {
            let value = value.as_f64().filter(|v| PATCH_SIZES.contains(v));
            let value = value.ok_or(format!("needs a {key} between 0.5 and 20 metres"))?;
            *limit = value as f32;
        }
    }
    Ok(limits)
}

/// The name of a material says what kind it is, as for the outside. The colour is linear.
fn read_inside(all: &Value) -> Result<Option<Inside>, String> {
    let [name, color] = ["inside_material", "inside_color"].map(|key| all.get(key));
    if name.or(color).is_none() {
        return Ok(None);
    }
    let material = match name {
        Some(name) => name
            .as_str()
            .ok_or("needs an inside_material that is a name")?,
        None => "",
    };
    let color = match color {
        Some(color) => {
            let parts = color
                .as_array()
                .filter(|parts| matches!(parts.len(), 3 | 4));
            let parts = parts.into_iter().flatten().take(3);
            let parts: Vec<f32> = parts
                .filter_map(|part| part.as_f64())
                .filter(|part| (0.0..=1.0).contains(part))
                .map(|part| part as f32)
                .collect();
            let [r, g, b] = parts[..] else {
                return Err("needs an inside_color of three numbers from 0 to 1".into());
            };
            Vec3::new(r, g, b)
        }
        None => Vec3::splat(0.4),
    };
    Ok(Some(Inside {
        material: material.into(),
        color,
    }))
}

fn read_style(all: &Value, key: &str) -> Result<Option<SurfaceStyle>, String> {
    let Some(style) = all.get(key) else {
        return Ok(None);
    };
    let known = style.as_str().and_then(SurfaceStyle::named);
    let names = SurfaceStyle::names();
    known
        .map(Some)
        .ok_or_else(|| format!("needs {key} to be one of {names}"))
}

/// A checkbox. Old versions of Blender only have numbers, so 1 and 0 will do as well.
fn read_switch(value: &Value) -> Option<bool> {
    match value.as_f64() {
        Some(1.0) => Some(true),
        Some(0.0) => Some(false),
        _ => value.as_bool(),
    }
}

fn read_fluid(all: &Value) -> Result<Option<Fluid>, String> {
    let [name, viscosity, density] = ["fluid", "viscosity", "density"].map(|key| all.get(key));
    if name.or(viscosity).or(density).is_none() {
        return Ok(None);
    }
    let mut fluid = Fluid::default();
    if let Some(name) = name {
        let known = name.as_str().and_then(Fluid::named);
        fluid = known.ok_or_else(|| format!("needs a fluid that is one of {}", Fluid::names()))?;
    }
    if let Some(viscosity) = viscosity {
        let viscosity = viscosity.as_f64().filter(|v| VISCOSITIES.contains(v));
        let viscosity = viscosity.ok_or("needs a viscosity between 0.01 and 1000000000")?;
        fluid.viscosity = viscosity as f32;
    }
    if let Some(density) = density {
        let density = density.as_f64().filter(|d| DENSITIES.contains(d));
        fluid.density = density.ok_or("needs a density between 0.01 and 20")? as f32;
    }
    Ok(Some(fluid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fade::FadeRule;

    #[test]
    fn a_scene_can_have_its_own_patch_limits() {
        let read = |text: &str| {
            let raw = serde_json::value::RawValue::from_string(text.into()).unwrap();
            read_patch_limits(&Some(raw))
        };
        assert_eq!(read(r#"{"fade_volume": 1}"#), Ok(USUAL_LIMITS));
        let expected = PatchLimits {
            radius: 4.5,
            ..USUAL_LIMITS
        };
        assert_eq!(read(r#"{"patch_radius": 4.5}"#), Ok(expected));
        assert!(read(r#"{"patch_radius": 0}"#).is_err());
        assert!(read(r#"{"patch_depth": "deep"}"#).is_err());
    }

    #[test]
    fn a_scene_can_have_its_own_fade_rule() {
        let read = |text: &str| {
            let raw = serde_json::value::RawValue::from_string(text.into()).unwrap();
            read_fade(&Some(raw))
        };
        // Castles have a limit of their own in the game, which stays if only the time is changed.
        let castle = FadeRule::under(8.0);
        let changed = |text: &str| read(text).unwrap().change(castle);
        assert_eq!(changed(r#"{"something": 1}"#), castle);
        let slower = castle.lasting(9.0);
        assert_eq!(changed(r#"{"fade_seconds": 9}"#), slower);
        let small = r#"{"fade_volume": 5, "fade_seconds": 3.5}"#;
        assert_eq!(changed(small), FadeRule::under(5.0).lasting(3.5));
        assert!(read(r#"{"fade_volume": -1}"#).is_err());
        assert!(read(r#"{"fade_seconds": "fast"}"#).is_err());
    }

    #[test]
    fn a_scene_can_have_its_own_cell_size() {
        let read = |text: &str| {
            let raw = serde_json::value::RawValue::from_string(text.into()).unwrap();
            read_scene_cell(&Some(raw))
        };
        assert_eq!(read_scene_cell(&None), Ok(None));
        assert_eq!(read(r#"{"fade_volume": 5}"#), Ok(None));
        assert_eq!(read(r#"{"cell_size": 0.25}"#), Ok(Some(0.25)));
        assert!(read(r#"{"cell_size": 3}"#).is_err());
    }

    fn read(text: &str) -> Result<Properties, String> {
        let raw = serde_json::value::RawValue::from_string(text.into()).unwrap();
        Properties::read(&Some(raw))
    }

    #[test]
    fn reads_the_properties_it_knows() {
        assert_eq!(Properties::read(&None), Ok(Properties::default()));
        let fine = read(r#"{"cell_size": 0.1, "someone_elses": [1, 2]}"#).unwrap();
        assert_eq!(fine.cell_size, Some(0.1));
        assert_eq!(read(r#"{"strength": 500}"#).unwrap().strength, Some(500.0));
        assert!(read(r#"{"strength": -1}"#).is_err());
        assert_eq!(read(r#"{"crumble": 0}"#).unwrap().crumble, Some(0.0));
        assert!(read(r#"{"crumble": 1.5}"#).is_err());
        assert_eq!(read(r#"{"flammable": 0.5}"#).unwrap().flammable, Some(0.5));
        assert!(read(r#"{"flammable": -1}"#).is_err());
        assert_eq!(read(r#"{"friction": 0.6}"#).unwrap().friction, Some(0.6));
        assert!(read(r#"{"friction": -1}"#).is_err());
        let ice = read(r#"{"surface_friction": 0.05}"#).unwrap();
        assert_eq!((ice.friction, ice.surface_friction), (None, Some(0.05)));
        assert!(read(r#"{"surface_friction": "ice"}"#).is_err());
        let style = |text| read(text).map(|p| p.style);
        let both = |outside, inside| Ok(SurfaceStyles { outside, inside });
        use SurfaceStyle::{Faceted, FlatShaded, Jagged, Smooth};
        assert_eq!(style("{}"), both(Smooth, Smooth));
        // One choice is for both, as far as it can be.
        let one = style(r#"{"surface": "Flat"}"#);
        assert_eq!(one, both(FlatShaded, FlatShaded));
        let one = style(r#"{"surface": "jagged"}"#);
        assert_eq!(one, both(Smooth, Jagged));
        let two = style(r#"{"surface": "faceted", "inside_surface": "jagged"}"#);
        assert_eq!(two, both(Faceted, Jagged));
        let two = style(r#"{"surface": "faceted", "inside_surface": "smooth"}"#);
        assert_eq!(two, both(Faceted, Smooth));
        assert!(style(r#"{"surface": "shiny"}"#).is_err());
        assert!(style(r#"{"inside_surface": 2}"#).is_err());
        let hinge = |text| read(text).map(|p| p.hinge);
        let easy = Hanging::by(Side::Left);
        assert_eq!(hinge(r#"{"hinge": "left"}"#), Ok(Some(easy)));
        let stiff = Hanging {
            friction: 30.0,
            ..easy
        };
        let text = r#"{"hinge": "left", "hinge_friction": 30}"#;
        assert_eq!(hinge(text), Ok(Some(stiff)));
        assert!(hinge(r#"{"hinge": "top"}"#).is_err());
        assert!(hinge(r#"{"hinge": "left", "hinge_friction": -1}"#).is_err());
        assert!(read(r#"{"cell_size": 0}"#).is_err());
        assert!(read(r#"{"cell_size": "small"}"#).is_err());
    }

    #[test]
    fn the_inside_has_a_material_of_its_own() {
        let inside = |text| read(text).map(|p| p.inside);
        assert_eq!(inside(r#"{"strength": 1}"#), Ok(None));
        let red = r#"{"inside_material": "Red Concrete", "inside_color": [0.5, 0.25, 0]}"#;
        let expected = Inside {
            color: Vec3::new(0.5, 0.25, 0.0),
            material: "Red Concrete".into(),
        };
        assert_eq!(inside(red), Ok(Some(expected)));
        let plain = inside(r#"{"inside_color": [1, 0, 0, 1]}"#)
            .unwrap()
            .unwrap();
        assert_eq!((plain.color, plain.material), (Vec3::X, String::new()));
        assert!(inside(r#"{"inside_color": [1, 0]}"#).is_err());
        assert!(inside(r#"{"inside_color": [2, 0, 0]}"#).is_err());
        assert!(inside(r#"{"inside_material": 3}"#).is_err());
    }

    #[test]
    fn sides_are_fused_unless_they_are_switched_off() {
        let off = |text| {
            let off = read(text).unwrap().bonds.off;
            let names = SIDES.iter().zip(off).filter(|(_, off)| *off);
            names.map(|((name, ..), _)| *name).collect::<Vec<_>>()
        };
        assert!(off("{}").is_empty());
        assert!(off(r#"{"bond_left": true, "bond_top": 1}"#).is_empty());
        let some = r#"{"bond_left": false, "bond_top": 0, "bond_back": true}"#;
        assert_eq!(off(some), ["bond_left", "bond_top"]);
        assert!(read(r#"{"bond_left": "no"}"#).is_err());
        assert!(read(r#"{"bond_left": 0.5}"#).is_err());
    }

    #[test]
    fn anything_can_be_a_water_source() {
        let spring = r#"{"water_source": 1000, "water_speed": 2.5, "water_side": "front"}"#;
        let spring = read(spring).unwrap();
        assert_eq!(spring.water_source, Some(1000.0));
        assert_eq!(spring.water_speed, Some(2.5));
        assert_eq!(spring.water_side, Some(Vec3::Z));
        let all = read(r#"{"water_source": 5, "water_side": "all"}"#);
        assert_eq!(all.unwrap().water_side, None);
        assert!(read(r#"{"water_source": 0}"#).is_err());
        assert!(read(r#"{"water_speed": "fast"}"#).is_err());
        assert!(read(r#"{"water_side": "up"}"#).is_err());
    }

    #[test]
    fn fluids_have_a_name_and_numbers_of_their_own() {
        let fluid = |text| read(text).unwrap().fluid;
        let honey = Fluid::named("honey").unwrap();
        assert_eq!(fluid(r#"{"strength": 1}"#), None);
        assert_eq!(fluid(r#"{"fluid": "water"}"#), Some(Fluid::WATER));
        assert_eq!(fluid(r#"{"fluid": "Honey"}"#), Some(honey));
        // A number replaces the one that comes with the name, and leaves the other.
        let runny = fluid(r#"{"fluid": "honey", "viscosity": 50}"#).unwrap();
        assert_eq!((runny.viscosity, runny.density), (50.0, honey.density));
        // Without a name it starts from water.
        let heavy = fluid(r#"{"density": 13.5}"#).unwrap();
        assert_eq!((heavy.viscosity, heavy.density), (1.0, 13.5));
        for wrong in [
            r#"{"fluid": "hony"}"#,
            r#"{"fluid": 3}"#,
            r#"{"viscosity": 0}"#,
            r#"{"density": "heavy"}"#,
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
