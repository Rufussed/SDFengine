//! Which side of a pane of glass is the outside of its building. Panes mirror more on that side.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use sdfengine_core::{physics::World as Physics, structure::Part};

/// The direction out of the building for each tower that is a pane in one, along the pane's own axes. Zero for
/// everything else. `towers` is how many there are.
///
/// This is for a level that was just built. The answer belongs to the pane, so it stays right when that falls.
pub fn outward_sides(physics: &Physics, towers: usize) -> Vec<Vec3> {
    // How far the parts of each building reach.
    let mut buildings: HashMap<u32, (Vec3, Vec3)> = HashMap::default();
    for body in &physics.bodies {
        let at = body.position;
        let (low, high) = buildings.entry(body.cluster).or_insert((at, at));
        (*low, *high) = (low.min(at), high.max(at));
    }

    let mut sides = vec![Vec3::ZERO; towers];
    let panes = physics.bodies.iter();
    for pane in panes.filter(|body| body.part == Some(Part::Cladding)) {
        let (low, high) = buildings[&pane.cluster];
        let from_middle = pane.rotation.inverse() * (pane.position - (low + high) * 0.5);
        // A pane faces along its shortest side.
        let size = pane.piece.size();
        let axis = Vec3::AXES[size.min_position()];
        let far = from_middle.dot(axis);
        // One in the middle of a building has no outside.
        if far.abs() > size.min_element()
            && let Some(side) = sides.get_mut(pane.tower as usize)
        {
            *side = axis * far.signum();
        }
    }
    sides
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::level::Level;

    #[test]
    fn the_glass_of_a_skyscraper_faces_away_from_its_core() {
        let bytes = include_bytes!("../crates/sdfengine-core/tests/data/skyscraper.glb");
        let mut level = Level::from_glb(bytes).unwrap();
        let physics = Physics::from_level(&mut level);
        let sides = outward_sides(&physics, level.carvables.len());
        let mut panes = 0;
        for (carvable, side) in level.carvables.iter().zip(sides) {
            if carvable.is_concrete() {
                assert_eq!(side, Vec3::ZERO);
                continue;
            }
            panes += 1;
            // The building stands around the origin.
            let shape = &carvable.shape;
            assert!((shape.rotation * side).dot(shape.centre) > 20.0);
        }
        assert_eq!(panes, 4);
    }
}
