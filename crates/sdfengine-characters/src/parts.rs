//! The arms and legs of the one who walks, as things that others bump into. Each is the same distance field as that
//! limb of a ragdoll, and goes wherever the walker holds it. Light things are pushed aside by them. Heavy ones
//! aren't: those stop the arms, see `arms.rs`, and push the walker back.
//!
//! The hips, the chest, the shoulders and the head have none, as the capsule around them keeps everything away. See `strides.rs`.

use crate::{
    arms::ARMS,
    figure::Place,
    ragdoll::{self, FEET, HEAD, HIPS, LIMBS, SHOULDERS, SPINE2},
};
use glam::Vec3;
use sdfengine_core::rapier::rapier3d::prelude::*;
use sdfengine_core::rapier::{Engine, push, rapier3d::prelude::Pose, shape::Field};

/// A foot doesn't drag along what it stands on.
const SLIPPERY: f32 = 0.0;
/// Something has to be this deep in them to push them back, in metres, and then they go this much of the way out in a
/// second, but at most this fast, in metres a second.
const TOUCHES: f32 = 0.005;
const YIELDS: f32 = 15.0;
const FASTEST: f32 = 4.0;

/// Those that there are, by their numbers in [`LIMBS`].
pub(crate) struct Parts([Option<(RigidBodyHandle, ColliderHandle)>; LIMBS.len()]);

impl Parts {
    pub fn new(engine: &mut Engine) -> Self {
        let pieces = ragdoll::limb_pieces(1.0);
        Self(std::array::from_fn(|limb| {
            if [HIPS, SPINE2, HEAD].contains(&limb) || SHOULDERS.contains(&limb) {
                return None;
            }
            let body = RigidBodyBuilder::kinematic_position_based().enabled(false);
            let body = engine.rapier.insert_body(body);
            // They don't stop the walker themselves.
            let groups = InteractionGroups::new(ARMS, Group::ALL, InteractionTestMode::And);
            let shape = SharedShape::new(Field::Piece(pieces[limb].clone()));
            let mut collider = ColliderBuilder::new(shape)
                .collision_groups(groups)
                .solver_groups(push::gentle());
            if FEET.contains(&limb) {
                collider = collider
                    .friction(SLIPPERY)
                    .friction_combine_rule(CoefficientCombineRule::Min);
            }
            Some((body, engine.rapier.insert_collider(collider, Some(body))))
        }))
    }

    /// Moves some of them along with the walker.
    pub fn follow(&self, engine: &mut Engine, places: &[(usize, Place)]) {
        for &(limb, (at, turn)) in places {
            let Some((handle, _)) = self.0[limb] else {
                continue;
            };
            let body = &mut engine.rapier.bodies[handle];
            let place = Pose::from_parts(at, turn);
            if body.is_enabled() {
                body.set_next_kinematic_position(place);
            } else {
                body.set_enabled(true);
                body.set_position(place, true);
            }
        }
    }

    /// Takes them away while the walker isn't on their feet.
    pub fn hide(&self, engine: &mut Engine) {
        for (handle, _) in self.0.iter().flatten() {
            engine.rapier.bodies[*handle].set_enabled(false);
        }
    }

    /// Takes them away for good.
    pub fn remove(&self, engine: &mut Engine) {
        for (handle, _) in self.0.iter().flatten() {
            engine.rapier.remove_body_with_colliders(*handle, true);
        }
    }

    pub fn colliders(&self) -> impl Iterator<Item = ColliderHandle> {
        self.0.iter().flatten().map(|(_, collider)| *collider)
    }
}

/// How fast the walker has to get out of the way of what is too heavy to be pushed aside by them, and got into any of
/// these colliders of theirs. Level, in metres a second.
pub(crate) fn pushed_out(engine: &Engine, colliders: impl Iterator<Item = ColliderHandle>) -> Vec3 {
    let rapier = &engine.rapier;
    let mut out = Vec3::ZERO;
    for own in colliders {
        for pair in rapier.narrow_phase.contact_pairs_with(own) {
            let is_first = pair.collider1 == own;
            let other = if is_first {
                pair.collider2
            } else {
                pair.collider1
            };
            let other = rapier.colliders.get(other);
            let moves = |c: &&Collider| {
                let body = c.parent().and_then(|handle| rapier.bodies.get(handle));
                body.is_some_and(|b| b.is_dynamic() && b.mass() >= push::LIGHT)
            };
            if other.filter(moves).is_none() {
                continue;
            }
            let Some((manifold, contact)) = pair.find_deepest_contact() else {
                continue;
            };
            let way = manifold.data.normal * if is_first { -1.0 } else { 1.0 };
            let push = way.with_y(0.0) * (-contact.dist - TOUCHES).max(0.0) * YIELDS;
            // Not twice for two that push the same way.
            let dir = push.normalize_or_zero();
            out += dir * (push.length() - out.dot(dir)).max(0.0);
        }
    }
    out.clamp_length_max(FASTEST)
}
