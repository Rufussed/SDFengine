//! The fireball: the weapon, and the ball while it flies. What it does to what it hits is in the engine's `fire.rs`.

use crate::{
    camera,
    cast::{Fire, Launched, Shooters},
    settings::Settings,
    weapons::Weapon,
};
use bevy::{
    asset::embedded_asset, light::NotShadowCaster, prelude::*,
    render::render_resource::AsBindGroup, shader::ShaderRef,
};
use sdfengine_bevy::{
    effects::Trails,
    rehearsal,
    simulation::{SceneObject, Simulation},
    water_view::Flood,
};
use sdfengine_core::{fire::Fireball, physics::Effect, timing};

const SHADER: &str = "embedded://sdfengine/fireball.wesl";
/// Flames lick out of the ball by this much, as a share of its radius. As in the shader.
const FLAMES: f32 = 1.5;
/// How far apart the bits of the tail are, as a share of the ball's radius, and the most of them in a frame.
const TRAIL: f32 = 0.9;
const MOST_TRAIL: f32 = 8.0;

pub struct FireballPlugin;

impl Plugin for FireballPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "fireball.wesl");
        app.add_plugins(MaterialPlugin::<FlameMaterial>::default())
            .add_systems(Startup, prepare_look)
            .add_systems(Update, draw_balls.after(camera::fly));
    }
}

/// How big and how fast fireballs are, in metres and metres per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireballSize {
    pub radius: f32,
    pub speed: f32,
    /// How far a ball gets before it goes out, in metres.
    pub range: f32,
}

impl Default for FireballSize {
    fn default() -> Self {
        Self {
            radius: 0.4,
            speed: 35.0,
            range: 400.0,
        }
    }
}

#[derive(Component)]
pub struct Ball(Fireball);

/// A ball of flames that lets some of what is behind it through. The shader does it all.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct FlameMaterial {}

impl Material for FlameMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The mesh and material that all balls share. The mesh has a radius of 1.
#[derive(Resource)]
pub struct BallLook(Handle<Mesh>, Handle<FlameMaterial>);

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<FlameMaterial>>,
) {
    let look = BallLook(
        meshes.add(Sphere::new(1.0)),
        materials.add(FlameMaterial {}),
    );
    commands.spawn(rehearsal::of(look.0.clone(), look.1.clone()));
    commands.insert_resource(look);
}

pub fn fire(
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<BallLook>,
    settings: Res<Settings>,
) {
    let _time = timing::span("weapons");
    let FireballSize {
        radius,
        speed,
        range,
    } = settings.fireball;
    for Fire {
        from,
        dir,
        launched,
        ..
    } in fires.read().filter(|fire| fire.weapon == Weapon::Fireball)
    {
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            // The flames stream back from the way it flies.
            Transform::from_translation(*from)
                .looking_to(**dir, Vec3::Y)
                .with_scale(Vec3::splat(radius * FLAMES)),
            Ball(Fireball {
                position: *from,
                dir: **dir,
                radius,
                speed,
                range,
            }),
            NotShadowCaster,
            SceneObject,
            *launched,
        ));
    }
}

/// Moves the balls until they hit something or fall into water.
pub fn advance(
    mut simulation: ResMut<Simulation>,
    mut flood: ResMut<Flood>,
    mut balls: Query<(Entity, &mut Ball, &Launched)>,
    mut shooters: Shooters,
    mut commands: Commands,
    time: Res<Time>,
) {
    let _time = timing::span("weapons");
    for (entity, mut ball, launched) in balls.iter_mut().sort::<&Launched>() {
        let world = &mut simulation.0;
        let is_wet = flood.use_up(ball.0.position);
        if is_wet {
            for _ in 0..6 {
                world.effects.push(Effect::Steam {
                    point: ball.0.position,
                    out: Vec3::Y,
                });
            }
        }
        let now = (ball.0.position, ball.0.radius);
        let flies = !is_wet
            && shooters.spare(launched, now, world, |world| {
                world.advance_fireball(&mut ball.0, time.delta_secs())
            });
        if !flies {
            commands.entity(entity).despawn();
            if !is_wet {
                let now = (ball.0.position, ball.0.radius);
                shooters.land(launched, now, Vec3::ZERO, 0.0);
            }
        }
    }
}

/// Places the balls, a little ahead of the simulation so that they move smoothly at any frame rate.
fn draw_balls(
    mut balls: Query<(&Ball, &mut Transform)>,
    mut trails: ResMut<Trails>,
    mut waited: Local<f32>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
) {
    for (Ball(ball), mut transform) in &mut balls {
        let velocity = ball.dir * ball.speed;
        let at = ball.position + velocity * fixed.overstep().as_secs_f32();
        *waited += ball.speed * time.delta_secs() / (TRAIL * ball.radius);
        let count = waited.floor().min(MOST_TRAIL);
        *waited = waited.fract();
        for n in 0..count as u32 {
            // All along the way since the last frame.
            let back = velocity * time.delta_secs() * n as f32 / count;
            trails.0.push((at - back, velocity, ball.radius));
        }
        transform.translation = at;
    }
}
