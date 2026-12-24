//! Custom properties that objects have been given in Blender. They are exported along with the
//! object if Custom Properties is ticked. `docs/blender-naming.md` lists them for modellers.

use serde_json::Value;

/// Strengths have to be in this range, in metres.
const STRENGTHS: std::ops::RangeInclusive<f64> = 1.0..=1e6;
/// Cells can't be smaller or bigger than this, in metres.
const CELL_SIZES: std::ops::RangeInclusive<f64> = 0.01..=2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Properties {
    /// `cell_size`: how fine the object's grid is, in metres. For water, that of the simulation.
    pub cell_size: Option<f32>,
    /// `strength`: how much a column can carry, as the height in metres of a pillar of the same
    /// stuff that would crush its own base. See `structure.rs`.
    pub strength: Option<f32>,
    /// `simulated`: for water, whether it is really simulated. See `flip.rs`.
    pub simulated: bool,
}

impl Properties {
    /// Reads the properties of an object in a GLB. Those that the game doesn't know are left alone.
    pub fn read(extras: &gltf::json::Extras) -> Result<Self, String> {
        let Some(raw) = extras else {
            return Ok(Self::default());
        };
        let all: Value = serde_json::from_str(raw.get()).map_err(|e| e.to_string())?;
        let mut properties = Self::default();
        if let Some(size) = all.get("cell_size") {
            let size = size.as_f64().filter(|size| CELL_SIZES.contains(size));
            let size = size.ok_or("needs a cell_size between 0.01 and 2 metres")?;
            properties.cell_size = Some(size as f32);
        }
        if let Some(strength) = all.get("strength") {
            let strength = strength.as_f64().filter(|s| STRENGTHS.contains(s));
            let strength = strength.ok_or("needs a strength between 1 and 1000000 metres")?;
            properties.strength = Some(strength as f32);
        }
        // Blender has both real yes-or-no properties and plain numbers.
        properties.simulated = match all.get("simulated") {
            Some(Value::Bool(yes)) => *yes,
            Some(Value::Number(number)) => number.as_f64() != Some(0.0),
            _ => false,
        };
        Ok(properties)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Properties, String> {
        let raw = serde_json::value::RawValue::from_string(text.into()).unwrap();
        Properties::read(&Some(raw))
    }

    #[test]
    fn reads_the_properties_it_knows() {
        assert_eq!(Properties::read(&None), Ok(Properties::default()));
        let fine = read(r#"{"cell_size": 0.1, "someone_elses": [1, 2]}"#).unwrap();
        assert_eq!(fine.cell_size, Some(0.1));
        assert!(!fine.simulated);
        assert!(read(r#"{"simulated": 1}"#).unwrap().simulated);
        assert!(read(r#"{"simulated": true}"#).unwrap().simulated);
        assert_eq!(read(r#"{"strength": 500}"#).unwrap().strength, Some(500.0));
        assert!(read(r#"{"strength": -1}"#).is_err());
        assert!(read(r#"{"cell_size": 0}"#).is_err());
        assert!(read(r#"{"cell_size": "small"}"#).is_err());
    }
}
