//! What the weapon in hand throws is made of, for the panel of the web page: lines like those of `settings.rs`, one for
//! each thing about the substance that can be changed. The desktop app shows the same with the window of
//! `substance_editor.rs`. What is changed goes to `substances.rs`.

// The desktop app has no page.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use crate::{settings::digits, shortcuts::json_text, substances::Substances, weapons::Weapon};
use bevy::prelude::*;
use sdfengine_core::{
    behaviour::{BREAKS_LIKE, Change, Nature, SWAP, TRAITS},
    ready::READY,
};

/// How the names of these lines start. After that come the kind of thing and the name of the property.
const START: &str = "substance.";
/// What the first choice is called, for the substance that it has by nature.
const AS_IT_WAS: &str = "as it was";

/// The places in [`READY`] of what it can be made of instead.
fn others(nature: &Nature) -> Vec<usize> {
    (0..READY.len())
        .filter(|&place| nature.can_become(&READY[place]))
        .collect()
}

/// The number of the choice that a change stands for. 0 is what it is by nature.
fn choice(nature: &Nature, change: &Change) -> usize {
    let name = change.swap().map(|ready| ready.name);
    let place = |place: &usize| Some(READY[*place].name) == name;
    others(nature).iter().position(place).map_or(0, |n| n + 1)
}

/// A change with one property as it is saved.
fn restored(change: &Change, saved: &Change, place: usize) -> Change {
    let mut restored = *change;
    restored.set(place, saved.get(place));
    restored
}

/// The lines about what a weapon throws, as JSON. None if that has no substance to change.
pub fn to_json(substances: &Substances, weapon: Weapon) -> Vec<String> {
    let Some(nature) = substances.thrown_by(weapon) else {
        return Vec::new();
    };
    let kind = &nature.kind;
    let change = substances.change_to(kind);
    let saved = substances.saved_change_to(kind);
    let id = |name: &str| json_text(&format!("{START}{kind}.{name}"));
    let names = [AS_IT_WAS].into_iter();
    let names = names.chain(others(nature).into_iter().map(|place| READY[place].name));
    let names: Vec<_> = names.map(json_text).collect();
    let (value, usual) = (choice(nature, &change), choice(nature, &saved));
    let swap = format!(
        r#"{{"id":{},"label":"Substance","unit":"","note":"","tells":"","least":0,"most":{},"step":1,"wide":false,"choices":[{}],"value":{value},"usual":{usual},"changed":{},"hidden":false}}"#,
        id(SWAP),
        names.len() - 1,
        names.join(","),
        value != usual,
    );
    let now = nature.with(&change);
    let traits = TRAITS.iter().enumerate().map(|(place, of)| {
        let usual = nature.with(&restored(&change, &saved, place));
        let digits = digits(of.step);
        let is_choice = of.name == "breaks_like";
        let choices = BREAKS_LIKE.iter().filter(|_| is_choice);
        let choices: Vec<_> = choices.map(|(name, _)| json_text(name)).collect();
        format!(
            r#"{{"id":{},"label":{},"unit":{},"note":{},"tells":"","least":{},"most":{},"step":{},"wide":{},"choices":[{}],"value":{:.digits$},"usual":{:.digits$},"changed":{},"hidden":{}}}"#,
            id(of.name),
            json_text(of.label),
            json_text(of.unit),
            json_text(of.note),
            of.least,
            of.most,
            of.step,
            of.is_wide,
            choices.join(","),
            (of.get)(&now),
            (of.get)(&usual),
            change.get(place) != saved.get(place),
            !nature.can(place, &change) || of.is_for_soft && now.flex == 0.0,
        )
    });
    [swap].into_iter().chain(traits).collect()
}

/// Takes over what was changed on the page, if it is about this. `near` is where that matters most.
pub fn take(substances: &mut Substances, id: &str, to: f32, near: Vec3) {
    let Some((kind, name)) = id.strip_prefix(START).and_then(|id| id.rsplit_once('.')) else {
        return;
    };
    let all = Weapon::ALL.into_iter();
    let Some(nature) = all
        .filter_map(|weapon| substances.thrown_by(weapon))
        .find(|nature| nature.kind == kind)
        .filter(|_| to.is_finite())
    else {
        return;
    };
    let saved = substances.saved_change_to(kind);
    let mut change = substances.change_to(kind);
    if name == SWAP {
        let chosen = (to as usize).checked_sub(1);
        let chosen = chosen.and_then(|n| others(nature).get(n).copied());
        let new = Change::swapped(chosen);
        // Back to what is saved, if that is the same substance.
        let is_saved = choice(nature, &new) == choice(nature, &saved);
        change = if is_saved { saved } else { new };
    } else if let Some(place) = TRAITS.iter().position(|of| of.name == name) {
        let restored = restored(&change, &saved, place);
        let usual = (TRAITS[place].get)(&nature.with(&restored));
        if (usual - to).abs() < TRAITS[place].step * 0.51 {
            change = restored;
        } else {
            change.set(place, Some(to));
        }
    }
    substances.near = Some(near);
    substances.set_change(kind, change);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(substances: &Substances, weapon: Weapon, name: &str) -> String {
        let id = format!(".{name}\"");
        let mut lines = to_json(substances, weapon).into_iter();
        lines
            .find(|line| line.contains(&id))
            .expect("there is such a line")
    }

    #[test]
    fn scoops_can_be_of_iron_and_ice_cream_again() {
        let mut substances = Substances::default();
        let nature = substances.thrown_by(Weapon::IcecreamLobber).unwrap();
        let iron = others(nature)
            .iter()
            .position(|&n| READY[n].name == "iron")
            .unwrap();
        assert!(others(nature).iter().all(|&n| !READY[n].is_soft()));
        let density = |s: &Substances| line(s, Weapon::IcecreamLobber, "density");
        assert!(density(&substances).contains(r#""hidden":true"#));
        take(
            &mut substances,
            "substance.scoop.substance",
            iron as f32 + 1.0,
            Vec3::ZERO,
        );
        let swap = substances.change_to("scoop").swap();
        assert_eq!(swap.map(|ready| ready.name), Some("iron"));
        assert!(density(&substances).contains(r#""hidden":false"#));
        take(
            &mut substances,
            "substance.scoop.substance",
            0.0,
            Vec3::ZERO,
        );
        assert!(substances.change_to("scoop").is_empty());
    }

    #[test]
    fn going_back_to_the_usual_number_is_no_change() {
        let mut substances = Substances::default();
        let id = "substance.crate.crumble";
        take(&mut substances, id, 0.9, Vec3::ZERO);
        assert!(line(&substances, Weapon::CrateThrower, "crumble").contains(r#""changed":true"#));
        take(&mut substances, id, 0.5, Vec3::ZERO);
        assert!(substances.change_to("crate").is_empty());
        take(&mut substances, "substance.stone.crumble", 0.9, Vec3::ZERO);
        assert!(substances.change_to("stone").is_empty(), "nobody throws it");
    }

    #[test]
    fn only_what_throws_something_carvable_has_lines() {
        let substances = Substances::default();
        let lines = Weapon::ALL.map(|weapon| to_json(&substances, weapon).len());
        assert_eq!(lines.iter().filter(|count| **count > 0).count(), 2);
    }
}
