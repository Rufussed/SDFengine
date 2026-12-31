//! Shows the ordinary meshes that are parented to something carvable, such as leaves. The engine's `attached.rs`
//! decides where they go, and `scenes.rs` puts them there.

use crate::{
    camera,
    city::{SceneObject, Simulation},
    ground::MatteMaterial,
    scenes::visual_mesh,
};
use bevy::prelude::*;
use sdfengine_core::attached::{Attached, Pose};

pub struct AttachedPlugin;

impl Plugin for AttachedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Attachments>()
            .add_systems(Update, follow.after(camera::fly));
    }
}

/// What a mesh that is drawn as it was modelled is drawn with.
pub enum VisualMaterial {
    Matte(Handle<MatteMaterial>),
    Standard(Handle<StandardMaterial>),
}

impl VisualMaterial {
    pub fn put_on(&self, entity: &mut EntityCommands) {
        match self {
            Self::Matte(material) => entity.insert(MeshMaterial3d(material.clone())),
            Self::Standard(material) => entity.insert(MeshMaterial3d(material.clone())),
        };
    }
}

/// Everything in the scene that is attached to something, each with its entity.
#[derive(Resource, Default)]
pub struct Attachments {
    attached: Attached,
    entities: Vec<Option<Entity>>,
}

impl Attachments {
    /// Shows what a new scene has. The entities of the old one have to be gone.
    pub fn new(
        attached: Attached,
        materials: Vec<VisualMaterial>,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
    ) -> Self {
        let entities = (attached.all.iter().zip(materials))
            .map(|(one, material)| {
                let mesh = Mesh3d(meshes.add(visual_mesh(&one.visual)));
                let mut entity = commands.spawn((mesh, transform(&one.pose?), SceneObject));
                material.put_on(&mut entity);
                Some(entity.id())
            })
            .collect();
        Self { attached, entities }
    }
}

fn transform(pose: &Pose) -> Transform {
    Transform {
        translation: pose.position,
        rotation: pose.rotation,
        scale: Vec3::splat(pose.scale),
    }
}

/// Moves everything along with what it is attached to.
fn follow(
    mut attachments: ResMut<Attachments>,
    simulation: Res<Simulation>,
    mut commands: Commands,
    mut transforms: Query<&mut Transform>,
) {
    let Attachments { attached, entities } = &mut *attachments;
    attached.update(&simulation.0);
    for (one, shown) in attached.all.iter().zip(entities) {
        let Some(entity) = *shown else { continue };
        let Some(pose) = &one.pose else {
            commands.entity(entity).despawn();
            *shown = None;
            continue;
        };
        if let Ok(mut old) = transforms.get_mut(entity) {
            // Most things stand still, and then nothing has to go to the graphics card.
            old.set_if_neq(transform(pose));
        }
    }
}
