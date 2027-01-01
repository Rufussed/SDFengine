//! Patches grow out of the cube that the patchGun fired. Their bodies are as big as they get from the start, so this is
//! only for show.

use crate::simulation::Draws;
use bevy::{platform::collections::HashMap, prelude::*};
use sdfengine_core::physics::Body;

/// How long a patch takes to grow, in seconds.
const GROWS_FOR: f32 = 0.6;

pub struct GrowingPlugin;

impl Plugin for GrowingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Growing>()
            .add_systems(Update, grow.before(Draws));
    }
}

/// The patches that are still growing, by the id of their body.
#[derive(Resource, Default)]
pub struct Growing(HashMap<u32, Growth>);

struct Growth {
    /// Where the cube stopped, as the body sees it.
    from: Vec3,
    /// How wide the cube was, in metres.
    width: f32,
    /// In seconds.
    age: f32,
}

impl Growing {
    /// Has a patch grow from a cube of this width, in metres, that stopped here.
    pub fn start(&mut self, body: &Body, at: Vec3, width: f32) {
        let growth = Growth {
            from: body.to_local(at),
            width,
            age: 0.0,
        };
        self.0.insert(body.id, growth);
    }

    /// Makes a patch smaller that is still growing. `transform` is where its box belongs in the end.
    pub(crate) fn shrink(&self, body: &Body, transform: &mut Transform) {
        let Some(growth) = self.0.get(&body.id) else {
            return;
        };
        // Fast at first, then slower.
        let left = 1.0 - (growth.age / GROWS_FOR).min(1.0);
        let least = (growth.width / body.piece.size().max_element()).min(1.0);
        let size = 1.0 - (1.0 - least) * left * left;
        let from = body.to_world(growth.from);
        transform.translation = from + (transform.translation - from) * size;
        transform.scale *= size;
    }
}

fn grow(mut growing: ResMut<Growing>, time: Res<Time>) {
    growing.0.retain(|_, growth| {
        growth.age += time.delta_secs();
        growth.age < GROWS_FOR
    });
}
