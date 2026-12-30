//! What a blade of light looks like: a bright middle, as thick as what it cuts, in a glow that fades outwards.
//! The lightsaber and the beam are both drawn with this.

use bevy::{camera::visibility::NoFrustumCulling, light::NotShadowCaster, prelude::*};

/// The layers from the inside out: how thick they are compared to the blade, and how opaque.
const LAYERS: [(f32, f32); 4] = [(0.5, 1.0), (1.0, 0.8), (1.7, 0.3), (2.6, 0.15)];

/// The layer that this entity shows.
#[derive(Component, Clone, Copy)]
pub struct Layer(f32);

impl Layer {
    /// Its shape, for a blade of this length and thickness.
    pub fn mesh(self, length: f32, thickness: f32) -> Mesh {
        let straight = (length - thickness).max(0.0);
        Capsule3d::new(thickness * 0.5 * self.0, straight).into()
    }
}

/// Where the layers go for a blade that starts here and points there.
pub fn place(hilt: Vec3, dir: Vec3, length: f32) -> Transform {
    Transform::from_translation(hilt + dir * length * 0.5)
        .with_rotation(Quat::from_rotation_arc(Vec3::Y, dir))
}

/// Makes the layers, hidden at first and without a shape.
pub fn spawn(
    commands: &mut Commands,
    materials: &mut Assets<StandardMaterial>,
    middle: Color,
    glow: Color,
) -> Vec<(Entity, Layer)> {
    let layers = LAYERS.map(|(wide, opacity)| {
        let is_middle = opacity == 1.0;
        let material = materials.add(StandardMaterial {
            base_color: if is_middle {
                middle
            } else {
                glow.with_alpha(opacity)
            },
            alpha_mode: if is_middle {
                AlphaMode::Opaque
            } else {
                AlphaMode::Blend
            },
            unlit: true,
            ..default()
        });
        let layer = Layer(wide);
        let looks = (MeshMaterial3d(material), NotShadowCaster, NoFrustumCulling);
        let entity = commands.spawn((layer, looks, Transform::default(), Visibility::Hidden));
        (entity.id(), layer)
    });
    layers.to_vec()
}
