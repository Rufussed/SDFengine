//! How somebody walks: step by step. One foot is lifted high, swings ahead and comes down until it meets the
//! ground, and then the body rises or sinks to that height. Nothing else holds the body up, so stairs, rubble and
//! holes in the floor need no rules of their own.
//!
//! The feet lead and the body follows: it is always drawn to the middle between them, also while one or both are in the
//! air. How far a foot steps depends on the speed that is wanted, and on what is ahead: this looks along its way
//! for the edges of stairs, and picks the next one, or the one after that for somebody who runs. As a foot can
//! only swing so fast, short steps slow the body down. So the speed that is asked for is only the most they do.
//!
//! What keeps the body out of walls is a capsule from above the knees to the top of the head. It never touches what
//! a foot can step on.
//!
//! The player and the ragdolls that run away share this. All lengths, speeds and accelerations here are for
//! somebody who is 2 m tall, and grow with them. Whoever's `yaw` is 0 faces +z.

use crate::{
    boot::{self, SOLE},
    crouch::{self, Crouch},
    heave::Heave,
    leap::Leap,
};
use glam::{Quat, Vec3};
use sdfengine_core::maths;
use sdfengine_core::rapier::rapier3d::prelude::Pose;
use sdfengine_core::rapier::rapier3d::{control::*, parry::query::ShapeCastOptions, prelude::*};
use sdfengine_core::snow::Boot;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

/// The capsule: the ends of its straight part above the ground, and its radius, in metres.
const LOW: f32 = 0.95;
const HIGH: f32 = 1.65;
const RADIUS: f32 = 0.35;
/// The space that is left between the capsule and everything else, in metres.
const GAP: f32 = 0.03;
/// The highest and the deepest step that is possible at all, in metres.
pub const HIGHEST_STEP: f32 = 0.55;
/// Whoever wants to go at least this fast runs, and takes two stairs at a time, in metres a second.
const RUNS: f32 = 9.0;
/// A foot is never lifted higher than this above the ground that they stand on, in metres.
const HIGHEST_LIFT: f32 = 0.68;
/// The hips are this high and this far to each side, in metres. The feet come down a little closer together.
pub(crate) const HIP: [f32; 2] = [0.12, 1.02];
const TRACK: f32 = 0.09;
/// So much further apart if they go to the side of where the hips face, so that the legs don't get in each other's way.
const WIDER: f32 = 0.06;
/// From the hip to the knee and from there to the ankle, and how high that is above the sole, in metres.
pub(crate) const THIGH: f32 = 0.5;
pub(crate) const SHIN: f32 = 0.42;
pub const ANKLE: f32 = boot::ANKLE.y;
/// How far the toes are ahead of the ankle, in metres.
const TOES: f32 = 0.18;
/// How much of its length a leg can use, so that a knee is never quite straight.
const STRETCH: f32 = 0.995;
/// A foot that stands is this far from the hips at most, in metres. With longer steps, both feet are in the air for
/// a moment.
const REACH: f32 = 0.38;
/// The longest share of the time that a foot stands.
const STANDS: f32 = 0.52;
/// A foot is down so much of two steps before it is due, as its plan leaves it some time to find the ground. So it is
/// also lifted that much earlier, and stands as far ahead of the body as behind it.
const EARLY: f32 = 0.07;
/// A foot that stands is lifted when the body is this far from it, in metres.
const TOO_FAR: f32 = 0.65;
/// The speed that [`Style::stride`] is for, in metres a second.
const BRISK: f32 = 7.0;
/// If there is a stair to step on, a step can be so many times longer than on level ground, or this long in any case,
/// in metres.
const LONGER: f32 = 1.15;
const LONG_ENOUGH: f32 = 0.45;
/// One step takes at least this long, in seconds: for somebody who walks at 7 m/s or less, and who runs at 14.
const QUICKEST: [f32; 2] = [0.2, 0.18];
/// And at most.
const SLOWEST: f32 = 0.6;
/// How long a foot takes that is just put back under the body, in seconds, and from how far away it is, in metres.
const SETTLES_IN: f32 = 0.28;
const SETTLES_FROM: f32 = 0.12;
/// Somebody who stops moves on as far as they did in this time, in seconds.
const COASTS: f32 = 0.1;
/// The ground is looked at with a ball of this radius, so far apart, in metres. Where its height changes by more than
/// this from one to the next, there is an edge.
const TOE: f32 = 0.05;
const LOOKS_EVERY: f32 = 0.075;
const EDGE: f32 = 0.08;
/// A foot comes down this far from an edge if there is room, in metres. Nobody steps on what is narrower than this.
const INSET: f32 = 0.2;
const NARROW: f32 = 0.14;
/// A plan is made anew after so many steps of time.
const PLAN_LASTS: u32 = 4;
/// How closely the body follows the middle between its feet: it is most of the way there after this share of a step.
/// Feet move in jerks, and this smooths them.
const FOLLOWS: f32 = 0.45;
/// The feet make up for it if the body is further than this from their middle, in metres, as something holds it back.
const DRIFT: f32 = 0.15;
/// How far the torso leans to where they go, in radians for each metre a second, and at most. And how quickly.
const LEANS: f32 = 0.025;
const LEANS_MOST: f32 = 0.3;
const LEANS_IN: f32 = 7.0;
/// The hips turn this far from where they look to where they go, in radians. The torso doesn't turn with them.
const TWIST: f32 = FRAC_PI_4;
/// How high the torso bends, in metres.
const WAIST: f32 = 1.11;
/// How quickly the body goes to the height of its feet, without a jolt at either end: it is most of the way there after
/// four times one over this, in seconds.
const RISES: f32 = 20.0;
/// Knees give way no faster than this, in metres a second.
const BENDS: f32 = 3.0;
/// The body is never this much lower than the ground right below it, wherever the feet are, in metres.
const BEHIND: f32 = 0.2;
/// Only something as level as this can be stood on, as the height of its normal.
const LEVEL: f32 = 0.5;
/// How thick the legs are: a thigh, a shin and a foot, as a radius in metres. A foot is as long as from its heel to its
/// ball, as seen from the ankle.
const THICK: [f32; 3] = [0.085, 0.07, 0.058];
const FOOT: [Vec3; 2] = [Vec3::new(0.0, -0.06, -0.055), Vec3::new(0.0, -0.06, 0.147)];
/// The legs stay this far from each other, in metres, and it takes so many tries at most to get there.
const APART: f32 = 0.015;
const UNCROSSES: usize = 6;
/// If there is no room for a knee that is lifted this far, its foot is lifted less: by these shares of that.
const LOWER: [f32; 4] = [0.75, 0.5, 0.25, 0.0];
/// A foot that would go into a wall comes back towards the body, by this much at a time and in all, in metres.
const BACK: f32 = 0.02;
const MOST_BACK: f32 = 0.2;
/// The same in a crouch, where one foot stands so far ahead that it could come down well inside of something.
const MOST_BACK_CROUCHED: f32 = 0.35;
/// The lowest that somebody gets who jumps out of a crouch, in metres.
const LOWEST: f32 = 0.55;
/// How quickly the legs stretch after a jump and give way in the air: most of the way in one over this, in seconds.
const STRETCHES: f32 = 30.0;
const GIVES_WAY: f32 = 10.0;
const FALLS: f32 = 9.81;
const FASTEST_FALL: f32 = 50.0;

/// What can be changed about the way somebody walks. For the usual size, like everything here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// The length of a step on level ground at 7 m/s, in metres. It grows with the root of the speed.
    pub stride: f32,
    /// How far a foot is lifted above everything on its way, in metres.
    pub lift: f32,
    /// How many times as far as usual the torso leans to where they go.
    pub lean: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            stride: 1.1,
            lift: 0.3,
            lean: 1.0,
        }
    }
}

impl Style {
    /// How long the steps are that somebody takes at this speed on level ground, in metres.
    fn step(&self, speed: f32) -> f32 {
        self.stride * (speed / BRISK).sqrt()
    }

    /// How fast somebody really is on level ground who wants to go at this speed, in metres a second.
    pub fn pace(&self, speed: f32) -> f32 {
        speed.min(self.step(speed) / quickest(speed))
    }
}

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
            sole: &SOLE,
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
    /// How long the step is, from where the other foot stands.
    length: f32,
}

#[derive(Clone, Copy)]
struct Swing {
    from: Vec3,
    plan: Plan,
    /// How far it is through its way, from 0 to 1.
    share: f32,
    /// The step that the plan was made for, and how many steps of time ago.
    wanted: Vec3,
    age: u32,
}

/// A stretch of ground on the way of a foot without an edge in it, in metres from where the other foot stands.
#[derive(Clone, Copy)]
struct Tread {
    from: f32,
    to: f32,
    /// The height at its end, and the highest ground up to there.
    y: f32,
    top: f32,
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
    pub style: Style,
    /// Where they are, at the height of the ground that they stand on.
    pub at: Vec3,
    /// How fast they go up, while in the air.
    pub fall: f32,
    /// Seconds since something held them up.
    pub in_air: f32,
    /// How fast they came down if they landed in this step, in metres a second.
    pub landed: f32,
    /// How fast the body goes up to the height of its feet, in metres a second.
    rise: f32,
    /// Where the hips face.
    yaw: f32,
    /// How the torso leans: its way over the ground, as long as the angle in radians.
    lean: Vec3,
    /// How much lower than upright the body is, as the legs are spread.
    crouch: f32,
    /// What bends their legs besides that: a crouch, a jump, and pushing or pulling something.
    pub squat: Crouch,
    pub leap: Leap,
    pub heave: Heave,
    /// The right and the left one, as in [`crate::ragdoll::LEGS`].
    feet: [Foot; 2],
    /// The height of the last place where a foot came down.
    ground: f32,
    /// How far they are through their two steps, in turns, how long one takes, and the share of both in which a foot
    /// stands.
    phase: f32,
    step_lasts: f32,
    stands_for: f32,
    /// How fast the body goes, without what others push it.
    speed: Vec3,
    /// How much of the speed that they want the things around them leave them, and which way they go with that.
    kept: f32,
    way: Vec3,
}

/// Slower at both ends.
pub(crate) fn ease(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// The shorter way around from one angle to another.
fn turn_between(from: f32, to: f32) -> f32 {
    let turn = to - from;
    maths::atan2(maths::sin(turn), maths::cos(turn))
}

fn ahead(yaw: f32) -> Vec3 {
    Vec3::new(maths::sin(yaw), 0.0, maths::cos(yaw))
}

/// The way to the right or the left side, as they see it.
fn side(yaw: f32, foot: usize) -> Vec3 {
    let left = Vec3::new(maths::cos(yaw), 0.0, -maths::sin(yaw));
    if foot == 0 { -left } else { left }
}

/// The capsule of somebody of this size, and how far its middle is above the ground.
pub fn torso(size: f32) -> (Capsule, f32) {
    let shape = Capsule::new_y((HIGH - LOW) * 0.5 * size, RADIUS * size);
    (shape, (HIGH + LOW) * 0.5 * size)
}

/// How long one step takes at least at this speed, in seconds.
fn quickest(speed: f32) -> f32 {
    let [walks, runs] = QUICKEST;
    walks + (runs - walks) * ((speed - BRISK) / BRISK).clamp(0.0, 1.0)
}

/// Where the knee and the ankle are of a leg that reaches from the hip towards `sole`, with its knee to the front.
pub(crate) fn bend(hip: Vec3, sole: Vec3, front: Vec3, size: f32) -> (Vec3, Vec3) {
    bend_leg(hip, sole, front, [THIGH * size, SHIN * size])
}

/// The same for a leg whose thigh and shin are this long.
pub(crate) fn bend_leg(
    hip: Vec3,
    sole: Vec3,
    front: Vec3,
    [thigh, shin]: [f32; 2],
) -> (Vec3, Vec3) {
    let way = (sole - hip).clamp_length_max((thigh + shin) * STRETCH);
    let far = way.length().max(1e-3);
    // The part of the thigh that is along the way to the ankle.
    let along = (far * far + thigh * thigh - shin * shin) / (2.0 * far);
    let along = along.clamp(-thigh, thigh);
    let out = (thigh * thigh - along * along).max(0.0).sqrt();
    let dir = way / far;
    let front = front.reject_from(dir).normalize_or(Vec3::Y);
    (hip + dir * along + front * out, hip + way)
}

/// The distance between two lines, each given by its ends.
fn apart(one: (Vec3, Vec3), other: (Vec3, Vec3)) -> f32 {
    use sdfengine_core::rapier::rapier3d::parry::query::details::closest_points_segment_segment_with_locations as closest;
    let (one, other) = (Segment::new(one.0, one.1), Segment::new(other.0, other.1));
    let (on_one, on_other) = closest(&Pose::IDENTITY, &one, &other);
    let point = |line: &Segment, at| line.point_at(&at);
    point(&one, on_one).distance(point(&other, on_other))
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
            style: Style::default(),
            at,
            fall: 0.0,
            in_air: 1.0,
            landed: 0.0,
            rise: 0.0,
            yaw,
            lean: Vec3::ZERO,
            crouch: 0.0,
            squat: Crouch::default(),
            leap: Leap::default(),
            heave: Heave::default(),
            feet,
            ground: at.y,
            phase: 0.0,
            step_lasts: SETTLES_IN,
            stands_for: 0.5,
            speed: Vec3::ZERO,
            kept: 1.0,
            way: Vec3::ZERO,
        }
    }

    /// How far each leg is through its two steps, in turns: at 0 it is right ahead and comes down.
    pub fn turns(&self) -> [f32; 2] {
        [0.0, 0.5].map(|half| (self.phase + half).fract())
    }

    /// How much lower the body is than that of somebody who stands upright, in metres.
    pub fn crouch(&self) -> f32 {
        self.crouch * self.size
    }

    /// The capsule around their torso as they are now, and how far its middle is above the ground. Crouching makes it
    /// shorter, so they get through where it is low.
    pub fn torso(&self) -> (Capsule, f32) {
        let lower = 0.5 * self.squat.lower() * self.size;
        let (shape, middle) = torso(self.size);
        let half = shape.segment.b.y - lower;
        (Capsule::new_y(half, shape.radius), middle - lower)
    }

    /// Whether there is nothing above them that would be in their way if they stood upright.
    pub fn can_rise(&self, queries: &QueryPipeline) -> bool {
        // A little thinner, so that a wall beside them doesn't count.
        let ball = Ball::new((RADIUS - GAP) * self.size);
        let from = self.at + Vec3::Y * ((HIGH - crouch::DEEP) * self.size);
        let options = ShapeCastOptions::with_max_time_of_impact((crouch::DEEP + GAP) * self.size);
        let place = Pose::from_translation(from);
        (queries.cast_shape(&place, Vec3::Y, &ball, options)).is_none()
    }

    /// How far crouching moves the hips back, and pushing forward.
    pub(crate) fn sits_back(&self) -> Vec3 {
        ahead(self.yaw) * ((self.heave.shifts() - self.squat.sits_back()) * self.size)
    }

    /// Which way the knees point. On stairs, a foot of somebody who crouches can be as high as their hips, and then the
    /// knee has to go up and not to the side.
    fn knees_to(&self) -> Vec3 {
        ahead(self.yaw) + Vec3::Y * (0.5 * self.squat.share())
    }

    /// How much further out from the middle a foot stands because they crouch.
    fn spread(&self, n: usize) -> Vec3 {
        let [out, forward] = self.squat.spread(n);
        (side(self.yaw, n) * out + ahead(self.yaw) * forward) * self.size
    }

    /// How long a step is on level ground at this speed, in metres, for the usual size.
    fn step(&self, speed: f32) -> f32 {
        if self.squat.wants {
            crouch::step(speed)
        } else {
            self.style.step(speed).min(self.heave.longest_step())
        }
    }

    /// How long it takes at least at this speed, in seconds.
    fn quickest(&self, speed: f32) -> f32 {
        if self.squat.wants {
            crouch::SHUFFLES_IN
        } else {
            quickest(speed)
        }
    }

    /// Where the hips face, as an angle about y from +z. The torso faces where they look.
    pub fn hips(&self) -> f32 {
        self.yaw
    }

    /// How the torso is turned from upright, as it leans to where they go, and forward if they crouch.
    pub fn lean(&self) -> Quat {
        let bows = ahead(self.yaw) * (self.squat.bows() + self.leap.bows() + self.heave.bows());
        Quat::from_scaled_axis(Vec3::Y.cross(self.lean + bows))
    }

    /// Where a part of the torso is that would be at `part` if it didn't lean, both from between the feet of somebody
    /// of the usual size.
    pub fn leaned(lean: Quat, part: Vec3) -> Vec3 {
        let waist = Vec3::Y * WAIST;
        waist + lean * (part - waist)
    }

    /// Where they go, and how fast they could if they didn't have to wait for their feet, in metres a second.
    pub fn way(&self) -> Vec3 {
        self.way
    }

    /// How much of their speed the things in their way left them, from 0 to 1. Waiting for their feet doesn't
    /// count.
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

    /// 1 m above the feet while they stand upright, and lower while they walk. Crouching moves it back a little.
    pub fn middle(&self) -> Vec3 {
        self.at + Vec3::Y * ((1.0 - self.crouch) * self.size) + self.sits_back()
    }

    /// Takes them along with what they stand on: each foot by as much as what is under it moved, and the body, unless
    /// something is in its way. `turn` is how far that turned about the vertical, in radians.
    pub fn carry(&mut self, queries: &QueryPipeline, feet: [Vec3; 2], body: Vec3, turn: f32) {
        if body == Vec3::ZERO && feet == [Vec3::ZERO; 2] && turn == 0.0 {
            return;
        }
        for (foot, moved) in self.feet.iter_mut().zip(feet) {
            foot.at += moved;
            foot.yaw += turn;
            if let Some(swing) = &mut foot.swing {
                swing.from += moved;
                swing.plan.to += moved;
                swing.plan.top += moved.y;
            }
        }
        self.yaw += turn;
        self.ground += body.y;
        // The time doesn't matter for this.
        self.at += self.slide(queries, body, 1.0, &mut Vec::new());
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
        self.landed = 0.0;
        self.squat.go(dt);
        self.heave.go(dt);
        self.turn_hips(wish, yaw, dt);
        for foot in &mut self.feet {
            foot.landed = false;
        }
        if held {
            // How far they would get in this step, as nobody walks into a wall.
            self.way = self.slide(queries, wish * dt, dt, hits) / dt;
            self.kept = (self.way.length() / wish.length().max(1e-3)).min(1.0);
            let was = self.between();
            self.tread(queries, wish, dt);
            self.follow(queries, was, aside, dt);
            self.bend_knees(dt);
        } else {
            self.fly(queries, wish, aside, dt, hits);
            self.hang(queries, dt);
        }
        self.uncross();
        self.keep_out(queries);
        let lean = self.speed / self.size * (LEANS * self.style.lean);
        self.lean += (lean.clamp_length_max(LEANS_MOST * self.style.lean.max(1.0)) - self.lean)
            * (LEANS_IN * dt).min(1.0);
    }

    /// The middle between the feet, at the height of the body.
    fn between(&self) -> Vec3 {
        let [right, left] = self.soles();
        ((right + left) * 0.5).with_y(self.at.y)
    }

    /// How far the torso gets along `step`.
    fn slide(
        &self,
        queries: &QueryPipeline,
        step: Vec3,
        dt: f32,
        hits: &mut Vec<CharacterCollision>,
    ) -> Vec3 {
        // If there is nowhere to go, Rapier pushes them out of things, which it does wrong for our shapes.
        if step.length() <= 1e-4 {
            return Vec3::ZERO;
        }
        let (shape, middle) = self.torso();
        let place = Pose::from_translation(self.at + Vec3::Y * middle);
        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(GAP),
            autostep: None,
            snap_to_ground: None,
            max_slope_climb_angle: 0.9,
            min_slope_slide_angle: 1.0,
            ..Default::default()
        };
        let moved = controller.move_shape(dt, queries, &shape, &place, step, |h| hits.push(h));
        if step.y == 0.0 {
            moved.translation.with_y(0.0)
        } else {
            moved.translation
        }
    }

    /// Moves the body to the middle between its feet, which was at `was`, and to their height.
    fn follow(&mut self, queries: &QueryPipeline, was: Vec3, aside: Vec3, dt: f32) {
        // Both are springs that never swing back.
        let mut height = self.height();
        if let Below::Ground(y) = self.below(queries, self.at) {
            height = height.max(y - BEHIND * self.size);
        }
        let gap = self.at.y - height;
        let pull = self.rise + RISES * gap;
        let left = maths::exp(-RISES * dt);
        self.rise = (self.rise - RISES * pull * dt) * left;
        let up = (gap + pull * dt) * left - gap;

        let between = self.between();
        let gap = self.at.with_y(0.0) - between.with_y(0.0);
        let feet = (between - was).with_y(0.0) / dt;
        let follows = 1.0 / (FOLLOWS * self.step_lasts);
        let pull = self.speed - feet + follows * gap;
        let left = maths::exp(-follows * dt);
        let step = feet * dt + (gap + pull * dt) * left - gap;
        let moved = self.slide(
            queries,
            step + aside * dt + Vec3::Y * up,
            dt,
            &mut Vec::new(),
        );
        self.at += moved;
        // What stops the body takes its speed away.
        let free = feet + (pull - follows * (gap + pull * dt)) * left;
        let own = moved.with_y(0.0) - aside * dt;
        let share = own.dot(step) / step.length_squared().max(1e-9);
        self.speed = free * share.clamp(0.0, 1.0);
    }

    /// Moves the body while nothing holds it up.
    fn fly(
        &mut self,
        queries: &QueryPipeline,
        wish: Vec3,
        aside: Vec3,
        dt: f32,
        hits: &mut Vec<CharacterCollision>,
    ) {
        self.rise = 0.0;
        self.fall = (self.fall - FALLS * dt).max(-FASTEST_FALL);
        let up = self.fall * dt;
        // Not faster than on the ground.
        let speed = self.style.pace(wish.length() / self.size) * self.size;
        let wanted = wish.normalize_or_zero() * speed + aside;
        let moved = self.slide(queries, wanted * dt + Vec3::Y * up, dt, hits);
        if self.fall > 0.0 && moved.y < 0.5 * up {
            // Bumped their head.
            self.fall = 0.0;
        }
        self.at += moved;
        self.speed = moved.with_y(0.0) / dt - aside;
        self.way = self.speed;
        self.kept = (self.speed.length() / speed.max(1e-3)).min(1.0);
    }

    /// Turns the hips where they go, or straight away from there if they go backwards, but only so far from where they
    /// look.
    fn turn_hips(&mut self, wish: Vec3, yaw: f32, dt: f32) {
        const TURNS: f32 = 12.0;
        let mut to = yaw;
        if wish.length() > 0.1 && !self.squat.wants {
            let mut aside = turn_between(yaw, maths::atan2(wish.x, wish.z));
            if aside.abs() > FRAC_PI_2 + 0.2 {
                aside -= PI * aside.signum();
            }
            to += aside.clamp(-TWIST, TWIST);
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

    /// How far to its side a foot stands, from the middle between both.
    fn track(&self, n: usize) -> Vec3 {
        let aside = self.way.normalize_or_zero().dot(side(self.yaw, 1)).abs();
        side(self.yaw, n) * ((TRACK + WIDER * aside) * self.size) + self.spread(n)
    }

    /// How much further the feet have to go because the body isn't between them, as something holds it back.
    fn drift(&self) -> Vec3 {
        let gap = (self.at - self.between()).with_y(0.0);
        let far = gap.length();
        gap * (1.0 - DRIFT * self.size / far.max(DRIFT * self.size))
    }

    /// Where the middle of somebody is who stands on the other foot, or will do so soon.
    fn beside(&self, n: usize) -> Vec3 {
        let other = &self.feet[1 - n];
        let at = match (&other.swing, &self.feet[n].swing) {
            // While both are in the air, the one that was lifted first comes down first.
            (Some(theirs), Some(own)) if theirs.share > own.share => theirs.plan.to,
            (Some(theirs), _) => theirs.from,
            (None, _) => other.at,
        };
        at - self.track(1 - n) + self.drift()
    }

    /// Finds a place for a foot of somebody who stops: beside the other one, or further ahead if the body won't come to
    /// rest there yet. Then the other one follows.
    fn stop(&self, queries: &QueryPipeline, n: usize) -> Plan {
        let mut middle = self.beside(n);
        if let Some(way) = self.speed.try_normalize() {
            let rests = self.at + self.speed * COASTS;
            let ahead = (rests - middle).dot(way);
            middle += way * ahead.clamp(0.0, 2.0 * REACH * self.size);
        }
        self.settle(queries, n, middle)
    }

    /// Finds a place for a foot of somebody who stands still with their middle here.
    fn settle(&self, queries: &QueryPipeline, n: usize, middle: Vec3) -> Plan {
        let home = self.track(n);
        // The body may still be on its way up to where the feet are.
        let level = if self.is_held() {
            self.at.y.max(self.ground - 0.5 * HIGHEST_STEP * self.size)
        } else {
            self.at.y
        };
        let places = [1.0, 0.4, -0.4, -1.0].map(|share| (middle + home * share).with_y(level));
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
            length: 0.0,
        }
    }

    /// Finds a place for a foot one step ahead of the other foot. `step` is how far that would be on level ground. An
    /// edge on the way there is a stair, and whoever walks takes the next one, however long the step is then.
    fn look_ahead(&self, queries: &QueryPipeline, n: usize, step: Vec3, runs: bool) -> Plan {
        let size = self.size;
        let far = step.length();
        let dir = step / far;
        let mut from = self.beside(n) + self.track(n);
        if self.squat.wants
            && let Below::Ground(y) = self.below(queries, from)
        {
            // That is well behind or ahead of the other foot, and can be on another stair.
            from.y = y;
        }
        let enough = if self.squat.wants {
            crouch::SHUFFLES_FAR
        } else {
            LONG_ENOUGH
        };
        let longest = (far * LONGER).max(enough * size);
        let stairs = if runs { 2 } else { 1 };
        let every = LOOKS_EVERY * size;

        // The ground between here and there, from edge to edge.
        let first = Tread {
            from: 0.0,
            to: 0.0,
            y: from.y,
            top: from.y,
        };
        let (mut treads, mut count) = ([first; 6], 1);
        let (mut in_hole, mut ends, mut blocked) = (false, false, false);
        // One more, as the last one has to have room for the foot.
        let looks = ((longest + INSET * size) / every).ceil() as usize;
        for i in 1..=looks {
            let distance = every * i as f32;
            let last = treads[count - 1];
            match self.below(queries, from + dir * distance) {
                Below::Ground(y) if !in_hole && (y - last.y).abs() < EDGE * size => {
                    let tread = &mut treads[count - 1];
                    (tread.to, tread.y, tread.top) = (distance, y, last.top.max(y));
                }
                Below::Ground(y) => {
                    in_hole = false;
                    if count > stairs || count == treads.len() {
                        ends = true;
                        break;
                    }
                    treads[count] = Tread {
                        from: distance,
                        to: distance,
                        y,
                        top: last.top.max(y),
                    };
                    // What is too narrow to stand on isn't a stair.
                    let is_narrow = last.to - last.from + every < NARROW * size;
                    if count > 1 && is_narrow {
                        treads[count - 1] = treads[count];
                    } else {
                        count += 1;
                    }
                }
                Below::Wall => {
                    blocked = true;
                    break;
                }
                Below::Steep | Below::Nothing => in_hole = true,
            }
        }
        // The foot is a little ahead of the ankle.
        let toes = dir.dot(ahead(self.yaw)) * 0.05 * size;
        // The foot that is ahead in a crouch may have to come back from a wall.
        let back = (2.0 * self.spread(n).dot(dir)).max(0.0);
        let place = |n: usize| {
            let tread = treads[n];
            // The edges are somewhere between two looks.
            let (start, end) = (tread.from - 0.5 * every, tread.to + 0.5 * every);
            let is_open = n + 1 == count && !ends && !in_hole && !blocked;
            let inset = (INSET * size).min(0.5 * (end - start));
            let least = if n == 0 { -back } else { start + inset - toes };
            let most = if is_open {
                f32::MAX
            } else {
                end - inset - toes
            };
            far.clamp(least, most.max(least))
        };
        let highest = HIGHEST_STEP * size;
        let next = (1..count).rev().find(|&n| {
            let rise = (treads[n].y - from.y).abs();
            rise <= highest && place(n) <= longest
        });
        let Some(on) = next.or((!in_hole || treads[0].to >= far).then_some(0)) else {
            // The ground just ends there. Nobody slows down for that.
            return Plan {
                to: from + dir * far,
                holds: false,
                top: treads[count - 1].top,
                length: far,
            };
        };
        let length = place(on);
        let to = from + dir * length;
        let y = match self.below(queries, to) {
            Below::Ground(y) => y,
            _ => treads[on].y,
        };
        Plan {
            to: self.fit(queries, to.with_y(y)),
            holds: true,
            top: treads[on].top,
            length,
        }
    }

    /// Lifts the feet and puts them down.
    fn tread(&mut self, queries: &QueryPipeline, wish: Vec3, dt: f32) {
        let size = self.size;
        // A wall takes away some of the speed that they want, but waiting for their feet doesn't.
        let going = self.way;
        let speed = going.length() / size;
        let is_idle = speed < 0.1 || wish.length() < 0.1 * size;
        let step = going.normalize_or_zero() * (self.step(speed) * size);
        if is_idle {
            self.step_lasts = QUICKEST[0];
            self.stands_for = STANDS - EARLY;
            // The next step starts at once.
            let first = self.trailing(wish);
            self.phase = (self.stands_for + 0.5 * first as f32).fract();
        } else {
            self.phase = (self.phase + dt / (2.0 * self.step_lasts)).fract();
        }
        for n in 0..2 {
            // A foot comes down at 0.
            let turn = self.turns()[n];
            let foot = self.feet[n];
            let Some(mut swing) = foot.swing else {
                let gap = foot.at - self.spread(n) - self.at;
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
                // The first step begins with both side by side, so the other foot is due early.
                let trails = -gap.dot(going.normalize_or_zero()) > REACH * size;
                let is_due = !is_idle && other_stands && trails && turn < self.stands_for;
                if is_due {
                    self.phase = (self.phase + self.stands_for - turn).fract();
                }
                let lifts = if is_idle {
                    let home = self.beside(n) + self.track(n);
                    let off = (foot.at - home).with_y(0.0).length();
                    let twisted = turn_between(foot.yaw, self.yaw).abs() > 0.6;
                    other_stands && (off > SETTLES_FROM * size || twisted)
                } else {
                    is_due || (self.stands_for..0.5 + 0.5 * self.stands_for).contains(&turn)
                };
                if beyond || !held || lifts {
                    self.feet[n].swing = Some(Swing {
                        from: foot.at,
                        plan: self.settle(queries, n, self.at),
                        share: 0.0,
                        wanted: Vec3::ZERO,
                        age: PLAN_LASTS,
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
            swing.age += 1;
            let is_new = swing.age >= PLAN_LASTS || swing.wanted.distance(step) > 0.05 * size;
            if (swing.share < 0.65 && (is_new || is_idle)) || !swing.plan.holds {
                (swing.age, swing.wanted) = (0, step);
                swing.plan = if is_idle {
                    self.stop(queries, n)
                } else {
                    self.look_ahead(queries, n, step, speed > RUNS)
                };
            }
            if !is_idle {
                let length = swing.plan.length / size;
                self.step_lasts = (length / speed).clamp(self.quickest(speed), SLOWEST);
                self.stands_for = (REACH / length.max(0.1)).min(STANDS) - EARLY;
            }
            let was = swing.share;
            swing.share += (1.0 - swing.share) * (dt / left.max(dt)).min(1.0);
            self.swing(queries, n, swing, was, is_idle, dt);
        }
        let holds = |foot: &Foot| foot.swing.is_none_or(|swing| swing.plan.holds);
        if self.feet.iter().any(holds) {
            (self.in_air, self.fall) = (0.0, 0.0);
        } else {
            self.in_air += dt;
            self.fall = 0.0;
        }
    }

    /// How far the legs are from each other, in metres for the usual size.
    fn between_legs(&self) -> f32 {
        let parts = self.footing().map(|leg| {
            let [heel, ball] = FOOT.map(|p| leg.ankle + leg.turn * p * self.size);
            [(leg.hip, leg.knee), (leg.knee, leg.ankle), (heel, ball)]
        });
        let [right, left] = parts;
        let mut least = f32::INFINITY;
        for (one, thick) in right.into_iter().zip(THICK) {
            for (other, as_thick) in left.into_iter().zip(THICK) {
                let gap = apart(one, other) / self.size - thick - as_thick;
                least = least.min(gap);
            }
        }
        least
    }

    /// Moves a foot that is in the air to its side if its leg would go through the other one.
    fn uncross(&mut self) {
        for _ in 0..UNCROSSES {
            let missing = APART - self.between_legs();
            if missing <= 1e-3 {
                break;
            }
            let in_air = [0, 1].map(|n| self.feet[n].swing.is_some() || !self.is_held());
            let share = if in_air == [true; 2] { 0.5 } else { 1.0 };
            for n in (0..2).filter(|&n| in_air[n]) {
                self.feet[n].at += side(self.yaw, n) * (1.5 * missing * share * self.size);
            }
            if in_air == [false; 2] {
                break;
            }
        }
    }

    /// Moves a foot that is in the air, or just came down, back from a wall that its heel or its toes would go into.
    fn keep_out(&mut self, queries: &QueryPipeline) {
        let ball = Ball::new((THICK[2] - 0.5 * BACK) * self.size);
        for n in 0..2 {
            let foot = self.feet[n];
            // What somebody pulls comes after them, and pushes along a foot that still stands.
            let is_followed = self.heave.wants < 0.0;
            if foot.swing.is_none() && !foot.landed && self.is_held() && !is_followed {
                continue;
            }
            let turn = self.footing()[n].turn;
            // A little above the sole, so that the ground isn't in the way.
            let ends = FOOT.map(|p| turn * (p + Vec3::Y * (ANKLE + BACK)) * self.size);
            let is_free = |back: Vec3| {
                ends.iter().all(|end| {
                    let place = Pose::from_translation(foot.at + end + back);
                    queries.intersect_shape(place, &ball).next().is_none()
                })
            };
            let way = (self.at - foot.at).with_y(0.0).normalize_or_zero() * (BACK * self.size);
            let most = if self.squat.share() > 0.0 {
                MOST_BACK_CROUCHED
            } else {
                MOST_BACK
            };
            let steps = (most / BACK) as usize;
            let back = (0..=steps).map(|n| way * n as f32);
            if let Some(back) = back.into_iter().find(|&back| is_free(back)) {
                self.feet[n].at += back;
            }
        }
    }

    /// Whether there is room for the knee if this foot is here.
    fn has_room(&self, queries: &QueryPipeline, n: usize, at: Vec3) -> bool {
        let hip = self.hip(n);
        let (knee, ankle) = bend(
            hip,
            at + Vec3::Y * (ANKLE * self.size),
            self.knees_to(),
            self.size,
        );
        let ball = Ball::new(THICK[1] * self.size);
        [knee, (knee + ankle) * 0.5].into_iter().all(|p| {
            let place = Pose::from_translation(p);
            queries.intersect_shape(place, &ball).next().is_none()
        })
    }

    /// The foot that is further behind.
    fn trailing(&self, wish: Vec3) -> usize {
        let along = |n: usize| (self.feet[n].at - self.at).dot(wish);
        usize::from(along(1) < along(0))
    }

    /// Lowers the body as far as the feet that stand need it to, as legs are only so long. So it goes up and down a
    /// little with each step, and a leg that is left behind on a stair holds it back until it is lifted.
    fn bend_knees(&mut self, dt: f32) {
        let leg = (THIGH + SHIN) * STRETCH;
        let standing = (0..2).filter(|&n| self.feet[n].swing.is_none());
        let needs = standing.map(|n| {
            let hip = self.at + side(self.yaw, n) * (HIP[0] * self.size);
            let gap = (self.feet[n].at - hip) / self.size;
            let far = gap.with_y(0.0).length().min(0.9 * leg);
            HIP[1] - gap.y - ANKLE - (leg * leg - far * far).sqrt()
        });
        let needs = needs.fold(0.0, f32::max).min(0.3);
        let low = self.squat.lower() + self.leap.lower() + self.heave.lower();
        let low = low.min(LOWEST);
        let needs = needs.max(low);
        let was = self.crouch;
        self.crouch += (needs - was) * (10.0 * dt).min(1.0);
        // On rubble a foot can suddenly be much lower. Then its leg is too short for a moment.
        self.crouch = self.crouch.max(needs.min(was + BENDS * dt));
    }

    /// Moves a foot through the air, and puts it down where it meets the ground.
    fn swing(
        &mut self,
        queries: &QueryPipeline,
        n: usize,
        swing: Swing,
        was: f32,
        is_idle: bool,
        dt: f32,
    ) {
        let size = self.size;
        let Swing {
            from, plan, share, ..
        } = swing;
        let mut foot = self.feet[n];
        // Along the ground, it goes on from where it is, as its plan may have changed.
        let across = |share: f32| {
            let share = (share / 0.92).min(1.0);
            0.7 * share + 0.3 * ease(share)
        };
        let left = 1.0 - across(was);
        let level = if left > 1e-3 {
            foot.at.lerp(plan.to, (across(share) - across(was)) / left)
        } else {
            plan.to
        };
        let skims = self.squat.lifts();
        let lift = if is_idle { 0.4 } else { skims } * self.style.lift * size;
        let top = (plan.top.max(from.y).max(plan.to.y) + lift)
            .min(self.at.y + HIGHEST_LIFT * size)
            .max(plan.to.y + 0.05 * size);
        let raised = from.y + (top - from.y) * maths::sin((share * PI * 1.25).min(FRAC_PI_2));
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
        // A knee that is lifted in front of a wall would go into it.
        let low = ground.unwrap_or(plan.to.y).min(y);
        if y > low + 0.02 * size && !self.has_room(queries, n, level.with_y(y)) {
            let lower = LOWER.map(|share| low + (y - low) * share);
            let free = lower
                .into_iter()
                .find(|&y| self.has_room(queries, n, level.with_y(y)));
            y = free.unwrap_or(low);
        }
        (foot.at, foot.swing) = (level.with_y(y), swing);
        self.feet[n] = foot;
    }

    /// While they are in the air, the legs hang down until there is ground.
    fn hang(&mut self, queries: &QueryPipeline, dt: f32) {
        let size = self.size;
        self.in_air += dt;
        let low = self.squat.lower();
        self.leap.fly(dt);
        let is_released = self.leap.released() > 0.0;
        let quickly = if is_released { STRETCHES } else { GIVES_WAY };
        self.crouch -= (self.crouch - low) * (quickly * dt).min(1.0);
        for n in 0..2 {
            // One leg ahead of the other.
            let leads = if n == 0 { 0.25 } else { -0.2 };
            let to = if is_released {
                // Pushed off, they hang straight down.
                side(self.yaw, n) * TRACK - ahead(self.yaw) * 0.08
            } else {
                side(self.yaw, n) * TRACK + ahead(self.yaw) * leads + Vec3::Y * 0.12
            };
            let to = self.at + to * size;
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
        self.crouch = (self.crouch - 0.02 * self.fall / size.sqrt()).clamp(0.0, low.max(0.3));
        self.at.y = ground.y;
        self.ground = ground.y;
        self.landed = -self.fall;
        (self.in_air, self.fall) = (0.0, 0.0);
        self.leap = Leap::default();
        for n in 0..2 {
            let plan = self.settle(queries, n, self.at);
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

    /// The joint that a leg hangs from.
    fn hip(&self, n: usize) -> Vec3 {
        let [wide, high] = HIP;
        let up = Vec3::Y * ((high - self.crouch) * self.size);
        self.at + side(self.yaw, n) * (wide * self.size) + up + self.sits_back()
    }

    /// Where the legs are, with their knees ahead of them.
    pub fn footing(&self) -> [Footing; 2] {
        let size = self.size;
        std::array::from_fn(|n| {
            let foot = &self.feet[n];
            let hip = self.hip(n);
            let sole = foot.at + Vec3::Y * (ANKLE * size);
            let (knee, ankle) = bend(hip, sole, self.knees_to(), size);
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
    pub(crate) fn tilt(&self, n: usize) -> f32 {
        let foot = &self.feet[n];
        if !self.is_held() {
            return 0.5 + 0.4 * self.leap.released();
        }
        let Some(swing) = foot.swing else { return 0.0 };
        // Only as far as there is room for the toes.
        let above = (foot.at.y - swing.from.y).max(0.0) / self.size;
        let down = 0.55 * (above / 0.2).min(1.0) * (1.0 - ease(swing.share / 0.6));
        down - 0.2 * maths::sin(swing.share * TAU * 0.5) * ease((swing.share - 0.4) / 0.3)
    }
}

#[cfg(test)]
mod tests;
