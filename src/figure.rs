//! What the player looks like: the simple shape of a ragdoll, with a crude walk. What the arms
//! do is up to `arms.rs`. Only for looks, the physics sees a capsule.

use crate::{
    arms::Arms,
    camera::Pov,
    city::{SceneObject, Simulation},
    eyes::EyeLook,
    glow::{self, Layer},
    lab::LabState,
    render::net_mesh,
    saber::SaberSize,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_core::{
    boot::{self, Boot},
    props::{ARMS, FEET, FORE_ARMS, HEAD, LEGS, LIMBS, UP_LEGS},
    snow::Foot,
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
/// From the hip to the knee, and from there to the ankle.
const THIGH: f32 = 0.5;
const SHIN: f32 = 0.42;
/// How much of the tilt of the shin a foot takes on while it comes forward.
const TRAILS: f32 = 0.6;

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
    /// How far through its two steps it is, in turns.
    stride: f32,
}

/// Places a limb, which is a capsule along its y axis, between two joints.
fn between(a: Vec3, b: Vec3) -> Transform {
    let way = (b - a).normalize_or(Vec3::Y);
    Transform::from_translation((a + b) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, way))
}

/// The leg on one side: thigh, shin and boot. `phase` is in turns.
fn leg(side: f32, phase: f32, share: f32) -> [Transform; 3] {
    let angle = phase * 2.0 * PI;
    let down = |forward: f32| Vec3::new(0.0, -forward.cos(), -forward.sin());
    let swing = angle.sin() * SWING * share;
    // The knee bends while the leg comes forward.
    let lifted = angle.cos().max(0.0) * share;
    let bend = lifted * 1.2 + 0.05;
    let hip = HIP * Vec3::new(side, 1.0, 1.0);
    let knee = hip + down(swing) * THIGH;
    let ankle = knee + down(swing - bend) * SHIN;
    // The boot is made with its toes the other way.
    let turn = Quat::from_rotation_x(TRAILS * lifted * (swing - bend)) * Quat::from_rotation_y(PI);
    let boot = Transform::from_translation(ankle).with_rotation(turn);
    [between(hip, knee), between(knee, ankle), boot]
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut on_screen: ResMut<OnScreen>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    eyes: Res<EyeLook>,
    lab: Res<LabState>,
    mut simulation: ResMut<Simulation>,
    weapon: Res<Weapon>,
    size: Res<SaberSize>,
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
        let [thigh, shin, boot] = leg(side, phase + 0.5 * n as f32, share);
        set(UP_LEGS[n], thigh);
        set(LEGS[n], shin);
        set(FEET[n], boot);
        if stance.upright {
            // The feet are those of the crude walk above, so this is the only place that knows them.
            let boot = place * boot;
            let boot = Boot {
                ankle: boot.translation,
                turn: boot.rotation,
                size: 1.0,
            };
            simulation.0.snow.tread(Foot::Player(1 - n), boot);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::{level::BoxShape, snow::Snow};

    /// How many prints somebody leaves on their way through 20 m of snow.
    fn prints(speed: f32, pictures_a_second: f32) -> usize {
        let mut snow = Snow::default();
        let shape = BoxShape {
            centre: Vec3::Y * 0.1,
            size: Vec3::new(4.0, 0.2, 24.0),
            rotation: Quat::IDENTITY,
            round: false,
        };
        snow.add_layer(&shape, 0.05, Vec3::ONE);
        let dt = 1.0 / pictures_a_second;
        let mut count = 0;
        for n in 0..(20.0 / speed / dt) as usize {
            let far = n as f32 * dt * speed;
            // As the walker floats a little above the ground.
            let place = Transform::from_xyz(0.0, 0.03, 10.0 - far);
            for (n, side) in [-1.0, 1.0].into_iter().enumerate() {
                let phase = (far / STRIDE).fract() + 0.5 * n as f32;
                let boot = place * leg(side, phase, (speed / BRISK).min(1.0))[2];
                let boot = Boot {
                    ankle: boot.translation,
                    turn: boot.rotation,
                    size: 1.0,
                };
                count += usize::from(snow.tread(Foot::Player(1 - n), boot));
            }
        }
        count
    }

    #[test]
    fn walking_and_running_leave_a_print_for_each_step() {
        // One for each 1.6 m, and those that they start with.
        for (speed, pictures) in [(7.0, 60.0), (7.0, 30.0), (14.0, 60.0), (14.0, 30.0)] {
            let count = prints(speed, pictures);
            assert!(
                (11..=16).contains(&count),
                "{count} at {speed} m/s and {pictures} pictures a second"
            );
        }
    }
}
