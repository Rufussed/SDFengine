//! Gets the graphics card ready for what a scene doesn't show at first: pieces with cuts in them, loose chunks,
//! dust, and the balls of the singularityLauncher.
//!
//! Each needs a program of its own on the graphics card (a "pipeline"), which is made when it is first drawn. That
//! takes long enough to notice in the middle of the first collapse. So each is drawn once while the scene loads,
//! far too small to see.

use crate::{
    city::{self, ICE_CREAM, OnScreen, SceneLook, SceneObject, Simulation},
    debris,
    render::{DrawnAs, Look, Mirrors, PieceMaterial, Variant, blank_grid},
    sky::SkyImage,
};
use bevy::{
    camera::visibility::NoFrustumCulling, light::NotShadowCaster, platform::collections::HashSet,
    prelude::*,
};
use std::time::Duration;

/// How long they stay. Slow devices need a while to make the programs, and some only finish that once
/// something is drawn with them.
const STAY: Duration = Duration::from_secs(10);
/// Size of what is drawn, as a share of the real thing.
const TINY: f32 = 1e-6;

pub struct RehearsalPlugin;

impl Plugin for RehearsalPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (rehearse_pieces.after(city::draw_pieces), leave_stage),
        );
    }
}

/// Something that is only there to be drawn once.
#[derive(Component)]
pub struct Rehearsal(Timer);

/// What makes the graphics card get ready for something with this mesh and material. All that counts about the mesh
/// is what it says about its corners.
pub fn of<M: Material>(mesh: Handle<Mesh>, material: Handle<M>) -> impl Bundle {
    (
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_scale(Vec3::splat(TINY)),
        // It counts as visible wherever the camera looks.
        NoFrustumCulling,
        Rehearsal(Timer::new(STAY, TimerMode::Once)),
    )
}

/// Draws one of each kind of cut piece and loose chunk that there can be in a new scene.
fn rehearse_pieces(
    mut is_new: Local<bool>,
    look: Res<SceneLook>,
    on_screen: Res<OnScreen>,
    simulation: Res<Simulation>,
    sky: Res<SkyImage>,
    mirrors: Res<Mirrors>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
) {
    *is_new |= look.is_changed();
    if !*is_new || on_screen.0.is_empty() {
        return;
    }
    *is_new = false;

    let blank = images.add(blank_grid());
    let chunks =
        |look: Look| PieceMaterial::of_chunks(look, blank.clone(), sky.0.clone(), &mirrors);
    // Scoops, patches, crates and ragdolls can turn up in any scene.
    let plain = chunks(Look::of(ICE_CREAM, look.images.clone()));
    let uncut = on_screen.0.values().map(|drawn| &drawn.material);
    let cut = uncut.filter_map(|material| materials.get(material));
    let mut cut: Vec<_> = cut
        .map(|material| material.drawn_as(DrawnAs::Grid))
        .collect();
    cut.push(plain.drawn_as(DrawnAs::Grid));
    // What can catch fire looks different then, cut or not. Crates can turn up anywhere.
    let flammable = (simulation.0.bodies.iter()).filter(|body| body.flammable > 0.0);
    let flammable = flammable.filter_map(|body| on_screen.0.get(&body.id));
    let whole = flammable.filter_map(|drawn| materials.get(&drawn.material));
    let whole = whole.flat_map(|m| [m.clone(), m.drawn_as(DrawnAs::Grid)]);
    let crates = [DrawnAs::Box, DrawnAs::Grid].map(|drawn| plain.drawn_as(drawn));
    let burnt: Vec<_> = whole
        .chain(crates)
        .map(|m| m.burnt(blank.clone()))
        .collect();
    // Leaves burn in a way of their own.
    let leaves = (simulation.0.bodies.iter()).filter(|body| body.foliage.is_some());
    let leaves = leaves.filter_map(|body| on_screen.0.get(&body.id));
    let leaves = leaves.filter_map(|drawn| materials.get(&drawn.material));
    let leaves = leaves.flat_map(|m| [m.clone(), m.drawn_as(DrawnAs::Grid)]);
    let leaves: Vec<_> = leaves.map(|m| m.burnt_whole()).collect();
    cut.extend(burnt);
    cut.extend(leaves);

    let towers: HashSet<u32> = simulation.0.bodies.iter().map(|body| body.tower).collect();
    let looks = towers
        .into_iter()
        .filter_map(|tower| look.look_of_chunks(tower));
    let loose = looks.map(chunks).chain([plain.clone()]);

    let mut known: HashSet<Variant> = HashSet::new();
    let block = meshes.add(Cuboid::from_length(1.0));
    let chunk = meshes.add(debris::sample());
    for material in cut {
        if known.insert(material.variant()) {
            commands.spawn((of(block.clone(), materials.add(material)), SceneObject));
        }
    }
    for material in loose {
        if known.insert(material.variant()) {
            let stand_in = of(chunk.clone(), materials.add(material));
            commands.spawn((stand_in, NotShadowCaster, SceneObject));
        }
    }
}

fn leave_stage(
    mut stand_ins: Query<(Entity, &mut Rehearsal)>,
    mut commands: Commands,
    time: Res<Time<Real>>,
) {
    // A single slow frame isn't enough time for all that has to happen.
    let passed = time.delta().min(Duration::from_millis(250));
    for (entity, mut rehearsal) in &mut stand_ins {
        if rehearsal.0.tick(passed).is_finished() {
            commands.entity(entity).try_despawn();
        }
    }
}
