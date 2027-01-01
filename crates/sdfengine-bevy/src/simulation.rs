//! Runs the physics, and says when everything else has its turn.

use bevy::{platform::time::Instant, prelude::*};
use sdfengine_core::physics::World as Physics;
use std::time::Duration;

pub struct SimulationPlugin;

impl Plugin for SimulationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Simulation>()
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .init_resource::<StepTimes>()
            .add_systems(Startup, slow_down_when_busy)
            .add_systems(FixedUpdate, step);
    }
}

/// The physics of every tower and fragment.
#[derive(Resource, Default)]
pub struct Simulation(pub Physics);

/// How long the physics took, in milliseconds, for each step since this was last emptied.
#[derive(Resource, Default)]
pub struct StepTimes(pub Vec<f32>);

/// Marks everything that goes away when the scene changes.
#[derive(Component)]
pub struct SceneObject;

/// When drawing starts, in `Update`. A game opens scenes and moves the camera before it.
#[derive(SystemSet, Clone, Debug, Hash, PartialEq, Eq)]
pub struct Draws;

/// When a collapse is too much for a phone, it plays in slow motion instead of stuttering ever more.
fn slow_down_when_busy(mut time: ResMut<Time<Virtual>>) {
    time.set_max_delta(Duration::from_millis(50));
}

pub fn step(mut simulation: ResMut<Simulation>, mut speed: ResMut<StepTimes>, time: Res<Time>) {
    let start = Instant::now();
    simulation.0.step(time.delta_secs());
    speed.0.push(start.elapsed().as_secs_f32() * 1e3);
}
