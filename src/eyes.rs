//! The black eyes of ragdolls and of the player's figure. Where they are is up to the engine's `props.rs`.

use crate::on_foot::OnFoot;
use bevy::{light::NotShadowCaster, prelude::*};
use sdfengine_bevy::{
    pieces::{self, PlacedBetween},
    simulation::{SceneObject, Simulation},
};
use sdfengine_characters::ragdoll::{EYE_RADIUS, EYES, Ragdolls};
use std::collections::HashMap;

pub struct EyesPlugin;

impl Plugin for EyesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EyeLook>()
            .add_systems(Update, draw.after(pieces::draw_pieces));
    }
}

/// What all eyes share: a ball with a radius of 1 m, and its material.
#[derive(Resource)]
pub struct EyeLook {
    ball: Handle<Mesh>,
    black: Handle<StandardMaterial>,
}

impl FromWorld for EyeLook {
    fn from_world(world: &mut World) -> Self {
        let ball = Sphere::new(1.0)
            .mesh()
            .ico(3)
            .expect("not too many triangles");
        let black = StandardMaterial {
            base_color: Color::BLACK,
            perceptual_roughness: 0.25,
            ..default()
        };
        Self {
            ball: world.resource_mut::<Assets<Mesh>>().add(ball),
            black: world.resource_mut::<Assets<StandardMaterial>>().add(black),
        }
    }
}

impl EyeLook {
    fn ball(&self, at: Vec3, radius: f32) -> impl Bundle {
        (
            Mesh3d(self.ball.clone()),
            MeshMaterial3d(self.black.clone()),
            Transform::from_translation(at).with_scale(Vec3::splat(radius)),
            NotShadowCaster,
        )
    }

    /// One that sits in something soft.
    pub fn soft(&self, at: Transform) -> impl Bundle {
        (
            Mesh3d(self.ball.clone()),
            MeshMaterial3d(self.black.clone()),
            at,
            NotShadowCaster,
        )
    }

    /// The eyes of the player's figure, which faces -z, as seen from the middle of its head.
    pub fn of_player(&self) -> [impl Bundle; 2] {
        EYES.map(|eye| self.ball(eye.with_z(-eye.z), EYE_RADIUS))
    }
}

/// An eye of a ragdoll: the body that it is in, and which of the two it is.
#[derive(Component)]
struct Eye(u32, usize);

/// Keeps the eyes in the heads of the ragdolls, and removes those whose head is gone.
fn draw(
    mut commands: Commands,
    look: Res<EyeLook>,
    simulation: Res<Simulation>,
    players: Query<&OnFoot>,
    placed: Res<PlacedBetween>,
    mut known: Query<(Entity, &Eye, &mut Transform)>,
) {
    let heads: Vec<u32> = players.iter().filter_map(OnFoot::fallen_head).collect();
    let eyes = simulation.0.eyes(&heads);
    let mut eyes: HashMap<(u32, usize), (Vec3, f32)> = eyes
        .into_iter()
        .map(|(body, n, at, radius)| {
            // Those of somebody on their feet go along with what is drawn, which is between two steps.
            let drawn = placed.0.get(&body).and_then(|(to, turn)| {
                let body = simulation.0.bodies.iter().find(|other| other.id == body)?;
                Some(*to + *turn * body.to_local(at))
            });
            ((body, n), (drawn.unwrap_or(at), radius))
        })
        .collect();
    for (entity, eye, mut transform) in &mut known {
        if let Some((at, radius)) = eyes.remove(&(eye.0, eye.1)) {
            let place = Transform::from_translation(at).with_scale(Vec3::splat(radius));
            transform.set_if_neq(place);
        } else {
            commands.entity(entity).try_despawn();
        }
    }
    for ((body, n), (at, radius)) in eyes {
        commands.spawn((look.ball(at, radius), Eye(body, n), SceneObject));
    }
}
