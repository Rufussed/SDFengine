//! Lets a second player join and leave. They play in the same world. In the Linux app they see it in a window of their own,
//! which can be put on another monitor. In a browser they get half of the page, see `split_screen.rs`. "Spawn Player 2" in the
//! panel lets them in, and closing their window is enough to leave. Who gets which game
//! controller is up to `gamepad.rs`.

use crate::{
    camera::{self, Newcomers, Pov},
    controls,
    on_foot::OnFoot,
    players::{HasKeys, Player},
};
use bevy::{
    camera::RenderTarget,
    light::EnvironmentMapLight,
    prelude::*,
    window::{PresentMode, WindowRef},
};
use sdfengine_bevy::simulation::{Draws, Simulation};
use sdfengine_characters::lab::Lab;
use sdfengine_core::physics::World as Physics;
use std::f32::consts::TAU;

/// How far from the first player the second one appears, and how much room there has to be beyond that, in metres.
const BESIDE: f32 = 1.5;
const ROOM: f32 = 0.6;
/// In how many directions from the first player a free place is looked for.
const WAYS: usize = 8;
/// A place counts if its floor is at most this far above or below the feet of the first player, in metres.
const STEP: f32 = 1.0;
/// If there is no such place, they drop from this far above the first player's feet.
const ABOVE: f32 = 2.5;

pub struct SecondPlayerPlugin;

impl Plugin for SecondPlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SecondPlayer>()
            .add_observer(leave_with_window)
            .add_systems(Update, come_and_go.before(camera::fly).before(Draws));
    }
}

/// Whether there is to be a second player. Can be changed at any time.
#[derive(Resource, Default)]
pub struct SecondPlayer {
    pub is_wanted: bool,
}

/// On the camera of whoever has another window than the first one, just for themselves of their own: that window.
#[derive(Component)]
struct OwnWindow(Entity);

/// Somebody who can be joined: where their feet are or would be.
#[derive(Clone, Copy)]
pub struct Place(Vec3);

/// Where somebody stands, or what is below them if they fly.
pub fn place_of(body: &OnFoot, pov: &Pov) -> Place {
    let stance = body.stance().filter(|_| body.is_walking());
    let feet = stance.map_or(pov.transform().translation, |stance| stance.at);
    Place(feet - Vec3::Y)
}

/// Puts the second player into a world that is new to them, next to the first one. `keeps` if they are to stay where they
/// were, because it is only another version of their old one.
pub fn join(physics: &mut Physics, body: &mut OnFoot, first: Place, keeps: bool) {
    let before = body.leave_world();
    let feet = beside(physics, Lab::above_floor(physics, first.0));
    body.stand_at(physics, feet);
    if keeps {
        body.go_on(physics, before);
    }
}

/// A free place to stand on, close to somebody with their feet here.
fn beside(physics: &Physics, feet: Vec3) -> Vec3 {
    let knees = feet + Vec3::Y * STEP;
    let ways = (0..WAYS).map(|n| Quat::from_rotation_y(n as f32 / WAYS as f32 * TAU) * Vec3::X);
    let mut places = ways.filter_map(|way| {
        let head = knees + Vec3::Y * 0.7;
        let is_blocked = |from: Vec3| physics.first_hit(from, way, BESIDE + ROOM).is_some();
        if is_blocked(knees) || is_blocked(head) {
            return None;
        }
        let there = knees + way * BESIDE;
        let down = physics.first_hit(there, Vec3::NEG_Y, 2.0 * STEP)?;
        // A little higher than the floor, so that they don't start in it.
        Some(there - Vec3::Y * (down - 0.05))
    });
    places.next().unwrap_or(feet + Vec3::Y * ABOVE)
}

/// Adds or removes the second player as soon as that is wanted.
fn come_and_go(
    mut wanted: ResMut<SecondPlayer>,
    mut newcomers: Newcomers,
    first: Single<(&OnFoot, &Pov, Option<&EnvironmentMapLight>), With<HasKeys>>,
    mut second: Query<(Entity, &mut OnFoot, Option<&OwnWindow>), Without<HasKeys>>,
    mut simulation: ResMut<Simulation>,
) {
    if controls::take_second_player_button() {
        wanted.is_wanted = !wanted.is_wanted;
    }
    let second = second.single_mut().ok();
    match second {
        None if wanted.is_wanted => {
            let (body, pov, light) = *first;
            let mut new = OnFoot::default();
            new.lab.seat = 1;
            join(&mut simulation.0, &mut new, place_of(body, pov), false);
            let camera = newcomers.add(
                Player(1),
                Pov::looking(pov.transform().translation, pov.ahead()),
            );
            let commands = &mut newcomers.commands;
            if !cfg!(target_arch = "wasm32") {
                let window = commands.spawn(window()).id();
                let target = RenderTarget::Window(WindowRef::Entity(window));
                (commands.entity(camera)).insert((target, OwnWindow(window)));
            }
            let mut camera = commands.entity(camera);
            camera.insert(new);
            if let Some(light) = light {
                camera.insert(light.clone());
            }
        }
        Some((player, mut body, window)) if !wanted.is_wanted => {
            body.lab.remove_walker(&mut simulation.0);
            // The camera first, as it can't draw without its window.
            newcomers.commands.entity(player).despawn();
            if let Some(OwnWindow(window)) = window {
                newcomers.commands.entity(*window).despawn();
            }
        }
        _ => {}
    }
}

fn window() -> Window {
    Window {
        title: "SDFengine, player 2".into(),
        // So that two monitors with different speeds don't wait for each other: only the first window does that.
        present_mode: PresentMode::AutoNoVsync,
        ..default()
    }
}

/// Whoever closes the window of the second player takes them out of the game.
fn leave_with_window(
    closed: On<Remove<Window>>,
    mut players: Query<(Entity, &mut OnFoot, &OwnWindow)>,
    mut wanted: ResMut<SecondPlayer>,
    mut simulation: ResMut<Simulation>,
    mut commands: Commands,
) {
    for (player, mut body, OwnWindow(window)) in &mut players {
        if *window == closed.entity {
            body.lab.remove_walker(&mut simulation.0);
            commands.entity(player).despawn();
            wanted.is_wanted = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_appear_beside_the_first_one_and_not_in_a_wall_or_off_the_edge() {
        let mut world = Physics::default();
        let at = Vec3::new(0.0, 0.0, 10.0);
        let is_beside = |place: Vec3| (place.with_y(0.0).distance(at) - BESIDE).abs() < 1e-3;
        let place = beside(&world, at);
        assert!(is_beside(place) && place.y.abs() < 0.1, "{place}");
        // Right where that was, there is a wall now.
        world.add_tower(7.0, 10.0, Vec3::new(12.0, 40.0, 30.0), 0.0);
        let other = beside(&world, at);
        assert!(is_beside(other) && other.distance(place) > 0.5, "{other}");
        // Nothing to stand on all around.
        world.ground = false;
        assert_eq!(beside(&world, at), at + Vec3::Y * ABOVE);
    }

    #[test]
    fn the_second_player_has_a_body_of_their_own() {
        let mut world = Physics::default();
        let mut bodies = [OnFoot::default(), OnFoot::default()];
        bodies[1].lab.seat = 1;
        let [first, second] = &mut bodies;
        first.stand_at(&mut world, Vec3::ZERO);
        let place = place_of(first, &Pov::default());
        join(&mut world, second, place, false);
        let at = |body: &OnFoot| body.stance().unwrap().at;
        assert!(second.is_walking() && second.lab.seat == 1);
        assert!((at(first).distance(at(second)) - BESIDE).abs() < 0.1);
        // In a new version of the same scene they stay where they are.
        second.stand_at(&mut world, Vec3::X * 9.0);
        let mut world = Physics::default();
        join(&mut world, second, place, true);
        assert!(at(second).x > 8.9 && second.is_walking());
    }
}
