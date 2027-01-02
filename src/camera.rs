//! The flying camera, and the touches, keys, mouse and game controller that steer it.

use crate::{
    chase::Chase,
    controls,
    gamepad::Pad,
    lab::LabState,
    sky::SkyMaterial,
    sky_map::{CloudImage, HeavensBuffer},
};
use bevy::{
    camera::Exposure,
    core_pipeline::tonemapping::Tonemapping,
    input::{mouse::AccumulatedMouseMotion, touch::Touches},
    light::cluster::{ClusterConfig, GlobalClusterSettings},
    prelude::*,
    window::PrimaryWindow,
};
use sdfengine_bevy::{
    simulation::{Draws, Simulation},
    views,
};
use sdfengine_core::maths;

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
/// Radians turned per pixel of mouse movement, or per step of the mouse in the desktop app.
const TURN_PER_MOUSE_PIXEL: f32 = 0.0025;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Tap>()
            .init_resource::<Held>()
            .add_systems(Startup, (spawn_camera, dont_sort_lamps))
            .add_systems(
                Update,
                (follow_touch, follow_mouse, follow_pad, fly)
                    .chain()
                    .before(Draws),
            );
    }
}

/// A tap or click, at this position on the screen.
#[derive(Message)]
pub struct Tap(pub Vec2);

/// Whether the mouse button or the controller's trigger is held down, or a finger after a long press. For what lasts as long as that.
#[derive(Resource, Default)]
pub struct Held {
    mouse: bool,
    finger: bool,
    trigger: bool,
}

impl Held {
    pub fn is_down(&self) -> bool {
        self.mouse || self.finger || self.trigger
    }
}

/// The camera's rig: where it pivots, and which way it faces.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Pov {
    pivot: Vec3,
    yaw: f32,
    pitch: f32,
    /// How far behind the pivot it is.
    distance: f32,
    /// Who it follows, if anybody. They can be some way from the pivot, see `chase.rs`.
    player: Option<Vec3>,
}

impl Default for Pov {
    /// Where every scene starts.
    fn default() -> Self {
        Self {
            pivot: Vec3::new(0.0, 32.0, 95.0),
            yaw: 0.0,
            pitch: -0.05,
            distance: PIVOT_DISTANCE,
            player: None,
        }
    }
}

impl Pov {
    /// A camera at this position, looking in this direction.
    pub fn looking(position: Vec3, ahead: Vec3) -> Self {
        Self {
            pivot: position + ahead * PIVOT_DISTANCE,
            yaw: maths::atan2(-ahead.x, -ahead.z),
            pitch: maths::asin(ahead.y.clamp(-1.0, 1.0)),
            distance: PIVOT_DISTANCE,
            player: None,
        }
    }

    /// A camera this far behind something at `pivot`, turned by these angles.
    pub fn behind(pivot: Vec3, yaw: f32, pitch: f32, distance: f32) -> Self {
        Self {
            pivot,
            yaw,
            pitch,
            distance,
            player: Some(pivot),
        }
    }

    /// Turns by these angles, in radians: sideways, then up.
    fn turn(&mut self, by: Vec2) {
        self.yaw += by.x;
        self.pitch = (self.pitch + by.y).clamp(-1.5, 1.5);
    }

    /// Goes behind something at `pivot`, which is near the `player`.
    pub fn follow(&mut self, pivot: Vec3, distance: f32, player: Vec3) {
        (self.pivot, self.distance) = (pivot, distance);
        self.player = Some(player);
    }

    /// Where whoever it follows was seen, or what it looks at if it follows nobody.
    pub fn player(&self) -> Vec3 {
        self.player.unwrap_or(self.pivot)
    }

    /// The same without any lag behind the player. They fire by this, straight out from themselves.
    pub fn on_player(&self) -> Self {
        Self {
            pivot: self.player(),
            ..self.clone()
        }
    }

    /// How far ahead of the camera the player is. What is nearer than that isn't aimed at. 0 when it flies.
    pub fn distance(&self) -> f32 {
        let beyond = |player: Vec3| (player - self.pivot).dot(self.ahead());
        (self.distance + self.player.map_or(0.0, beyond)).max(0.0)
    }

    /// The way from the camera to what it looks at.
    pub fn ahead(&self) -> Vec3 {
        self.transform().rotation * Vec3::NEG_Z
    }

    pub fn transform(&self) -> Transform {
        let rotation = Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0);
        let back = rotation * Vec3::Z * self.distance;
        Transform::from_translation(self.pivot + back).with_rotation(rotation)
    }
}

/// The finger being followed.
struct Press {
    finger: u64,
    last: Vec2,
    moved: f32,
    seconds: f32,
    /// Whether it stayed in one place for longer than a tap. It can move after that.
    is_long: bool,
}

/// Bevy sorts lamps into thousands of small parts of the view, so that each pixel only looks at those near it. That
/// takes new buffers in every frame, which a browser only takes back now and then: half a megabyte if the graphics
/// chip does it, and a quarter if the processor does. Scenes have few lamps, so every pixel looks at all of them.
fn dont_sort_lamps(mut settings: ResMut<GlobalClusterSettings>) {
    settings.gpu_clustering = None;
}

/// What the ground fades into far away. `sky.rs` keeps its colour that of the horizon.
pub fn haze_in_air() -> DistanceFog {
    DistanceFog {
        falloff: FogFalloff::Linear {
            start: 200.0,
            end: 900.0,
        },
        ..default()
    }
}

fn spawn_camera(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    (heavens, clouds): (Res<HeavensBuffer>, Res<CloudImage>),
) {
    let pov = Pov::default();
    commands.spawn((
        Camera3d::default(),
        views::camera(0),
        Projection::from(PerspectiveProjection {
            fov: 1.05,
            far: 3000.0,
            ..default()
        }),
        // Plain colours, matching what the piece shader writes.
        Tonemapping::None,
        Exposure { ev100: 0.0 },
        Msaa::Off,
        // All lamps are in one lot, see `dont_sort_lamps`.
        ClusterConfig::Single,
        haze_in_air(),
        pov.transform(),
        pov,
        Chase::default(),
        // Moves with the camera, so it always surrounds it.
        children![(
            views::View(0).alone(),
            Mesh3d(meshes.add(Cuboid::from_length(100.0))),
            MeshMaterial3d(sky_materials.add(SkyMaterial::new(&heavens, &clouds))),
        )],
    ));
}

/// Tells drags, which turn the camera, from taps, which are passed on as [`Tap`] messages.
fn follow_touch(
    mut followed: Local<Option<Press>>,
    touches: Res<Touches>,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut pov: Single<&mut Pov>,
    mut taps: MessageWriter<Tap>,
    mut held: ResMut<Held>,
) {
    held.finger = false;
    if followed.is_none() {
        *followed = touches.iter_just_pressed().next().map(|touch| Press {
            finger: touch.id(),
            last: touch.position(),
            moved: 0.0,
            seconds: 0.0,
            is_long: false,
        });
    }
    let Some(press) = followed.as_mut() else {
        return;
    };

    let touch = touches.get_pressed(press.finger);
    let position = touch.map_or(press.last, |touch| touch.position());
    let delta = position - press.last;
    press.last = position;
    press.moved += delta.length();
    press.seconds += time.delta_secs();

    press.is_long |= press.seconds > TAP_TIME && press.moved <= TAP_SLOP;
    held.finger = press.is_long && touch.is_some();

    if press.moved > TAP_SLOP {
        // The scene follows the finger.
        pov.turn(delta * TURN_PER_SCREEN / window.height().max(1.0));
    }
    if touches.just_released(press.finger) && press.moved <= TAP_SLOP && press.seconds <= TAP_TIME {
        taps.write(Tap(press.last));
    }
    if touch.is_none() {
        *followed = None;
    }
}

/// While the page or the desktop app has captured the mouse, moving it turns the camera and a click
/// fires at the crosshair in the middle of the screen.
fn follow_mouse(
    mut was_captured: Local<bool>,
    motion: Res<AccumulatedMouseMotion>,
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut pov: Single<&mut Pov>,
    mut taps: MessageWriter<Tap>,
    mut held: ResMut<Held>,
) {
    let captured = controls::mouse_captured();
    // The click that captures the mouse shouldn't fire as well.
    if captured && *was_captured {
        // The view follows the mouse, so the scene moves the other way.
        // Browsers count in pixels of the screen. The desktop app gets the mouse's own steps, which
        // have nothing to do with the screen.
        let per_pixel = if cfg!(target_arch = "wasm32") {
            window.scale_factor()
        } else {
            1.0
        };
        pov.turn(-motion.delta / per_pixel * TURN_PER_MOUSE_PIXEL);
        if buttons.just_pressed(MouseButton::Left) {
            taps.write(Tap(window.size() * 0.5));
            held.mouse = true;
        }
    }
    held.mouse &= captured && buttons.pressed(MouseButton::Left);
    *was_captured = captured;
}

/// The right stick turns the camera, and the trigger fires at the crosshair in the middle of the screen.
fn follow_pad(
    pad: Res<Pad>,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut pov: Single<&mut Pov>,
    mut taps: MessageWriter<Tap>,
    mut held: ResMut<Held>,
) {
    pov.turn(pad.turn * time.delta_secs());
    if pad.fired {
        taps.write(Tap(window.size() * 0.5));
    }
    held.trigger = pad.fires;
}

/// Which way the held keys point: right, up and forward, each -1, 0 or 1.
pub fn key_direction(keys: &ButtonInput<KeyCode>) -> Vec3 {
    let axis = |plus: [KeyCode; 2], minus: [KeyCode; 2]| {
        f32::from(keys.any_pressed(plus)) - f32::from(keys.any_pressed(minus))
    };
    // These are positions on the keyboard, so they also work on layouts other than QWERTY.
    Vec3::new(
        axis(
            [KeyCode::KeyD, KeyCode::ArrowRight],
            [KeyCode::KeyA, KeyCode::ArrowLeft],
        ),
        f32::from(keys.pressed(KeyCode::KeyR)) - f32::from(keys.pressed(KeyCode::KeyF)),
        axis(
            [KeyCode::KeyW, KeyCode::ArrowUp],
            [KeyCode::KeyS, KeyCode::ArrowDown],
        ),
    )
}

/// Flies the camera while the on-screen buttons, keys or the controller's stick are held. Forward is wherever it looks, but
/// up is always straight up.
pub fn fly(
    camera: Single<(&mut Pov, &mut Transform)>,
    simulation: Res<Simulation>,
    keys: Res<ButtonInput<KeyCode>>,
    pad: Res<Pad>,
    lab: Res<LabState>,
    time: Res<Time>,
) {
    let (mut pov, mut transform) = camera.into_inner();
    if lab.is_walking() {
        // It follows the walker, see `lab.rs`.
        *transform = pov.transform();
        return;
    }
    let buttons = controls::direction() + pad.go;
    let held = key_direction(&keys) + Vec3::new(buttons.x, 0.0, buttons.y);
    // Limited to 1 before `up` joins in, and again after, so that no mix of keys is faster.
    let level = Vec2::new(held.x, held.z).clamp_length_max(1.0);
    let ahead = pov.transform().rotation * Vec3::new(level.x, 0.0, -level.y);
    let heading = (ahead + Vec3::Y * held.y).clamp_length_max(1.0);
    // Capped so that a slow frame can't step through a wall.
    let step = heading * MOVE_SPEED * time.delta_secs().min(0.05);
    // Checked even when standing still, because towers can fall on the camera.
    pov.pivot = simulation.0.push_out(pov.pivot + step, CAMERA_RADIUS);
    pov.pivot.y = pov.pivot.y.min(CEILING);
    *transform = pov.transform();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_aimed_at_is_past_the_player_even_if_the_camera_lags() {
        let mut pov = Pov::looking(Vec3::ZERO, Vec3::NEG_Z);
        assert_eq!(pov.distance(), 0.0);
        // They ran two metres ahead, and one to the side.
        pov.follow(Vec3::Y, 5.0, Vec3::new(1.0, 1.0, -2.0));
        assert!((pov.distance() - 7.0).abs() < 1e-5);
        // They fire as if it didn't lag.
        let own = pov.on_player();
        assert_eq!(own.distance(), 5.0);
        assert!((own.transform().translation).distance(Vec3::new(1.0, 1.0, 3.0)) < 1e-5);
    }

    #[test]
    fn keys_point_the_camera() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyR);
        assert_eq!(key_direction(&keys), Vec3::Y);
        keys.press(KeyCode::KeyW);
        assert_eq!(key_direction(&keys), Vec3::new(0.0, 1.0, 1.0));
        // Opposite keys cancel out.
        keys.press(KeyCode::KeyF);
        assert_eq!(key_direction(&keys), Vec3::Z);
    }
}
