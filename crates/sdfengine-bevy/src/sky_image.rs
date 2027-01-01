//! What the engine has to know about the sky of a game: an image of it, which mirrors, water and matte surfaces take their
//! light from. What is in the sky, and who draws that, is up to the game.

use bevy::{prelude::*, shader::load_shader_library};

/// The size of that image, in the same projection as a map of the world. The rows below the sky hold the soft light on matte
/// surfaces, by the way they face. `sky.wesl` has the same, and says where what is.
pub const WIDTH: u32 = 1536;
pub const SKY_ROWS: u32 = 768;
pub const ROWS: u32 = SKY_ROWS + 16;

pub struct SkyImagePlugin;

impl Plugin for SkyImagePlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "sky.wesl");
        load_shader_library!(app, "haze.wesl");
        app.init_resource::<SkyImage>();
    }
}

/// The image. Everything that shows a sharp picture of the sky looks it up there. Without one from the game, it is white.
/// A game has to have it in here before the app starts, as materials take it from here only once.
#[derive(Resource, Clone, Default)]
pub struct SkyImage(pub Handle<Image>);
