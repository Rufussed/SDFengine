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
    render::{
        RenderPlugin,
        settings::{WgpuLimits, WgpuSettings},
    },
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
                .set(RenderPlugin {
                    render_creation: WgpuSettings {
                        limits: WgpuLimits {
                            // The sky is this wide. Every phone with WebGL2 can handle it, but
                            // Bevy's default for the web is 2048.
                            max_texture_dimension_2d: 4096,
                            ..WgpuSettings::default().limits
                        },
                        ..default()
                    }
                    .into(),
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
        .run();
}
