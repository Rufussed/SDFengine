//! Glass towers you can shoot holes in, on the web. See the README for how it fits together.

mod aim;
mod arms;
mod beam;
mod blood;
mod busy;
mod camera;
mod cast;
mod chase;
mod controls;
mod enemies;
mod eyes;
mod figure;
mod files;
mod fireball;
mod gamepad;
mod gingerbread;
mod glow;
mod health_bar;
mod heavens;
mod input;
mod lab;
mod launch;
mod lobber;
mod made_of;
#[cfg(not(target_arch = "wasm32"))]
mod mouse;
mod on_foot;
#[cfg(not(target_arch = "wasm32"))]
mod panel;
mod patches;
mod players;
mod replay;
mod respawn;
mod rifle;
mod ripples;
mod saber;
mod saved;
mod scenes;
mod second_player;
mod settings;
#[cfg(any(test, target_arch = "wasm32"))]
mod sharpness;
mod shortcuts;
mod shots;
mod sky;
mod sky_map;
mod sky_settings;
mod spawned;
mod split_screen;
#[cfg(not(target_arch = "wasm32"))]
mod substance_editor;
mod substances;
mod trebuchet;
mod turns;
mod water_strike;
mod weapon_substance;
#[cfg(not(target_arch = "wasm32"))]
mod weapon_tag;
mod weapons;

use bevy::{
    asset::AssetMetaCheck,
    prelude::*,
    render::error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy},
    window::ExitCondition,
};

#[cfg(target_arch = "wasm32")]
unsafe extern "C" {
    /// The linker makes this. It runs what has to run once before anything else does.
    fn __wasm_call_ctors();
}

fn main() {
    // Unless the program calls this itself, the linker has every function that the page can call do so
    // first, which is many times per frame. That took about half of the processor's time.
    #[cfg(target_arch = "wasm32")]
    // SAFETY: it is there to be called once, before anything else, and nothing else calls it.
    unsafe {
        __wasm_call_ctors();
    }
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "SDFengine".into(),
                    canvas: Some("#game".into()),
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                // The game ends with the first player's window, also if there is a second one.
                exit_condition: ExitCondition::OnPrimaryClosed,
                ..default()
            })
            .set(AssetPlugin {
                meta_check: AssetMetaCheck::Never,
                ..default()
            }),
        (sky::SkyPlugin, sdfengine_bevy::DrawingPlugin),
        (camera::CameraPlugin, gamepad::GamepadPlugin),
        (scenes::ScenesPlugin, replay::ReplayPlugin, busy::BusyPlugin),
        (input::InputPlugin, turns::TurnsPlugin),
        weapons::WeaponsPlugin,
        shots::ShotsPlugin,
        rifle::RiflePlugin,
        (
            lobber::LobberPlugin,
            trebuchet::TrebuchetPlugin,
            patches::PatchesPlugin,
            (
                lab::LabPlugin,
                on_foot::OnFootPlugin,
                second_player::SecondPlayerPlugin,
                split_screen::SplitScreenPlugin,
                eyes::EyesPlugin,
                gingerbread::GingerbreadPlugin,
                made_of::MadeOfPlugin,
            ),
            (
                (figure::FigurePlugin, health_bar::HealthBarPlugin),
                saber::SaberPlugin,
                beam::BeamPlugin,
                fireball::FireballPlugin,
                water_strike::WaterStrikePlugin,
                cast::CastPlugin,
            ),
            (settings::SettingsPlugin, substances::SubstancesPlugin),
        ),
        blood::BloodPlugin,
    ))
    .insert_resource(RenderErrorHandler(stop_drawing));
    #[cfg(target_arch = "wasm32")]
    app.add_plugins(sharpness::SharpnessPlugin);
    // On the web, the page captures the mouse.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins((
        mouse::MousePlugin,
        panel::PanelPlugin,
        weapon_tag::WeaponTagPlugin,
        substance_editor::SubstanceEditorPlugin,
    ));
    app.run();
}

/// Says on the page what went wrong with the graphics, since phones have no console to look in. Bevy
/// would quit the game without a word.
fn stop_drawing(error: &RenderError, _: &mut World, _: &mut World) -> RenderErrorPolicy {
    let problem = match error.ty {
        ErrorType::DeviceLost => "The graphics chip stopped. Reload the page to go on.",
        ErrorType::OutOfMemory => "The graphics chip ran out of memory. Reload the page to go on.",
        _ => "The graphics chip can't do this.",
    };
    controls::show_failure(&format!("{problem} {}", error.description));
    RenderErrorPolicy::StopRendering
}
