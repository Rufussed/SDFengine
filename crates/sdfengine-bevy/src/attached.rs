//! Shows the ordinary meshes that are parented to something carvable, such as leaves. The engine's `attached.rs`
//! decides where they go, and the game puts them there.

use crate::{
    ground::MatteMaterial,
    simulation::{Draws, SceneObject, Simulation},
    visuals::visual_mesh,
};
use bevy::prelude::*;
use sdfengine_core::{
    attached::{Attached, Attachment, Pose},
    fire::{self, Ember},
    physics::World as Physics,
    timing,
};

pub struct AttachedPlugin;

impl Plugin for AttachedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Attachments>()
            .add_systems(Update, (follow, scorch).chain().in_set(Draws));
    }
}

/// What a mesh that is drawn as it was modelled is drawn with.
#[derive(Clone)]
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

/// How far leaves and the like have burnt, as far as it shows: 0 if they never did, or else the whole part of the
/// stage in the engine's `fire.rs`, which is at least 1.
fn burnt(one: &Attachment) -> u8 {
    if one.is_black {
        one.stage.max(fire::BLACK) as u8
    } else {
        0
    }
}

/// What a colour turns into there, and the light it gives off.
fn scorched(color: Vec3, burnt: u8) -> (Vec3, Vec3) {
    let black = color * 0.12 + 0.008;
    match burnt {
        0 => (color, Vec3::ZERO),
        1 => (black, Vec3::ZERO),
        2 | 6 => (
            black.lerp(Vec3::new(0.2, 0.04, 0.01), 0.6),
            Vec3::new(0.12, 0.02, 0.0),
        ),
        3..=5 => (Vec3::new(0.2, 0.05, 0.012), Vec3::new(0.24, 0.05, 0.005)),
        _ => (Vec3::splat(0.2), Vec3::ZERO),
    }
}

impl VisualMaterial {
    /// The same after a fire has got to it.
    fn scorched(
        &self,
        burnt: u8,
        mattes: &mut Assets<MatteMaterial>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Option<Self> {
        Some(match self {
            Self::Matte(material) => {
                let other = (mattes.get(material)?).recolored(|color| scorched(color, burnt).0);
                Self::Matte(mattes.add(other))
            }
            Self::Standard(material) => {
                let mut other = materials.get(material)?.clone();
                let color = other.base_color.to_linear();
                // Its image has a colour of its own, which can only get darker.
                let (now, glow) = scorched(color.to_vec3(), burnt);
                other.base_color = Color::linear_rgba(now.x, now.y, now.z, color.alpha);
                other.emissive = LinearRgba::rgb(glow.x, glow.y, glow.z);
                Self::Standard(materials.add(other))
            }
        })
    }
}

/// Everything in the scene that is attached to something, each with its entity.
#[derive(Resource, Default)]
pub struct Attachments {
    attached: Attached,
    entities: Vec<Option<Entity>>,
    /// What each is drawn with as long as it isn't burnt, and how far it is burnt as far as it shows.
    materials: Vec<VisualMaterial>,
    burnt: Vec<u8>,
}

impl Attachments {
    /// Shows what a new scene has. The entities of the old one have to be gone.
    pub fn new(
        attached: Attached,
        materials: Vec<VisualMaterial>,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
    ) -> Self {
        let entities = (attached.all.iter().zip(&materials))
            .map(|(one, material)| {
                let mesh = Mesh3d(meshes.add(visual_mesh(&one.visual)));
                let mut entity = commands.spawn((mesh, transform(&one.pose?), SceneObject));
                material.put_on(&mut entity);
                Some(entity.id())
            })
            .collect();
        Self {
            burnt: vec![0; attached.all.len()],
            attached,
            entities,
            materials,
        }
    }

    /// See [`Attached::burn`]. First looks where everything is now, as `follow` only does that once a frame.
    pub fn burn(&mut self, world: &mut Physics, is_wet: impl FnMut(Vec3, Vec3, f32) -> bool) {
        self.attached.update(world);
        self.attached.burn(world, is_wet);
    }

    pub fn embers(&self) -> Vec<Ember> {
        self.attached.embers()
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
    let _time = timing::span("picture: attached things");
    let Attachments {
        attached, entities, ..
    } = &mut *attachments;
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

/// Changes the colours of what is on fire, whenever it gets to the next stage.
fn scorch(
    mut attachments: ResMut<Attachments>,
    mut commands: Commands,
    mut mattes: ResMut<Assets<MatteMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let _time = timing::span("picture: attached things");
    let changed = |own: &Attachments| {
        let all = own.attached.all.iter().zip(&own.burnt);
        all.enumerate()
            .filter(|(_, (one, was))| burnt(one) != **was)
            .map(|(i, _)| i)
            .collect::<Vec<_>>()
    };
    let changed = changed(&attachments);
    if changed.is_empty() {
        return;
    }
    let own = &mut *attachments;
    for i in changed {
        let now = burnt(&own.attached.all[i]);
        own.burnt[i] = now;
        let material = own.materials[i].scorched(now, &mut mattes, &mut materials);
        if let (Some(entity), Some(material)) = (own.entities[i], material) {
            material.put_on(&mut commands.entity(entity));
        }
    }
}
