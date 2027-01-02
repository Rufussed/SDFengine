//! The enemies of this game: every number that says how they behave, and what connects them to the player.
//!
//! This is the place to tune them. The first three of [`RULES`] and the main ones of [`SPIDER`] can also be
//! changed during play, in the panel that C opens. How they move is in the crate of the characters, in `enemies.rs` and `pose.rs`, and how much they bleed
//! is in `BloodRule` in its `blood.rs`.

use crate::{camera::Pov, lab::LabState, on_foot::OnFoot, settings::Settings};
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;
use sdfengine_characters::{
    enemies::EnemyRules,
    ragdoll::{Build, DOLL, Ragdolls},
    spider::SpiderRules,
};
use sdfengine_core::{physics::World as Physics, random::Random};

/// How tall the ones are that the ragdollThrower fires, from the smallest to the biggest, in metres. All sizes
/// in between are as likely, in steps of 25 cm. Everything about them grows along: a giant of 5 m
/// runs 2.5 times as fast as one of 2 m, jumps 2.5 times as high, and weighs 16 times as much.
pub const HEIGHTS: [f32; 2] = [2.0, 5.0];

/// How they behave. Speeds and heights are for one that is 2 m tall.
pub const RULES: EnemyRules = EnemyRules {
    // They get up this many seconds after they hit the ground...
    lie_for: 3.0,
    // ...and run until they are this far from the player, in metres...
    flee_distance: 30.0,
    // ...at this many times the player's walking speed. That itself is in the player's settings, and so is how
    // high a jump goes, which is the same for enemies. `flee` fills in both.
    run_factor: 1.5,
    walk_speed: 0.0,
    jump: 0.0,

    // While they run, or are stuck, they look back over their shoulder once in 3 seconds, and stay fully
    // turned for one. Turning there and back takes 0.7 seconds more.
    look_every: 3.0,
    look_for: 1.0,

    // When something has kept them from running away for 4 seconds, they either jump and keep trying to get away,
    // or run in a random direction for 2 seconds. `jump_chance` is how often they jump: 0 is never, 1 is always.
    cornered_for: 4.0,
    jump_chance: 0.5,
    dash_for: 2.0,

    // Any cut in the head or chest: they fall to their knees and sway for 5 seconds, by up to so many radians to
    // each side (0.25 is the most that works), and drop dead.
    kneel_for: 5.0,
    sway: 0.22,
    // Without a leg they lie there, and die after 10 seconds.
    lame_for: 10.0,
    // After 30 seconds the dead fade, with everything that was cut off them and their blood. That takes as long as
    // the fade rule of the scene says.
    dead_for: 30.0,
};

/// How the spiderCreature gets about. She watches the player, but doesn't mind them yet.
pub const SPIDER: SpiderRules = SpiderRules {
    // In metres and radians a second.
    speed: 1.0,
    turn: 0.35,
    // She turns back when she is this far from where she started, in metres.
    strays: 11.0,
    // About how long she walks and then stands still, in seconds.
    walks_for: 14.0,
    rests_for: 3.0,
    // Each foot is torn off by more than this, where 1 is her own weight. Less makes it easier to knock her off a wall.
    grip: 0.7,
    // Pushed along a floor she slides, and falls over if that is faster than this. It is in the player's settings, as it
    // is the same for both, and `walk_spiders` fills it in.
    trips_at: 0.0,
    // If something gets deeper into her than this, in metres, she loses her footing and is pushed out of there.
    overlaps: 0.3,
    // Once she lies on her back, it takes her about this long to roll over, in seconds. That is when she is helpless.
    gets_up: 3.0,
};

pub struct EnemiesPlugin;

impl Plugin for EnemiesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            (flee, walk_spiders)
                .chain()
                .after(crate::on_foot::walk)
                .before(sdfengine_bevy::simulation::step),
        );
    }
}

/// Where each player is, this far above their middle, or their camera while that flies.
fn places(players: &Query<(&OnFoot, &Pov)>, above: f32) -> Vec<Vec3> {
    let place = |(body, pov): (&OnFoot, &Pov)| {
        let walker = body.stance().filter(|_| body.is_walking());
        walker.map_or(pov.transform().translation, |stance| {
            stance.at + Vec3::Y * above
        })
    };
    players.iter().map(place).collect()
}

/// Lets them run away from the players, or from the camera while that flies.
fn flee(
    settings: Res<Settings>,
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    players: Query<(&OnFoot, &Pov)>,
    time: Res<Time>,
) {
    let threats = places(&players, 0.0);
    let rules = EnemyRules {
        walk_speed: settings.player.walk_speed,
        jump: settings.player.jump,
        ..settings.enemies
    };
    let enemies = state.enemies();
    enemies.step(&mut simulation.0, &threats, &rules, time.delta_secs());
}

/// How high the player's face is above the middle of their body, in metres.
const FACE: f32 = 0.65;

/// Lets them walk about, and look at the player, or at the camera while that flies.
fn walk_spiders(
    settings: Res<Settings>,
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    players: Query<(&OnFoot, &Pov)>,
    time: Res<Time>,
) {
    let faces = places(&players, FACE);
    let rules = SpiderRules {
        trips_at: settings.player.trips_at,
        ..settings.spider
    };
    let spiders = state.spiders();
    spiders.step(&mut simulation.0, &faces, &rules, time.delta_secs());
}

/// Fires one of a random size, whose middle starts at `from`.
pub fn fire(physics: &mut Physics, random: &mut Random, density: f32, from: Vec3, velocity: Vec3) {
    let [least, most] = HEIGHTS;
    let height = random.range(least, most);
    let (feet, height) = fit(physics, from, height, least);
    let turn = Quat::from_rotation_y((-velocity.x).atan2(-velocity.z));
    let build = Build { height, density };
    physics.add_doll_of(build, feet, turn, DOLL, velocity);
}

/// Where the feet of somebody are whose middle should be here, so that they are above the floor, and how tall they
/// can be under what is above. That is never less than `least`.
fn fit(physics: &Physics, middle: Vec3, height: f32, least: f32) -> (Vec3, f32) {
    let gap = |way: Vec3| {
        let hit = physics.first_hit(middle, way, height);
        hit.unwrap_or(height)
    };
    let (below, above) = (gap(Vec3::NEG_Y), gap(Vec3::Y));
    let height = height.min(below + above).max(least);
    let down = (height * 0.5).max(height - above).min(below);
    (middle - Vec3::Y * down, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::piece::Piece;

    #[test]
    fn they_start_above_the_floor_and_fit_under_a_ceiling() {
        let mut world = Physics::default();
        let from = Vec3::new(0.0, 1.4, 0.0);
        // In the open.
        let (feet, height) = fit(&world, from, 5.0, 2.0);
        assert!(feet.y.abs() < 1e-3 && height == 5.0, "{feet} {height}");
        let (feet, _) = fit(&world, Vec3::Y * 20.0, 5.0, 2.0);
        assert!((feet.y - 17.5).abs() < 1e-3, "{feet}");
        // The ceiling is at 3 m.
        let roof = Piece::cuboid(Vec3::new(8.0, 2.0, 8.0));
        world.place(roof, Vec3::Y * 4.0, Quat::IDENTITY, true);
        let (feet, height) = fit(&world, from, 5.0, 2.0);
        assert!(
            feet.y.abs() < 0.05 && (2.9..3.05).contains(&height),
            "{feet} {height}"
        );
    }

    #[test]
    fn they_come_in_all_sizes() {
        let mut world = Physics::default();
        let mut random = Random::default();
        let mut tops = Vec::new();
        for n in 0..30 {
            let from = Vec3::new(n as f32 * 10.0, 10.0, 0.0);
            let before = world.bodies.len();
            fire(&mut world, &mut random, 0.45, from, Vec3::NEG_Z);
            let ys = world.bodies[before..].iter().map(|b| b.position.y);
            // The head is this far above the middle.
            tops.push(2.0 * (ys.fold(0.0, f32::max) - 10.0) / 0.835);
        }
        let least = tops.iter().copied().fold(f32::INFINITY, f32::min);
        let most = tops.iter().copied().fold(0.0, f32::max);
        assert!((1.9..2.6).contains(&least), "{least}");
        assert!((4.4..5.2).contains(&most), "{most}");
    }
}
