//! Draws the worlds of `sdfengine-core` with Bevy: carvable pieces, water, snow, fire, soot, dust and everything else that
//! the engine has. Nothing in here decides what happens, so that another game engine could draw the same worlds in its own way.
//!
//! How a game uses it:
//!
//! 1. Add [`DrawingPlugin`] after Bevy's own plugins. It also runs the physics, 60 times a second.
//! 2. Read a level, turn it into a world and its look with [`scene_look::build_level`], and put them into
//!    [`Simulation`](simulation::Simulation) and [`SceneLook`](pieces::SceneLook). Everything on the screen that belongs to
//!    the old scene has a [`SceneObject`](simulation::SceneObject), and has to go by then, and so does what is in
//!    [`OnScreen`](pieces::OnScreen).
//! 3. Do that and move the camera before [`Draws`](simulation::Draws), and change the world before
//!    [`step`](simulation::step).
//! 4. Put an image of the sky into [`SkyImage`](sky_image::SkyImage), or mirrors show nothing but white.
//!
//! There can be several `Camera3d`, for several players. Each needs [`views::camera`] with a number of its own.

// The world, and when what happens.
pub mod simulation;

// What the pieces look like.
pub mod facades;
pub mod growing;
pub mod pieces;
pub mod render;
pub mod scene_look;
pub mod surfaces;
pub mod visuals;

// Everything else that the engine has.
pub mod attached;
pub mod debris;
pub mod effects;
pub mod fires;
pub mod ground;
pub mod jelly;
pub mod snow;
pub mod soot;
pub mod strings;
pub mod views;
pub mod water_view;

// Light.
pub mod lamps;
pub mod sky_image;

// Getting the graphics card ready.
pub mod rehearsal;

use bevy::prelude::*;

/// Everything in here.
pub struct DrawingPlugin;

impl Plugin for DrawingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            sky_image::SkyImagePlugin,
            lamps::LampsPlugin,
            render::PieceRenderPlugin,
            ground::GroundPlugin,
            attached::AttachedPlugin,
            simulation::SimulationPlugin,
            pieces::PiecesPlugin,
            growing::GrowingPlugin,
            effects::EffectsPlugin,
            fires::FiresPlugin,
            debris::DebrisPlugin,
            rehearsal::RehearsalPlugin,
            water_view::WaterPlugin,
            (
                snow::SnowPlugin,
                jelly::JellyPlugin,
                soot::SootPlugin,
                strings::StringsPlugin,
            ),
        ));
    }
}
