//! Capturing the mouse in the desktop app, and the crosshair it then aims with. On the web, the page
//! does both: see `index.html`.

use crate::{
    controls, gamepad::Pad, panel::Panel, players::HasKeys, scenes::ctrl_held,
    substance_editor::Editor,
};
use bevy::{
    input::{InputSystems, mouse::MouseButtonInput},
    light::NotShadowCaster,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused},
};
use bevy_egui::EguiPreUpdateSet;
use sdfengine_bevy::views::View;

/// How far in front of the camera the crosshair floats, in metres. Nothing solid gets this close,
/// because the camera keeps a larger distance from walls.
const CROSSHAIR_DISTANCE: f32 = 0.5;
/// Metres per pixel at that distance, in a window 1080 pixels high.
const PIXEL: f32 = 0.000536;
/// Where the arms of the crosshair start and end, in pixels from its centre, and how wide they are.
const ARM: (f32, f32) = (4.0, 11.0);
const ARM_WIDTH: f32 = 2.0;
/// The dark edge that keeps the crosshair visible against bright things, in pixels.
const EDGE: f32 = 1.0;

pub struct MousePlugin;

impl Plugin for MousePlugin {
    fn build(&self, app: &mut App) {
        // Before anything in `Update` asks whether the mouse is captured.
        // The panel has to have taken the clicks and keys that are for it.
        app.add_systems(
            PreUpdate,
            capture
                .after(InputSystems)
                .after(EguiPreUpdateSet::ProcessInput),
        )
        .add_observer(add_crosshair)
        .add_systems(Update, show_crosshairs);
    }
}

/// A click captures the mouse. Esc, or switching to another window, lets go of it. Opening the panel does too, and
/// closing it by its key takes the mouse back. A click beside the panel closes it. The window for substances does the
/// same.
fn capture(
    buttons: Res<ButtonInput<MouseButton>>,
    mut presses: MessageReader<MouseButtonInput>,
    keys: Res<ButtonInput<KeyCode>>,
    mut focus: MessageReader<WindowFocused>,
    window: Single<(Entity, &mut CursorOptions), With<PrimaryWindow>>,
    mut panel: ResMut<Panel>,
    mut editor: ResMut<Editor>,
) {
    let (window, mut cursor) = window.into_inner();
    let left = focus
        .read()
        .any(|change| !change.focused && change.window == window);
    let captured = controls::mouse_captured();
    if keys.just_pressed(KeyCode::KeyC) && !ctrl_held(&keys) {
        panel.toggle(captured);
        editor.close();
    }
    // The mouse is the first player's, so clicks in another window are only there to switch to that.
    let elsewhere = presses.read().any(|press| press.window != window);
    let clicked = buttons.just_pressed(MouseButton::Left) && !elsewhere;
    if clicked || keys.just_pressed(KeyCode::Escape) {
        panel.is_open = false;
        editor.close();
    }
    let wants_back = std::mem::take(&mut panel.gives_back) | std::mem::take(&mut editor.gives_back);
    let wanted = if left || panel.is_open || editor.is_open() || keys.just_pressed(KeyCode::Escape)
    {
        false
    } else {
        captured || clicked || wants_back
    };
    if wanted == captured {
        return;
    }
    controls::capture_mouse(wanted);
    cursor.visible = !wanted;
    // X11 can't lock the pointer. Bevy then keeps it inside the window, which does as well, since
    // looking around goes by the movements of the mouse and not by where the pointer is.
    cursor.grab_mode = if wanted {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
}

#[derive(Component)]
struct Crosshair;

/// Hangs a crosshair in front of the camera. It is made of plain meshes, so that the game needs
/// nothing for drawing user interfaces.
fn add_crosshair(
    camera: On<Add<Camera3d>>,
    views: Query<&View>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> Result {
    let only_here = views.get(camera.entity)?.alone();
    let crosshair = commands
        .spawn((
            Crosshair,
            Transform::from_xyz(0.0, 0.0, -CROSSHAIR_DISTANCE).with_scale(Vec3::splat(PIXEL)),
            Visibility::Hidden,
            ChildOf(camera.entity),
        ))
        .id();
    let length = ARM.1 - ARM.0;
    // The dark edge is a slightly larger copy, a little further back.
    for (color, edge, z) in [(Color::BLACK, EDGE, -1.0), (Color::WHITE, 0.0, 0.0)] {
        let mesh = meshes.add(Rectangle::new(length + 2.0 * edge, ARM_WIDTH + 2.0 * edge));
        let material = materials.add(StandardMaterial {
            base_color: color,
            unlit: true,
            fog_enabled: false,
            ..default()
        });
        for direction in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
            let centre = direction * (ARM.0 + length * 0.5);
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(centre.extend(z))
                    .with_rotation(Quat::from_rotation_z(direction.to_angle())),
                NotShadowCaster,
                only_here.clone(),
                ChildOf(crosshair),
            ));
        }
    }
    Ok(())
}

/// A crosshair only shows while the mouse of its player is captured or a controller is used, because that is when shots go to
/// it.
fn show_crosshairs(
    mut crosshairs: Query<(&ChildOf, &mut Visibility), With<Crosshair>>,
    players: Query<(&Pad, Has<HasKeys>)>,
) {
    for (of, mut crosshair) in &mut crosshairs {
        let aims = (players.get(of.parent()))
            .is_ok_and(|(pad, has_keys)| pad.aims || has_keys && controls::mouse_captured());
        crosshair.set_if_neq(if aims {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
