//! What pieces are made of: how much they can carry, how they break, and the shape of a cut. Concrete
//! crumbles away in lumps, and glass breaks into jagged teeth.
//!
//! Most of this bends the distance to a smooth cut. A hole only ever gets wider than whatever made
//! it, never narrower, because nothing can stay where that went through. Positions are relative to the corner of the
//! tower, so a cut has the same shape whichever way a tower has broken up.
//!
//! A level can define more of them, which start from one of these. See `own_substances.rs`.

use crate::maths;
use glam::{IVec3, Vec3};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Substance {
    #[default]
    Glass,
    Concrete,
    /// Light, and splits along its grain, which is upright.
    Wood,
    /// Heavy, and hard to break.
    Iron,
    /// Packed, so that it keeps its shape. Feet and whatever falls on it leave their print, see `imprint.rs`.
    Snow,
    /// Damp, as for a castle. The edges of what is pressed into it or cut out of it are round.
    Sand,
}

/// No cut reaches further than this past its smooth shape, in metres.
pub const MAX_ROUGHNESS: f32 = 0.9;
/// No crack strays further than this from its plane, in metres.
const MAX_JAGGEDNESS: f32 = 0.75;
/// Distances to a very rough cut are scaled down by this, so that its slopes can't make them too
/// long. Drawing and collision both rely on that.
pub(crate) const SAFETY: f32 = 0.75;
/// Size of the lumps in concrete, in metres.
const LUMPS: f32 = 2.2;
/// Width of the teeth around a hole in glass, in metres.
const TEETH: f32 = 1.4;

/// What they are called in the custom property `breaks_like`.
const NAMES: [(&str, Substance); 7] = [
    ("concrete", Substance::Concrete),
    ("stone", Substance::Concrete),
    ("glass", Substance::Glass),
    ("wood", Substance::Wood),
    ("iron", Substance::Iron),
    ("snow", Substance::Snow),
    ("sand", Substance::Sand),
];

impl Substance {
    pub fn named(name: &str) -> Option<Self> {
        let found = NAMES.iter().find(|(own, _)| own.eq_ignore_ascii_case(name));
        found.map(|(_, substance)| *substance)
    }

    /// All names, for a message.
    pub fn names() -> String {
        NAMES.map(|(name, _)| name).join(", ")
    }

    /// What it can carry, as the height in metres of a pillar that would crush its own base. The core
    /// of the first sample skyscraper carried about 3900 there. Objects can have their own.
    pub fn strength(self) -> f32 {
        match self {
            Self::Concrete => 14_000.0,
            Self::Glass => 350.0,
            Self::Wood => 5_000.0,
            Self::Iron => 100_000.0,
            Self::Snow => 60.0,
            Self::Sand => 25.0,
        }
    }

    /// Mass of a cubic metre, where concrete has 1.
    pub fn density(self) -> f32 {
        match self {
            Self::Concrete | Self::Glass => 1.0,
            Self::Wood => 0.3,
            Self::Iron => 3.2,
            // Packed snow is about 0.4 times as heavy as water, and damp sand 1.8 times.
            Self::Snow => 0.17,
            Self::Sand => 0.75,
        }
    }

    /// The share of that which it can take when it is pulled apart or bent, and not pressed together.
    pub fn toughness(self) -> f32 {
        match self {
            Self::Concrete | Self::Snow => 0.4,
            Self::Sand => 0.3,
            Self::Glass | Self::Wood | Self::Iron => 1.0,
        }
    }

    /// How it breaks: 0 is one clean break, and at 1 it falls apart into many small pieces. Objects
    /// can have their own.
    pub fn crumble(self) -> f32 {
        match self {
            Self::Concrete => 0.4,
            Self::Glass => 0.7,
            Self::Wood => 0.5,
            Self::Iron => 0.0,
            Self::Snow => 0.8,
            Self::Sand => 1.0,
        }
    }

    /// How well it takes prints, from 0 for not at all to 1 for crisp ones that stay as they are. In between, they are
    /// shallower and round out. Objects can have their own. See `imprint.rs`.
    pub fn imprint(self) -> f32 {
        match self {
            Self::Snow => 1.0,
            Self::Sand => 0.3,
            Self::Concrete | Self::Glass | Self::Wood | Self::Iron => 0.0,
        }
    }

    /// How fast it burns, or 0 if it doesn't. Objects can have their own. See `fire.rs`.
    pub fn flammable(self) -> f32 {
        match self {
            Self::Wood => 1.0,
            Self::Concrete | Self::Glass | Self::Iron | Self::Snow | Self::Sand => 0.0,
        }
    }

    /// How far past its radius a hole can break out, in metres. Small holes stay round: there is
    /// less to break off, and a grid with cells of the usual size is too coarse to show it.
    pub fn roughness(self, radius: f32, cell: f32) -> f32 {
        let most = match self {
            Self::Glass => MAX_ROUGHNESS,
            Self::Concrete => 0.9,
            Self::Wood => 0.6,
            Self::Snow => 0.5,
            Self::Sand => 0.3,
            Self::Iron => return 0.0,
        };
        most * scale_of(radius) * (radius / (6.0 * cell)).min(1.0)
    }

    /// Bends the distance to a cylindrical hole. `p` is where that was measured and `centre` a point
    /// on the hole's `axis`.
    pub fn roughen_hole(
        self,
        hole: f32,
        p: Vec3,
        centre: Vec3,
        axis: Vec3,
        radius: f32,
        cell: f32,
    ) -> f32 {
        let scale = scale_of(radius);
        let bump = match self {
            Self::Concrete | Self::Snow | Self::Sand => lumps(p / scale),
            Self::Glass => teeth(p, centre, axis, radius),
            Self::Wood => splinters(p / scale),
            Self::Iron => 0.0,
        };
        let roughness = self.roughness(radius, cell);
        let safety = 1.0 - (1.0 - SAFETY) * roughness / (MAX_ROUGHNESS * scale);
        (hole - roughness * (0.5 - 0.5 * bump)) * safety
    }

    /// At least this far from a hole whatever [`Self::roughen_hole`] makes of it, and much quicker.
    pub fn least_to_hole(self, hole: f32, radius: f32, cell: f32) -> f32 {
        let least = hole - self.roughness(radius, cell);
        least.min(least * SAFETY)
    }

    /// Bends the distance to a flat crack through `centre`. `across` and `along` span its plane.
    /// `scale` is 1 for a piece with cells of the usual size, and less for a finer one.
    pub fn roughen_crack(
        self,
        distance: f32,
        p: Vec3,
        across: Vec3,
        along: Vec3,
        scale: f32,
    ) -> f32 {
        let p = p / scale;
        let bump = match self {
            Self::Concrete | Self::Snow => 0.6 * lumps(p),
            Self::Sand => 0.4 * lumps(p),
            Self::Wood => 0.4 * splinters(p),
            Self::Iron => 0.0,
            Self::Glass => {
                let (u, v) = (p.dot(across), p.dot(along));
                0.45 * zigzag((1.1 * u + 0.6 * v) / TAU) + 0.3 * zigzag((1.9 * v - 0.8 * u) / TAU)
            }
        };
        (distance + bump * scale) * SAFETY
    }

    /// Whether [`Self::roughen_crack`] makes at least `far` of a distance, on either side.
    pub fn is_far_from_crack(distance: f32, scale: f32, far: f32) -> bool {
        (distance.abs() - MAX_JAGGEDNESS * scale) * SAFETY >= far
    }
}

/// The size of everything around a hole, compared to one that a ball makes.
pub(crate) fn scale_of(radius: f32) -> f32 {
    (radius / 3.0).min(1.0)
}

/// Two sizes of smooth lumps, from -1 to 1.
fn lumps(p: Vec3) -> f32 {
    let both = 0.65 * noise(p / LUMPS) + 0.35 * noise(p / (LUMPS * 0.5) + 17.3);
    // Noise hardly ever gets near its limits.
    (both * 1.8).clamp(-1.0, 1.0)
}

/// Long upright splinters, from -1 to 1.
fn splinters(p: Vec3) -> f32 {
    (1.4 * noise(p * Vec3::new(0.8, 0.2, 0.8))).clamp(-1.0, 1.0)
}

/// Pointed teeth all around a hole, each of its own size, from -1 to 1.
fn teeth(p: Vec3, centre: Vec3, axis: Vec3, radius: f32) -> f32 {
    let (across, along) = axis.any_orthonormal_pair();
    let depth = p.dot(axis);
    let p = p - centre;
    let angle = maths::atan2(p.dot(along), p.dot(across)) / TAU + 0.5;
    let count = (TAU * radius / (TEETH * scale_of(radius))).round().max(3.0);
    // Each hole gets its own teeth. They lean this way and that on the way through thick glass.
    let place = ((centre - axis * centre.dot(axis)) / scale_of(radius))
        .round()
        .as_ivec3();
    let turn = (angle * count + 0.5 * zigzag(depth / (9.0 * scale_of(radius)))).rem_euclid(count);
    let size = 0.4 + 0.6 * random(place + IVec3::new(0, 0, turn as i32 * 31));
    // Near the axis the teeth would be infinitely thin.
    let fade = ((p - axis * p.dot(axis)).length() / radius).min(1.0);
    (1.0 - size * (1.0 + zigzag(turn))) * fade
}

/// A wave with straight flanks, from -1 at whole numbers to 1 halfway between them.
pub(crate) fn zigzag(x: f32) -> f32 {
    1.0 - 4.0 * (x.rem_euclid(1.0) - 0.5).abs()
}

/// Smooth noise from -1 to 1 that changes over a distance of about 1.
pub fn noise(p: Vec3) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let f = f * f * (3.0 - 2.0 * f);
    let at = |x: i32, y: i32, z: i32| random(cell.as_ivec3() + IVec3::new(x, y, z));
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let row = |y, z| mix(at(0, y, z), at(1, y, z), f.x);
    let layer = |z| mix(row(0, z), row(1, z), f.y);
    mix(layer(0), layer(1), f.z) * 2.0 - 1.0
}

/// A number from 0 to 1 that only depends on the place.
pub(crate) fn random(n: IVec3) -> f32 {
    let n = n.as_uvec3();
    let mut h = n.x.wrapping_mul(0x9E37_79B1)
        ^ n.y.wrapping_mul(0x85EB_CA77)
        ^ n.z.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUGH: [Substance; 5] = [
        Substance::Glass,
        Substance::Concrete,
        Substance::Wood,
        Substance::Snow,
        Substance::Sand,
    ];

    /// Cuts skip the noise wherever these say that it can't matter.
    #[test]
    fn shortcuts_never_promise_too_much() {
        let (centre, axis) = (Vec3::new(20.3, 41.0, 6.1), Vec3::new(0.6, 0.0, 0.8));
        let (across, along) = axis.any_orthonormal_pair();
        for substance in ROUGH {
            for i in 0..100_000 {
                let spot = |k| random(IVec3::new(i, k, 7)) * 2.0 - 1.0;
                let from = Vec3::new(spot(0), spot(1), spot(2)) * 9.0;
                let p = centre + from;
                for (radius, cell) in [(3.0, 0.5), (0.35, 0.25)] {
                    let radial = (from - axis * from.dot(axis)).length() - radius;
                    let hole = substance.roughen_hole(radial, p, centre, axis, radius, cell);
                    assert!(substance.least_to_hole(radial, radius, cell) <= hole + 1e-4);
                }
                let distance = from.dot(axis);
                let crack = substance.roughen_crack(distance, p, across, along, 1.0);
                if Substance::is_far_from_crack(distance, 1.0, 4.0) {
                    assert!(crack.abs() >= 4.0 && crack.signum() == distance.signum());
                }
            }
        }
    }

    /// The drawn surface has holes in it if a distance is longer than the way to the cut really is.
    #[test]
    fn distances_never_change_faster_than_the_way_there() {
        let (centre, axis) = (
            Vec3::new(20.3, 41.0, 6.1),
            Vec3::new(0.2, -0.3, 1.0).normalize(),
        );
        for substance in ROUGH {
            let hole = |p: Vec3| {
                let from = p - centre;
                let radial = (from - axis * from.dot(axis)).length() - 3.0;
                (
                    substance.roughen_hole(radial, p, centre, axis, 3.0, 0.5),
                    radial,
                )
            };
            let (mut steepest, mut widest) = (0.0f32, 0.0f32);
            for i in 0..200_000 {
                let spot = |k| random(IVec3::new(i, k, 7)) * 2.0 - 1.0;
                let p = centre + Vec3::new(spot(0), spot(1), spot(2)) * 6.0;
                let (distance, radial) = hole(p);
                if !(-0.8..0.8).contains(&radial) {
                    continue;
                }
                let step = Vec3::new(spot(3), spot(4), spot(5)).normalize() * 0.01;
                steepest = steepest.max((hole(p + step).0 - distance).abs() / 0.01);
                widest = widest.max((distance / SAFETY - radial).abs());
            }
            println!("{substance:?}: slope {steepest}, strays {widest} m");
            // Only right at the points of the teeth is it any steeper than the 1 it should be.
            assert!(steepest < 1.6);
            assert!((0.15..=MAX_ROUGHNESS + 0.01).contains(&widest));
        }
    }
}
