//! How hard the one who walks can push. The colliders of their body and arms go wherever they are told to, so
//! Rapier would let them move anything, even a tower that was just cut. So only light things feel those. Whatever
//! is heavier stops them, and gets a push that is no stronger than they are.

use rapier3d::{geometry::Group, prelude::*};

/// How hard they push unless something else is asked for, with their body and arms together, in newtons. About three times what a strong person
/// manages.
pub const NEWTONS: f32 = 2000.0;
/// Masses are in cubic metres of concrete, which weigh this much, in kilograms.
pub const CONCRETE: f32 = 2400.0;
/// Things under 120 kg are light: a person can slide those along the ground.
pub const LIGHT: f32 = 120.0 / CONCRETE;
/// A push wakes whatever sleeps and has less than this mass. Heavier things wouldn't move noticeably.
pub const STIRS: f32 = 1.0;

/// Colliders of everything that isn't light are in this group.
const HEAVY_GROUP: Group = Group::GROUP_3;
const LIGHT_GROUP: Group = Group::GROUP_4;

/// The group for the colliders of something with this mass.
pub fn groups_of(is_heavy: bool) -> InteractionGroups {
    let group = if is_heavy { HEAVY_GROUP } else { LIGHT_GROUP };
    InteractionGroups::new(group, Group::ALL, InteractionTestMode::And)
}

/// For the colliders of the one who walks: they touch everything, but heavy things don't feel it.
pub fn gentle() -> InteractionGroups {
    InteractionGroups::new(Group::ALL, !HEAVY_GROUP, InteractionTestMode::And)
}

/// The strength that is left in a step, for the body and both arms together. As an impulse.
#[derive(Clone, Copy, Default)]
pub struct Strength(f32);

impl Strength {
    /// All of it, in newtons, for a step of this length.
    pub fn fresh(newtons: f32, dt: f32) -> Self {
        Self(newtons / CONCRETE * dt)
    }

    /// How much of it is gone by then, as an impulse.
    pub fn spent_until(&self, then: &Self) -> f32 {
        self.0 - then.0
    }

    /// Pushes something at a point, until that goes this fast in the direction, which is 1 long.
    pub fn push(&mut self, body: &mut RigidBody, at: Vector, dir: Vector, speed: f32) {
        if !body.is_dynamic() {
            return;
        }
        let missing = speed - body.velocity_at_point(at).dot(dir);
        // Its whole mass is more than what resists at one point, so this is a bit too much for a tall thing, but
        // never more than there is strength for.
        let impulse = (missing * body.mass()).clamp(0.0, self.0);
        self.0 -= impulse;
        body.apply_impulse_at_point(dir * impulse, at, true);
    }

    /// The same for a firm hold, which also turns things without getting that point any faster than asked.
    pub fn heave(&mut self, body: &mut RigidBody, at: Vector, dir: Vector, speed: f32) {
        if !body.is_dynamic() {
            return;
        }
        let missing = speed - body.velocity_at_point(at).dot(dir);
        let turns = (at - body.center_of_mass()).cross(dir);
        let inverse = body.mass_properties().effective_world_inv_inertia;
        // What resists at that point.
        let resists = 1.0 / (1.0 / body.mass() + turns.dot(inverse * turns));
        let impulse = (missing * resists).clamp(0.0, self.0);
        self.0 -= impulse;
        body.apply_impulse_at_point(dir * impulse, at, true);
    }
}
