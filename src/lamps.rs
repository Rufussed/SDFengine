//! The sun and the lamps. A scene can bring its own, which were lights in Blender. All of them are Bevy's, so that
//! ordinary materials know about them. `light.wesl` is for the game's own materials.

use crate::city::SceneObject;
use bevy::{
    light::{CascadeShadowConfigBuilder, cluster::ClusterConfig},
    prelude::*,
    shader::load_shader_library,
};
use sdfengine_core::lights::{Light, LightKind};

/// Where the light comes from until the sky has its say.
const SUN_POSITION: Vec3 = Vec3::new(60.0, 110.0, 80.0);
/// What a watt from Blender is here, which makes up for the exposure of the camera. Something white looks as bright
/// as in Blender with that.
const PER_WATT: f32 = 1.2;

pub struct LampsPlugin;

impl Plugin for LampsPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "light.wesl");
        app.add_systems(Startup, spawn_sun);
    }
}

/// Marks the sun. There is always one, even if it is dark.
#[derive(Component)]
pub struct Sun;

fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        Sun,
        sun(None),
        // Four shadow maps, each for a stretch of about four times the distance of the one before. Close to
        // the camera, one of their pixels is under 2 cm wide, so that even thin arms have a shadow. A single
        // map for everything has pixels of 70 cm.
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            minimum_distance: 0.1,
            first_cascade_far_bound: 15.0,
            maximum_distance: 600.0,
            // Where two of them overlap, both are read, which takes time.
            overlap_proportion: 0.1,
        }
        .build(),
    ));
}

/// The sun of a scene, or else a usual one. `sky.rs` moves that and gives it the colour of the hour.
pub fn sun(own: Option<&Light>) -> (DirectionalLight, Transform) {
    let Some(own) = own else {
        let light = DirectionalLight {
            color: Color::srgb(1.0, 0.95, 0.85),
            illuminance: 3.2,
            shadow_maps_enabled: true,
            ..default()
        };
        let place = Transform::from_translation(SUN_POSITION).looking_at(Vec3::ZERO, Vec3::Y);
        return (light, place);
    };
    let light = DirectionalLight {
        // `light.wesl` tells it from the usual one by the alpha, which means nothing to Bevy.
        color: color_of(own).with_alpha(0.0),
        illuminance: own.strength * PER_WATT,
        shadow_maps_enabled: own.shadows,
        ..default()
    };
    (light, Transform::default().looking_to(own.ahead, Vec3::Y))
}

fn color_of(light: &Light) -> Color {
    Color::linear_rgb(light.color.x, light.color.y, light.color.z)
}

/// Adds a lamp to the scene.
pub fn spawn(lamp: &Light, commands: &mut Commands) {
    let place = Transform::from_translation(lamp.position).looking_to(lamp.ahead, Vec3::Y);
    // Both kinds are as strong as if they shone in all directions, in Blender as well as here.
    let intensity = lamp.strength * PER_WATT;
    let mut entity = commands.spawn((place, SceneObject));
    match lamp.kind {
        // The scene's one sun is set by `sun`.
        LightKind::Sun => {}
        LightKind::Point => {
            entity.insert(PointLight {
                color: color_of(lamp),
                intensity,
                range: lamp.range,
                shadow_maps_enabled: lamp.shadows,
                ..default()
            });
        }
        LightKind::Spot { inner, outer } => {
            // Its shadow map can't see as much as half of everything.
            let outer = outer.min(1.5);
            entity.insert(SpotLight {
                color: color_of(lamp),
                intensity,
                range: lamp.range,
                shadow_maps_enabled: lamp.shadows,
                outer_angle: outer,
                inner_angle: inner.min(outer),
                ..default()
            });
        }
    }
}

/// How the camera sorts this many lamps by the part of the view that they reach. With a few, looking at all of them
/// everywhere is quicker.
pub fn sorting(lamps: usize) -> ClusterConfig {
    if lamps <= 4 {
        ClusterConfig::Single
    } else {
        ClusterConfig::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sun_from_blender_takes_the_place_of_the_usual_one() {
        let level = include_bytes!("../crates/sdfengine-core/tests/data/lights.glb");
        let level = sdfengine_core::level::Level::from_glb(level).unwrap();
        let (usual, _) = sun(None);
        assert_eq!(usual.color.alpha(), 1.0);
        let (own, place) = sun(level.sun.as_ref());
        // 2.7 W in Blender are about as strong as the usual one.
        assert!((own.illuminance - usual.illuminance).abs() < 0.1);
        assert_eq!(own.color.alpha(), 0.0);
        assert!(place.forward().y < -0.1 && place.forward().z < -0.9);
    }
}
