//! The flying camera, and the touches and mouse presses that steer it.

use crate::{
    city::Simulation,
    sky::{HAZE, SkyImage, SkyMaterial},
    steer,
};
use bevy::{
    camera::Exposure, core_pipeline::tonemapping::Tonemapping, input::touch::Touches, prelude::*,
    window::PrimaryWindow,
};

const MOVE_SPEED: f32 = 25.0;
/// The camera can't fly higher than this, in metres.
const CEILING: f32 = 400.0;
/// How close the camera can get to a wall. Smaller than the ball, so it fits through the holes.
const CAMERA_RADIUS: f32 = 1.5;
/// Distance from the camera to the point it turns around. At zero it turns on the spot.
/// Larger values orbit a point that far ahead.
const PIVOT_DISTANCE: f32 = 0.0;
/// A finger that moves less than this many pixels, for less than this many seconds, is a tap.
const TAP_SLOP: f32 = 12.0;
const TAP_TIME: f32 = 0.4;
/// Radians turned by dragging across the full height of the screen.
const TURN_PER_SCREEN: f32 = 1.6;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Tap>()
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, (follow_press, fly).chain());
    }
}

/// A tap, at this position on the screen.
#[derive(Message)]
pub struct Tap(pub Vec2);

/// The camera's rig: where it pivots, and which way it faces.
#[derive(Component)]
pub struct Pov {
    pivot: Vec3,
    yaw: f32,
    pitch: f32,
}

impl Pov {
    fn transform(&self) -> Transform {
        let rotation = Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0);
        let back = rotation * Vec3::Z * PIVOT_DISTANCE;
        Transform::from_translation(self.pivot + back).with_rotation(rotation)
    }
}

/// The finger or mouse press being followed.
#[derive(Default)]
struct Press {
    /// Touch id, or `None` for the mouse.
    pointer: Option<u64>,
    active: bool,
    last: Vec2,
    moved: f32,
    seconds: f32,
}

fn spawn_camera(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    sky: Res<SkyImage>,
) {
    let pov = Pov {
        pivot: Vec3::new(0.0, 32.0, 95.0),
        yaw: 0.0,
        pitch: -0.05,
    };
    commands.spawn((
        Camera3d::default(),
        Projection::from(PerspectiveProjection {
            fov: 1.05,
            far: 3000.0,
            ..default()
        }),
        // Plain colours, matching what the piece shader writes.
        Tonemapping::None,
        Exposure { ev100: 0.0 },
        Msaa::Off,
        DistanceFog {
            color: HAZE,
            falloff: FogFalloff::Linear {
                start: 200.0,
                end: 900.0,
            },
            ..default()
        },
        pov.transform(),
        pov,
        // Moves with the camera, so it always surrounds it.
        children![(
            Mesh3d(meshes.add(Cuboid::from_length(100.0))),
            MeshMaterial3d(sky_materials.add(SkyMaterial { sky: sky.0.clone() })),
        )],
    ));
}

/// Tells drags, which turn the camera, from taps, which are passed on as [`Tap`] messages.
fn follow_press(
    mut press: Local<Press>,
    touches: Res<Touches>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut pov: Single<&mut Pov>,
    mut taps: MessageWriter<Tap>,
) {
    if !press.active {
        if let Some(touch) = touches.iter_just_pressed().next() {
            *press = Press {
                pointer: Some(touch.id()),
                active: true,
                last: touch.position(),
                ..default()
            };
        } else if buttons.just_pressed(MouseButton::Left)
            && let Some(cursor) = window.cursor_position()
        {
            *press = Press {
                active: true,
                last: cursor,
                ..default()
            };
        }
    }
    if !press.active {
        return;
    }

    let (position, released, cancelled) = match press.pointer {
        Some(id) => (
            touches.get_pressed(id).map(|t| t.position()),
            touches.just_released(id),
            touches.just_canceled(id) || touches.get_pressed(id).is_none(),
        ),
        None => (
            window.cursor_position(),
            buttons.just_released(MouseButton::Left),
            !buttons.pressed(MouseButton::Left),
        ),
    };
    let position = position.unwrap_or(press.last);
    let delta = position - press.last;
    press.last = position;
    press.moved += delta.length();
    press.seconds += time.delta_secs();

    if press.moved > TAP_SLOP {
        // The scene follows the finger.
        let turn = delta * TURN_PER_SCREEN / window.height().max(1.0);
        pov.yaw += turn.x;
        pov.pitch = (pov.pitch + turn.y).clamp(-1.5, 1.5);
    }
    if released && press.moved <= TAP_SLOP && press.seconds <= TAP_TIME {
        taps.write(Tap(press.last));
    }
    if released || cancelled {
        press.active = false;
    }
}

/// Flies the camera while the on-screen buttons are held. Forward is wherever it looks.
pub fn fly(
    camera: Single<(&mut Pov, &mut Transform)>,
    simulation: Res<Simulation>,
    time: Res<Time>,
) {
    let (mut pov, mut transform) = camera.into_inner();
    let held = steer::direction().normalize_or_zero();
    let heading = pov.transform().rotation * Vec3::new(held.x, 0.0, -held.y);
    // Capped so that a slow frame can't step through a wall.
    let step = heading * MOVE_SPEED * time.delta_secs().min(0.05);
    // Checked even when standing still, because towers can fall on the camera.
    pov.pivot = simulation.0.push_out(pov.pivot + step, CAMERA_RADIUS);
    pov.pivot.y = pov.pivot.y.min(CEILING);
    *transform = pov.transform();
}
