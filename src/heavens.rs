//! What is in the sky and where: a sun, a planet with rings and two moons, each on an orbit of its own around the
//! place we are. Also the colours that follow from that, and what is left of the sunlight in an eclipse. Nothing in
//! here draws, `heavens.wesl` does.
//!
//! Distances in space have a scale of their own, in which the ringed planet is 100 away.

use bevy::{prelude::*, render::render_resource::ShaderType};
use std::f32::consts::TAU;

/// The directions in which the sun rises, and in which it is a quarter of its orbit later. The camera of most scenes
/// looks along -Z at first, so the sun comes up on the right and climbs to the left, across the view.
const RISE_AROUND: f32 = 0.66;
const HIGHEST: f32 = 0.52;
/// How far away the sun is, and how big it looks: its radius as an angle, in radians.
const SUN_DISTANCE: f32 = 3000.0;
pub const SUN_RADIUS: f32 = 0.085;
/// Our own planet, as big as its shadow is on the others: between the ringed planet and the moons.
const HOME_RADIUS: f32 = 8.0;
/// How far below level the horizon of the ocean is, seen from a level, in radians. The sun still shines up there when
/// it is down for somebody on the water.
const HORIZON: f32 = -0.21;

/// A circle around us. All of them are near that of the sun, or nothing would ever cover anything.
struct Orbit {
    /// How long once around takes, in seconds. Negative goes the other way.
    period: f32,
    /// Where it is at the start, in radians after sunrise along the orbit.
    start: f32,
    /// How far it is tilted against the sun's orbit, in radians, and where it crosses that.
    tilt: f32,
    node: f32,
    distance: f32,
}

const SUN: Orbit = Orbit {
    period: 720.0,
    start: 0.32,
    tilt: 0.0,
    node: 0.0,
    distance: SUN_DISTANCE,
};
const PLANET: Orbit = Orbit {
    period: 1900.0,
    start: 1.05,
    tilt: 0.16,
    node: 2.3,
    distance: 100.0,
};
const MOON_A: Orbit = Orbit {
    period: 1260.0,
    start: 0.62,
    tilt: 0.10,
    node: 0.85,
    distance: 60.0,
};
const MOON_B: Orbit = Orbit {
    period: -430.0,
    start: 2.05,
    tilt: 0.26,
    node: 1.1,
    distance: 40.0,
};
const PLANET_RADIUS: f32 = 17.0;
const RING_RADIUS: f32 = 39.0;
const MOON_A_RADIUS: f32 = 5.9;
const MOON_B_RADIUS: f32 = 2.2;

/// Where the sun rises and where it is at its highest, and what is at right angles to both.
fn sun_path() -> [Vec3; 3] {
    let rise = Vec3::new(RISE_AROUND.sin(), 0.0, -RISE_AROUND.cos());
    let level = Vec3::new(-RISE_AROUND.cos(), 0.0, -RISE_AROUND.sin());
    let top = level * HIGHEST.cos() + Vec3::Y * HIGHEST.sin();
    [rise, top, rise.cross(top)]
}

impl Orbit {
    fn place(&self, seconds: f32) -> Vec3 {
        let turn = self.start + TAU * (seconds / self.period).fract();
        let [rise, top, out] = sun_path();
        // Up and down through the sun's orbit twice per round.
        let around = rise * turn.cos() + top * turn.sin();
        let aside = (turn - self.node).sin() * self.tilt.tan();
        (around + out * aside).normalize() * self.distance
    }
}

/// Everything that `heavens.wesl` has to know. Colours are light, from 0 up without a limit.
#[derive(Clone, Copy, ShaderType, Debug, Default)]
pub struct Heavens {
    /// The direction of the sun, and its radius in radians.
    pub sun: Vec4,
    /// Centres, and radii.
    pub planet: Vec4,
    pub moon_a: Vec4,
    pub moon_b: Vec4,
    /// The axis of the planet and its rings, and their outer radius.
    pub ring: Vec4,
    /// The colours of the sky straight up, half way and at the horizon.
    pub zenith: Vec4,
    pub middle: Vec4,
    pub horizon: Vec4,
    /// The colour of deep water.
    pub ocean: Vec4,
    /// The light of the sun up there. The last part is how much of the sun can be seen, from 0 to 1.
    pub sunlight: Vec4,
    /// The light that matte surfaces get from above, from below, and from the sun's side of the sky.
    pub above: Vec4,
    pub below: Vec4,
    pub beside: Vec4,
    /// The radius of our own planet, the seconds that passed, how strong the patterns are, and how much of the stars
    /// can be seen.
    pub more: Vec4,
}

/// A light that comes from one direction.
#[derive(Clone, Copy, Debug)]
pub struct Beam {
    pub towards: Vec3,
    pub color: Vec3,
    pub strength: f32,
}

/// The colours of the sky while the sun is at one height.
#[derive(Clone, Copy)]
struct Palette {
    zenith: Vec3,
    middle: Vec3,
    horizon: Vec3,
    ocean: Vec3,
    patterns: f32,
    stars: f32,
}

impl Palette {
    const NIGHT: Self = Self {
        zenith: Vec3::new(0.020, 0.012, 0.085),
        middle: Vec3::new(0.075, 0.018, 0.190),
        horizon: Vec3::new(0.210, 0.045, 0.300),
        ocean: Vec3::new(0.008, 0.020, 0.055),
        patterns: 0.55,
        stars: 1.0,
    };
    const LOW: Self = Self {
        zenith: Vec3::new(0.060, 0.018, 0.270),
        middle: Vec3::new(0.420, 0.040, 0.330),
        horizon: Vec3::new(1.450, 0.270, 0.055),
        ocean: Vec3::new(0.030, 0.045, 0.130),
        patterns: 1.0,
        stars: 0.10,
    };
    const HIGH: Self = Self {
        zenith: Vec3::new(0.012, 0.130, 0.300),
        middle: Vec3::new(0.040, 0.360, 0.400),
        horizon: Vec3::new(1.350, 0.500, 0.070),
        ocean: Vec3::new(0.012, 0.120, 0.150),
        patterns: 0.75,
        stars: 0.0,
    };

    fn mix(self, other: Self, share: f32) -> Self {
        let mix = |a: Vec3, b: Vec3| a.lerp(b, share);
        Self {
            zenith: mix(self.zenith, other.zenith),
            middle: mix(self.middle, other.middle),
            horizon: mix(self.horizon, other.horizon),
            ocean: mix(self.ocean, other.ocean),
            patterns: self.patterns.lerp(other.patterns, share),
            stars: self.stars.lerp(other.stars, share),
        }
    }

    /// For a sun this high, in radians, of which this share can be seen.
    fn at(height: f32, seen: f32) -> Self {
        let day = Self::NIGHT
            .mix(Self::LOW, smooth(HORIZON - 0.10, 0.10, height))
            .mix(Self::HIGH, smooth(0.16, 0.50, height));
        // An eclipse makes a night of its own, but never quite.
        Self::NIGHT.mix(day, 0.15 + 0.85 * smooth(0.0, 0.6, seen))
    }
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Heavens {
    pub fn at(seconds: f32) -> Self {
        let sun = SUN.place(seconds).normalize();
        let planet = PLANET.place(seconds).extend(PLANET_RADIUS);
        let moon_a = MOON_A.place(seconds).extend(MOON_A_RADIUS);
        let moon_b = MOON_B.place(seconds).extend(MOON_B_RADIUS);
        // Tilted so that the rings are seen from the side only while the planet is down.
        let [rise, top, out] = sun_path();
        let ring = (out * 0.9 + top * 0.42 + rise * 0.22).normalize();
        let ring = ring.extend(RING_RADIUS);
        let mut all = Self {
            sun: sun.extend(SUN_RADIUS),
            planet,
            moon_a,
            moon_b,
            ring,
            ..default()
        };
        let seen = all.sun_seen();
        let height = sun.y.clamp(-1.0, 1.0).asin();
        let palette = Palette::at(height, seen);
        all.zenith = palette.zenith.extend(0.0);
        all.middle = palette.middle.extend(0.0);
        all.horizon = palette.horizon.extend(0.0);
        all.ocean = palette.ocean.extend(0.0);
        let color =
            Vec3::new(1.0, 0.40, 0.15).lerp(Vec3::new(1.0, 0.88, 0.66), smooth(0.0, 0.6, height));
        all.sunlight = color.extend(seen);
        // Averages of what the shader draws, as far as they matter to something matte.
        let up = height_of_day(height) * seen;
        all.above =
            (palette.zenith * 0.55 + palette.middle * 0.35 + palette.horizon * 0.14 + 0.055)
                .extend(0.0);
        all.below =
            (palette.ocean * 0.8 + palette.horizon * 0.12 + color * 0.05 * up + 0.02).extend(0.0);
        all.beside = (palette.horizon * 0.22).extend(0.0);
        all.more = Vec4::new(HOME_RADIUS, seconds, palette.patterns, palette.stars);
        all
    }

    /// Which share of the sun isn't covered by anything, from 0 to 1.
    fn sun_seen(&self) -> f32 {
        // Points spread evenly over its disc.
        const POINTS: usize = 256;
        let sun = self.sun.truncate();
        let (across, up) = sun.any_orthonormal_pair();
        let clear = |n: usize| {
            let out = ((n as f32 + 0.5) / POINTS as f32).sqrt() * SUN_RADIUS;
            let turn = n as f32 * 2.399_963;
            let dir = (sun + (across * turn.cos() + up * turn.sin()) * out).normalize();
            let bodies = [self.planet, self.moon_a, self.moon_b];
            if bodies.iter().any(|&body| is_covered(dir, body)) {
                return 0.0;
            }
            // The rings let some light through. There is a gap between them and the planet.
            let axis = self.ring.truncate();
            let far = self.planet.truncate().dot(axis) / dir.dot(axis);
            let apart = (dir * far).distance(self.planet.truncate()) / self.ring.w;
            if far > 0.0 && (0.56..1.0).contains(&apart) {
                0.45
            } else {
                1.0
            }
        };
        (0..POINTS).map(clear).sum::<f32>() / POINTS as f32
    }

    /// The light that throws the shadows: that of the sun, or of the brightest thing in the sky at night.
    ///
    /// There is only one, so it is as strong as it is ahead of the next one. That way it is gone when they swap.
    pub fn beam(&self) -> Beam {
        let sun = self.sun.truncate();
        let height = sun.y.clamp(-1.0, 1.0).asin();
        let sunny = Beam {
            towards: sun,
            color: self.sunlight.truncate(),
            strength: 4.2 * height_of_day(height) * (0.03 + 0.97 * self.sunlight.w),
        };
        let lit = |body: Vec4, color: Vec3, most: f32| {
            let towards = body.truncate().normalize();
            // Full when the sun is opposite, and new when it is on the same side.
            let phase = 0.5 - 0.5 * towards.dot(sun);
            let shaded = 1.0 - self.in_our_shadow(body);
            Beam {
                towards,
                color,
                strength: most * phase * shaded * smooth(0.0, 0.3, towards.y),
            }
        };
        let mut all = [
            sunny,
            lit(self.planet, Vec3::new(1.0, 0.62, 0.50), 1.5),
            lit(self.moon_a, Vec3::new(0.45, 0.85, 1.0), 0.9),
            lit(self.moon_b, Vec3::new(1.0, 0.55, 0.85), 0.5),
        ];
        all.sort_by(|a, b| b.strength.total_cmp(&a.strength));
        Beam {
            strength: all[0].strength - all[1].strength,
            ..all[0]
        }
    }

    /// How much of a body is in the shadow of our own planet, from 0 to 1.
    fn in_our_shadow(&self, body: Vec4) -> f32 {
        let (centre, sun) = (body.truncate(), self.sun.truncate());
        if centre.dot(sun) > 0.0 {
            return 0.0;
        }
        let aside = centre.reject_from_normalized(sun).length();
        let most = (HOME_RADIUS / body.w).powi(2).min(1.0);
        most * (1.0 - smooth((HOME_RADIUS - body.w).abs(), HOME_RADIUS + body.w, aside))
    }

    /// The light from all around, for materials that only know one colour of it.
    pub fn around(&self) -> Vec3 {
        (self.above * 1.1 + self.below * 0.2 + self.beside * 0.6).truncate()
    }
}

/// How much of the sunlight gets to a level while the sun is this high, in radians.
fn height_of_day(height: f32) -> f32 {
    smooth(HORIZON - 0.03, 0.12, height)
}

fn is_covered(dir: Vec3, body: Vec4) -> bool {
    let centre = body.truncate();
    let ahead = centre.dot(dir);
    ahead > 0.0 && centre.length_squared() - ahead * ahead < body.w * body.w
}

/// The colour on the screen of any amount of light. The same as in `sky.wesl`.
pub fn to_screen(light: Vec3) -> Vec3 {
    Vec3::ONE - (-light).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every second of two hours.
    fn hours() -> impl Iterator<Item = Heavens> {
        (0..7200).map(|second| Heavens::at(second as f32))
    }

    #[test]
    fn everything_goes_all_the_way_around() {
        for orbit in [SUN, PLANET, MOON_A, MOON_B] {
            let places = (0..64).map(|n| orbit.place(orbit.period.abs() * n as f32 / 64.0));
            let (low, high) = places.fold((f32::MAX, f32::MIN), |(low, high), place| {
                assert!((place.length() / orbit.distance - 1.0).abs() < 1e-4);
                (low.min(place.y), high.max(place.y))
            });
            assert!(low < -0.35 * orbit.distance && high > 0.35 * orbit.distance);
            assert!(orbit.place(0.0).distance(orbit.place(orbit.period)) < 1e-2 * orbit.distance);
        }
    }

    #[test]
    fn there_are_eclipses_of_the_sun_and_of_the_others() {
        let covered = hours()
            .filter(|now| now.sun.y > 0.0 && now.sunlight.w < 0.1)
            .count();
        assert!((20..1200).contains(&covered), "{covered} seconds");
        for n in 0..3 {
            let most = hours().map(|now| {
                let bodies = [now.planet, now.moon_a, now.moon_b];
                now.in_our_shadow(bodies[n])
            });
            assert!(most.fold(0.0, f32::max) > 0.15);
        }
        // They cover each other too.
        let crossed = |now: Heavens| is_covered(now.moon_a.truncate().normalize(), now.planet);
        assert!(hours().any(crossed));
    }

    #[test]
    fn the_first_eclipse_comes_soon() {
        assert!(Heavens::at(0.0).sunlight.w > 0.99);
        let soon = (0..180).map(|second| Heavens::at(second as f32).sunlight.w);
        assert!(soon.fold(1.0, f32::min) < 0.1);
    }

    #[test]
    fn light_never_jumps() {
        let beams: Vec<_> = (0..72_000)
            .map(|n| Heavens::at(n as f32 * 0.1).beam())
            .collect();
        for pair in beams.windows(2) {
            let step = pair[0].towards * pair[0].strength - pair[1].towards * pair[1].strength;
            assert!(step.length() < 0.12, "{pair:?}");
        }
    }
}
