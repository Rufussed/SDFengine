//! What can be changed about the sky while the game runs: how time passes up there, the orbit of each body, and the
//! clouds. The lists at the end are what the panel shows, see `settings.rs`. `heavens.rs` works with the numbers.

use crate::settings::{METRES, Setting, setting};

/// The numbers of the sky. All angles are in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkySettings {
    /// How many minutes the 24 hours of a day take.
    pub day: f32,
    /// How many times as fast as that everything up there moves, and how many times as fast again at night.
    pub speed: f32,
    pub night_speed: f32,
    /// How many hours it is ahead.
    pub ahead: f32,
    /// 0 if each scene starts at some time by day with any phases, and 1 if always at `start_time` of the first day.
    pub start: f32,
    /// In hours after 00:00.
    pub start_time: f32,
    pub sun: Sun,
    /// The ringed planet, the red moon and the blue one.
    pub planet: Body,
    pub red_moon: Body,
    pub blue_moon: Body,
    /// The outer radius of the rings, as a multiple of the planet's.
    pub rings: f32,
    /// 0 for the painted clouds and 1 for the soft ones.
    pub cloud_type: f32,
    pub painted: PaintedClouds,
    pub soft: SoftClouds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Its diameter as it is seen from here.
    pub size: f32,
    /// How high it is at noon.
    pub noon: f32,
    /// Where it rises, clockwise from -Z, which is where most scenes look at first.
    pub sunrise: f32,
}

/// The planet or a moon, on a circle around us near that of the sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// Its diameter as it is seen from here.
    pub size: f32,
    /// How many minutes it takes once around us. The sun needs `SkySettings::day` for that, and overtakes the slower
    /// ones, which makes their phases.
    pub period: f32,
    /// How far its orbit is tilted against that of the sun.
    pub tilt: f32,
    /// Where on its way the two orbits cross, from sunrise on.
    pub offset: f32,
    /// How far it is ahead of the sun at 00:00 on the first day. At 0 it is new, and at 180 it is full.
    pub phase: f32,
}

/// The clouds of `clouds.wesl`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintedClouds {
    /// How many times as big as usual they are.
    pub size: f32,
    /// How many there can be all around us. About half of them are there at any time.
    pub many: f32,
    /// How high above level their feet are, at least and at most.
    pub lowest: f32,
    pub highest: f32,
}

/// The clouds of `soft_clouds.wesl`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftClouds {
    /// How many times as big as usual they are.
    pub size: f32,
    /// How much of the sky they cover, from 0 to 100.
    pub cover: f32,
    /// The heights above the ocean between which they are, in metres.
    pub lowest: f32,
    pub highest: f32,
}

impl Default for SkySettings {
    fn default() -> Self {
        // On the first morning, the planet is a bit more than half full, the red moon is a crescent, and the blue one
        // nearly full.
        let body = |size, period, tilt, offset, phase| Body {
            size,
            period,
            tilt,
            offset,
            phase,
        };
        Self {
            day: 7.0,
            speed: 1.0,
            night_speed: 1.0,
            ahead: 0.0,
            start: 0.0,
            start_time: 9.0,
            sun: Sun {
                size: 9.2,
                noon: 46.0,
                sunrise: 38.0,
            },
            planet: body(7.7, 8.3, 5.2, 132.0, 123.0),
            red_moon: body(4.8, 9.7, 5.7, 158.0, 69.0),
            blue_moon: body(2.6, 12.4, 8.0, 63.0, -155.0),
            rings: 2.3,
            cloud_type: 0.0,
            painted: PaintedClouds {
                size: 1.0,
                many: 7.0,
                lowest: 0.0,
                highest: 5.0,
            },
            soft: SoftClouds {
                size: 1.0,
                cover: 50.0,
                lowest: 780.0,
                highest: 1330.0,
            },
        }
    }
}

const DEGREES: &str = "°";

/// The clock of the sky.
pub const SKY: &[Setting] = &[
    setting(
        "sky_start",
        "A scene starts",
        "",
        (0.0, 1.0, 1.0),
        |s| s.sky.start,
        |s, to| s.sky.start = to,
    )
    .choice(&["at random", "at a given time"]),
    setting(
        "sky_start_time",
        "Start time",
        "h",
        (0.0, 24.0, 0.25),
        |s| s.sky.start_time,
        |s, to| s.sky.start_time = to,
    )
    .note("The given time. 0 is midnight, 12 is noon, and 9.5 is 9:30. Sunrise is at 6"),
    setting(
        "sky_day",
        "24 hours =",
        "min",
        (0.5, 60.0, 0.5),
        |s| s.sky.day,
        |s, to| s.sky.day = to,
    )
    .wide()
    .note("The period of the sun"),
    setting(
        "sky_speed",
        "Multiplier",
        "x",
        (0.0, 60.0, 0.1),
        |s| s.sky.speed,
        |s, to| s.sky.speed = to,
    )
    .wide()
    .note("How many times as fast as that it goes. At 0, everything stands still"),
    setting(
        "sky_night_speed",
        "Multiplier at night",
        "x",
        (0.5, 20.0, 0.5),
        |s| s.sky.night_speed,
        |s, to| s.sky.night_speed = to,
    )
    .wide()
    .note("On top of that, to get nights over with sooner"),
    setting(
        "sky_ahead_hours",
        "Skip ahead",
        "h",
        (-240.0, 240.0, 0.5),
        |s| s.sky.ahead,
        |s, to| s.sky.ahead = to,
    ),
];

pub const SUN: &[Setting] = &[
    setting(
        "sun_size",
        "Size",
        DEGREES,
        (1.0, 30.0, 0.1),
        |s| s.sky.sun.size,
        |s, to| s.sky.sun.size = to,
    ),
    setting(
        "sun_noon",
        "Orbit angle",
        DEGREES,
        (5.0, 90.0, 1.0),
        |s| s.sky.sun.noon,
        |s, to| s.sky.sun.noon = to,
    )
    .note("Its height at noon. The other orbits tilt with it"),
    setting(
        "sun_rise",
        "Orbit offset",
        DEGREES,
        (-180.0, 180.0, 1.0),
        |s| s.sky.sun.sunrise,
        |s, to| s.sky.sun.sunrise = to,
    )
    .note("The direction of the sunrise. 0 is straight ahead at the start of most scenes"),
];

/// The settings of a [`Body`]: where it is in [`SkySettings`], what the names of its settings begin with, and any
/// others that only it has.
macro_rules! body {
    ($body:ident, $size:literal, $period:literal, $tilt:literal, $offset:literal, $phase:literal $(, $more:expr)*) => {
        &[
            setting(
                $size,
                "Size",
                DEGREES,
                (0.5, 30.0, 0.1),
                |s| s.sky.$body.size,
                |s, to| s.sky.$body.size = to,
            ),
            $($more,)*
            setting(
                $period,
                "Period",
                "min",
                (1.0, 120.0, 0.1),
                |s| s.sky.$body.period,
                |s, to| s.sky.$body.period = to,
            )
            .wide()
            .note("Once around the sky. The more it differs from the sun's, the faster the phases change"),
            setting(
                $tilt,
                "Orbit angle",
                DEGREES,
                (0.0, 60.0, 0.1),
                |s| s.sky.$body.tilt,
                |s, to| s.sky.$body.tilt = to,
            )
            .note("Against the orbit of the sun. Near 0 there are more eclipses"),
            setting(
                $offset,
                "Orbit offset",
                DEGREES,
                (-180.0, 180.0, 1.0),
                |s| s.sky.$body.offset,
                |s, to| s.sky.$body.offset = to,
            )
            .note("Where it crosses the orbit of the sun"),
            setting(
                $phase,
                "Phase",
                DEGREES,
                (-180.0, 180.0, 1.0),
                |s| s.sky.$body.phase,
                |s, to| s.sky.$body.phase = to,
            )
            .note("At 00:00 on the first day. At 0 it is new, and at 180 full"),
        ]
    };
}

pub const PLANET: &[Setting] = body!(
    planet,
    "planet_size",
    "planet_minutes",
    "planet_tilt",
    "planet_offset",
    "planet_phase",
    setting(
        "planet_rings",
        "Size of the rings",
        "x",
        (1.9, 3.0, 0.1),
        |s| s.sky.rings,
        |s, to| s.sky.rings = to,
    )
);
pub const RED_MOON: &[Setting] = body!(
    red_moon,
    "red_moon_size",
    "red_moon_minutes",
    "red_moon_tilt",
    "red_moon_offset",
    "red_moon_phase"
);
pub const BLUE_MOON: &[Setting] = body!(
    blue_moon,
    "blue_moon_size",
    "blue_moon_minutes",
    "blue_moon_tilt",
    "blue_moon_offset",
    "blue_moon_phase"
);

pub const CLOUDS: &[Setting] = &[setting(
    "cloud_type",
    "Type",
    "",
    (0.0, 1.0, 1.0),
    |s| s.sky.cloud_type,
    |s, to| s.sky.cloud_type = to,
)
.choice(&["painted", "soft"])
.note("Each type has settings of its own below")];

pub const PAINTED_CLOUDS: &[Setting] = &[
    setting(
        "painted_size",
        "Size",
        "x",
        (0.2, 4.0, 0.1),
        |s| s.sky.painted.size,
        |s, to| s.sky.painted.size = to,
    ),
    setting(
        "painted_many",
        "How many",
        "",
        (0.0, 40.0, 1.0),
        |s| s.sky.painted.many,
        |s, to| s.sky.painted.many = to,
    )
    .note("All around. About half of them are there at any time. Many are slower to draw"),
    setting(
        "painted_lowest",
        "Lowest",
        DEGREES,
        (-5.0, 80.0, 1.0),
        |s| s.sky.painted.lowest,
        |s, to| s.sky.painted.lowest = to,
    )
    .note("Above level. The horizon is at about -12"),
    setting(
        "painted_highest",
        "Highest",
        DEGREES,
        (-5.0, 80.0, 1.0),
        |s| s.sky.painted.highest,
        |s, to| s.sky.painted.highest = to,
    ),
];

pub const SOFT_CLOUDS: &[Setting] = &[
    setting(
        "soft_size",
        "Size",
        "x",
        (0.3, 4.0, 0.1),
        |s| s.sky.soft.size,
        |s, to| s.sky.soft.size = to,
    ),
    setting(
        "soft_cover",
        "How many",
        "%",
        (0.0, 100.0, 1.0),
        |s| s.sky.soft.cover,
        |s, to| s.sky.soft.cover = to,
    ),
    setting(
        "soft_lowest",
        "Lowest",
        METRES,
        (400.0, 3000.0, 10.0),
        |s| s.sky.soft.lowest,
        |s, to| s.sky.soft.lowest = to,
    )
    .note("Above the ocean"),
    setting(
        "soft_highest",
        "Highest",
        METRES,
        (500.0, 4000.0, 10.0),
        |s| s.sky.soft.highest,
        |s, to| s.sky.soft.highest = to,
    )
    .note("At least 100 m above the lowest"),
];
