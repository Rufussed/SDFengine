//! What the player looks like: the simple shape of a ragdoll. Where its limbs are is up to the engine's
//! `rapier/figure.rs`, and what the arms do to `arms.rs`.

use crate::{
    arms::{Arms, gait},
    camera::Pov,
    eyes::EyeLook,
    glow::{self, Layer},
    lab::LabState,
    on_foot::OnFoot,
    players::Player,
    saber::SaberSize,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::{
    pieces::{self, FLESH_ALPHA, OwnLook, PLAIN_ALPHA, PlacedBetween, SceneLook},
    render::net_mesh,
    simulation::{SceneObject, Simulation},
    surfaces::SurfaceUniform,
};
use sdfengine_characters::{
    boot, figure, flesh,
    ragdoll::{DOLL, HEAD, LIMBS, fallen_player},
};
use sdfengine_core::timing;

/// Ragdolls look like ice cream, but orange, and everybody is flesh inside.
const DOLL_COLOR: Color = Color::linear_rgba(0.8, 0.3, 0.05, PLAIN_ALPHA);
const FLESH: Color = Color::linear_rgba(0.3, 0.01, 0.01, FLESH_ALPHA);
/// From the soles to the middle, in metres.
const MIDDLE: f32 = 1.0;
/// The arms swing all the way from this speed on, in metres a second.
pub const BRISK: f32 = 5.0;

/// Tells the engine what ragdolls look like, and the player who fell over.
pub fn add_looks(look: &mut SceneLook) {
    let players = (0..Player::MOST).map(Player);
    let players = players.map(|player| (fallen_player(player.0), look_of(player)));
    look.own
        .extend(players.chain([(DOLL, of_flesh(DOLL_COLOR))]));
}

/// What a player looks like who is of flesh and blood.
pub fn look_of(player: Player) -> OwnLook {
    of_flesh(player.color().with_alpha(PLAIN_ALPHA))
}

/// Something alive of this colour. No chunks fly off it.
fn of_flesh(tint: Color) -> OwnLook {
    OwnLook {
        tint,
        inside: Some(FLESH),
        surfaces: [SurfaceUniform::NONE; 2],
        makeup: None,
    }
}

pub struct FigurePlugin;

impl Plugin for FigurePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            draw.after(crate::camera::fly)
                .after(crate::weapons::swap)
                .before(pieces::draw_pieces),
        )
        .add_observer(remove);
    }
}

/// The entities of the figure: one for each limb, and those that the blade is made of.
#[derive(Component, Default)]
pub struct OnScreen {
    scene: u32,
    root: Option<Entity>,
    limbs: Vec<Entity>,
    /// Whether the limbs are hidden, because something soft is there instead.
    is_soft: bool,
    blade: Vec<(Entity, Layer)>,
    /// What the blade was drawn for.
    size: SaberSize,
}

/// Whoever left takes their figure along.
fn remove(left: On<Remove<OnScreen>>, figures: Query<&OnScreen>, mut commands: Commands) {
    let figure = figures.get(left.entity).ok();
    if let Some(root) = figure.and_then(|figure| figure.root) {
        commands.entity(root).try_despawn();
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw(
    mut players: Query<(&Player, &mut OnScreen, &mut Arms, &OnFoot, &Weapon, &Pov)>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    eyes: Res<EyeLook>,
    lab: Res<LabState>,
    size: Res<SaberSize>,
    steps: Res<Time<Fixed>>,
    simulation: Res<Simulation>,
    mut placed: ResMut<PlacedBetween>,
) {
    let _time = timing::span("picture: players");
    let share_of_step = steps.overstep_fraction();
    placed.0.clear();
    for (player, mut on_screen, mut arms, body, weapon, pov) in &mut players {
        if on_screen.scene != lab.scene() {
            // The entities went with the old scene.
            *on_screen = OnScreen {
                scene: lab.scene(),
                ..default()
            };
        }
        let Some(stance) = body.seen(share_of_step) else {
            continue;
        };
        let is_new = on_screen.root.is_none();
        if is_new {
            spawn(
                &mut on_screen,
                &mut commands,
                &mut meshes,
                &mut materials,
                &eyes,
                player.color(),
            );
        }
        if is_new || on_screen.size != *size {
            on_screen.size = *size;
            for (part, layer) in &on_screen.blade {
                let mesh = meshes.add(layer.mesh(size.length, size.thickness));
                commands.entity(*part).insert(Mesh3d(mesh));
            }
        }
        let Some(root) = on_screen.root else {
            continue;
        };
        // While it lies on the ground, there is a ragdoll in its place.
        let shown = |yes: bool| {
            if yes {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            }
        };
        let ahead = pov.ahead();
        let yaw = (-ahead.x).atan2(-ahead.z);
        let place = Transform::from_translation(stance.at - Vec3::Y * MIDDLE)
            .with_rotation(Quat::from_rotation_y(yaw));
        commands.entity(root).insert((place, shown(stance.upright)));

        let is_soft = body.lab.soft_body.is_some();
        if is_new && is_soft || on_screen.is_soft != is_soft {
            // They have another body then. All that is left of this one is what it holds.
            on_screen.is_soft = is_soft;
            for limb in &on_screen.limbs {
                commands.entity(*limb).insert(shown(!is_soft));
            }
        }

        if !(player.0 == 0 && lab.gingerbread.is_player()) {
            // The engine draws what is left of limbs that were cut, and all of those that aren't of flesh.
            for (n, limb) in on_screen.limbs.iter().enumerate() {
                let is_plain = !is_soft && body.lab.is_plain(n);
                commands.entity(*limb).insert(shown(is_plain));
            }
        }

        arms.gait = gait(&stance, BRISK);
        let mut set = |limb: usize, at: Transform| {
            commands.entity(on_screen.limbs[limb]).insert(at);
        };
        let back = place.rotation.inverse();
        // As the root sees it.
        let seen = |(at, turn): (Vec3, Quat)| {
            Transform::from_translation(back * (at - place.translation)).with_rotation(back * turn)
        };
        for (limb, at) in figure::legs(&stance) {
            let at = seen(at);
            // The mesh of a boot begins at the ankle, and the limb in its middle.
            let to_ankle = if LIMBS[limb].is_boot() {
                boot::ANKLE - boot::MIDDLE
            } else {
                Vec3::ZERO
            };
            set(limb, at * Transform::from_translation(to_ankle));
        }
        for (limb, at) in figure::torso(&stance, place.rotation) {
            set(limb, seen(at));
        }
        let holds = *weapon == Weapon::Lightsaber && body.lab.has_right_hand();
        let Some((now, dir)) = arms.seen(share_of_step) else {
            continue;
        };
        for (n, arm) in now.iter().enumerate() {
            for (limb, (at, turn)) in figure::arm(n, arm, Quat::IDENTITY) {
                set(limb, Transform::from_translation(at).with_rotation(turn));
            }
        }
        if stance.upright {
            let feet = place.translation;
            let held = now.map(|arm| arm.map(|p| feet + place.rotation * p));
            let places = flesh::places(&stance, &held, place.rotation);
            placed
                .0
                .extend(body.lab.shown_places(&simulation.0, &places));
        }
        // From the palm, wherever that got to, as something may be in its way.
        let at = glow::place(now[1].palm, dir, size.length);
        for &(part, _) in &on_screen.blade {
            commands.entity(part).insert((at, shown(holds)));
        }
    }
}

fn spawn(
    on_screen: &mut OnScreen,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    eyes: &EyeLook,
    color: Color,
) {
    let skin = materials.add(StandardMaterial {
        base_color: color,
        perceptual_roughness: 0.8,
        ..default()
    });
    let root = commands
        .spawn((Transform::default(), Visibility::default(), SceneObject))
        .id();
    let limbs = LIMBS.iter().map(|limb| {
        let at =
            Transform::from_translation(limb.at).with_rotation(Quat::from_rotation_z(limb.lies));
        let mesh = meshes.add(if limb.is_boot() {
            net_mesh(boot::mesh())
        } else {
            let capsule: Mesh = Capsule3d::new(limb.radius, limb.half * 2.0).into();
            capsule.scaled_by(Vec3::new(limb.flat, 1.0, 1.0))
        });
        let entity = commands.spawn((Mesh3d(mesh), MeshMaterial3d(skin.clone()), at));
        entity.id()
    });
    let limbs: Vec<Entity> = limbs.collect();
    let (middle, glow) = (Color::srgb(1.0, 0.55, 0.5), Color::srgb(1.0, 0.02, 0.02));
    let blade = glow::spawn(commands, materials, middle, glow);
    let parts: Vec<Entity> = blade.iter().map(|(part, _)| *part).collect();
    for eye in eyes.of_player() {
        commands.entity(limbs[HEAD]).with_child(eye);
    }
    commands.entity(root).add_children(&limbs);
    commands.entity(root).add_children(&parts);
    (on_screen.root, on_screen.limbs, on_screen.blade) = (Some(root), limbs, blade);
}
