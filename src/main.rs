//! Glass towers you can shoot holes in, on the web. See the README for how it fits together.

mod bullets;
mod camera;
mod city;
mod controls;
mod effects;
mod flip;
mod fluid;
mod frame;
mod glazing;
mod level;
mod lobber;
mod movers;
mod names;
mod particles;
mod physics;
mod piece;
mod properties;
mod render;
mod rifle;
mod scenes;
mod scoops;
mod shots;
mod sky;
mod solid;
mod structure;
mod substance;
mod water_jets;
mod water_simple;
mod water_surface;
mod water_view;
mod weapons;

use bevy::{
    asset::AssetMetaCheck,
    prelude::*,
    render::error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy},
};

fn main() {
    App::new()
        .add_plugins((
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
            sky::SkyPlugin,
            render::PieceRenderPlugin,
            camera::CameraPlugin,
            city::CityPlugin,
            scenes::ScenesPlugin,
            weapons::WeaponsPlugin,
            shots::ShotsPlugin,
            rifle::RiflePlugin,
            lobber::LobberPlugin,
            effects::EffectsPlugin,
            water_view::WaterPlugin,
        ))
        .insert_resource(RenderErrorHandler(stop_drawing))
        .run();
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
