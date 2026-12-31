//! How somebody walks: step by step. One foot is lifted high, swings ahead and comes down until it meets the
//! ground, and then the body rises or sinks to that height. Nothing else holds the body up, so stairs, rubble and
//! holes in the floor need no rules of their own.
//!
//! What keeps the body out of walls is a capsule from above the knees to the top of the head. It never touches what
//! a foot can step on. Before a foot comes down, this looks along its way for a place where it can stand. If
//! that is closer than a whole step, as on stairs, the step gets shorter, and the body waits for its feet.
//!
//! The player and the ragdolls that run away share this. All lengths, speeds and accelerations here are for
//! somebody who is 2 m tall, and grow with them. Whoever's `yaw` is 0 faces +z.

use super::Pose;
use crate::boot::{self, Boot};
use glam::{Quat, Vec3};
use rapier3d::{control::*, parry::query::ShapeCastOptions, prelude::*};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// The capsule: the ends of its straight part above the ground, and its radius, in metres.
const LOW: f32 = 0.95;
const HIGH: f32 = 1.65;
const RADIUS: f32 = 0.35;
/// The space that is left between the capsule and everything else, in metres.
const GAP: f32 = 0.03;
/// The highest and the deepest step that is possible at all, in metres.
pub const HIGHEST_STEP: f32 = 0.55;
/// The highest that is taken gladly: this for somebody who walks slowly, and so much more for each metre a
/// second, up to the last one. That is one stair at a time, or two in a hurry.
const EASY_STEP: [f32; 3] = [0.2, 0.05, 0.42];
/// How far a foot is lifted above everything on its way, and never higher than this above the ground that
/// they stand on, in metres.
const LIFT: f32 = 0.3;
const HIGHEST_LIFT: f32 = 0.68;
/// The hips are this high and this far to each side, in metres. The feet come down a little closer together.
const HIP: [f32; 2] = [0.12, 1.02];
const TRACK: f32 = 0.09;
/// From the hip to the knee and from there to the ankle, and how high that is above the sole, in metres.
const THIGH: f32 = 0.5;
const SHIN: f32 = 0.42;
pub const ANKLE: f32 = boot::ANKLE.y;
/// How far the toes are ahead of the ankle, in metres.
const TOES: f32 = 0.18;
/// How much of its length a leg can use, so that a knee is never quite straight.
const STRETCH: f32 = 0.995;
/// The body moves this far over a foot that stands, at most, in metres.
const TRAVEL: f32 = 0.84;
/// A foot that stands is lifted when the body is this far from it, in metres.
const TOO_FAR: f32 = 0.56;
/// The length of a step is this times the root of the speed: 1.6 m at 7 m/s.
const STEP: f32 = 0.6;
/// How quickly one step can follow another, in seconds: when standing still, and so much less for each metre a
/// second, down to the last one.
const QUICKEST: [f32; 3] = [0.23, 0.0057, 0.15];
/// How long a foot takes that is just put back under the body, in seconds, and from how far away it is, in metres.
const SETTLES_IN: f32 = 0.28;
const SETTLES_FROM: f32 = 0.12;
/// The ground is looked at with a ball of this radius, about so far apart, in metres.
const TOE: f32 = 0.05;
const LOOKS_EVERY: f32 = 0.15;
/// The body goes at least this fast however short its steps are, in metres a second, and changes its speed this
/// quickly for its feet, in metres per second squared.
const CREEP: f32 = 0.8;
const WAITS: f32 = 160.0;
/// How quickly the body goes to the height of its feet, without a jolt at either end: it is most of the way there after
/// four times one over this, in seconds.
const RISES: f32 = 20.0;
/// The body is never this much lower than the ground right below it, wherever the feet are, in metres.
const BEHIND: f32 = 0.2;
/// Only something as level as this can be stood on, as the height of its normal.
const LEVEL: f32 = 0.5;
const FALLS: f32 = 9.81;
const FASTEST_FALL: f32 = 50.0;

/// A foot, for drawing it and for the marks that it leaves.
#[derive(Clone, Copy, Debug, Default)]
pub struct Footing {
    /// The joints of its leg.
    pub hip: Vec3,
    pub knee: Vec3,
    pub ankle: Vec3,
    /// How the foot is turned, from flat on the ground with its toes towards +z.
    pub turn: Quat,
    /// Whether it stands on something, and whether it came down in this step of time.
    pub stands: bool,
    pub landed: bool,
}

impl Footing {
    /// The boot of the player, who is as big as usual.
    pub fn boot(&self) -> Boot {
        Boot {
            ankle: self.ankle,
            turn: self.turn,
            size: 1.0,
        }
    }

    /// Between this and what it is later.
    pub fn towards(&self, to: &Self, share: f32) -> Self {
        Self {
            hip: self.hip.lerp(to.hip, share),
            knee: self.knee.lerp(to.knee, share),
            ankle: self.ankle.lerp(to.ankle, share),
            turn: self.turn.slerp(to.turn, share),
            ..*to
        }
    }
}

/// What there is below a place.
#[derive(Clone, Copy, PartialEq)]
enum Below {
    Ground(f32),
    /// Too steep to stand there, but not in the way.
    Steep,
    /// Something higher than anybody can step.
    Wall,
    Nothing,
}

/// Where a foot is going.
#[derive(Clone, Copy)]
struct Plan {
    to: Vec3,
    /// Whether there is anything to stand on.
    holds: bool,
    /// The highest ground on the way there.
    top: f32,
    /// How long the step is, if something made it shorter than they wanted.
    short: Option<f32>,
    /// Whether the body has to wait for that. In front of a wall it doesn't, as that stops it anyway.
    waits: bool,
}

#[derive(Clone, Copy)]
struct Swing {
    from: Vec3,
    plan: Plan,
    /// How far it is through its way, from 0 to 1.
    share: f32,
}

/// Its place is where the sole is, below the ankle.
#[derive(Clone, Copy)]
struct Foot {
    at: Vec3,
    yaw: f32,
    swing: Option<Swing>,
    landed: bool,
}

/// Somebody on their feet, or in the air.
pub struct Strides {
    /// How many times bigger than 2 m they are.
    pub size: f32,
    /// Where they are, at the height of the ground that they stand on.
    pub at: Vec3,
    /// How fast they go up, while in the air.
    pub fall: f32,
    /// Seconds since something held them up.
    pub in_air: f32,
    /// How fast the body goes up to the height of its feet, in metres a second.
    rise: f32,
    /// Where the hips face.
    yaw: f32,
    /// How much lower than upright the body is, as the legs are spread.
    crouch: f32,
    /// The right and the left one, as in [`crate::props::LEGS`].
    feet: [Foot; 2],
    /// The height of the last place where a foot came down.
    ground: f32,
    /// How far they are through their two steps, in turns, how long one takes, and the share of both in which a foot
    /// stands.
    phase: f32,
    step_lasts: f32,
    stands_for: f32,
    /// The body can't be faster than this without leaving its feet behind.
    pace: f32,
    /// How much of its speed the body kept in the last step, and which way it went.
    kept: f32,
    way: Vec3,
}

/// Slower at both ends.
fn ease(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// The shorter way around from one angle to another.
fn turn_between(from: f32, to: f32) -> f32 {
    let turn = to - from;
    turn.sin().atan2(turn.cos())
}

fn ahead(yaw: f32) -> Vec3 {
    Vec3::new(yaw.sin(), 0.0, yaw.cos())
}

/// The way to the right or the left side, as they see it.
fn side(yaw: f32, foot: usize) -> Vec3 {
    let left = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
    if foot == 0 { -left } else { left }
}

/// The capsule of somebody of this size, and how far its middle is above the ground.
pub fn torso(size: f32) -> (Capsule, f32) {
    let shape = Capsule::new_y((HIGH - LOW) * 0.5 * size, RADIUS * size);
    (shape, (HIGH + LOW) * 0.5 * size)
}

/// How long the steps are that somebody takes at this speed, in metres.
fn step_length(speed: f32) -> f32 {
    STEP * speed.sqrt()
}

/// Where the knee and the ankle are of a leg that reaches from the hip towards `sole`, with its knee to the front.
pub(super) fn bend(hip: Vec3, sole: Vec3, front: Vec3, size: f32) -> (Vec3, Vec3) {
    let way = (sole - hip).clamp_length_max((THIGH + SHIN) * STRETCH * size);
    let far = way.length().max(1e-3);
    // The part of the thigh that is along the way to the ankle.
    let (thigh, shin) = (THIGH * size, SHIN * size);
    let along = (far * far + thigh * thigh - shin * shin) / (2.0 * far);
    let along = along.clamp(-thigh, thigh);
    let out = (thigh * thigh - along * along).max(0.0).sqrt();
    let dir = way / far;
    let front = front.reject_from(dir).normalize_or(Vec3::Y);
    (hip + dir * along + front * out, hip + way)
}

impl Strides {
    /// Somebody who is in the air until they find ground under their feet.
    pub fn new(at: Vec3, size: f32, yaw: f32) -> Self {
        let feet = [0, 1].map(|n| Foot {
            at: at + side(yaw, n) * (TRACK * size),
            yaw,
            swing: None,
            landed: false,
        });
        Self {
            size,
            at,
            fall: 0.0,
            in_air: 1.0,
            rise: 0.0,
            yaw,
            crouch: 0.0,
            feet,
            ground: at.y,
            phase: 0.0,
            step_lasts: SETTLES_IN,
            stands_for: 0.5,
            pace: f32::INFINITY,
            kept: 1.0,
            way: Vec3::ZERO,
        }
    }

    /// How far each leg is through its two steps, in turns: at 0 it is right ahead and comes down.
    pub fn turns(&self) -> [f32; 2] {
        [0.0, 0.5].map(|half| (self.phase + self.stands_for + half).fract())
    }

    /// How much lower the body is than that of somebody who stands upright, in metres.
    pub fn crouch(&self) -> f32 {
        self.crouch * self.size
    }

    /// The part of the speed in the last step that they chose themselves, in metres a second.
    pub fn way(&self) -> Vec3 {
        self.way
    }

    /// How much of their speed the things in their way left them, from 0 to 1. Waiting for their feet doesn't count.
    pub fn kept(&self) -> f32 {
        self.kept
    }

    /// Whether anything holds them up now.
    pub fn is_held(&self) -> bool {
        self.in_air == 0.0
    }

    /// Where the soles of the right and the left foot are, below the ankles.
    pub fn soles(&self) -> [Vec3; 2] {
        self.feet.map(|foot| foot.at)
    }

    /// Whether both feet stand on something.
    pub fn stands(&self) -> bool {
        self.is_held() && self.feet.iter().all(|foot| foot.swing.is_none())
    }

    /// 1 m above the feet while they stand upright, and lower while they walk.
    pub fn middle(&self) -> Vec3 {
        self.at + Vec3::Y * ((1.0 - self.crouch) * self.size)
    }

    /// Leaves the ground this fast.
    pub fn jump(&mut self, speed: f32) {
        self.fall = speed;
        self.in_air = self.in_air.max(1e-3);
    }

    /// Moves them by one step of time. `wish` is where they want to go, in metres a second, `aside` is added to that
    /// by others who push them, and `yaw` is where they face. Adds what they bump into to `hits`.
    pub fn go(
        &mut self,
        queries: &QueryPipeline,
        wish: Vec3,
        aside: Vec3,
        yaw: f32,
        dt: f32,
        hits: &mut Vec<CharacterCollision>,
    ) {
        let held = self.is_held();
        let speed = if held {
            wish.length().min(self.pace * self.size)
        } else {
            wish.length()
        };
        let wanted = wish.normalize_or_zero() * speed + aside;
        let up = if held {
            // A spring that never swings back.
            let mut height = self.height();
            if let Below::Ground(y) = self.below(queries, self.at) {
                height = height.max(y - BEHIND * self.size);
            }
            let gap = self.at.y - height;
            let pull = self.rise + RISES * gap;
            let left = (-RISES * dt).exp();
            self.rise = (self.rise - RISES * pull * dt) * left;
            (gap + pull * dt) * left - gap
        } else {
            self.rise = 0.0;
            self.fall = (self.fall - FALLS * dt).max(-FASTEST_FALL);
            self.fall * dt
        };
        let (shape, middle) = torso(self.size);
        let place = Pose::from_translation(self.at + Vec3::Y * middle);
        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(GAP),
            autostep: None,
            snap_to_ground: None,
            max_slope_climb_angle: 0.9,
            min_slope_slide_angle: 1.0,
            ..Default::default()
        };
        let step = wanted * dt + Vec3::Y * up;
        // If there is nowhere to go, Rapier pushes them out of things, which it does wrong for our shapes.
        let moved = if step.length() > 1e-4 {
            let moved = controller.move_shape(dt, queries, &shape, &place, step, |h| hits.push(h));
            moved.translation
        } else {
            Vec3::ZERO
        };
        if !held && self.fall > 0.0 && moved.y < 0.5 * up {
            // Bumped their head.
            self.fall = 0.0;
        }
        self.at += moved;
        let level = moved.with_y(0.0) / dt;
        let own = level - aside;
        self.kept = if speed > 0.0 {
            (own.length() / speed).min(1.0)
        } else {
            1.0
        };
        self.way = own;
        self.turn_hips(wish, yaw, dt);
        for foot in &mut self.feet {
            foot.landed = false;
        }
        if held {
            self.tread(queries, wish, dt);
        } else {
            self.hang(queries, dt);
        }
    }

    /// Turns the hips where they go, or straight away from there if they go backwards.
    fn turn_hips(&mut self, wish: Vec3, yaw: f32, dt: f32) {
        const TURNS: f32 = 12.0;
        let mut to = yaw;
        if wish.length() > 0.1 {
            let mut aside = turn_between(yaw, wish.x.atan2(wish.z));
            if aside.abs() > FRAC_PI_2 + 0.2 {
                aside -= PI * aside.signum();
            }
            to += aside.clamp(-1.2, 1.2);
        }
        self.yaw += turn_between(self.yaw, to) * (TURNS * dt).min(1.0);
    }

    /// The height that the body goes to. It rises only after a foot came down, but sinks before that, or
    /// the foot wouldn't get there.
    fn height(&self) -> f32 {
        let standing = self.feet.iter().filter(|foot| foot.swing.is_none());
        let is_idle = self.way.length() < 0.1 * self.size;
        let mut height = self.ground;
        if is_idle {
            let lowest = standing.map(|foot| foot.at.y).fold(f32::INFINITY, f32::min);
            height = if lowest.is_finite() { lowest } else { height };
        }
        for swing in self.feet.iter().filter_map(|foot| foot.swing) {
            if swing.plan.holds && swing.share > 0.35 {
                height = height.min(swing.plan.to.y);
            }
        }
        height
    }

    /// Looks for the ground near this height, for somebody who stands at that.
    fn below(&self, queries: &QueryPipeline, at: Vec3) -> Below {
        let toe = TOE * self.size;
        let reach = (HIGHEST_STEP + 0.02) * self.size;
        let from = at + Vec3::Y * (reach + toe);
        let options = ShapeCastOptions::with_max_time_of_impact(2.0 * reach);
        let place = Pose::from_translation(from);
        match queries.cast_shape(&place, Vec3::NEG_Y, &Ball::new(toe), options) {
            None => Below::Nothing,
            Some((_, hit)) if hit.time_of_impact <= 1e-4 => Below::Wall,
            Some((_, hit)) if hit.normal1.y > LEVEL => {
                Below::Ground(from.y - hit.time_of_impact - toe)
            }
            Some(_) => Below::Steep,
        }
    }

    /// Moves a foot back a little if its toes would be in the next stair.
    fn fit(&self, queries: &QueryPipeline, to: Vec3) -> Vec3 {
        let size = self.size;
        let front = ahead(self.yaw);
        let is_free = |at: Vec3| match self.below(queries, at + front * (TOES * size)) {
            Below::Ground(y) => y < to.y + 0.05 * size,
            Below::Wall => false,
            Below::Steep | Below::Nothing => true,
        };
        if is_free(to) {
            return to;
        }
        for back in [0.05, 0.1, 0.15, 0.2] {
            let at = to - front * (back * size);
            match self.below(queries, at) {
                Below::Ground(y) if (y - to.y).abs() < 0.05 * size => {
                    if is_free(at) {
                        return at.with_y(y);
                    }
                }
                _ => break,
            }
        }
        to
    }

    /// Finds a place for a foot of somebody who stands still: below its hip, or closer to the middle.
    fn settle(&self, queries: &QueryPipeline, n: usize) -> Plan {
        let home = side(self.yaw, n) * (TRACK * self.size);
        // The body may still be on its way up to where the feet are.
        let level = if self.is_held() {
            self.at.y.max(self.ground - 0.5 * HIGHEST_STEP * self.size)
        } else {
            self.at.y
        };
        let places = [1.0, 0.4, -0.4, -1.0].map(|share| (self.at + home * share).with_y(level));
        let found = places
            .into_iter()
            .find_map(|to| match self.below(queries, to) {
                Below::Ground(y) => Some(to.with_y(y)),
                _ => None,
            });
        let to = found.unwrap_or(places[0]);
        Plan {
            to,
            holds: found.is_some(),
            top: to.y,
            short: None,
            waits: false,
        }
    }

    /// Finds a place for a foot that comes down in `left` seconds, one step ahead of the other foot.
    fn look_ahead(&self, queries: &QueryPipeline, n: usize, going: Vec3, left: f32) -> Plan {
        let size = self.size;
        let speed = going.length();
        let dir = going / speed;
        let track = |n: usize| side(self.yaw, n) * (TRACK * size);
        let other = &self.feet[1 - n];
        let other_at = match (&other.swing, &self.feet[n].swing) {
            // While both are in the air, the one that was lifted first comes down first.
            (Some(theirs), Some(own)) if theirs.share > own.share => theirs.plan.to,
            (Some(theirs), _) => theirs.from,
            (None, _) => other.at,
        };
        let from = other_at - track(1 - n) + track(n);
        let reach = 0.5 * self.travel(speed) * size;
        let way = (self.at + track(n) + dir * (speed * left + reach) - from).with_y(0.0);
        let far = way.length().min(1.2 * step_length(speed / size) * size);
        if way.dot(dir) <= 0.1 * size {
            return self.settle(queries, n);
        }
        let way = way.normalize();
        let [least, more, most] = EASY_STEP;
        let easy = (least + more * speed / size).min(most) * size;
        let highest = HIGHEST_STEP * size;

        let count = (far / (LOOKS_EVERY * size)).ceil().max(1.0) as usize;
        let mut top = from.y;
        // The furthest places with an easy step and with any step at all, and the highest ground before each.
        let mut best: [Option<(f32, Vec3, f32)>; 2] = [None; 2];
        let (mut end, mut blocked) = (Below::Nothing, false);
        for i in 1..=count {
            let distance = far * i as f32 / count as f32;
            let to = from + way * distance;
            end = self.below(queries, to);
            match end {
                Below::Ground(y) => {
                    top = top.max(y);
                    let place = Some((distance, to.with_y(y), top));
                    if (y - from.y).abs() <= easy {
                        best[0] = place;
                    }
                    if (y - from.y).abs() <= highest {
                        best[1] = place;
                    }
                }
                Below::Wall => {
                    blocked = true;
                    break;
                }
                Below::Steep | Below::Nothing => {}
            }
        }
        let is_whole = |place: &(f32, Vec3, f32)| place.0 >= far - 1e-3;
        let plan = |(distance, to, top): (f32, Vec3, f32)| Plan {
            to: self.fit(queries, to),
            holds: true,
            top,
            short: (distance < 0.95 * far).then_some(distance),
            waits: !blocked || (to.y - from.y).abs() > 0.05 * size,
        };
        if let Some(place) = best[0].filter(is_whole) {
            return plan(place);
        }
        if end == Below::Nothing && !blocked {
            // Stairs go down there, or the ground just ends. Nobody slows down for that.
            let is_lower = |(_, to, _): &(f32, Vec3, f32)| to.y < from.y - 0.05 * size;
            let down = best.into_iter().flatten().find(is_lower);
            return match down {
                Some(place) => plan(place),
                None => Plan {
                    to: from + way * far,
                    holds: false,
                    top,
                    short: None,
                    waits: false,
                },
            };
        }
        // Not a tiny step just because the next one is high.
        let easy = best[0].filter(|place| place.0 >= (0.4 * size).min(0.7 * far));
        let any = best[1].filter(|place| place.0 >= 0.2 * size);
        match easy.or(any).or(best[0]) {
            Some(place) => plan(place),
            None => Plan {
                short: Some(0.0),
                ..self.settle(queries, n)
            },
        }
    }

    /// How far the body moves over a foot that stands, for the usual size.
    fn travel(&self, speed: f32) -> f32 {
        let step = step_length(speed / self.size).min(self.pace.max(CREEP) * self.step_lasts);
        TRAVEL.min(1.1 * step)
    }

    /// Lifts the feet and puts them down.
    fn tread(&mut self, queries: &QueryPipeline, wish: Vec3, dt: f32) {
        let size = self.size;
        // A wall takes away some of the speed that they want, but waiting for their feet doesn't.
        let going = self.way.normalize_or_zero() * wish.length() * self.kept;
        let speed = going.length() / size;
        let is_idle = speed < 0.1 || wish.length() < 0.1 * size;
        if is_idle {
            self.step_lasts = SETTLES_IN;
            self.stands_for = 0.5;
            // The next step starts at once.
            let first = self.trailing(wish);
            self.phase = 0.5 * first as f32;
        } else {
            self.phase = (self.phase + dt / (2.0 * self.step_lasts)).fract();
        }
        let mut shortest: Option<f32> = None;
        let mut pace: Option<f32> = None;
        for n in 0..2 {
            // A foot comes down at 0.
            let turn = self.turns()[n];
            let foot = self.feet[n];
            let Some(mut swing) = foot.swing else {
                let gap = foot.at - self.at;
                let beyond = gap.with_y(0.0).length() > TOO_FAR * size
                    || -gap.y > (HIGHEST_STEP + 0.1) * size;
                let below = self.below(queries, foot.at);
                let held = match below {
                    Below::Ground(y) if (y - foot.at.y).abs() < 0.12 * size => {
                        self.feet[n].at.y = y;
                        true
                    }
                    // Something came down on it, or it is at the edge of a hole.
                    Below::Wall | Below::Steep => true,
                    _ => false,
                };
                let other_stands = self.feet[1 - n].swing.is_none();
                let lifts = if is_idle {
                    let home = self.at + side(self.yaw, n) * (TRACK * size);
                    let off = (foot.at - home).with_y(0.0).length();
                    let twisted = turn_between(foot.yaw, self.yaw).abs() > 0.6;
                    other_stands && (off > SETTLES_FROM * size || twisted)
                } else {
                    (self.stands_for..0.5 + 0.5 * self.stands_for).contains(&turn)
                };
                if beyond || !held || lifts {
                    let plan = self.settle(queries, n);
                    self.feet[n].swing = Some(Swing {
                        from: foot.at,
                        plan,
                        share: 0.0,
                    });
                }
                continue;
            };
            // How long it still has.
            let whole = if is_idle {
                SETTLES_IN
            } else {
                (1.0 - self.stands_for) * 2.0 * self.step_lasts
            };
            let left = if is_idle {
                (1.0 - swing.share) * whole
            } else if swing.share > 0.5 && turn < 0.5 * self.stands_for {
                0.0
            } else {
                ((1.0 - turn) * 2.0 * self.step_lasts).max(0.4 * (1.0 - swing.share) * whole)
            };
            // It can change its mind until it comes down.
            if swing.share < 0.65 || !swing.plan.holds {
                swing.plan = if is_idle {
                    self.settle(queries, n)
                } else {
                    self.look_ahead(queries, n, going, left)
                };
            }
            if let Some(step) = swing.plan.short.filter(|_| !is_idle) {
                shortest = Some(shortest.map_or(step, |least| least.min(step)));
                if swing.plan.waits {
                    let dir = going.normalize_or_zero();
                    let to_go = (swing.plan.to - self.at).dot(dir) / size
                        - 0.5 * self.travel(going.length());
                    let needs = (to_go / left.max(0.04)).max(CREEP);
                    pace = Some(pace.map_or(needs, |least| least.min(needs)));
                }
            }
            swing.share += (1.0 - swing.share) * (dt / left.max(dt)).min(1.0);
            self.swing(queries, n, swing, is_idle, dt);
        }
        self.keep_pace(speed, shortest, pace, dt);
        let spread = if is_idle {
            0.0
        } else {
            0.5 * self.travel(going.length())
        };
        let leg = THIGH + SHIN;
        let crouch = leg - (leg * leg - spread * spread).sqrt() + 0.05 * spread;
        self.crouch += (crouch - self.crouch) * (10.0 * dt).min(1.0);
        let holds = |foot: &Foot| foot.swing.is_none_or(|swing| swing.plan.holds);
        if self.feet.iter().any(holds) {
            (self.in_air, self.fall) = (0.0, 0.0);
        } else {
            self.in_air += dt;
            self.fall = 0.0;
        }
    }

    /// The foot that is further behind.
    fn trailing(&self, wish: Vec3) -> usize {
        let along = |n: usize| (self.feet[n].at - self.at).dot(wish);
        usize::from(along(1) < along(0))
    }

    /// Works out how long steps take now, and how fast the body can go with that.
    fn keep_pace(&mut self, speed: f32, shortest: Option<f32>, pace: Option<f32>, dt: f32) {
        if speed < 0.1 {
            self.pace = f32::INFINITY;
            return;
        }
        let swings = self.feet.iter().any(|foot| foot.swing.is_some());
        if !swings {
            // Both stand, so nothing new is known.
            return;
        }
        let whole = step_length(speed);
        let step = shortest.map_or(whole, |short| (short / self.size).max(0.25).min(whole));
        let [slow, less, least] = QUICKEST;
        let quickest = (slow - less * speed).max(least);
        self.step_lasts = (step / speed).clamp(quickest, 0.6);
        self.stands_for = (TRAVEL / (2.0 * step)).min(0.55);
        let now = self.way.length() / self.size;
        let wanted = pace.unwrap_or(f32::INFINITY);
        let change = WAITS * dt;
        self.pace = if wanted.is_infinite() && now + change >= speed {
            f32::INFINITY
        } else {
            now + (wanted.min(speed) - now).clamp(-change, change)
        };
    }

    /// Moves a foot through the air, and puts it down where it meets the ground.
    fn swing(&mut self, queries: &QueryPipeline, n: usize, swing: Swing, is_idle: bool, dt: f32) {
        let size = self.size;
        let Swing { from, plan, share } = swing;
        let mut foot = self.feet[n];
        let across = ease((share - 0.05) / 0.85);
        let level = from.lerp(plan.to, across);
        let lift = if is_idle { 0.4 * LIFT } else { LIFT } * size;
        let top = (plan.top.max(from.y).max(plan.to.y) + lift)
            .min(self.at.y + HIGHEST_LIFT * size)
            .max(plan.to.y + 0.05 * size);
        let raised = from.y + (top - from.y) * ease(share / 0.4);
        let mut y = raised + (plan.to.y - raised) * ease((share - 0.5) / 0.5);
        if share >= 1.0 {
            // Further down than it thought, if there is nothing yet.
            y = y.min(foot.at.y - 4.0 * size * dt);
        }
        foot.yaw += turn_between(foot.yaw, self.yaw) * (15.0 * dt).min(1.0);
        let near = if plan.holds { plan.to.y } else { self.at.y };
        let place = level.with_y(near);
        let ground = match self.below(queries, place) {
            Below::Ground(y) => Some(y),
            _ => (share >= 1.0 && plan.holds).then_some(plan.to.y),
        };
        let mut swing = Some(swing);
        if let Some(ground) = ground {
            if share > 0.85 && y <= ground + 0.004 {
                (y, swing) = (ground, None);
                foot.landed = true;
                self.ground = ground;
            } else {
                y = y.max(ground);
            }
        }
        y = y.max(self.at.y - HIGHEST_STEP * size);
        (foot.at, foot.swing) = (level.with_y(y), swing);
        self.feet[n] = foot;
    }

    /// While they are in the air, the legs hang down until there is ground.
    fn hang(&mut self, queries: &QueryPipeline, dt: f32) {
        let size = self.size;
        self.in_air += dt;
        self.pace = f32::INFINITY;
        self.crouch -= self.crouch * (10.0 * dt).min(1.0);
        for n in 0..2 {
            // One leg ahead of the other.
            let leads = if n == 0 { 0.25 } else { -0.2 };
            let to = self.at
                + (side(self.yaw, n) * TRACK + ahead(self.yaw) * leads + Vec3::Y * 0.12) * size;
            let foot = &mut self.feet[n];
            // They go along with the body.
            let gap = foot.at - self.at + self.way * dt + Vec3::Y * self.fall * dt;
            let gap = gap.clamp_length_max(size);
            foot.at = self.at + gap + (to - self.at - gap) * (12.0 * dt).min(1.0);
            foot.yaw = self.yaw;
            foot.swing = None;
        }
        if self.fall > 0.0 {
            return;
        }
        let Some(ground) = self.lands_on(queries) else {
            return;
        };
        // The knees give way for a moment.
        self.crouch = (self.crouch - 0.02 * self.fall / size.sqrt()).clamp(0.0, 0.3);
        self.at.y = ground.y;
        self.ground = ground.y;
        (self.in_air, self.fall) = (0.0, 0.0);
        for n in 0..2 {
            let plan = self.settle(queries, n);
            let foot = &mut self.feet[n];
            foot.at = if plan.holds { plan.to } else { ground };
            foot.landed = true;
        }
    }

    /// The ground that they have reached: below their middle, or an edge beside it.
    fn lands_on(&self, queries: &QueryPipeline) -> Option<Vec3> {
        let size = self.size;
        let close = self.at.y + 0.01 * size;
        let middle = match self.below(queries, self.at) {
            Below::Ground(y) => Some(self.at.with_y(y)),
            _ => None,
        };
        let radius = (RADIUS - 0.03) * size;
        let from = self.at + Vec3::Y * (LOW * size);
        let options = ShapeCastOptions::with_max_time_of_impact(LOW * size - radius);
        let place = Pose::from_translation(from);
        let hit = queries.cast_shape(&place, Vec3::NEG_Y, &Ball::new(radius), options);
        let edge = hit
            .filter(|(_, hit)| hit.normal1.y > 0.7 && hit.time_of_impact > 1e-4)
            .map(|(_, hit)| from - Vec3::Y * hit.time_of_impact - hit.normal1 * radius);
        let found = [middle, edge].into_iter().flatten();
        found
            .filter(|p| p.y >= close - 0.02 * size)
            .max_by(|a, b| a.y.total_cmp(&b.y))
    }

    /// Where the legs are, with their knees ahead of them.
    pub fn footing(&self) -> [Footing; 2] {
        let size = self.size;
        let [wide, high] = HIP;
        std::array::from_fn(|n| {
            let foot = &self.feet[n];
            let hip = self.at
                + side(self.yaw, n) * (wide * size)
                + Vec3::Y * ((high - self.crouch) * size);
            let sole = foot.at + Vec3::Y * (ANKLE * size);
            let (knee, ankle) = bend(hip, sole, ahead(self.yaw), size);
            Footing {
                hip,
                knee,
                ankle,
                turn: Quat::from_rotation_y(foot.yaw) * Quat::from_rotation_x(self.tilt(n)),
                stands: self.is_held() && foot.swing.is_none(),
                landed: foot.landed,
            }
        })
    }

    /// How far the toes of a foot point down, in radians.
    pub(super) fn tilt(&self, n: usize) -> f32 {
        let foot = &self.feet[n];
        if !self.is_held() {
            return 0.5;
        }
        let Some(swing) = foot.swing else { return 0.0 };
        // Only as far as there is room for the toes.
        let above = (foot.at.y - swing.from.y).max(0.0) / self.size;
        let down = 0.8 * (above / 0.2).min(1.0) * (1.0 - ease(swing.share / 0.6));
        down - 0.2 * (swing.share * TAU * 0.5).sin() * ease((swing.share - 0.4) / 0.3)
    }
}

#[cfg(test)]
mod tests;
