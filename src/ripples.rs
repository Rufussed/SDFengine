//! What falls off a level ends in the sea far below. It vanishes there, and a few rings of ripples grow and fade.
//! `heavens.wesl` draws them, and nothing about them is simulated.

use crate::heavens::RIPPLES;
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;
use sdfengine_core::physics::World as Physics;

/// The height of the sea, in metres. `ALTITUDE` in `now.wesl` is the same.
pub const SEA: f32 = -210.0;
/// How many seconds ripples last. `heavens.wesl` has the same.
const LAST: f32 = 7.0;
/// What falls in within this many seconds of something right beside it joins its ripples, such as the limbs of a ragdoll.
const TOGETHER: f32 = 0.5;

pub struct RipplesPlugin;

impl Plugin for RipplesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ripples>().add_systems(Update, grow);
    }
}

/// X and Z, the seconds since something fell in there, and how wide that was from its middle on. As
/// `Heavens::ripples` has it.
#[derive(Resource)]
pub struct Ripples(pub [Vec4; RIPPLES]);

impl Default for Ripples {
    fn default() -> Self {
        Self([Vec4::new(0.0, 0.0, LAST, 0.0); RIPPLES])
    }
}

impl Ripples {
    /// Whether a ball that flies is in the sea, which starts its ripples. It has to go then.
    pub fn swallow_ball(&mut self, at: Vec3, radius: f32) -> bool {
        let is_in = at.y < SEA;
        if is_in {
            self.start(at.xz(), radius);
        }
        is_in
    }

    pub fn start(&mut self, at: Vec2, size: f32) {
        let same = self.0.iter_mut().find(|ripple| {
            ripple.z < TOGETHER && ripple.xy().distance(at) < (size + ripple.w).max(2.0)
        });
        if let Some(ripple) = same {
            ripple.w = ripple.w.max(size);
            return;
        }
        // In place of the oldest.
        let oldest = self.0.iter_mut().max_by(|a, b| a.z.total_cmp(&b.z));
        *oldest.expect("there are some") = Vec4::new(at.x, at.y, 0.0, size);
    }
}

/// Lets ripples grow. This is only looks, so it goes by the time of the frames.
pub fn grow(mut ripples: ResMut<Ripples>, time: Res<Time>) {
    for ripple in &mut ripples.0 {
        ripple.z = (ripple.z + time.delta_secs()).min(LAST);
    }
}

/// Takes out of the world what fell in during this step, and starts its ripples.
pub fn swallow(mut ripples: ResMut<Ripples>, mut simulation: ResMut<Simulation>) {
    let world = &simulation.0;
    let is_any_in = world.bodies.iter().any(|body| is_in(body.bounds()))
        || world.elastics.iter().any(|elastic| is_in(elastic.bounds()));
    if is_any_in {
        take_out(&mut simulation.0, &mut ripples);
    }
}

/// Whether something with these bounds is halfway in the sea.
fn is_in((low, high): (Vec3, Vec3)) -> bool {
    low.y + high.y < 2.0 * SEA
}

/// Takes what fell in out of the world. The engine does the same with whatever falls even farther.
fn take_out(world: &mut Physics, ripples: &mut Ripples) {
    let mut stays = |bounds: (Vec3, Vec3)| {
        if is_in(bounds) {
            let (low, high) = bounds;
            let size = high - low;
            ripples.start(((low + high) * 0.5).xz(), size.x.max(size.z) * 0.5);
        }
        !is_in(bounds)
    };
    world.bodies.retain(|body| stays(body.bounds()));
    world.elastics.retain(|elastic| stays(elastic.bounds()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_falls_in_is_gone_and_leaves_ripples() {
        let mut world = Physics::default();
        world.add_crate(
            Vec3::new(5.0, 3.0, 0.0),
            Quat::IDENTITY,
            Vec3::splat(2.0),
            Vec3::ZERO,
        );
        // Two parts of one thing, and something else.
        for x in [80.0, 81.0, 150.0] {
            let at = Vec3::new(x, SEA - 1.0, 7.0);
            world.add_crate(at, Quat::IDENTITY, Vec3::splat(4.0), Vec3::ZERO);
        }
        let mut ripples = Ripples::default();
        take_out(&mut world, &mut ripples);
        assert_eq!(world.bodies.len(), 1);
        let mut new: Vec<_> = ripples.0.iter().filter(|ripple| ripple.z == 0.0).collect();
        new.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(new.len(), 2, "{new:?}");
        assert!(new[0].xy().distance(Vec2::new(80.0, 7.0)) < 0.5 && new[1].x > 149.0);
        assert!((1.9..2.6).contains(&new[0].w));
    }

    #[test]
    fn a_ball_that_flies_goes_in_too() {
        let mut ripples = Ripples::default();
        assert!(!ripples.swallow_ball(Vec3::new(3.0, SEA + 1.0, 4.0), 1.0));
        assert!(ripples.0.iter().all(|ripple| ripple.z == LAST));
        assert!(ripples.swallow_ball(Vec3::new(3.0, SEA - 1.0, 4.0), 1.0));
        let new = ripples.0.iter().find(|ripple| ripple.z == 0.0);
        assert_eq!(new, Some(&Vec4::new(3.0, 4.0, 0.0, 1.0)));
    }
}
