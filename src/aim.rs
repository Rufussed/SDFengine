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

impl Aim {
    /// What a player with this point of view aims at with what [`Sights::at`] says.
    pub fn new(pov: &Pov, seen: Vec3) -> Option<Self> {
        // Not the camera's own `Transform`, as that is only where the picture is taken from, and lags.
        let pov = pov.on_player();
        let look = pov.transform();
        let dir = Dir3::new(look.rotation * seen).ok()?;
        // The camera is behind the player, so what they aim at is looked for from beside them.
        let eye = look.translation + *dir * pov.distance();
        Some(Self { eye, dir })
    }
}

/// Turns places on the screen into the way there, as seen from the camera: -z is ahead.
#[derive(SystemParam)]
pub struct Sights<'w, 's> {
    cameras: Query<'w, 's, &'static Camera, With<Pov>>,
}

impl Sights<'_, '_> {
    /// For this place in the window of `player`. The middle of their view is straight ahead of them.
    pub fn at(&self, player: Entity, on_screen: Vec2) -> Option<Vec3> {
        let camera = self.cameras.get(player).ok()?;
        let ray = camera.viewport_to_world(&GlobalTransform::IDENTITY, on_screen);
        Some(*ray.ok()?.direction)
    }
}
