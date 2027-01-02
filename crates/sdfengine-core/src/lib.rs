//! The engine underneath SDFengine: solids that can be carved, crack and collapse, water that flows
//! through the holes, and levels made in Blender. It doesn't draw anything and doesn't know which
//! game engine it runs in. The game in `src/` at the top of the repository shows it with Bevy.
//!
//! A game builds a [`physics::World`], shoots at it, steps it, and draws what is in it:
//!
//! ```
//! use sdfengine_core::{glam::Vec3, physics::World};
//!
//! let mut world = World::default();
//! world.add_tower(0.0, 0.0, Vec3::new(14.0, 70.0, 14.0), 0.0);
//!
//! // Shoot a hole of 3 m in radius through the tower.
//! let mut shot = world.launch(Vec3::new(0.0, 20.0, 50.0), Vec3::NEG_Z, 3.0, 1000.0);
//! while !shot.finished() {
//!     world.advance_shot(&mut shot, 5.0);
//! }
//! world.step(1.0 / 60.0);
//!
//! // Every body has a grid of distances to draw it from. `version` goes up when that changes.
//! for body in &world.bodies {
//!     println!("{} {} {} {}", body.id, body.version, body.position, body.rotation);
//! }
//! ```
//!
//! Levels come from GLB files, with [`level::Level::from_glb`] and [`physics::World::from_level`].
//! Sizes are in metres and y is up.

pub mod collections;

// Carving.
mod chisel;
pub mod elastic;
pub mod piece;
pub mod substance;
pub mod surface_style;

// Ropes, nets and webs.
pub mod strings;

// Physics, and buildings that collapse.
mod blocks;
mod bonds;
pub mod fade;
pub mod fingerprint;
mod frame;
mod glazing;
pub mod hinges;
mod impact;
pub mod links;
mod masonry;
pub mod maths;
mod movers;
mod overlaps;
pub mod physics;
pub mod rapier;
mod refine;
mod rubble;
pub mod solid;
pub mod soot;
mod strain;
pub mod structure;
mod support;

// What weapons shoot besides the plain cut of `physics::Shot`.
pub mod balls;
pub mod bullets;
pub mod fire;
pub mod patch_gun;
pub mod props;
pub mod saber;
pub mod scoops;
mod touch;
pub mod trebuchet;

// Prints in snow and sand, and the mesh to draw it with.
pub mod imprint;
pub mod nets;
pub mod snow;

// Dust, spray, sparks and loose chunks.
pub mod chunks;
pub mod own_substances;
pub mod particles;
pub mod random;
pub mod ready;
pub mod rig;

// The two kinds of water, and the meshes to draw them with.
pub mod flip;
pub mod foliage;
mod spawned;
pub mod splashes;
mod springs;
pub mod water_jets;
pub mod water_simple;
pub mod water_surface;

// Where the time goes.
pub mod timing;

// Levels from Blender.
pub mod attached;
pub mod behaviour;
pub mod fluid;
pub mod level;
pub mod lights;
pub mod mesh;
mod names;
mod properties;
pub mod surface;

/// The vectors and rotations that everything here uses.
pub use glam;
