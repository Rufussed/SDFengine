//! The waterStrike: each tap throws a ball of water. How it flies and bursts is in the engine's `splashes.rs`, and
//! `water_view.rs` shows the water that it turns into. This fires the balls, and draws them in the air.

use crate::{
    camera::{self, Eyes, Pov},
    cast::{Fire, Launched, Shooters},
    lab::LabState,
    settings::Settings,
    weapons::Weapon,
};
use bevy::{light::NotShadowCaster, prelude::*};
use sdfengine_bevy::{
    simulation::{SceneObject, Simulation},
    water_view::{Flood, WaterLook, to_mesh},
};
use sdfengine_core::{maths, splashes::Flight, timing, water_jets::Drop, water_surface::Surface};
use std::f32::consts::PI;

/// A ball starts out around the camera, and only shows once its outside is this far away, in metres.
const SHOWS_FROM: f32 = 0.5;
/// How much a ball wobbles, and how much longer than wide it is, as shares of its radius.
const WOBBLE: f32 = 0.09;
const STRETCH: f32 = 0.12;
/// How white it is, from 0 to 1.
const FOAM: f32 = 0.12;
/// Drops that come off a ball per metre, how big they are compared to it, and how fast they leave it, in metres per
/// second.
const TRAIL: f32 = 0.8;
const TRAIL_SIZE: f32 = 0.09;
const TRAIL_SPEED: f32 = 1.5;
/// The mass of a cubic metre of it, where concrete is 1.
const WATER: f32 = 0.42;

pub struct WaterStrikePlugin;

impl Plugin for WaterStrikePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_shape)
            .add_systems(Update, draw_balls.after(camera::fly));
    }
}

#[derive(Component)]
pub struct Ball {
    flight: Flight,
    /// Seconds since it was thrown.
    age: f32,
    /// Drops that are due.
    due: f32,
}

/// The corners of the triangles of a ball with a radius of 1.
#[derive(Resource)]
struct Shape(Vec<Vec3>);

fn prepare_shape(mut commands: Commands) {
    let mut mesh = Sphere::new(1.0)
        .mesh()
        .ico(7)
        .expect("few enough triangles");
    mesh.duplicate_vertices();
    let corners = mesh.attribute(Mesh::ATTRIBUTE_POSITION);
    let corners = corners.and_then(|corners| corners.as_float3());
    let corners = corners.unwrap_or_default().iter().map(|&p| Vec3::from(p));
    commands.insert_resource(Shape(corners.collect()));
}

/// Throws a ball from the camera or the player towards what was aimed at.
pub fn fire(
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<WaterLook>,
    settings: Res<Settings>,
) {
    let _time = timing::span("weapons");
    for Fire {
        from,
        dir,
        launched,
        ..
    } in fires
        .read()
        .filter(|fire| fire.weapon == Weapon::WaterStrike)
    {
        commands.spawn((
            MeshMaterial3d(look.drops.clone()),
            Transform::from_translation(*from),
            Visibility::Hidden,
            Ball {
                flight: Flight::launch(settings.water_ball, *from, **dir),
                age: 0.0,
                due: 0.0,
            },
            NotShadowCaster,
            SceneObject,
            *launched,
        ));
    }
}

/// Moves the balls. One that has hit something is water like any other from then on.
pub fn advance(
    mut simulation: ResMut<Simulation>,
    mut flood: ResMut<Flood>,
    mut balls: Query<(Entity, &mut Ball, &Launched)>,
    mut shooters: Shooters,
    mut commands: Commands,
    mut lab: ResMut<LabState>,
    time: Res<Time>,
) {
    let _time = timing::span("weapons");
    let dt = time.delta_secs();
    let random = &mut lab.random;
    for (entity, mut ball, launched) in balls.iter_mut().sort::<&Launched>() {
        let ball = &mut *ball;
        ball.age += dt;
        let now = (ball.flight.position, ball.flight.ball.radius);
        // It is slowed down by what it hits.
        let velocity = ball.flight.velocity;
        shooters.spare(launched, now, &mut simulation.0, |world| {
            flood.advance(world, &mut ball.flight, dt);
        });
        if ball.flight.finished() {
            let (now, radius) = (ball.flight.position, ball.flight.ball.radius);
            let mass = WATER * 4.0 / 3.0 * PI * maths::powi(radius, 3);
            shooters.land(launched, (now, radius), velocity, mass);
            commands.entity(entity).despawn();
            continue;
        }
        let Flight {
            position, velocity, ..
        } = ball.flight;
        let radius = ball.flight.ball.radius;
        ball.due += TRAIL * velocity.length() * dt;
        while ball.due >= 1.0 {
            ball.due -= 1.0;
            let out = random.in_ball();
            let behind = velocity.normalize_or_zero() * radius;
            flood.splashes.drops.push(Drop {
                position: position - behind + out * 0.6 * radius,
                velocity: velocity * 0.8 + out * TRAIL_SPEED,
                volume: maths::powi(radius * TRAIL_SIZE * random.range(0.5, 1.5), 3),
                age: 0.3,
            });
        }
    }
}

/// Draws the balls, a little ahead of the simulation so that they move smoothly.
fn draw_balls(
    mut balls: Query<(Entity, &Ball, &mut Transform, &mut Visibility), Without<Pov>>,
    eyes: Eyes,
    shape: Res<Shape>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    time: Res<Time<Fixed>>,
) {
    let ahead = time.overstep().as_secs_f32();
    for (entity, ball, mut transform, mut visibility) in &mut balls {
        let Flight {
            position, velocity, ..
        } = ball.flight;
        let radius = ball.flight.ball.radius;
        transform.translation = position + velocity * ahead;
        let away = eyes.distance(transform.translation);
        let shown = if away > radius + SHOWS_FROM {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
        let surface = wobbling(&shape.0, radius, velocity, ball.age + ahead);
        let mesh = Mesh3d(meshes.add(to_mesh(surface)));
        commands.entity(entity).insert(mesh);
    }
}

/// The surface of a ball at some moment of its flight, around its middle.
fn wobbling(corners: &[Vec3], radius: f32, velocity: Vec3, age: f32) -> Surface {
    let ahead = velocity.normalize_or(Vec3::NEG_Z);
    // Waves that run across it in several directions.
    let height = |p: Vec3| {
        let slow = maths::sin(p.dot(Vec3::new(2.1, 3.0, -1.4)) + age * 11.0);
        let other = maths::sin(p.dot(Vec3::new(-3.3, 1.2, 2.6)) - age * 14.0);
        let fine = maths::sin(p.dot(Vec3::new(5.2, -4.4, 4.8)) + age * 21.0);
        1.0 + WOBBLE * (0.45 * slow + 0.4 * other + 0.25 * fine)
    };
    let place = |p: Vec3| {
        let p = p * height(p);
        (p + ahead * p.dot(ahead) * STRETCH) * radius
    };
    let mut surface = Surface::default();
    for &corner in corners {
        // Two more places close by say how it slopes.
        let (across, up) = corner.any_orthonormal_pair();
        let near = |way: Vec3| place((corner + way * 0.05).normalize());
        let at = place(corner);
        let normal = (near(across) - at).cross(near(up) - at);
        let normal = normal.normalize_or(corner) * normal.dot(corner).signum();
        // The more water is behind it, the more it hides.
        surface.positions.push(at.to_array());
        surface.normals.push(normal.to_array());
        surface.uvs.push([FOAM, radius * 2.0]);
    }
    surface
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wobbling_ball_stays_about_as_big_and_faces_outwards() {
        let corners = [Vec3::X, Vec3::Y, Vec3::NEG_Z, Vec3::ONE.normalize()];
        for n in 0..20 {
            let surface = wobbling(&corners, 0.75, Vec3::X * 40.0, n as f32 * 0.05);
            for (at, normal) in surface.positions.iter().zip(&surface.normals) {
                let (at, normal) = (Vec3::from(*at), Vec3::from(*normal));
                assert!((0.6..1.0).contains(&at.length()), "{at}");
                assert!(normal.dot(at.normalize()) > 0.6, "{normal} {at}");
            }
        }
    }
}
