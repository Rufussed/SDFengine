//! What the player looks like: the simple shape of a ragdoll. Where the legs go is up to the engine's
//! `rapier/strides.rs`, and what the arms do to `arms.rs`.

use crate::{
    arms::{Arms, gait},
    camera::Pov,
    city::SceneObject,
    eyes::EyeLook,
    glow::{self, Layer},
    lab::LabState,
    render::net_mesh,
    saber::SaberSize,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_core::{
    boot,
    props::{ARMS, FEET, FORE_ARMS, HEAD, HIPS, LEGS, LIMBS, SPINE2, UP_LEGS},
    rapier::strides::Strides,
};

pub const COLOR: Color = Color::linear_rgb(0.05, 0.25, 0.8);
/// From the soles to the middle, in metres.
const MIDDLE: f32 = 1.0;
/// The arms swing all the way from this speed on, in metres a second.
pub const BRISK: f32 = 5.0;
/// How high the hips and knees of a ragdoll are that stands, in metres.
const HIP: f32 = 1.02;
const KNEE: f32 = 0.52;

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
    blade: Vec<(Entity, Layer)>,
    /// What the blade was drawn for.
    size: SaberSize,
}

/// Places a limb, which is a capsule along its y axis, between two joints.
fn between(a: Vec3, b: Vec3) -> Transform {
    let way = (b - a).normalize_or(Vec3::Y);
    Transform::from_translation((a + b) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, way))
}

/// Places a limb that hangs from a joint and points to the next one. `high` is how high that joint is in a ragdoll
/// that stands.
fn hangs(limb: usize, high: f32, from: Vec3, to: Vec3) -> Transform {
    let way = (to - from).normalize_or(Vec3::NEG_Y);
    Transform::from_translation(from + way * (high - LIMBS[limb].at.y))
        .with_rotation(Quat::from_rotation_arc(Vec3::NEG_Y, way))
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut on_screen: ResMut<OnScreen>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    eyes: Res<EyeLook>,
    lab: Res<LabState>,
    weapon: Res<Weapon>,
    size: Res<SaberSize>,
    mut arms: ResMut<Arms>,
    pov: Single<&Pov>,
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
    let is_new = on_screen.root.is_none();
    if is_new {
        spawn(
            &mut on_screen,
            &mut commands,
            &mut meshes,
            &mut materials,
            &eyes,
        );
    }
    if is_new || on_screen.size != *size {
        on_screen.size = *size;
        for (part, layer) in &on_screen.blade {
            let mesh = meshes.add(layer.mesh(size.length, size.thickness));
            commands.entity(*part).insert(Mesh3d(mesh));
        }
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

    if is_new && lab.gingerbread.is_player() {
        // They have another body. All that is left of this one is what it holds.
        for limb in &on_screen.limbs {
            commands.entity(*limb).insert(Visibility::Hidden);
        }
    }

    arms.gait = gait(&stance, BRISK);
    let mut set = |limb: usize, at: Transform| {
        commands.entity(on_screen.limbs[limb]).insert(at);
    };
    let back = place.rotation.inverse();
    for (n, leg) in stance.legs.iter().enumerate() {
        let [hip, knee, ankle] =
            [leg.hip, leg.knee, leg.ankle].map(|p| back * (p - place.translation));
        set(UP_LEGS[n], hangs(UP_LEGS[n], HIP, hip, knee));
        set(LEGS[n], hangs(LEGS[n], KNEE, knee, ankle));
        let boot = Transform::from_translation(ankle).with_rotation(back * leg.turn);
        set(FEET[n], boot);
    }
    // The hips turn to where the legs go, and the torso leans that way but keeps facing ahead.
    let hips = back * Quat::from_rotation_y(stance.hips) * Quat::from_rotation_z(LIMBS[HIPS].lies);
    set(
        HIPS,
        Transform::from_translation(LIMBS[HIPS].at).with_rotation(hips),
    );
    let lean = back * stance.lean * place.rotation;
    for (limb, share) in [(SPINE2, 1.0), (HEAD, 0.4)] {
        // The head stays more upright.
        let at = Strides::leaned(lean, LIMBS[limb].at);
        let turn = Quat::IDENTITY.slerp(lean, share);
        set(limb, Transform::from_translation(at).with_rotation(turn));
    }
    let holds = *weapon == Weapon::Lightsaber;
    let Some((now, dir)) = arms.seen(share_of_step) else {
        return;
    };
    for (n, arm) in now.iter().enumerate() {
        set(ARMS[n], between(arm.shoulder, arm.elbow));
        set(FORE_ARMS[n], between(arm.elbow, arm.hand));
    }
    // From where the hand got to, as something may be in its way.
    let at = glow::place(now[1].hand, dir, size.length);
    for &(part, _) in &on_screen.blade {
        commands.entity(part).insert((at, shown(holds)));
    }
}

fn spawn(
    on_screen: &mut OnScreen,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    eyes: &EyeLook,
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
        let mesh = meshes.add(if limb.is_boot() {
            net_mesh(boot::mesh())
        } else {
            Capsule3d::new(limb.radius, limb.half * 2.0).into()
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
