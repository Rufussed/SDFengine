//! The autoRifle: each tap fires a burst of small rounds. How they bore into things is in
//! `bullets.rs`, and the shape of the holes in `holes.rs`.

use crate::{
    bullets::Bullet,
    camera::{self, Pov, Tap},
    city::{self, SceneObject, Simulation},
    weapons::{self, Weapon},
};
use bevy::prelude::*;

const ROUNDS_PER_TAP: u32 = 4;
/// How long the rounds of one tap are spread over, in seconds.
const BURST_TIME: f32 = 1.0;
const INTERVAL: f32 = BURST_TIME / ROUNDS_PER_TAP as f32;
/// The furthest a round strays from where it was aimed, in radians: 1.5 m at a distance of 60 m.
const SPREAD: f32 = 0.025;
/// Slower than the ultraCanon's balls, so that something this small can be seen flying.
const BULLET_SPEED: f32 = 150.0;
/// How far a round flies if it hits nothing, in metres.
const BULLET_RANGE: f32 = 1000.0;
/// The visible part of a round, which leads the invisible shape that cuts the hole.
const BULLET_RADIUS: f32 = 0.05;
const BULLET_LENGTH: f32 = 0.2;

pub struct RiflePlugin;

impl Plugin for RiflePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_look)
            .add_systems(FixedUpdate, advance.before(city::step))
            .add_systems(
                Update,
                (pull_trigger, fire, draw_rounds)
                    .chain()
                    .after(camera::fly)
                    .after(weapons::swap),
            );
    }
}

#[derive(Component)]
struct Round(Bullet);

/// The rounds that a tap still has to fire.
#[derive(Component)]
struct Burst {
    /// The tapped point on the screen. Every round goes there, even if the camera has moved.
    target: Vec2,
    rounds_left: u32,
    /// Seconds until the next round.
    wait: f32,
}

/// The mesh and material that all rounds share.
#[derive(Resource)]
struct RoundLook(Handle<Mesh>, Handle<StandardMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(RoundLook(
        meshes.add(Cylinder::new(BULLET_RADIUS, BULLET_LENGTH)),
        materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.45, 0.05),
            // Full brightness, like a tracer, because it is so small.
            unlit: true,
            ..default()
        }),
    ));
}

fn pull_trigger(mut taps: MessageReader<Tap>, mut commands: Commands, weapon: Res<Weapon>) {
    if *weapon != Weapon::AutoRifle {
        taps.clear();
        return;
    }
    for Tap(target) in taps.read() {
        commands.spawn((
            Burst {
                target: *target,
                rounds_left: ROUNDS_PER_TAP,
                wait: 0.0,
            },
            SceneObject,
        ));
    }
}

/// A small random number generator, which is all the spread needs.
struct Random(u32);

impl Default for Random {
    fn default() -> Self {
        Self(0x9E37_79B9)
    }
}

impl Random {
    /// A random number from 0 up to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    /// Turns a direction by up to `most` radians, any way round and evenly spread.
    fn stray(&mut self, dir: Vec3, most: f32) -> Vec3 {
        let (across, up) = dir.any_orthonormal_pair();
        // The square root keeps rounds from bunching up in the middle.
        let away = most.tan() * self.next().sqrt();
        let (sin, cos) = (self.next() * std::f32::consts::TAU).sin_cos();
        (dir + (across * cos + up * sin) * away).normalize()
    }
}

/// Launches the rounds that are due, from wherever the camera is by now.
fn fire(
    mut bursts: Query<(Entity, &mut Burst)>,
    mut random: Local<Random>,
    mut commands: Commands,
    look: Res<RoundLook>,
    simulation: Res<Simulation>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
    time: Res<Time>,
) {
    let (camera, transform) = *camera;
    for (entity, mut burst) in &mut bursts {
        burst.wait -= time.delta_secs();
        if burst.wait > 0.0 {
            continue;
        }
        burst.wait += INTERVAL;
        burst.rounds_left -= 1;
        if burst.rounds_left == 0 {
            commands.entity(entity).despawn();
        }

        let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), burst.target)
        else {
            continue;
        };
        let dir = random.stray(*ray.direction, SPREAD);
        let bullet = simulation
            .0
            .launch_bullet(transform.translation, dir, BULLET_RANGE);
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(bullet.nose())
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, bullet.dir)),
            Round(bullet),
            SceneObject,
        ));
    }
}

/// Moves the rounds. Each disappears once it is embedded and has cut its hole.
fn advance(
    mut simulation: ResMut<Simulation>,
    mut rounds: Query<(Entity, &mut Round)>,
    mut commands: Commands,
    time: Res<Time>,
) {
    for (entity, mut round) in &mut rounds {
        simulation
            .0
            .advance_bullet(&mut round.0, BULLET_SPEED * time.delta_secs());
        if round.0.finished() {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the rounds, a little ahead of the simulation so that they move smoothly.
fn draw_rounds(mut rounds: Query<(&Round, &mut Transform)>, time: Res<Time<Fixed>>) {
    let ahead = BULLET_SPEED * time.overstep().as_secs_f32();
    for (Round(bullet), mut transform) in &mut rounds {
        transform.translation = bullet.nose() + bullet.dir * (ahead - BULLET_LENGTH * 0.5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_spray_all_around_the_target_but_stay_close() {
        let mut random = Random::default();
        let aim = Vec3::new(0.3, -0.2, -1.0).normalize();
        let shots: Vec<Vec3> = (0..500).map(|_| random.stray(aim, SPREAD)).collect();
        let furthest = shots
            .iter()
            .map(|s| s.angle_between(aim))
            .fold(0.0, f32::max);
        assert!(furthest <= SPREAD * 1.02 && furthest > SPREAD * 0.9);
        let average = shots.iter().sum::<Vec3>().normalize();
        assert!(average.angle_between(aim) < SPREAD * 0.1);
    }
}
