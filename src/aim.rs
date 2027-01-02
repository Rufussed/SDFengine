//! Where the player aims. That goes by the player's own eyes and by where they look, so that it stays right if the
//! picture on the screen lags behind them. This is all that firing knows of the camera.

use crate::camera::Pov;
use bevy::{ecs::system::SystemParam, prelude::*};

/// Somebody looks from here, in this direction.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    pub eye: Vec3,
    pub dir: Dir3,
}

/// Turns places on the screen into what the player aims at there.
#[derive(SystemParam)]
pub struct Sights<'w, 's> {
    view: Single<'w, 's, (&'static Camera, &'static Pov)>,
}

impl Sights<'_, '_> {
    /// The middle of the screen is straight ahead of the player.
    pub fn at(&self, on_screen: Vec2) -> Option<Aim> {
        let (camera, pov) = *self.view;
        // Not the camera's own `Transform`, as that is only where the picture is taken from, and lags.
        let pov = pov.on_player();
        let look = pov.transform();
        let ray = camera.viewport_to_world(&GlobalTransform::from(look), on_screen);
        let dir = ray.ok()?.direction;
        // The camera is behind the player, so what they aim at is looked for from beside them.
        let eye = look.translation + *dir * pov.distance();
        Some(Aim { eye, dir })
    }
}
