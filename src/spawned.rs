//! How many things that the players threw stay: crates, ragdolls, trebuchet stones and scoops. The engine's `spawned.rs`
//! keeps count of them.

use crate::settings::Settings;
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;

/// How many there can be, of all kinds and from all players together, unless the panel says otherwise. Beyond that the
/// oldest fades, as debris does.
pub const MOST: usize = 20;

pub fn limit(settings: Res<Settings>, mut simulation: ResMut<Simulation>) {
    simulation.0.limit_spawned(settings.most_thrown);
}

#[cfg(test)]
mod tests {
    use crate::enemies::{RULES, fire};
    use bevy::prelude::*;
    use sdfengine_characters::enemies::Enemies;
    use sdfengine_core::{physics::World as Physics, random::Random};

    #[test]
    fn a_living_enemy_goes_as_a_whole() {
        const DT: f32 = 1.0 / 60.0;
        let mut world = Physics::default();
        let mut enemies = Enemies::default();
        let mut random = Random::default();
        let rules = sdfengine_characters::enemies::EnemyRules {
            walk_speed: 3.0,
            jump: 2.0,
            ..RULES
        };
        let mut run = |world: &mut Physics, most: usize, seconds: f32| {
            for _ in 0..(seconds / DT) as usize {
                enemies.step(world, &[Vec3::ZERO], &rules, DT);
                world.limit_spawned(most);
                world.step(DT);
            }
            enemies.count().up
        };
        for x in [-6.0, 6.0] {
            fire(
                &mut world,
                &mut random,
                0.45,
                Vec3::new(x, 1.5, 0.0),
                Vec3::NEG_Z,
            );
        }
        let limbs = world.bodies.len();
        assert!(run(&mut world, 2, 8.0) > 0, "somebody is on their feet");
        assert_eq!(world.bodies.len(), limbs);
        run(&mut world, 1, 6.5);
        assert_eq!(world.bodies.len(), limbs / 2);
        assert!(world.bodies.iter().all(|body| !body.is_fading()));
    }
}
