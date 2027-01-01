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
const HIGHEST: f32 = 0.80;
/// How far away the sun is, and how big it looks: its radius as an angle, in radians.
const SUN_DISTANCE: f32 = 3000.0;
pub const SUN_RADIUS: f32 = 0.080;
/// Our own planet, as big as its shadow is on the others: between the ringed planet and the moons.
const HOME_RADIUS: f32 = 4.0;
/// How far below level the horizon of the ocean is, seen from a level, in radians. The sun still shines up there when
/// it is down for somebody on the water.
const HORIZON: f32 = -0.21;

/// How long a day takes with a speed of 1, in seconds.
pub const DAY: f32 = 420.0;

/// A circle around us. All of them are near that of the sun, and everything goes the same way: up on one side and down
/// on the other, as our own planet turns. The others fall behind the sun a little each day, as our Moon does. That is
/// what makes them wax and wane.
struct Orbit {
    /// How many days it takes until the sun has overtaken it once, so from full to full.
    month: f32,
    /// How far it is ahead of the sun at the start, in radians.
    ahead: f32,
    /// How far it is tilted against the sun's orbit, in radians, and where it crosses that.
    tilt: f32,
    node: f32,
    distance: f32,
}

/// Where the sun is at the start, in radians after sunrise.
const MORNING: f32 = 0.32;
const SUN: Orbit = Orbit {
    month: f32::INFINITY,
    ahead: 0.0,
    tilt: 0.0,
    node: 0.0,
    distance: SUN_DISTANCE,
};
// At the start, the planet is a bit more than half full, the first moon is a crescent, and the other one nearly full.
const PLANET: Orbit = Orbit {
    month: 6.5,
    ahead: 1.85,
    tilt: 0.09,
    node: 2.3,
    distance: 100.0,
};
const MOON_A: Orbit = Orbit {
    month: 3.6,
    ahead: 0.68,
    tilt: 0.10,
    node: 2.75,
    distance: 60.0,
};
const MOON_B: Orbit = Orbit {
    month: 2.3,
    ahead: 2.75,
    tilt: 0.14,
    node: 1.1,
    distance: 40.0,
};
const PLANET_RADIUS: f32 = 6.75;
const RING_RADIUS: f32 = 15.5;
const MOON_A_RADIUS: f32 = 2.5;
const MOON_B_RADIUS: f32 = 0.9;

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
/// The halo of the sun is sky blue, and white near it. It reaches farther. `heavens.wesl` has the same numbers.
const SUN_BLUE: Vec3 = Vec3::new(0.08, 0.50, 1.35);
const SUN_WHITE: Vec3 = Vec3::new(1.10, 1.00, 0.85);
const SUN_REACH: f32 = 1.95;
/// How rich the colours of the sky are. 1 leaves them as they are.
const RICH: f32 = 1.22;
/// What is left without any halo: straight up and at the horizon.
const EMPTY: Vec3 = Vec3::new(0.007, 0.006, 0.024);
const EMPTY_LOW: Vec3 = Vec3::new(0.030, 0.014, 0.060);

/// Where the sun rises and where it is at its highest, and what is at right angles to both.
fn sun_path() -> [Vec3; 3] {
    let rise = Vec3::new(RISE_AROUND.sin(), 0.0, -RISE_AROUND.cos());
    let level = Vec3::new(-RISE_AROUND.cos(), 0.0, -RISE_AROUND.sin());
    let top = level * HIGHEST.cos() + Vec3::Y * HIGHEST.sin();
    [rise, top, rise.cross(top)]
}

impl Orbit {
    fn place(&self, seconds: f32) -> Vec3 {
        // In whole days, or the numbers would get too big to be exact.
        let days = seconds / DAY;
        let turn = MORNING + self.ahead + TAU * (days.fract() - (days / self.month).fract());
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
    /// How far the wind has carried the clouds around us, in radians.
    pub clouds: Vec4,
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
        all.clouds = Vec4::new(wind(seconds), 0.0, 0.0, 0.0);
        all.soft = all.gather(ocean, color * day * seen);
        all
    }

    /// Some time by day, in seconds: `share` is 0 in the morning and 1 in the evening, and the moons look different
    /// each `day`.
    pub fn daytime(day: u32, share: f32) -> f32 {
        let turn = 0.20_f32.lerp(2.75, share);
        (day as f32 + (turn - MORNING) / TAU) * DAY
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

/// How far the clouds have come around us, in radians. The wind changes its strength and its direction all the time,
/// but this only depends on the clock, so that skipping ahead works.
fn wind(seconds: f32) -> f32 {
    let t = seconds;
    0.0011 * t + 0.16 * (t / 97.0).sin() + 0.07 * (t / 41.0 + 1.0).sin()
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
    fn everything_rises_on_one_side_and_sets_on_the_other() {
        let [rise, ..] = sun_path();
        for orbit in [SUN, PLANET, MOON_A, MOON_B] {
            let places: Vec<_> = (0..7200).map(|t| orbit.place(t as f32)).collect();
            for pair in places.windows(2) {
                assert!((pair[0].length() / orbit.distance - 1.0).abs() < 1e-4);
                if pair[0].y < 0.0 && pair[1].y >= 0.0 {
                    assert!(pair[1].normalize().dot(rise) > 0.8);
                }
                if pair[0].y >= 0.0 && pair[1].y < 0.0 {
                    assert!(pair[1].normalize().dot(rise) < -0.8);
                }
            }
            let high = places.iter().map(|place| place.y / orbit.distance);
            assert!(high.fold(0.0, f32::max) > 0.6);
        }
    }

    #[test]
    fn they_are_all_in_phases_of_their_own() {
        let phases = |now: &Heavens| [now.planet, now.moon_a, now.moon_b].map(|b| now.phase(b));
        let [planet, moon_a, moon_b] = phases(&Heavens::at(0.0));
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
        assert!(Heavens::at(0.0).sunlight.w > 0.99);
        let first = (0..420).map(|second| Heavens::at(second as f32));
        let most = first
            .filter(|now| now.sun.y > 0.1)
            .map(|now| (now.sunlight.w * 1e3) as i32);
        assert!(most.min().is_some_and(|least| least < 800));
    }

    #[test]
    fn daytime_is_by_day() {
        for n in 0..1000 {
            let now = Heavens::at(Heavens::daytime(n % 20, n as f32 / 999.0));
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
        let beams: Vec<_> = (0..72_000)
            .map(|n| Heavens::at(n as f32 * 0.1).beam())
            .collect();
        for pair in beams.windows(2) {
            let step = pair[0].towards * pair[0].strength - pair[1].towards * pair[1].strength;
            assert!(step.length() < 0.12, "{pair:?}");
        }
    }
}
