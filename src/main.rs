//! Glass towers you can shoot holes in, on the web. See the README for how it fits together.

mod arms;
mod attached;
mod beam;
mod blood;
mod camera;
mod cast;
mod city;
mod controls;
mod debris;
mod effects;
mod enemies;
mod eyes;
mod facades;
mod figure;
mod files;
mod fireball;
mod fires;
mod gingerbread;
mod glow;
mod ground;
mod heavens;
mod jelly;
mod lab;
mod lamps;
mod lobber;
#[cfg(not(target_arch = "wasm32"))]
mod mouse;
#[cfg(not(target_arch = "wasm32"))]
mod panel;
mod patches;
mod rehearsal;
mod render;
mod rifle;
mod saber;
mod saved;
mod scenes;
mod settings;
#[cfg(any(test, target_arch = "wasm32"))]
mod sharpness;
mod shortcuts;
mod shots;
mod sky;
mod sky_map;
mod sky_settings;
mod snow;
mod soot;
#[cfg(not(target_arch = "wasm32"))]
mod substance_editor;
mod substances;
mod surfaces;
mod trebuchet;
mod water_strike;
mod water_view;
mod weapons;

use bevy::{
    asset::AssetMetaCheck,
    prelude::*,
    render::error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy},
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
                ..default()
            })
            .set(AssetPlugin {
                meta_check: AssetMetaCheck::Never,
                ..default()
            }),
        (sky::SkyPlugin, lamps::LampsPlugin),
        render::PieceRenderPlugin,
        ground::GroundPlugin,
        camera::CameraPlugin,
        (attached::AttachedPlugin, city::CityPlugin),
        scenes::ScenesPlugin,
        weapons::WeaponsPlugin,
        shots::ShotsPlugin,
        rifle::RiflePlugin,
        (
            lobber::LobberPlugin,
            trebuchet::TrebuchetPlugin,
            patches::PatchesPlugin,
            (
                lab::LabPlugin,
                enemies::EnemiesPlugin,
                eyes::EyesPlugin,
                gingerbread::GingerbreadPlugin,
            ),
            (
                figure::FigurePlugin,
                saber::SaberPlugin,
                beam::BeamPlugin,
                fireball::FireballPlugin,
                water_strike::WaterStrikePlugin,
                cast::CastPlugin,
            ),
            (settings::SettingsPlugin, substances::SubstancesPlugin),
        ),
        (
            effects::EffectsPlugin,
            fires::FiresPlugin,
            debris::DebrisPlugin,
            rehearsal::RehearsalPlugin,
        ),
        water_view::WaterPlugin,
        blood::BloodPlugin,
        (snow::SnowPlugin, jelly::JellyPlugin, soot::SootPlugin),
    ))
    .insert_resource(RenderErrorHandler(stop_drawing));
    #[cfg(target_arch = "wasm32")]
    app.add_plugins(sharpness::SharpnessPlugin);
    // On the web, the page captures the mouse.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins((
        mouse::MousePlugin,
        panel::PanelPlugin,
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
