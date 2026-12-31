//! What is in the sky and where: a sun, a planet with rings and two moons, each on an orbit of its own around the
//! place we are. Each of them has a halo of its own colour across a good part of the sky, and where halos overlap,
//! their light adds up. Also what is left of the sunlight in an eclipse, and the wind that moves the clouds. Nothing
//! in here draws, `heavens.wesl` and `clouds.wesl` do.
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
pub const SUN_RADIUS: f32 = 0.080;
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
    tilt: 0.09,
    node: 1.15,
    distance: 60.0,
};
const MOON_B: Orbit = Orbit {
    period: -430.0,
    start: 2.05,
    tilt: 0.26,
    node: 1.1,
    distance: 40.0,
};
const PLANET_RADIUS: f32 = 13.5;
const RING_RADIUS: f32 = 31.0;
const MOON_A_RADIUS: f32 = 5.0;
const MOON_B_RADIUS: f32 = 1.8;

/// The light of the halos right beside the planet, the first moon and the second: green, red and blue.
const GLOWS: [Vec3; 3] = [
    Vec3::new(0.020, 0.82, 0.110),
    Vec3::new(1.15, 0.030, 0.050),
    Vec3::new(0.050, 0.120, 1.40),
];
/// How far a halo reaches, in radians. This much is a third of everything around us.
const GLOW_REACH: f32 = 1.23;
/// The halo of the sun is sky blue, and white near it. It reaches farther. `heavens.wesl` has the same numbers.
const SUN_BLUE: Vec3 = Vec3::new(0.08, 0.50, 1.35);
const SUN_WHITE: Vec3 = Vec3::new(1.10, 1.00, 0.85);
const SUN_REACH: f32 = 1.95;
/// How rich the colours of the sky are. 1 leaves them as they are.
const RICH: f32 = 1.22;
/// What is left without any halo: straight up and at the horizon.
const EMPTY: Vec3 = Vec3::new(0.007, 0.006, 0.024);
const EMPTY_LOW: Vec3 = Vec3::new(0.030, 0.014, 0.060);

/// In how many parts `sky_map.rs` draws the clouds, one after the other.
pub const CLOUD_BANDS: usize = 32;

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
    /// The halo of the sun is this strong, from 0 to 1.
    pub sun_glow: Vec4,
    /// The light of the other halos beside their middle, and how far they reach in radians.
    pub glows: [Vec4; 3],
    /// The colours without any halo, straight up and at the horizon.
    pub empty: Vec4,
    pub empty_low: Vec4,
    /// The colour of deep water.
    pub ocean: Vec4,
    /// The light of the sun up there. The last part is how much of the sun can be seen, from 0 to 1.
    pub sunlight: Vec4,
    /// The light that matte surfaces get from all around, and how much more there is if they face along X, Y and Z.
    pub soft: [Vec4; 4],
    /// The radius of our own planet, the seconds that passed, and how much sunlight gets to a level.
    pub more: Vec4,
    /// How far the wind has carried the clouds, in metres along X and Z, and how many there are, from 0 to 1.
    pub clouds: Vec4,
    /// The first two of that at the time when each part of the clouds was drawn. `sky_map.rs` writes it.
    pub drawn: [Vec4; CLOUD_BANDS],
}

/// A light that comes from one direction.
#[derive(Clone, Copy, Debug)]
pub struct Beam {
    pub towards: Vec3,
    pub color: Vec3,
    pub strength: f32,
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
        let day = height_of_day(height);
        // An eclipse makes a night of its own, but never quite.
        let glow = smooth(HORIZON - 0.35, 0.15, height) * (0.10 + 0.90 * smooth(0.0, 0.8, seen));
        all.sun_glow = Vec4::splat(glow);
        for (n, body) in [planet, moon_a, moon_b].into_iter().enumerate() {
            // They glow by themselves too, so that there is some of it left when they are new or in our shadow.
            let strength = (0.45 + 0.55 * all.phase(body)) * (1.0 - 0.7 * all.in_our_shadow(body));
            all.glows[n] = (GLOWS[n] * strength).extend(GLOW_REACH);
        }
        all.empty = EMPTY.extend(0.0);
        all.empty_low = EMPTY_LOW.extend(0.0);
        let ocean = Vec3::new(0.004, 0.012, 0.035).lerp(Vec3::new(0.010, 0.095, 0.150), glow);
        all.ocean = ocean.extend(0.0);
        let color =
            Vec3::new(1.0, 0.40, 0.15).lerp(Vec3::new(1.0, 0.88, 0.66), smooth(0.0, 0.6, height));
        all.sunlight = color.extend(seen);
        all.more = Vec4::new(HOME_RADIUS, seconds, day, 0.0);
        let [x, z] = wind(seconds);
        all.clouds = Vec4::new(x, z, cloudiness(seconds), 0.0);
        all.soft = all.gather(ocean + color * 0.04 * day * seen);
        all
    }

    /// The light of the sky in one direction, without the things in it. The same as `air` in `heavens.wesl`.
    pub fn air(&self, dir: Vec3) -> Vec3 {
        let up = smooth(0.0, 0.7, dir.y + 0.12);
        let mut light = self.empty_low.lerp(self.empty, up).truncate();
        let near = 1.0 - dir.angle_between(self.sun.truncate()) / SUN_REACH;
        if near > 0.0 {
            light += (SUN_BLUE * near * near + SUN_WHITE * near.powi(8)) * self.sun_glow.x;
        }
        for (glow, body) in self
            .glows
            .iter()
            .zip([self.planet, self.moon_a, self.moon_b])
        {
            let near = 1.0 - dir.angle_between(body.truncate()) / glow.w;
            if near > 0.0 {
                light += glow.truncate() * near.powf(1.5) * (0.55 + 0.45 * near * near);
            }
        }
        // Halos on top of each other make grey sooner than one would like.
        let grey = Vec3::splat(light.dot(Vec3::new(0.3, 0.5, 0.2)));
        grey.lerp(light, RICH).max(Vec3::ZERO)
    }

    /// Adds up the light from everywhere for `soft`, with water of this colour below.
    fn gather(&self, water: Vec3) -> [Vec4; 4] {
        const POINTS: usize = 128;
        let mut sums = [Vec3::ZERO; 4];
        for n in 0..POINTS {
            // Evenly spread over a ball.
            let y = 1.0 - (2.0 * n as f32 + 1.0) / POINTS as f32;
            let turn = n as f32 * 2.399_963;
            let level = (1.0 - y * y).sqrt();
            let dir = Vec3::new(level * turn.cos(), y, level * turn.sin());
            let light = if y > HORIZON {
                self.air(dir)
            } else {
                water + self.air(dir * Vec3::new(1.0, -1.0, 1.0)) * 0.12
            };
            for (sum, part) in sums.iter_mut().zip([1.0, dir.x, dir.y, dir.z]) {
                *sum += light * part / POINTS as f32;
            }
        }
        let [all, x, y, z] = sums;
        // It would be twice, because of how light spreads on matte surfaces. But things nearby throw some of it
        // back into the shade.
        [all, x * 1.5, y * 1.5, z * 1.5].map(|part| part.extend(0.0))
    }

    /// How much of the sunny side of something up there can be seen from here, from 0 to 1.
    fn phase(&self, body: Vec4) -> f32 {
        0.5 - 0.5 * body.truncate().normalize().dot(self.sun.truncate())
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
        let sunny = Beam {
            towards: sun,
            color: self.sunlight.truncate(),
            strength: 4.2 * self.more.z * (0.03 + 0.97 * self.sunlight.w),
        };
        let lit = |body: Vec4, color: Vec3, most: f32| {
            let towards = body.truncate().normalize();
            let shaded = 1.0 - self.in_our_shadow(body);
            Beam {
                towards,
                color,
                strength: most * self.phase(body) * shaded * smooth(0.0, 0.3, towards.y),
            }
        };
        let mut all = [
            sunny,
            lit(self.planet, Vec3::new(0.32, 1.0, 0.40), 1.5),
            lit(self.moon_a, Vec3::new(1.0, 0.30, 0.25), 1.1),
            lit(self.moon_b, Vec3::new(0.34, 0.50, 1.0), 0.8),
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
        (self.soft[0] + self.soft[2] * 0.4)
            .truncate()
            .max(Vec3::ZERO)
    }
}

/// How much of the sunlight gets to a level while the sun is this high, in radians.
fn height_of_day(height: f32) -> f32 {
    smooth(HORIZON - 0.03, 0.12, height)
}

/// How far the clouds have come, in metres along X and Z. The wind changes its strength and its direction all the
/// time, but this only depends on the clock, so that skipping ahead works.
fn wind(seconds: f32) -> [f32; 2] {
    let t = seconds;
    [
        6.0 * t + 900.0 * (t / 173.0).sin() + 420.0 * (t / 71.0 + 1.0).sin(),
        2.0 * t + 1100.0 * (t / 229.0 + 2.0).sin() + 380.0 * (t / 59.0).sin(),
    ]
}

/// How many clouds there are, from none to 1.
fn cloudiness(seconds: f32) -> f32 {
    let t = seconds;
    let sway = 0.5 * (t / 97.0 + 0.6).sin() + 0.35 * (t / 41.0).sin() + 0.3 * (t / 263.0).cos();
    smooth(-0.75, 0.95, sway)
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
    fn clouds_come_and_go_in_a_gentle_wind() {
        let many = hours().map(|now| now.clouds.z).fold(0.0, f32::max);
        let few = hours().map(|now| now.clouds.z).fold(1.0, f32::min);
        assert!(few < 0.05 && many > 0.9, "{few} to {many}");
        for second in 0..7200 {
            let [a, b] = [second, second + 1].map(|t| Vec2::from(wind(t as f32)));
            assert!(a.distance(b) < 40.0);
        }
    }

    #[test]
    fn halos_mix() {
        // Half way between the red and the blue moon there is some of both, while they are near each other.
        let near = |now: &Heavens| {
            let apart = now.moon_a.truncate().angle_between(now.moon_b.truncate());
            (0.3..0.9).contains(&apart) && now.sun_glow.x < 0.1
        };
        let now = hours().find(near).expect("they meet at night");
        let between = now.moon_a.truncate().normalize() + now.moon_b.truncate().normalize();
        let light = now.air(between.normalize());
        assert!(light.x > 0.15 && light.z > 0.15, "{light}");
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
