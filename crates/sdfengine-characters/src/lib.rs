//! Everything alive in the worlds of `sdfengine-core`: how it walks, climbs, falls over, comes apart and bleeds. All of it is
//! animated by rules and not by recorded movements. This draws nothing and decides nothing: a game says where somebody wants
//! to go and how they look.
//!
//! [`lab::Lab`] has one of each: the player who walks, the enemies and the spiderCreatures. Its steps come before those of
//! the [`World`](sdfengine_core::physics::World) that they are in.
//!
//! The engine knows nothing about any of this. What it offers for it is in its `links.rs`: links between bodies, and a note of
//! which part of what each body is.

// Bodies, and what comes out of them.
pub mod blood;
pub mod boot;
pub mod ragdoll;

// Two legs.
pub mod crouch;
pub mod enemies;
pub mod figure;
pub mod heave;
pub mod leap;
pub mod pose;
pub mod strides;

// The player.
pub mod arms;
mod fallen;
pub mod flesh;
mod footing;
pub mod grasp;
pub mod hanging;
pub mod jelly_man;
pub mod lab;
mod parts;
mod rising;
mod thud;

// Eight legs.
pub mod spider;

#[cfg(test)]
mod crouch_tests;
#[cfg(test)]
mod grasp_tests;
#[cfg(test)]
mod passing_tests;
#[cfg(test)]
mod physical_tests;
#[cfg(test)]
mod snow_tests;
#[cfg(test)]
mod testing;

/// The kinds of creatures that a level may have, for
/// [`Level::from_glb_with`](sdfengine_core::level::Level::from_glb_with).
pub const CREATURES: &[&str] = &[spider::KIND, jelly_man::KIND];
