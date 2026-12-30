//! What the player looks like: the simple shape of a ragdoll, with a crude walk. What the arms
//! do is up to `arms.rs`. Only for looks, the physics sees a capsule.

use crate::{arms::Arms, camera::Pov, city::SceneObject, lab::LabState, weapons::Weapon};
use bevy::{light::NotShadowCaster, prelude::*};
use sdfengine_core::{
    props::{LIMBS, LOWER_ARMS, SHINS, THIGHS, UPPER_ARMS},
    saber,
};
use std::f32::consts::PI;

pub const COLOR: Color = Color::linear_rgb(0.05, 0.25, 0.8);
/// From the soles to the middle, in metres.
const MIDDLE: f32 = 1.0;
/// How far the legs swing, in radians, and how many metres two steps cover, at a normal walk.
const SWING: f32 = 0.75;
const STRIDE: f32 = 3.2;
const BRISK: f32 = 5.0;
/// The right hip.
const HIP: Vec3 = Vec3::new(0.12, 1.02, 0.0);
/// From one joint of a leg to the next.
const LEG: f32 = 0.5;

pub struct FigurePlugin;

impl Plugin for FigurePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OnScreen>().add_systems(
            Update,
            draw.after(crate::camera::fly).after(crate::weapons::swap),
        );
    }
}

/// The entities of the figure: one for each limb, and those that the blade is made of.
#[derive(Default, Resource)]
struct OnScreen {
    scene: u32,
    root: Option<Entity>,
    limbs: Vec<Entity>,
    blade: Vec<Entity>,
    /// How far through its two steps it is, in turns.
    stride: f32,
}

/// Places a limb, which is a capsule along its y axis, between two joints.
fn between(a: Vec3, b: Vec3) -> Transform {
    let way = (b - a).normalize_or(Vec3::Y);
    Transform::from_translation((a + b) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, way))
}

/// The leg on one side: thigh and shin. `phase` is in turns.
fn leg(side: f32, phase: f32, share: f32) -> [Transform; 2] {
    let angle = phase * 2.0 * PI;
    let down = |forward: f32| Vec3::new(0.0, -forward.cos(), -forward.sin());
    let swing = angle.sin() * SWING * share;
    // The knee bends while the leg comes forward.
    let bend = angle.cos().max(0.0) * 1.2 * share + 0.05;
    let hip = HIP * Vec3::new(side, 1.0, 1.0);
    let knee = hip + down(swing) * LEG;
    let foot = knee + down(swing - bend) * LEG;
    [between(hip, knee), between(knee, foot)]
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut on_screen: ResMut<OnScreen>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    lab: Res<LabState>,
    weapon: Res<Weapon>,
    mut arms: ResMut<Arms>,
    pov: Single<&Pov>,
    time: Res<Time>,
    steps: Res<Time<Fixed>>,
) {
    if on_screen.scene != lab.scene() {
        // The entities went with the old scene.
        *on_screen = OnScreen {
            scene: lab.scene(),
            ..default()
        };
    }
    let share_of_step = steps.overstep_fraction();
    let Some(stance) = lab.seen(share_of_step) else {
        return;
    };
    if on_screen.root.is_none() {
        spawn(&mut on_screen, &mut commands, &mut meshes, &mut materials);
    }
    let Some(root) = on_screen.root else { return };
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

    on_screen.stride = (on_screen.stride + stance.speed * time.delta_secs() / STRIDE).fract();
    let (phase, share) = if stance.grounded {
        (on_screen.stride, (stance.speed / BRISK).min(1.0))
    } else {
        // One leg ahead of the other in the air.
        (0.1, 0.8)
    };
    arms.gait = (phase, share);
    let mut set = |limb: usize, at: Transform| {
        commands.entity(on_screen.limbs[limb]).insert(at);
    };
    for (n, side) in [-1.0, 1.0].into_iter().enumerate() {
        let [thigh, shin] = leg(side, phase + 0.5 * n as f32, share);
        set(THIGHS[n], thigh);
        set(SHINS[n], shin);
    }
    let holds = *weapon == Weapon::Lightsaber;
    let Some((now, dir)) = arms.seen(share_of_step) else {
        return;
    };
    for (n, arm) in now.iter().enumerate() {
        set(UPPER_ARMS[n], between(arm.shoulder, arm.elbow));
        set(LOWER_ARMS[n], between(arm.elbow, arm.hand));
    }
    // From where the hand got to, as something may be in its way.
    let middle = now[1].hand + dir * saber::LENGTH * 0.5;
    let along = Quat::from_rotation_arc(Vec3::Y, dir);
    for &part in &on_screen.blade {
        let at = Transform::from_translation(middle).with_rotation(along);
        commands.entity(part).insert((at, shown(holds)));
    }
}

fn spawn(
    on_screen: &mut OnScreen,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let skin = materials.add(StandardMaterial {
        base_color: COLOR,
        perceptual_roughness: 0.8,
        ..default()
    });
    let root = commands
        .spawn((Transform::default(), Visibility::default(), SceneObject))
        .id();
    let limbs = LIMBS.iter().map(|limb| {
        let at =
            Transform::from_translation(limb.at).with_rotation(Quat::from_rotation_z(limb.lies));
        let mesh = meshes.add(Capsule3d::new(limb.radius, limb.half * 2.0));
        let entity = commands.spawn((Mesh3d(mesh), MeshMaterial3d(skin.clone()), at));
        entity.id()
    });
    let limbs: Vec<Entity> = limbs.collect();
    // The blade: a bright middle, as thick as what it cuts, in a glow that fades outwards.
    let radius = saber::THICKNESS * 0.5;
    let shells = [
        (0.5, Color::srgb(1.0, 0.55, 0.5), AlphaMode::Opaque),
        (1.0, Color::srgba(1.0, 0.02, 0.02, 0.8), AlphaMode::Blend),
        (1.7, Color::srgba(1.0, 0.02, 0.02, 0.3), AlphaMode::Blend),
        (2.6, Color::srgba(1.0, 0.02, 0.02, 0.15), AlphaMode::Blend),
    ];
    let blade = shells.into_iter().map(|(wide, base_color, alpha_mode)| {
        let mesh = meshes.add(Capsule3d::new(radius * wide, saber::LENGTH - 2.0 * radius));
        let material = materials.add(StandardMaterial {
            base_color,
            alpha_mode,
            unlit: true,
            ..default()
        });
        let parts = (Mesh3d(mesh), MeshMaterial3d(material), NotShadowCaster);
        commands.spawn((parts, Visibility::Hidden)).id()
    });
    let blade: Vec<Entity> = blade.collect();
    commands.entity(root).add_children(&limbs);
    commands.entity(root).add_children(&blade);
    (on_screen.root, on_screen.limbs, on_screen.blade) = (Some(root), limbs, blade);
}
