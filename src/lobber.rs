//! The icecreamLobber: each tap lobs one scoop of ice cream. How it flies and sticks to things is in
//! `scoops.rs`.

use crate::{
    camera::{self, Eyes, Pov},
    cast::{Fire, Launched, Shooters},
    ripples::Ripples,
    settings::Settings,
    substances::Substances,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::{
    pieces::{ICE_CREAM, OwnLook, SceneLook},
    render::{DrawnAs, Look, Mirrors, PieceMaterial, grid_image},
    simulation::{SceneObject, Simulation},
    sky_image::SkyImage,
    surfaces::{Pictures, Stack},
};
use sdfengine_core::{
    scoops::{self, Scoop},
    timing,
};

/// A scoop starts out around the camera, and only shows once its outside is this far away, in metres.
const SHOWS_FROM: f32 = 1.0;

pub struct LobberPlugin;

impl Plugin for LobberPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw_scoops.after(camera::fly));
    }
}

#[derive(Component)]
pub struct Flying(Scoop);

/// The mesh and material of flying scoops with this radius, that are made of something else than usual if it has a look. They are drawn in the same way as the bodies that
/// they turn into, so nothing seems to change when they do.
pub struct ScoopLook(f32, Option<OwnLook>, Handle<Mesh>, Handle<PieceMaterial>);

/// Lobs a scoop from the camera towards the tapped point. It falls short of anything far away.
pub fn fire(
    mut look: Local<Option<ScoopLook>>,
    mut fires: MessageReader<Fire>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
    scene: Res<SceneLook>,
    sky: Res<SkyImage>,
    mirrors: Res<Mirrors>,
    settings: Res<Settings>,
) {
    let _time = timing::span("weapons");
    let fired = fires
        .read()
        .filter(|fire| fire.weapon == Weapon::IcecreamLobber);
    let fired: Vec<_> = fired.collect();
    if fired.is_empty() {
        return;
    }
    let ball = settings.scoop.ball();
    let now = scene.own.get(&scoops::TOWER);
    if look
        .as_ref()
        .is_some_and(|look| look.0 != ball.radius || look.1.as_ref() != now)
    {
        *look = None;
    }
    let look = look.get_or_insert_with(|| {
        let piece = &ball.piece();
        let color = now.map_or(ICE_CREAM, |now| now.tint);
        let mut colors = Look::of(color, images.add(Stack::new(&Pictures::none()).image()));
        if let Some(now) = now {
            (colors.inside, [colors.outside, colors.within]) = (now.inside, now.surfaces);
        }
        ScoopLook(
            ball.radius,
            now.copied(),
            meshes.add(Cuboid::from_size(piece.size())),
            materials.add(PieceMaterial::new(
                piece,
                images.add(grid_image(piece)),
                sky.0.clone(),
                None,
                colors,
                DrawnAs::Grid,
                &mirrors,
            )),
        )
    });
    for Fire {
        from,
        dir,
        launched,
        ..
    } in fired
    {
        commands.spawn((
            Mesh3d(look.2.clone()),
            MeshMaterial3d(look.3.clone()),
            Transform::from_translation(*from),
            Visibility::Hidden,
            Flying(Scoop::launch(ball, *from, **dir)),
            SceneObject,
            *launched,
        ));
    }
}

/// Moves the scoops. One that has stuck to something is drawn by the engine from then on.
pub fn advance(
    mut simulation: ResMut<Simulation>,
    mut ripples: ResMut<Ripples>,
    mut scoops: Query<(Entity, &mut Flying, &Launched)>,
    mut shooters: Shooters,
    settings: Res<Settings>,
    substances: Res<Substances>,
    mut commands: Commands,
    time: Res<Time>,
) {
    let _time = timing::span("weapons");
    // One of iron hits harder. In what the engine measures masses in.
    let mass = settings.scoop.volume() * substances.scoop_density(settings.scoop.density);
    for (entity, mut scoop, launched) in scoops.iter_mut().sort::<&Launched>() {
        let (now, velocity) = ((scoop.0.position, scoop.0.ball.radius), scoop.0.velocity);
        shooters.spare(launched, now, &mut simulation.0, |world| {
            world.advance_scoop(&mut scoop.0, time.delta_secs());
        });
        // It goes through somebody like through soft snow, and takes them along.
        let now = (scoop.0.position, now.1);
        shooters.land(launched, now, velocity, mass);
        let scoop = &scoop.0;
        if scoop.finished() || ripples.swallow_ball(scoop.position, scoop.ball.radius) {
            commands.entity(entity).despawn();
        }
    }
}

/// Places the scoops, a little ahead of the simulation so that they move smoothly.
fn draw_scoops(
    mut scoops: Query<(&Flying, &mut Transform, &mut Visibility), Without<Pov>>,
    eyes: Eyes,
    time: Res<Time<Fixed>>,
) {
    for (Flying(scoop), mut transform, mut visibility) in &mut scoops {
        transform.translation = scoop.position + scoop.velocity * time.overstep().as_secs_f32();
        let away = eyes.distance(transform.translation);
        let shown = if away > scoop.ball.radius + SHOWS_FROM {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
    }
}
