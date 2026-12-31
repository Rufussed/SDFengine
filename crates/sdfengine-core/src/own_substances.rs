//! Substances that a level defines itself. A substance says how something behaves: how strong it is, how it
//! breaks, what it weighs. That is not its material, which only says what it looks like.
//!
//! The scene has a custom property `substances` with all of them by name, each with the same properties that an
//! object can have. An object asks for one with the custom property `substance`, and then has everything
//! that is in there, except for what it says itself.

use serde_json::{Map, Value, json};

use crate::{properties::Properties, substance::Substance};

/// These two describe one thing, so an object that has either doesn't get the other from its substance.
const INSIDE: [&str; 2] = ["inside_material", "inside_color"];

#[derive(Default)]
pub struct OwnSubstances(Map<String, Value>);

impl OwnSubstances {
    /// Reads those of a scene. One with a mistake in it is reported, and then has no properties at all.
    pub fn read(extras: &gltf::json::Extras, mut report: impl FnMut(&str, &str)) -> Self {
        let all = extras.as_ref().map(|raw| serde_json::from_str(raw.get()));
        let Some(Ok(Value::Object(mut all))) = all else {
            return Self::default();
        };
        let mut found = match all.remove("substances") {
            None => return Self::default(),
            Some(Value::Object(found)) => found,
            Some(_) => {
                report("The scene", "needs substances that are a list of names");
                return Self::default();
            }
        };
        for (name, properties) in &mut found {
            let problem = if properties.is_object() {
                Properties::from_json(properties).err()
            } else {
                Some("has no properties".into())
            };
            if let Some(problem) = problem {
                report(&format!("The substance {name}"), &problem);
                *properties = json!({});
            }
        }
        Self(found)
    }

    /// The custom properties of an object, completed with those of its substance. Also says what is wrong with
    /// that, if anything.
    pub fn complete(&self, extras: &gltf::json::Extras) -> (Value, Option<String>) {
        let own = extras
            .as_ref()
            .map(|raw| serde_json::from_str::<Value>(raw.get()));
        let Some(Ok(mut own)) = own else {
            return (Value::Null, None);
        };
        let Some(object) = own.as_object_mut() else {
            return (own, None);
        };
        let Some(name) = object.get("substance") else {
            return (own, None);
        };
        let Some(substance) = name.as_str().and_then(|name| self.named(name)) else {
            let problem = format!("asks for the substance {name}, which the scene doesn't have");
            return (own, Some(problem));
        };
        let own_inside = INSIDE.iter().any(|key| object.contains_key(*key));
        for (key, value) in substance {
            if !(own_inside && INSIDE.contains(&key.as_str())) {
                object.entry(key).or_insert(value);
            }
        }
        (own, None)
    }

    /// Those of the level come first, and then the ones that the engine has itself.
    fn named(&self, name: &str) -> Option<Map<String, Value>> {
        let same = |known: &&String| known.trim().eq_ignore_ascii_case(name.trim());
        let known = self
            .0
            .get_key_value(name)
            .or_else(|| self.0.iter().find(|(known, _)| same(known)));
        if let Some((_, properties)) = known {
            return properties.as_object().cloned();
        }
        Substance::named(name.trim())?;
        json!({ "breaks_like": name.trim() }).as_object().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extras(text: &str) -> gltf::json::Extras {
        Some(serde_json::value::RawValue::from_string(text.into()).unwrap())
    }

    fn read(text: &str) -> (OwnSubstances, Vec<String>) {
        let mut problems = Vec::new();
        let found = OwnSubstances::read(&extras(text), |name, problem| {
            problems.push(format!("{name} {problem}"));
        });
        (found, problems)
    }

    #[test]
    fn an_object_has_the_properties_of_its_substance() {
        let (known, problems) = read(
            r#"{"substances": {"Jelly": {"breaks_like": "wood", "strength": 40, "density": 1, "cell_size": 0.2,
                "surface": "jagged", "inside_material": "jam", "inside_color": [1, 0, 0]}}}"#,
        );
        assert!(problems.is_empty(), "{problems:?}");
        let of = |text| {
            let (all, problem) = known.complete(&extras(text));
            (Properties::from_json(&all).unwrap(), problem)
        };
        let (jelly, problem) = of(r#"{"substance": "jelly", "crumble": 0.9}"#);
        assert_eq!(problem, None);
        assert_eq!(jelly.breaks_like, Some(Substance::Wood));
        assert_eq!((jelly.strength, jelly.crumble), (Some(40.0), Some(0.9)));
        assert!((jelly.density.unwrap() - 0.42).abs() < 1e-6);
        assert_eq!(jelly.inside.unwrap().material, "jam");
        // The level uses that of the scene for whatever has none after this.
        assert_eq!(jelly.cell_size, Some(0.2));
        let (fine, _) = of(r#"{"substance": "jelly", "cell_size": 0.05}"#);
        assert_eq!(fine.cell_size, Some(0.05));
        assert_eq!(of(r#"{"substance": "wood"}"#).0.cell_size, None);
        // What the object says itself counts for more.
        let (own, _) = of(r#"{"substance": "Jelly", "strength": 7, "inside_material": "ice"}"#);
        assert_eq!(own.strength, Some(7.0));
        let inside = own.inside.unwrap();
        assert_eq!(inside.material, "ice");
        assert_ne!(inside.color, glam::Vec3::X, "that is the colour of the jam");
        // The engine's own need no definition.
        let (iron, _) = of(r#"{"substance": "iron"}"#);
        assert_eq!(iron.breaks_like, Some(Substance::Iron));
        assert!(of(r#"{"substance": "cheese"}"#).1.is_some());
        assert!(of(r#"{"substance": 3}"#).1.is_some());
        assert_eq!(of(r#"{"strength": 3}"#).0.strength, Some(3.0));
    }

    #[test]
    fn mistakes_in_a_substance_are_reported_once() {
        let (known, problems) = read(r#"{"substances": {"a": {"strength": -1}, "b": 3, "c": {}}}"#);
        assert_eq!(problems.len(), 2, "{problems:?}");
        let (_, problem) = known.complete(&extras(r#"{"substance": "a"}"#));
        assert_eq!(problem, None);
        assert_eq!(read(r#"{"substances": "a"}"#).1.len(), 1);
        assert!(read(r#"{"cell_size": 1}"#).1.is_empty());
    }
}
