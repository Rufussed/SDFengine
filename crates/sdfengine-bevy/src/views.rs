//! More than one camera at a time, each for a player of its own. Most things look the same to all of them. What doesn't, such
//! as the sky around a camera or dust that is turned towards it, is drawn once for each, and no other camera sees it.

use bevy::{camera::visibility::RenderLayers, prelude::*};

/// On each camera: which one it is, counted from 0. [`camera`] puts it there, with all else that a camera needs.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct View(pub usize);

impl View {
    /// Put this on what only this camera is to see. Children need it too.
    pub fn alone(self) -> RenderLayers {
        RenderLayers::layer(self.0 + 1)
    }
}

/// What a camera needs to see what everybody sees, and what is only for it. Each has a number of its own, from 0.
pub fn camera(n: usize) -> impl Bundle {
    let view = View(n);
    (view, view.alone().with(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_sees_what_is_for_all_and_its_own_but_not_that_of_others() {
        let mut world = World::new();
        let cameras = [0, 1].map(|n| world.spawn(camera(n)).id());
        for (n, camera) in cameras.into_iter().enumerate() {
            let sees = world.get::<RenderLayers>(camera).unwrap();
            assert!(sees.intersects(&RenderLayers::default()));
            assert!(sees.intersects(&View(n).alone()));
            assert!(!sees.intersects(&View(1 - n).alone()));
        }
    }
}
