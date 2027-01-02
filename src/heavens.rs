//! What is in the sky and where: a sun, a planet with rings and two moons, each on an orbit of its own around the
//! place we are. Each of them has a halo of its own colour across a good part of the sky, and where halos overlap,
//! their light adds up. Also what is left of the sunlight in an eclipse, and the wind that moves the clouds. Nothing
//! in here draws, `heavens.wesl`, `clouds.wesl` and `soft_clouds.wesl` do. What the player can change about it is in
//! `sky_settings.rs`.
//!
//! Distances in space have a scale of their own, in which the ringed planet is 100 away.

use crate::sky_settings::{Body, SkySettings};
use bevy::{prelude::*, render::render_resource::ShaderType};
use std::f32::consts::{FRAC_PI_2, TAU};

/// How far away the ringed planet, the red moon and the blue one are. Moons are always in front of the planet.
const DISTANCES: [f32; 3] = [100.0, 60.0, 40.0];
/// Our own planet, as big as its shadow is on the others: between the ringed planet and the moons.
const HOME_RADIUS: f32 = 4.0;
/// How far below level the horizon of the ocean is, seen from a level, in radians. The sun still shines up there when
/// it is down for somebody on the water.
const HORIZON: f32 = -0.21;

/// How long a day takes with a speed of 1, in seconds.
pub const DAY: f32 = 420.0;

/// Where the sun is at 00:00, in radians after sunrise. The clock starts there, so it rises at 6:00.
const MIDNIGHT: f32 = -FRAC_PI_2;

/// In how many parts `sky_map.rs` draws the soft clouds, one after the other.
pub const CLOUD_BANDS: usize = 32;
/// How many rings of ripples there can be on the sea at once.
pub const RIPPLES: usize = 16;

/// The light of the halos right beside the planet, the first moon and the second: green, red and blue.
const GLOWS: [Vec3; 3] = [
    Vec3::new(0.020, 0.82, 0.110),
    Vec3::new(1.15, 0.030, 0.050),
    Vec3::new(0.050, 0.120, 1.40),
];
/// How strong the sun is on a level. The usual one of `lamps.rs` has 3.2.
const SUNSHINE: f32 = 8.0;
/// How much brighter the light from all around is for a level than what the sky would give. In real life, light goes
/// back and forth between things until it is everywhere. This stands for that, and so does the next one.
const AROUND: f32 = 1.5;
/// The share of the sunlight that the ground and the water throw back up.
const BOUNCE: Vec3 = Vec3::new(0.42, 0.38, 0.32);

/// How far a halo reaches, in radians. This much is a third of everything around us.
const GLOW_REACH: f32 = 1.23;
/// The halo of the sun is sky blue, and white near it. It reaches farther. `heavens.wesl` has the same reach.
const SUN_BLUE: Vec3 = Vec3::new(0.08, 0.50, 1.35);
const SUN_WHITE: Vec3 = Vec3::new(1.10, 1.00, 0.85);
const SUN_REACH: f32 = 1.95;
/// What both turn into when the sun goes down, and come from when it rises.
const SUN_RED: Vec3 = Vec3::new(1.30, 0.17, 0.07);
const SUN_ORANGE: Vec3 = Vec3::new(1.60, 0.62, 0.20);
/// The height of the sun where they begin to, in radians: 15 degrees. They are all red once it is below the horizon.
const REDDENS: f32 = 0.262;
/// How rich the colours of the sky are. 1 leaves them as they are.
const RICH: f32 = 1.22;
/// What is left without any halo: straight up and at the horizon.
const EMPTY: Vec3 = Vec3::new(0.007, 0.006, 0.024);
const EMPTY_LOW: Vec3 = Vec3::new(0.030, 0.014, 0.060);

/// The circle of the sun around us: where it rises, where it is at its highest, and what is at right angles to both.
/// The others are near it, and everything goes the same way: up on one side and down on the other, as our own planet
/// turns. They are usually a bit slower than the sun, as our Moon is. That is what makes them wax and wane.
struct SunPath {
    rise: Vec3,
    top: Vec3,
    out: Vec3,
}

impl SunPath {
    fn new(sky: &SkySettings) -> Self {
        let (around, high) = (sky.sun.sunrise.to_radians(), sky.sun.noon.to_radians());
        // The camera of most scenes looks along -Z at first, so the sun usually comes up on the right and climbs to
        // the left, across the view.
        let rise = Vec3::new(around.sin(), 0.0, -around.cos());
        let level = Vec3::new(-around.cos(), 0.0, -around.sin());
        let top = level * high.cos() + Vec3::Y * high.sin();
        Self {
            rise,
            top,
            out: rise.cross(top),
        }
    }

    /// The direction this far along, in radians after sunrise.
    fn at(&self, turn: f32) -> Vec3 {
        self.rise * turn.cos() + self.top * turn.sin()
    }

    /// The direction of the sun.
    fn sun(&self, seconds: f32) -> Vec3 {
        // In whole rounds, or the numbers would get too big to be exact.
        self.at(MIDNIGHT + TAU * (seconds / DAY).fract())
    }

    /// The direction of another body, which goes around at a speed of its own. `lead` is how far ahead of its usual
    /// place it is, in rounds, and `minutes` how long a day takes on the screen.
    fn place(&self, body: &Body, seconds: f32, lead: f32, minutes: f32) -> Vec3 {
        let rounds = lead + seconds / DAY * minutes / body.period;
        let turn = MIDNIGHT + body.phase.to_radians() + TAU * rounds.fract();
        // Up and down through the sun's orbit twice per round.
        let aside = (turn - body.offset.to_radians()).sin() * body.tilt.to_radians().tan();
        (self.at(turn) + self.out * aside).normalize()
    }
}

/// How big a ball is that looks this wide from so far away, in degrees.
fn radius(size: f32, distance: f32) -> f32 {
    (size * 0.5).to_radians().sin() * distance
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
    /// The colours of that halo: far from the sun, and near it.
    pub sun_far: Vec4,
    pub sun_near: Vec4,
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
    /// The radius of our own planet, the seconds that passed, how much sunlight gets to a level, and the number of
    /// `ripples`.
    pub more: Vec4,
    /// How far the wind has carried the painted clouds around us, in radians, then the type of clouds, 0 for those, and
    /// how far the soft ones have come, in metres along X and Z.
    pub clouds: Vec4,
    /// How many there can be, how many times as big as usual they are, and the lowest and the highest in radians.
    pub painted_clouds: Vec4,
    /// Their lowest and highest point in metres, how many times as big as usual they are, and how many there are: none
    /// at 0, and a good part of the sky at 1.
    pub soft_clouds: Vec4,
    /// Where something fell into the sea a moment ago: X and Z, the seconds since then, and how wide it was from its
    /// middle on. `more` says how many there are.
    pub ripples: [Vec4; RIPPLES],
    /// What `clouds` was when each part of the soft ones was drawn. `sky_map.rs` writes it.
    pub drawn: [Vec4; CLOUD_BANDS],
}

/// A light that comes from one direction.
#[derive(Clone, Copy, Debug)]
pub struct Beam {
    pub towards: Vec3,
    pub color: Vec3,
    pub strength: f32,
}

/// Goes from 0 to 1 while `x` goes from one number to another.
pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Heavens {
    /// What is up there `seconds` after 00:00 on the first day. The planet and the moons are this much ahead of their
    /// usual places, in rounds.
    pub fn at(seconds: f32, leads: [f32; 3], sky: &SkySettings) -> Self {
        let path = SunPath::new(sky);
        let sun = path.sun(seconds).normalize();
        let bodies = [&sky.planet, &sky.red_moon, &sky.blue_moon];
        let [planet, moon_a, moon_b] = std::array::from_fn(|n| {
            let (body, far) = (bodies[n], DISTANCES[n]);
            (path.place(body, seconds, leads[n], sky.day) * far).extend(radius(body.size, far))
        });
        // Tilted so that the rings are seen from the side only while the planet is down.
        let ring = (path.out * 0.9 + path.top * 0.42 + path.rise * 0.22).normalize();
        let ring = ring.extend(planet.w * sky.rings);
        let mut all = Self {
            sun: sun.extend(sky.sun.size.to_radians() * 0.5),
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
        let red = 1.0 - smooth(HORIZON, REDDENS, height);
        all.sun_far = SUN_BLUE.lerp(SUN_RED, red).extend(0.0);
        all.sun_near = SUN_WHITE.lerp(SUN_ORANGE, red).extend(0.0);
        for (n, body) in [planet, moon_a, moon_b].into_iter().enumerate() {
            // They glow by themselves too, so that there is some of it left when they are new or in our shadow.
            let strength = (0.25 + 0.75 * all.phase(body)) * (1.0 - 0.7 * all.in_our_shadow(body));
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
        let [x, z] = high_wind(seconds);
        all.clouds = Vec4::new(wind(seconds), sky.cloud_type, x, z);
        let (painted, soft) = (&sky.painted, &sky.soft);
        // The player may have them the wrong way around.
        let [low, high] = [
            painted.lowest.min(painted.highest),
            painted.highest.max(painted.lowest),
        ];
        let [low, high] = [low, high].map(f32::to_radians);
        all.painted_clouds = Vec4::new(painted.many, painted.size, low, high);
        all.soft_clouds = Vec4::new(
            soft.lowest,
            soft.highest.max(soft.lowest + 100.0),
            soft.size,
            cloudiness(seconds) + (soft.cover / 50.0 - 1.0) * 1.2,
        );
        all.soft = all.gather(ocean, color * day * seen);
        all
    }

    /// Some time by day, in seconds: `share` is 0 in the morning and 1 in the evening.
    pub fn daytime(share: f32) -> f32 {
        (0.20_f32.lerp(2.75, share) - MIDNIGHT) / TAU * DAY
    }

    /// The light of the sky in one direction, without the things in it. The same as `air` in `heavens.wesl`.
    pub fn air(&self, dir: Vec3) -> Vec3 {
        let up = smooth(0.0, 0.7, dir.y + 0.12);
        let mut light = self.empty_low.lerp(self.empty, up).truncate();
        let near = 1.0 - dir.angle_between(self.sun.truncate()) / SUN_REACH;
        if near > 0.0 {
            let colors = self.sun_far * near * near + self.sun_near * near.powi(8);
            light += colors.truncate() * self.sun_glow.x;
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

    /// Adds up the light from everywhere for `soft`, with water of this colour below and this sunlight on everything.
    fn gather(&self, water: Vec3, sunlight: Vec3) -> [Vec4; 4] {
        const POINTS: usize = 128;
        // As much as falls on something level. The materials measure light as shares of the usual sun.
        let bounced = sunlight * (0.10 + 0.9 * self.sun.y.max(0.0)) * SUNSHINE / 3.2 * BOUNCE;
        let mut sums = [Vec3::ZERO; 4];
        for n in 0..POINTS {
            // Evenly spread over a ball.
            let y = 1.0 - (2.0 * n as f32 + 1.0) / POINTS as f32;
            let turn = n as f32 * 2.399_963;
            let level = (1.0 - y * y).sqrt();
            let dir = Vec3::new(level * turn.cos(), y, level * turn.sin());
            let light = if y > HORIZON {
                // Some of it comes from walls and haze.
                self.air(dir) * AROUND + bounced * 0.18
            } else {
                water + bounced + self.air(dir * Vec3::new(1.0, -1.0, 1.0)) * 0.12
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
        const POINTS: usize = 1024;
        let sun = self.sun.truncate();
        let (across, up) = sun.any_orthonormal_pair();
        let clear = |n: usize| {
            let out = ((n as f32 + 0.5) / POINTS as f32).sqrt() * self.sun.w;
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
            strength: SUNSHINE * self.more.z * (0.03 + 0.97 * self.sunlight.w),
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

    /// The light from all around, for materials that only know one colour of it. `piece.wesl` takes as much more of it.
    pub fn around(&self) -> Vec3 {
        (self.soft[0] + self.soft[2] * 0.3)
            .truncate()
            .max(Vec3::ZERO)
            * 1.6
    }
}

/// How much of the sunlight gets to a level while the sun is this high, in radians.
fn height_of_day(height: f32) -> f32 {
    smooth(HORIZON - 0.03, 0.12, height)
}

/// How far the painted clouds have come around us, in radians. The wind changes its strength and its direction all the time,
/// but this only depends on the clock, so that skipping ahead works.
fn wind(seconds: f32) -> f32 {
    let t = seconds;
    0.0011 * t + 0.16 * (t / 97.0).sin() + 0.07 * (t / 41.0 + 1.0).sin()
}

/// How far the soft clouds have come, in metres along X and Z. This only depends on the clock too.
fn high_wind(seconds: f32) -> [f32; 2] {
    let t = seconds;
    [
        6.0 * t + 900.0 * (t / 173.0).sin() + 420.0 * (t / 71.0 + 1.0).sin(),
        2.0 * t + 1100.0 * (t / 229.0 + 2.0).sin() + 380.0 * (t / 59.0).sin(),
    ]
}

/// How many soft clouds there are, from none to 1.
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

    /// With the usual settings, from the first morning on, at 7:13.
    fn at(seconds: f32) -> Heavens {
        Heavens::at(seconds + 0.301 * DAY, [0.0; 3], &SkySettings::default())
    }

    /// Every second of two hours.
    fn hours() -> impl Iterator<Item = Heavens> {
        (0..7200).map(|second| at(second as f32))
    }

    #[test]
    fn everything_rises_on_one_side_and_sets_on_the_other() {
        let sky = SkySettings::default();
        let path = SunPath::new(&sky);
        let rise = path.rise;
        for body in [
            None,
            Some(&sky.planet),
            Some(&sky.red_moon),
            Some(&sky.blue_moon),
        ] {
            let place = |t: f32| match body {
                Some(body) => path.place(body, t, 0.0, sky.day),
                None => path.sun(t),
            };
            let places: Vec<_> = (0..7200).map(|t| place(t as f32)).collect();
            for pair in places.windows(2) {
                assert!((pair[0].length() - 1.0).abs() < 1e-4);
                if pair[0].y < 0.0 && pair[1].y >= 0.0 {
                    assert!(pair[1].dot(rise) > 0.8);
                }
                if pair[0].y >= 0.0 && pair[1].y < 0.0 {
                    assert!(pair[1].dot(rise) < -0.8);
                }
            }
            let high = places.iter().map(|place| place.y);
            assert!(high.fold(0.0, f32::max) > 0.6);
        }
    }

    #[test]
    fn they_are_all_in_phases_of_their_own() {
        let phases = |now: &Heavens| [now.planet, now.moon_a, now.moon_b].map(|b| now.phase(b));
        let [planet, moon_a, moon_b] = phases(&at(0.0));
        assert!((0.5..0.75).contains(&planet), "{planet}");
        assert!((0.05..0.2).contains(&moon_a), "{moon_a}");
        assert!(moon_b > 0.9, "{moon_b}");
        for n in 0..3 {
            let all: Vec<f32> = hours().map(|now| phases(&now)[n]).collect();
            assert!(all.iter().any(|&phase| phase > 0.98) && all.iter().any(|&phase| phase < 0.02));
        }
    }

    #[test]
    fn there_are_eclipses_of_the_sun_and_of_the_others() {
        // None of them is big enough to hide all of the sun.
        let covered = hours()
            .filter(|now| now.sun.y > 0.0 && now.sunlight.w < 0.8)
            .count();
        assert!((10..1200).contains(&covered), "{covered} seconds");
        for n in 0..3 {
            let most = hours().map(|now| {
                let bodies = [now.planet, now.moon_a, now.moon_b];
                now.in_our_shadow(bodies[n])
            });
            assert!(most.fold(0.0, f32::max) > 0.15, "{n}");
        }
        // They cover each other too.
        let crossed = |now: Heavens| {
            is_covered(now.moon_a.truncate().normalize(), now.planet)
                || is_covered(now.moon_b.truncate().normalize(), now.planet)
                || is_covered(now.moon_b.truncate().normalize(), now.moon_a)
        };
        assert!(hours().any(crossed));
    }

    #[test]
    fn the_first_eclipse_is_on_the_first_day() {
        assert!(at(0.0).sunlight.w > 0.99);
        let first = (0..420).map(|second| at(second as f32));
        let most = first
            .filter(|now| now.sun.y > 0.1)
            .map(|now| (now.sunlight.w * 1e3) as i32);
        assert!(most.min().is_some_and(|least| least < 800));
    }

    #[test]
    fn daytime_is_by_day() {
        for n in 0..1000 {
            let now = Heavens::at(
                Heavens::daytime(n as f32 / 999.0),
                [0.0; 3],
                &SkySettings::default(),
            );
            assert!(now.sun.y > 0.1, "{n}");
        }
    }

    #[test]
    fn the_wind_is_gentle() {
        for second in 0..7200 {
            let [a, b] = [second, second + 1].map(|t| wind(t as f32));
            assert!((a - b).abs() < 0.006);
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
        let beams: Vec<_> = (0..72_000).map(|n| at(n as f32 * 0.1).beam()).collect();
        for pair in beams.windows(2) {
            let step = pair[0].towards * pair[0].strength - pair[1].towards * pair[1].strength;
            // The sun coming out of an eclipse is the fastest change, 2% in a tenth of a second.
            assert!(step.length() < 0.12, "{pair:?}");
        }
    }

    #[test]
    fn each_body_goes_by_its_own_settings() {
        let mut sky = SkySettings::default();
        sky.red_moon.phase = 180.0;
        sky.red_moon.tilt = 0.0;
        sky.red_moon.size = 20.0;
        let (usual, now) = (
            Heavens::at(0.0, [0.0; 3], &SkySettings::default()),
            Heavens::at(0.0, [0.0; 3], &sky),
        );
        assert!(now.phase(now.moon_a) > 0.999);
        assert!((now.moon_a.w / usual.moon_a.w - 4.15).abs() < 0.05);
        assert_eq!((now.planet, now.moon_b), (usual.planet, usual.moon_b));
        // At half the speed of the sun, it is new after a day and full after two.
        sky.red_moon.period = sky.day * 2.0;
        let phase = |days: f32| {
            let now = Heavens::at(days * DAY, [0.0; 3], &sky);
            now.phase(now.moon_a)
        };
        assert!(phase(1.0) < 0.001 && phase(2.0) > 0.999);
        sky.sun.noon = 90.0;
        let high = (0..420).map(|t| Heavens::at(t as f32, [0.0; 3], &sky).sun.y);
        assert!(high.fold(0.0, f32::max) > 0.999);
    }

    #[test]
    fn the_clock_has_24_hours() {
        let height = |hour: f32| {
            Heavens::at(hour / 24.0 * DAY, [0.0; 3], &SkySettings::default())
                .sun
                .y
        };
        assert!(height(6.0).abs() < 1e-3 && height(18.0).abs() < 1e-3);
        for hour in 0..24 {
            assert!(height(12.0) >= height(hour as f32) && height(0.0) <= height(hour as f32));
        }
    }

    #[test]
    fn the_sky_reddens_as_the_sun_goes_down() {
        // The height of the sun in degrees, and how red its halo is compared to how blue, at every minute.
        let sky = SkySettings::default();
        let minutes = (0..1440).map(|n| {
            let now = Heavens::at(n as f32 / 1440.0 * DAY, [0.0; 3], &sky);
            (now.sun.y.asin().to_degrees(), now.sun_far.x - now.sun_far.z)
        });
        for (height, red) in minutes {
            assert!(height < 15.1 || red < -1.2, "{height}: {red}");
            assert!(height > -12.1 || red > 1.2, "{height}: {red}");
        }
    }
}
