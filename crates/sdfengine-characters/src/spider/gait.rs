//! Her steps. A foot that has fallen too far behind is pulled in towards the body and reaches out again in an arc, and
//! whatever it touches there is its new footing: the ground, a wall, a ceiling, or the far side of an edge. The
//! body goes where its feet are. It is as high above each of them as when she stands, and tilted as they are: if those
//! on one side stand higher, that side goes up. So she climbs walls without knowing what a wall is.

use super::{
    Place,
    grip::FLOOR,
    limbs::{Limbs, SINKS},
    rig::{Leg, Rig},
};
use glam::{Quat, Vec3};
use sdfengine_core::{maths, random::Random, strings::Grasp};
use std::f32::consts::PI;

/// These lengths and speeds are for a body that is this high above the ground, in metres, and grow with it.
const USUAL_HEIGHT: f32 = 1.36;
/// When each leg of `LEGS` steps, as a share of a whole round of steps. Spiders walk on two sets of four that take turns:
/// the first and third legs of one side go with the second and fourth of the other, so that legs next to each other
/// and across from each other are never in the air together. Within a set they go one after another from the back to
/// the front, which looks like a wave along her side.
/// See Weihmann 2013 (doi 10.1371/journal.pone.0065788) and Silva-Pereyra et al. 2019 (doi 10.7717/peerj.7748).
const ORDER: [f32; 8] = [0.68, 0.12, 0.56, 0.0, 0.5, 0.06, 0.62, 0.18];
/// Her body gets this far in a round. Spiders take quicker steps to go faster, and hardly any longer ones.
const STRIDE: f32 = 1.4;
/// A leg is in the air for this share of a round, so there are four or five on the ground at any time.
const SWINGS: f32 = 0.38;
/// While she stands still, feet that are off by more than this are put right, at this many rounds in a second.
const SETTLES: f32 = 0.3;
const SETTLING: f32 = 0.6;
/// A foot this close to its place needs no step.
const CLOSE: f32 = 0.1;
/// Only a foot whose leg is stretched this far, as a share of its reach, doesn't wait for its turn. All others do, also
/// after a step that came out short: the next round is another try.
const TAUT: f32 = 0.97;
/// But with this many feet on something or fewer, all that dangle look for a hold right away.
const FEW: usize = 4;
/// It stays where it is rather than step to a place that is no further away than this.
const SHORTEST: f32 = 0.35;
/// How long a step takes at least and at most, in seconds.
const LASTS: [f32; 2] = [0.3, 0.8];
/// How far ahead of its place a foot is put down at most.
const AHEAD: f32 = 0.75;
/// How close to the hip a foot is pulled in on its way, how high above the hip, and how high above its new place
/// it is stretched out before it comes down.
const TUCKS: f32 = 1.5;
const TUCK_HEIGHT: f32 = 1.1;
const REACHES_OVER: f32 = 1.3;
/// The foot joint curls in by this much more as the foot is lifted, in radians, is this straight while the leg reaches
/// up and out, and curls in again until the foot touches something. The shares of a step say when it unfolds and when
/// it folds.
const CURLS_IN: f32 = 0.35;
const STRAIGHT: f32 = 0.0;
const UNFOLDS: [f32; 2] = [0.1, 0.35];
const FOLDS: [f32; 2] = [0.6, 0.95];
/// How quickly that joint follows: this share of the way in a second.
const BENDS: f32 = 14.0;
/// The same for a foot that came down and goes back to how it stands.
const SETTLES_DOWN: f32 = 5.0;
/// How fast the joints of a leg with nothing to stand on turn, in radians a second.
const HOMEWARD: f32 = 3.0;
/// On a detour, a foot stays this far out from the hip, and not higher above it than this, in metres.
const CLOSEST: f32 = 0.5;
const HIGHEST: f32 = 1.3;
/// How far a foot leans in to grip a surface that faces away from her, in radians.
const GRIPS: f32 = 0.5;
/// After so many seconds of something in its way, a foot in the air settles for a shorter step, and one on the ground
/// takes a step out of turn.
const SETTLES_FOR_LESS: f32 = 0.1;
const MAKES_WAY: f32 = 0.2;
/// A leg that stands around a corner so that it would be in there tries to curl its foot by this much more or less. If
/// none of that helps for so many seconds, it lets go.
const OTHER_CURLS: [f32; 6] = [0.1, -0.1, 0.3, -0.3, 0.7, -0.7];
const LETS_GO: f32 = 0.1;
/// What it tries in a single step, as its parts have to keep up with that.
const CURLS_BY: [f32; 5] = [0.0, 0.04, -0.04, 0.08, -0.08];
/// A leg in the air gets out of the way of a wall at most this fast, in metres a second, and so much
/// faster while she falls. She walks on more slowly if one
/// of them is in something by more than the first of these, in metres, and waits at the second.
const GETS_OUT: f32 = 4.0;
const FALLING: f32 = 3.0;
const TRIES: usize = 3;
/// Her body doesn't push a leg into something if it is in the air, nor further than the last of those if it stands.
/// But after waiting for so long it pushes on for a moment, both in seconds, so that she never gets stuck for good.
const PATIENCE: f32 = 1.5;
const PUSHES_ON: f32 = 0.7;
const WAITS_FOR: [f32; 2] = [0.03, 0.12];
/// A foot in the air that runs into something feels its way on from there, or it would bounce back and forth: each time it
/// slows down to this share of its speed, but not below the second. It takes so many seconds to get back to full speed.
const SLOWS_TO: f32 = 0.6;
const FEELS_AT: f32 = 0.2;
const SPEEDS_UP: f32 = 0.2;
/// Its step goes on at no less than this share of the usual speed meanwhile, or it would hang there half done.
const GOES_ON_AT: f32 = 0.6;
/// How quickly walls that come close push her body away: this share of the way in a second.
const STEADIES: f32 = 10.0;
/// At the end of its arc a foot looks for its footing no longer than this, in seconds.
const REACHES_FOR: f32 = 0.2;
/// A leg that can't get all the way up doesn't wait for that any longer than this, in seconds.
const WAITS: f32 = 1.5;
/// A foot comes down from this much further out than where it will stand, so that it closes in on it.
const FROM_OUTSIDE: f32 = 0.6;
/// If there is nothing within reach along the arc, it curls in deeper: along arcs that are this much smaller.
const DEEPER: [f32; 4] = [1.0, 0.85, 0.65, 0.45];
/// A foot in the air passes the hip at least this far out, and moves at most this fast as she sees it, in metres and
/// metres a second.
const PASSES: f32 = 0.7;
const FASTEST: f32 = 7.0;
/// Where it feels for something to stand on, as an arc from above the hip to below the body: how far out, as a
/// share of the way to its place, and how high above the hip.
const FEELS: [(f32, f32); 7] = [
    (0.3, 0.5),
    (0.8, 1.15),
    (1.15, 0.9),
    (1.3, 0.1),
    (1.1, -1.9),
    (0.75, -2.6),
    (0.1, -2.6),
];
/// A foot goes this share of the way to where the next leg would start, to either side, so that they don't get in each
/// other's way. Between the two front legs is the neck, and between the two at the back the abdomen: there it is this
/// angle at most, in radians.
const SIDEWAYS: f32 = 0.42;
const TO_THE_MIDDLE: f32 = 0.15;
/// One that is this share of that way off has to step right away.
const BESIDE: f32 = 1.0;
/// How many feet can be in the air at the same time.
const MOST_IN_AIR: usize = 4;
/// She needs this many on something to get hold of it, and to hold on once something tore at her. Left alone, she clings
/// to what she has with a single one, and waits for the others to find something.
const HOLDS_ON: usize = 3;
/// With fewer feet on something than this she slows down.
const CAREFUL: usize = 6;
/// The body goes to where its feet have it at this pace: this share of the way in a second. Along the way that
/// she walks, and away from the ground.
const FOLLOWS: f32 = 2.5;
const RISES: f32 = 6.0;
/// She slows down when her body is this far ahead of her feet.
const LEADS: f32 = 1.2;
const TILTS: f32 = 3.5;
/// How high it is above what is right below it at least, as a share of how high it is when she stands.
const CLEARS: f32 = 0.9;
/// The body keeps this far from everything, from its middle.
const ROOM: f32 = 1.0;
/// How far off its surface a foot may be before it isn't on it any more.
const SLIPS: f32 = 0.2;
/// A blow can bend a leg so that her own body is in its way whichever way it goes. If a foot in the air hasn't got
/// further than this for so many seconds, in metres, it may pass through other parts of her on its way home, for no
/// longer than the last of these.
const HARDLY_MOVES: f32 = 0.25;
const LOST_FOR: f32 = 2.5;
const GETS_BACK_IN: f32 = 1.5;
/// A foot comes off what it is on if its leg is this far from there, in metres.
const LEFT_BEHIND: f32 = 0.4;
/// A foot that was torn off something doesn't look for another hold for this long, in seconds.
const TORN_FOR: f32 = 0.4;
/// While she is loose she only steps on what faces her this much, as the cosine of an angle. So on her back, the floor
/// behind her is nothing to stand on.
const FACES: f32 = -0.1;
/// While she is loose her legs wave about this place for the tip, as how far out from the hip and above it, and by so
/// much out, up and to the side. At most this fast, in metres a second.
const WAVES_AT: (f32, f32) = (1.3, 0.35);
const WAVES_BY: [f32; 3] = [0.45, 0.8, 0.5];
const WAVES: f32 = 5.0;
/// How quickly they do that, in radians a second, for two waves that hardly ever meet. That looks like panic.
const PANIC: [f32; 2] = [7.3, 11.9];

/// She holds on to a thread that her foot would pass within this distance of, in metres. It reaches over to that, so this
/// is how wide the gaps of a web can be: twice as much.
const HOOKS: f32 = 0.75;
/// A surface in the same place as a thread comes first, unless the thread is closer than this, in metres.
const ON_THREAD: f32 = 0.2;

/// How quickly her body gets to the speed that she wants, as a share of what is missing in each second.
const HURRY: f32 = 10.0;

/// What a foot stands on, if that can move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum On {
    /// A body, by its id, with the place and the normal as that sees it.
    Body(u32, Vec3, Vec3),
    Thread(Grasp),
}

/// Something to stand on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Footing {
    pub at: Vec3,
    pub normal: Vec3,
    pub on: Option<On>,
    /// How well feet hold on to that, from 0 to 1 for as usual. Ice has next to nothing.
    pub sticks: f32,
}

impl Footing {
    /// The thread that she holds on to there, if it is one.
    pub fn thread(&self) -> Option<Grasp> {
        match self.on {
            Some(On::Thread(grasp)) => Some(grasp),
            _ => None,
        }
    }
}

/// What she can feel of the world around her.
pub(super) trait Ground {
    /// The first surface on the way from one point to another.
    fn between(&self, from: Vec3, to: Vec3) -> Option<Footing>;
    /// The threads that come this close to the way from one point to another, and how far they are from that. The closest
    /// comes first. What counts is where they come closest.
    fn threads(&self, from: Vec3, to: Vec3, reach: f32) -> Vec<(f32, Footing)>;
    /// How far a point is from the nearest surface, or how deep it is in something if that is below zero.
    fn gap(&self, at: Vec3) -> f32;
    /// Where something that she stood on is now, or nothing if it is gone.
    fn moved(&self, footing: &Footing) -> Option<Footing>;
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Foot {
    On(Footing),
    /// On its way from here to there. The number goes from 0 to 1, and the last one is how long that takes.
    Steps {
        from: Vec3,
        to: Footing,
        share: f32,
        lasts: f32,
    },
    /// Found nothing to stand on, and is held up until its next turn. Or isn't there.
    Dangles,
}

/// Where she wants to go, as she sees it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Wish {
    /// To the front, in metres a second.
    pub speed: f32,
    /// To her left, in radians a second.
    pub turn: f32,
}

#[derive(Clone, Debug)]
pub(super) struct Gait {
    /// Her body: where its middle is, and how it is turned. She faces +z then.
    pub body: Place,
    pub feet: Vec<Foot>,
    /// Where each tip is now, in the world.
    pub tips: Vec<Vec3>,
    /// How far each foot joint curls in, in radians.
    pub curls: Vec<f32>,
    /// How far she is in her round of steps, from 0 to 1, and whose turn it is.
    round: f32,
    due: Vec<bool>,
    random: Random,
    /// For how long something was in the way of each leg, in seconds.
    blocked: Vec<f32>,
    /// For how long a part of each leg was inside of something, and how long it is held up already, in seconds.
    sunk: Vec<f32>,
    /// How deep that is, in metres.
    pub depths: Vec<f32>,
    /// For how long her body waited for that, in seconds. Below zero, it pushes on for that long.
    waited: f32,
    held_up: Vec<f32>,
    /// For how long each foot has been at the end of its arc, in seconds.
    reached: Vec<f32>,
    /// Which ones made do with a shorter step because of that.
    has_settled: Vec<bool>,
    /// Which legs she still has.
    pub has: Vec<bool>,
    /// How fast each foot in the air goes, as a share of its usual speed. See `SLOWS_TO`.
    paces: Vec<f32>,
    /// For how much longer each foot is no use after it was torn off, in seconds.
    torn: Vec<f32>,
    /// Where each foot in the air has hardly moved from, as her body sees it, and for how long, in seconds. See
    /// `LOST_FOR`.
    lost: Vec<(Vec3, f32)>,
    velocity: Vec3,
    /// What keeps her body out of whatever is close to it, in metres.
    pushed: Vec3,
    /// How much bigger than usual she is.
    size: f32,
    /// Whether nothing holds her, and whether her feet look for something then. For how long her legs waved, in seconds.
    is_falling: bool,
    pub can_catch: bool,
    waved: f32,
    /// Whether she is still where the level has put her.
    is_new: bool,
}

/// How straight the last joint of a leg is to be at this share of a step, from 0 to 1.
fn straightens(share: f32) -> f32 {
    let eased = |[from, to]: [f32; 2]| {
        let t = ((share - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    eased(UNFOLDS) * (1.0 - eased(FOLDS))
}

/// How far to the side something is from where a leg points when she stands, as an angle about y.
fn angle_from(rig: &Rig, n: usize, way: Vec3) -> f32 {
    let out = rig.legs[n].out;
    maths::atan2(out.cross(way).y, out.dot(way))
}

/// How far a foot can go to both sides, as such an angle: this share of the way to where the next leg points.
fn sides(rig: &Rig, n: usize, share: f32) -> [f32; 2] {
    let count = rig.legs.len();
    let mut sides = [-PI, PI];
    for next in [(n + 1) % count, (n + count - 1) % count] {
        let out = rig.legs[next].out;
        let to = angle_from(rig, n, out);
        let room = if out.x * rig.legs[n].out.x < 0.0 {
            TO_THE_MIDDLE * share / SIDEWAYS
        } else {
            share * to.abs()
        };
        sides[usize::from(to > 0.0)] = room.copysign(to);
    }
    sides
}

/// Turns a place for a foot, as her body sees it, to where that leg doesn't get in the way of those next to it.
fn in_its_place(rig: &Rig, n: usize, foot: Vec3) -> Vec3 {
    let hip = rig.legs[n].joints[0];
    let way = foot - hip;
    let [least, most] = sides(rig, n, SIDEWAYS);
    let is = angle_from(rig, n, way);
    hip + Quat::from_rotation_y(is.clamp(least, most) - is) * way
}

fn turn_towards(from: Quat, up: Vec3, share: f32) -> Quat {
    let now = from * Vec3::Y;
    // Exactly upside down, she rolls to the front.
    let way = if now.dot(up) < -0.999 {
        Quat::from_axis_angle(from * Vec3::X, std::f32::consts::PI)
    } else {
        Quat::from_rotation_arc(now, up)
    };
    (Quat::IDENTITY.slerp(way, share.min(1.0)) * from).normalize()
}

impl Gait {
    pub fn new(rig: &Rig, body: Place) -> Self {
        let tips: Vec<Vec3> = rig.legs.iter().map(|leg| body * leg.joints[4]).collect();
        let normal = body.rotation * Vec3::Y;
        let foot = |&at: &Vec3| {
            Foot::On(Footing {
                at,
                normal,
                on: None,
                sticks: 1.0,
            })
        };
        Self {
            body,
            feet: tips.iter().map(foot).collect(),
            has: vec![true; tips.len()],
            curls: rig.legs.iter().map(|leg| leg.curl).collect(),
            round: 0.0,
            due: vec![false; tips.len()],
            random: Random::default(),
            blocked: vec![0.0; tips.len()],
            has_settled: vec![false; tips.len()],
            sunk: vec![0.0; tips.len()],
            depths: vec![0.0; tips.len()],
            waited: 0.0,
            held_up: vec![0.0; tips.len()],
            reached: vec![0.0; tips.len()],
            paces: vec![1.0; tips.len()],
            torn: vec![0.0; tips.len()],
            tips,
            lost: vec![(Vec3::ZERO, 0.0); rig.legs.len()],
            velocity: Vec3::ZERO,
            pushed: Vec3::ZERO,
            size: rig.height / USUAL_HEIGHT,
            is_falling: false,
            can_catch: true,
            waved: 0.0,
            is_new: true,
        }
    }

    /// The feet that are on something right now.
    pub fn stands_on(&self) -> Vec<(usize, Footing)> {
        let feet = self.feet.iter().enumerate();
        feet.filter_map(|(n, foot)| match foot {
            Foot::On(footing) => Some((n, *footing)),
            _ => None,
        })
        .collect()
    }

    /// Has a foot torn off what it is on.
    pub fn let_go(&mut self, leg: usize) {
        self.feet[leg] = Foot::Dangles;
        self.torn[leg] = TORN_FOR;
    }

    /// While she is loose, something else says where her body is and how fast that goes. Her legs come along.
    pub fn carry(&mut self, body: Place, velocity: Vec3) {
        for (tip, foot) in self.tips.iter_mut().zip(&self.feet) {
            if !matches!(foot, Foot::On(_)) {
                *tip = body * self.body.inverse_transform_point(*tip);
            }
        }
        (self.body, self.velocity) = (body, velocity);
    }

    /// Slides along the floor by this much, and her feet with her. Returns the surface of a wall that is in the way, and then
    /// stays where she is. A foot that slides over an edge has nothing to stand on any more.
    pub fn slide(&mut self, by: Vec3, ground: &impl Ground) -> Option<Vec3> {
        let middle = self.body.translation;
        let ahead = by.normalize_or_zero() * (ROOM * self.size);
        let feet = self.feet.iter().filter_map(|foot| match foot {
            Foot::On(footing) => Some(footing.at + footing.normal * (SLIPS * self.size)),
            _ => None,
        });
        let wall = (feet.map(|at| (at, at + by)))
            .chain([(middle, middle + ahead + by)])
            .find_map(|(from, to)| ground.between(from, to));
        if let Some(wall) = wall {
            return Some(wall.normal);
        }
        self.body.translation += by;
        for (foot, tip) in self.feet.iter_mut().zip(&mut self.tips) {
            *tip += by;
            match foot {
                Foot::On(footing) => {
                    let (at, off) = (footing.at + by, footing.normal * (SLIPS * self.size));
                    *foot = match ground.between(at + off, at - off) {
                        Some(found) => {
                            *tip = found.at;
                            Foot::On(found)
                        }
                        None => Foot::Dangles,
                    };
                }
                Foot::Steps { from, to, .. } => {
                    *from += by;
                    let (at, off) = (to.at + by, to.normal * (SLIPS * self.size));
                    *to = ground.between(at + off, at - off).unwrap_or(*to);
                }
                Foot::Dangles => {}
            }
        }
        None
    }

    /// How fast her body moves, in metres a second for the usual size.
    pub fn pace(&self) -> f32 {
        self.velocity.length() / self.size
    }

    pub fn is_falling(&self) -> bool {
        self.is_falling
    }

    /// How many legs that she has find nothing to stand on.
    pub fn dangling(&self) -> usize {
        let dangles = |(foot, has): (&Foot, &bool)| *has && matches!(foot, Foot::Dangles);
        (self.feet.iter().zip(&self.has))
            .filter(|&pair| dangles(pair))
            .count()
    }

    /// Where a foot stands, or will in a moment.
    fn footing(&self, leg: usize) -> Option<Footing> {
        match self.feet[leg] {
            Foot::On(footing) | Foot::Steps { to: footing, .. } if self.has[leg] => Some(footing),
            _ => None,
        }
    }

    /// Looks for something to stand on along the arc that a leg can reach, around `place`, and closer in if that finds
    /// nothing, or if the leg would be in something there. Without `limbs` that doesn't matter.
    fn feel(
        &self,
        rig: &Rig,
        limbs: Option<&Limbs>,
        n: usize,
        body: Place,
        place: Vec3,
        ground: &impl Ground,
    ) -> Option<Footing> {
        let leg = &rig.legs[n];
        let hip = leg.joints[0];
        let to = body.inverse_transform_point(place);
        let level = (to - hip).with_y(0.0);
        let along = |deeper: f32| {
            let mut from = body * hip;
            let accepts = |found: &Footing| {
                let is_near = found.at.distance(body * hip) < leg.reach() * 0.95;
                let is_astray = self.is_astray(rig, n, body.inverse_transform_point(found.at));
                let fits = || limbs.is_none_or(|limbs| self.fits(leg, limbs, body, *found, ground));
                is_near && !is_astray && fits()
            };
            // The thread that it came closest to so far, and how close.
            let mut thread: Option<(f32, Footing)> = None;
            for (out, up) in FEELS {
                let next = hip + (level * out + Vec3::Y * (up * self.size)) * deeper;
                let next = body * next;
                // The first thing in the way, so that she doesn't step through a wall that is right next to her.
                let surface = ground.between(from, next);
                let end = surface.map_or(next, |found| found.at);
                let threads = ground.threads(from, end, HOOKS * self.size);
                let closer = (threads.into_iter())
                    .take_while(|(far, _)| thread.is_none_or(|(best, _)| *far < best))
                    .find(|(_, found)| accepts(found));
                // Once it gets further away from one again, that is the one.
                if let (Some((_, found)), None) = (thread, closer) {
                    return Some(found);
                }
                thread = closer.or(thread);
                if let Some(found) = surface {
                    let is_closer = |far: f32| far < ON_THREAD * self.size;
                    let thread = thread.filter(|(far, _)| is_closer(*far) || !accepts(&found));
                    return match thread {
                        Some((_, thread)) => Some(thread),
                        None => accepts(&found).then_some(found),
                    };
                }
                from = next;
            }
            thread.map(|(_, found)| found)
        };
        DEEPER.into_iter().find_map(along)
    }

    /// Whether a leg can stand there without being in anything, however it curls its foot for that.
    fn fits(
        &self,
        leg: &Leg,
        limbs: &Limbs,
        body: Place,
        footing: Footing,
        ground: &impl Ground,
    ) -> bool {
        let tip = body.inverse_transform_point(footing.at);
        let usual = self.grips(leg, body, tip, footing);
        let mut curls = std::iter::once(0.0).chain(OTHER_CURLS);
        curls.any(|other| {
            let curl = leg.fitting(tip, usual + other);
            limbs.is_clear(leg, (tip, curl), body, ground)
        })
    }

    /// Lets go of what is gone or out of reach, and follows what moves.
    fn check_feet(&mut self, rig: &Rig, ground: &impl Ground) {
        for (n, leg) in rig.legs.iter().enumerate() {
            if !self.has[n] {
                self.feet[n] = Foot::Dangles;
                continue;
            }
            let hip = self.body * leg.joints[0];
            let still = |footing: &Footing| {
                if self.is_new {
                    // Put on a web, she holds on to the threads that are closest to where her feet are.
                    let mut near = ground.threads(footing.at, footing.at, HOOKS * self.size);
                    near.retain(|(_, found)| found.at.distance(hip) < leg.reach());
                    if let Some((_, found)) = near.first() {
                        return Some(*found);
                    }
                }
                let now = ground.moved(footing)?;
                if now.thread().is_some() {
                    return (now.at.distance(hip) < leg.reach()).then_some(now);
                }
                let off = now.normal * (SLIPS * self.size);
                let found = ground.between(now.at + off, now.at - off)?;
                (found.at.distance(hip) < leg.reach()).then_some(found)
            };
            self.feet[n] = match self.feet[n] {
                Foot::On(footing) => still(&footing).map_or(Foot::Dangles, Foot::On),
                Foot::Steps {
                    from,
                    to,
                    share,
                    lasts,
                } => match ground.moved(&to) {
                    Some(to) => Foot::Steps {
                        from,
                        to,
                        share,
                        lasts,
                    },
                    None => Foot::Dangles,
                },
                Foot::Dangles => Foot::Dangles,
            };
        }
    }

    /// How far a foot is from where it would stand.
    fn off(&self, rig: &Rig, leg: usize) -> f32 {
        let place = self.body * rig.legs[leg].joints[4];
        self.tips[leg].distance(place) / self.size
    }

    /// Whether a leg is about to be too short for the foot that it stands on.
    fn is_taut(&self, rig: &Rig, leg: usize) -> bool {
        let hip = self.body * rig.legs[leg].joints[0];
        self.tips[leg].distance(hip) > TAUT * rig.legs[leg].reach()
    }

    /// Whether something is under her, or in front of another leg, as she sees it, and no place for the foot of this one.
    fn is_astray(&self, rig: &Rig, leg: usize, tip: Vec3) -> bool {
        let way = tip - rig.legs[leg].joints[0];
        let [least, most] = sides(rig, leg, BESIDE);
        let angle = angle_from(rig, leg, way);
        way.dot(rig.legs[leg].out) < 0.1 * self.size || angle < least || angle > most
    }

    /// Goes on with the round of steps, and says how many of those there are in a second now.
    fn take_turns(&mut self, rig: &Rig, wish: Wish, dt: f32) -> f32 {
        // As fast as the foot that has the longest way to go.
        let fastest = (rig.legs.iter())
            .map(|leg| {
                let at = leg.joints[4];
                let moves = Vec3::Z * wish.speed + Vec3::Y.cross(at / self.size) * wish.turn;
                moves.length()
            })
            .fold(0.0, f32::max);
        let is_settled = || {
            let mut on = (0..rig.legs.len()).filter(|&n| matches!(self.feet[n], Foot::On(_)));
            on.all(|n| self.off(rig, n) < SETTLES)
        };
        let pace = match fastest / STRIDE {
            pace if pace > SETTLING => pace,
            pace if pace > 0.05 || !is_settled() => SETTLING,
            _ => 0.0,
        };
        let last = self.round;
        self.round = (last + pace * dt).fract();
        for (due, leg) in self.due.iter_mut().zip(&rig.legs) {
            let since = |round: f32| (round - ORDER[leg.which]).rem_euclid(1.0);
            if since(self.round) < since(last) {
                *due = true;
            } else if since(self.round) > SWINGS {
                // It missed its turn.
                *due = false;
            }
        }
        pace
    }

    /// Starts the steps of those whose turn it is, and of those that can't wait.
    fn start_steps(
        &mut self,
        rig: &Rig,
        limbs: &Limbs,
        wish: Wish,
        pace: f32,
        ground: &impl Ground,
    ) {
        let count = rig.legs.len();
        let up = self.body.rotation * Vec3::Y;
        let velocity = |at: Vec3| {
            let out = at - self.body.translation;
            self.velocity + (up * wish.turn).cross(out)
        };
        let round = 1.0 / pace.max(0.1);
        let lasts = (SWINGS * round).clamp(LASTS[0], LASTS[1]);
        let held = (0..count).filter(|&n| self.footing(n).is_some()).count();
        let is_slipping = held <= FEW;
        let mut late: Vec<(f32, usize)> = (0..count)
            .filter(|&n| self.has[n] && self.torn[n] <= 0.0 && self.lost[n].1 < LOST_FOR)
            .filter_map(|n| match self.feet[n] {
                Foot::On(_) => {
                    let far = self.off(rig, n);
                    (self.is_taut(rig, n)
                        || self.is_astray(rig, n, self.body.inverse_transform_point(self.tips[n]))
                        || self.blocked[n] > MAKES_WAY
                        || self.sunk[n] > LETS_GO
                        || self.due[n] && far > CLOSE)
                        .then_some((far, n))
                }
                Foot::Dangles => {
                    let is_up = self.is_home(rig, n) || self.held_up[n] > WAITS;
                    (self.due[n] && is_up || is_slipping).then_some((f32::INFINITY, n))
                }
                Foot::Steps { .. } => None,
            })
            .collect();
        late.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (far, n) in late {
            // As others may just have let go.
            let on = (0..count).filter(|&n| self.footing(n).is_some()).count();
            let is_slipping = on <= FEW;
            let steps = |n: usize| matches!(self.feet[n], Foot::Steps { .. });
            let in_air = (0..count).filter(|&n| steps(n)).count();
            let next = [(n + 1) % count, (n + count - 1) % count];
            // Its neighbours hold her up while it is in the air.
            let waits = in_air >= MOST_IN_AIR || next.into_iter().any(steps);
            let is_urgent = far == f32::INFINITY
                || self.is_taut(rig, n)
                || self.blocked[n] > MAKES_WAY
                || self.sunk[n] > LETS_GO;
            if waits && !is_urgent {
                continue;
            }
            let leg = &rig.legs[n];
            let tip = self.body.inverse_transform_point(self.tips[n]);
            if matches!(self.feet[n], Foot::On(_)) && self.is_astray(rig, n, tip) {
                // First out of where the others are.
                self.feet[n] = Foot::Dangles;
                continue;
            }
            let speed = velocity(self.body * leg.joints[4]);
            // Where her body will be by then. The foot goes ahead of its place by half of what it falls behind until
            // its next step.
            let turn = Quat::from_axis_angle(up, wish.turn * lasts);
            let body = Place::from_parts(
                self.body.translation + self.velocity * lasts,
                turn * self.body.rotation,
            );
            let ahead =
                (speed * (round - lasts).max(0.0) * 0.5).clamp_length_max(AHEAD * self.size);
            let place = body.inverse_transform_point(body * leg.joints[4] + ahead);
            let place = body * in_its_place(rig, n, place);
            // Not over an edge, if there is something closer by. Before she falls, anything will do.
            let usual = self.body * leg.joints[4];
            let feel = |limbs| {
                self.feel(rig, limbs, n, body, place, ground)
                    .or_else(|| self.feel(rig, limbs, n, self.body, usual, ground))
            };
            let found = feel(Some(limbs)).or_else(|| is_slipping.then(|| feel(None))?);
            let found = found.filter(|to| !self.is_falling || to.normal.dot(up) > FACES);
            self.due[n] = false;
            self.blocked[n] = 0.0;
            self.sunk[n] = 0.0;
            self.held_up[n] = 0.0;
            self.reached[n] = 0.0;
            self.has_settled[n] = false;
            self.paces[n] = 1.0;
            self.feet[n] = match (found, self.feet[n]) {
                (Some(to), Foot::On(footing))
                    if !is_urgent && to.at.distance(footing.at) < SHORTEST * self.size =>
                {
                    Foot::On(footing)
                }
                (Some(to), _) => Foot::Steps {
                    from: self.tips[n],
                    to,
                    share: 0.0,
                    lasts,
                },
                // Better a bad footing than none, unless enough others hold her.
                (None, Foot::On(footing)) if !is_urgent || is_slipping => Foot::On(footing),
                (None, _) => Foot::Dangles,
            };
        }
    }

    /// Keeps a foot in the air from whipping past the hip: out to the side of her, and not too fast.
    fn after(&self, leg: &Leg, tip: Vec3, next: Vec3, share: f32, dt: f32) -> Vec3 {
        let seen = self.body.inverse_transform_point(next);
        let short = PASSES * self.size - (seen - leg.joints[0]).dot(leg.out);
        // Not at either end of the step, where it is wherever there is something to stand on.
        let aside = short.max(0.0) * maths::sin(std::f32::consts::PI * share).max(0.0);
        let next = next + self.body.rotation * leg.out * aside;
        tip + (next - tip).clamp_length_max(FASTEST * self.size * dt)
    }

    /// Moves the feet that are in the air. The first thing that one touches on its way down is where it stays.
    fn swing(&mut self, rig: &Rig, limbs: &mut Limbs, ground: &impl Ground, dt: f32) {
        let up = self.body.rotation * Vec3::Y;
        for (n, leg) in rig.legs.iter().enumerate() {
            let hip = self.body * leg.joints[0];
            match self.feet[n] {
                Foot::On(footing) => {
                    self.move_leg(rig, limbs, n, footing.at, ground, dt);
                    self.tips[n] = footing.at;
                }
                Foot::Dangles if self.is_falling => self.wave(rig, limbs, n, ground, dt),
                Foot::Dangles => self.go_home(rig, limbs, n, ground, dt),
                Foot::Steps {
                    from,
                    to,
                    share,
                    lasts,
                } => {
                    let passes = dt / lasts * self.paces[n].max(GOES_ON_AT);
                    let share = (share + passes).min(1.0);
                    let out = (to.at - hip).reject_from_normalized(up);
                    let out = out.normalize_or(self.body.rotation * leg.out);
                    let tucked = hip + (out * TUCKS + up * TUCK_HEIGHT) * self.size;
                    // From above, and from off the wall if that is what it is.
                    let above = (to.normal + up * 0.35).normalize_or(up) * REACHES_OVER;
                    let outside = out.reject_from_normalized(to.normal) * FROM_OUTSIDE;
                    let over = to.at + (above + outside) * self.size;
                    // Quickly in, and it slows down again before it touches.
                    let t = share * share * (3.0 - 2.0 * share);
                    let s = 1.0 - t;
                    let next = from * (s * s * s)
                        + tucked * (3.0 * s * s * t)
                        + over * (3.0 * s * t * t)
                        + to.at * (t * t * t);
                    let next = self.body.inverse_transform_point(next);
                    let next = self.body * leg.around(next, straightens(share));
                    let was = self.tips[n];
                    let to_go = self.after(leg, was, next, share, dt);
                    let is_free = self.move_leg(rig, limbs, n, to_go, ground, dt);
                    let now = self.tips[n];
                    // It doesn't go on while something is in the way.
                    let share = if is_free { share } else { share - passes };
                    self.blocked[n] = if is_free { 0.0 } else { self.blocked[n] + dt };
                    let has_come = is_free && share >= 1.0 && now.distance(next) < 0.05 * self.size;
                    let touched = if share > 0.5 {
                        let way = now - was;
                        let past = way.normalize_or_zero() * (0.03 * self.size);
                        ground.between(was, now + past)
                    } else {
                        None
                    };
                    self.feet[n] = match touched {
                        Some(touched) => Foot::On(touched),
                        None if has_come => Foot::On(to),
                        None => Foot::Steps {
                            from,
                            to,
                            share,
                            lasts,
                        },
                    };
                    if let Some(touched) = touched {
                        self.tips[n] = touched.at;
                    }
                    self.reached[n] += if share > 0.9 { dt * self.paces[n] } else { 0.0 };
                    if self.reached[n] > REACHES_FOR + 0.1 * lasts
                        && matches!(self.feet[n], Foot::Steps { .. })
                    {
                        // Its whole arc, and nothing there. It is held up, and tries again in the next round.
                        self.feet[n] = Foot::Dangles;
                    } else if self.blocked[n] > SETTLES_FOR_LESS {
                        self.settle_for_less(rig, limbs, n, ground);
                    }
                }
            }
        }
    }

    /// How far the foot joint curls in to hold on to something.
    fn grips(&self, leg: &Leg, body: Place, tip: Vec3, footing: Footing) -> f32 {
        let normal = body.rotation.inverse() * footing.normal;
        let inward = (leg.joints[0] - tip)
            .reject_from_normalized(normal)
            .normalize_or(-leg.out);
        let around = (1.0 - normal.y).clamp(0.0, 1.0);
        let leans = leg.leans + (GRIPS - leg.leans).max(0.0) * around;
        leg.curl_for(tip, inward * maths::sin(leans) - normal * maths::cos(leans))
    }

    /// How far the foot joint is to curl in for a tip that is there as her body sees it. On something, a foot leans as it
    /// does when she stands on level ground, and in towards her on the far side of an edge, to grip it. In the air it
    /// straightens as the leg reaches up and out, and curls in as it comes down.
    fn curl_of(&self, leg: &Leg, n: usize, tip: Vec3, dt: f32) -> f32 {
        let grips = |footing| self.grips(leg, self.body, tip, footing);
        let (curl, pace) = match self.feet[n] {
            Foot::On(footing) => (grips(footing), SETTLES_DOWN),
            Foot::Steps { to, share, .. } => {
                let folded = grips(to) + CURLS_IN;
                let straight = straightens(share);
                (folded + (STRAIGHT - folded) * straight, BENDS)
            }
            Foot::Dangles => (leg.curl + CURLS_IN, BENDS),
        };
        let curl = self.curls[n] + (curl - self.curls[n]) * (pace * dt).min(1.0);
        leg.fitting(tip, curl)
    }

    /// Moves a leg so that its tip gets there, if nothing is in the way. Otherwise it looks for a way past that.
    fn move_leg(
        &mut self,
        rig: &Rig,
        limbs: &mut Limbs,
        n: usize,
        to: Vec3,
        ground: &impl Ground,
        dt: f32,
    ) -> bool {
        let leg = &rig.legs[n];
        let from = self.body.inverse_transform_point(self.tips[n]);
        let to = self.body.inverse_transform_point(to);
        let stands = matches!(self.feet[n], Foot::On(_));
        let pace = if stands { 1.0 } else { self.paces[n] };
        let way = (to - from).clamp_length_max(if stands {
            f32::INFINITY
        } else {
            pace * FASTEST * self.size * dt
        });
        let to = from + way;
        let far = way.length().max(0.02 * self.size * pace);
        let aside = leg.out.cross(Vec3::Y);
        let mut any = || self.random.range(-1.0, 1.0);
        let anywhere = Vec3::new(any(), any(), any());
        let past = [Vec3::Y, leg.out, aside, -aside, Vec3::NEG_Y, anywhere];
        let detours = past.map(|past| from + (way * 0.5 + past * far).clamp_length_max(far));
        let strays = |tip: Vec3| {
            let [was, is] = [from, tip].map(|tip| tip - leg.joints[0]);
            let near = CLOSEST * self.size;
            let high = HIGHEST * self.size;
            is.dot(leg.out) < near.min(was.dot(leg.out)) || is.y > high.max(was.y)
        };
        let detours = detours.into_iter().filter(|&tip| !strays(tip));
        for (tries, tip) in std::iter::once(to).chain(detours).enumerate() {
            // With the foot joint as it should be, or as it is.
            for curl in [
                self.curl_of(leg, n, tip, dt),
                leg.fitting(tip, self.curls[n]),
            ] {
                if limbs.move_leg(leg, (tip, curl), self.body, ground) {
                    self.tips[n] = self.body * tip;
                    self.curls[n] = curl;
                    self.slow_down(n, tries > 0, dt);
                    return tries == 0;
                }
            }
        }
        self.slow_down(n, true, dt);
        false
    }

    /// Has a foot in the air feel its way on, or speed up again if nothing is in its way.
    fn slow_down(&mut self, n: usize, is_hit: bool, dt: f32) {
        let pace = self.paces[n];
        self.paces[n] = if is_hit {
            (pace * SLOWS_TO).max(FEELS_AT)
        } else {
            (pace + dt / SPEEDS_UP).min(1.0)
        };
    }

    /// Gets a leg out of something that it was carried into as her body moved on. One that stands around a corner curls
    /// its foot another way, and one in the air makes way for the wall.
    fn get_clear(&mut self, rig: &Rig, limbs: &mut Limbs, n: usize, ground: &impl Ground, dt: f32) {
        let leg = &rig.legs[n];
        let stands = matches!(self.feet[n], Foot::On(_));
        for _ in 0..if stands { 1 } else { TRIES } {
            let (depth, at) = limbs.sunk(leg, self.body, ground);
            self.depths[n] = depth;
            if depth < SINKS {
                self.sunk[n] = 0.0;
                return;
            }
            let side = |axis: Vec3| ground.gap(at + axis * 0.05) - ground.gap(at - axis * 0.05);
            let out = Vec3::new(side(Vec3::X), side(Vec3::Y), side(Vec3::Z)).normalize_or_zero();
            let quick = if self.is_falling { FALLING } else { 1.0 };
            let far = (depth + 0.01).min(quick * GETS_OUT * self.size * dt / TRIES as f32);
            let up = self.body.rotation * Vec3::Y;
            let ways: &[Vec3] = if stands {
                &[Vec3::ZERO]
            } else {
                let (aside, hip) = (up.cross(out), self.body.rotation * -leg.out);
                &[
                    out,
                    out * 2.0,
                    out + up,
                    up,
                    out - up,
                    out + aside,
                    out - aside,
                    hip,
                ]
            };
            'ways: for &way in ways {
                let tip = self.tips[n] + way * far;
                let seen = self.body.inverse_transform_point(tip);
                for other in CURLS_BY {
                    let curl = leg.fitting(seen, self.curls[n] + other);
                    if limbs.move_leg(leg, (seen, curl), self.body, ground) {
                        (self.tips[n], self.curls[n]) = (tip, curl);
                        break 'ways;
                    }
                }
            }
        }
        self.depths[n] = limbs.sunk(leg, self.body, ground).0;
        self.sunk[n] += dt;
    }

    /// Holds up a leg with nothing to stand on, like in the middle of a step, joint by joint. It waits there for its next
    /// turn.
    fn go_home(&mut self, rig: &Rig, limbs: &mut Limbs, n: usize, ground: &impl Ground, dt: f32) {
        self.held_up[n] += dt;
        let leg = &rig.legs[n];
        let tip = self.body.inverse_transform_point(self.tips[n]);
        let (to, curl) = leg.homeward(tip, self.curls[n], HOMEWARD * self.paces[n] * dt);
        if limbs.move_leg(leg, (to, curl), self.body, ground) {
            self.tips[n] = self.body * to;
            self.curls[n] = curl;
            self.slow_down(n, false, dt);
        } else {
            self.move_leg(rig, limbs, n, self.body * to, ground, dt);
        }
    }

    /// Waves a leg about, in search of anything to hold on to.
    fn wave(&mut self, rig: &Rig, limbs: &mut Limbs, n: usize, ground: &impl Ground, dt: f32) {
        let leg = &rig.legs[n];
        let [slow, quick] = PANIC.map(|pace| pace * self.waved + 2.4 * n as f32 * pace);
        // In bursts, and never all of them alike.
        let burst = 0.6 + 0.4 * maths::sin(0.23 * slow + n as f32);
        let sways = [
            maths::sin(0.7 * slow),
            0.6 * maths::cos(slow) + 0.4 * maths::sin(quick),
            maths::cos(0.5 * quick),
        ];
        let [out, high, aside] = std::array::from_fn(|i| sways[i] * WAVES_BY[i] * burst);
        let way = leg.out * (WAVES_AT.0 + out)
            + Vec3::Y * (WAVES_AT.1 + high)
            + leg.out.cross(Vec3::Y) * aside;
        let to = in_its_place(rig, n, leg.joints[0] + way * self.size);
        let tip = self.body.inverse_transform_point(self.tips[n]);
        let to = tip + (to - tip).clamp_length_max(WAVES * self.size * dt);
        self.move_leg(rig, limbs, n, self.body * to, ground, dt);
    }

    /// Whether a leg is about as far home as it gets.
    fn is_home(&self, rig: &Rig, n: usize) -> bool {
        let leg = &rig.legs[n];
        let tip = self.body.inverse_transform_point(self.tips[n]);
        let (next, _) = leg.homeward(tip, self.curls[n], 0.3);
        next.distance(tip) < 0.3 * self.size
    }

    /// Lets a foot that can't get any further curl down to whatever is there. That makes a shorter step. If it can't do
    /// that either, it is held up until its next turn.
    fn settle_for_less(&mut self, rig: &Rig, limbs: &Limbs, n: usize, ground: &impl Ground) {
        let Foot::Steps { lasts, .. } = self.feet[n] else {
            return;
        };
        let here = self.feel(rig, Some(limbs), n, self.body, self.tips[n], ground);
        self.feet[n] = Foot::Dangles;
        if let Some(to) = here.filter(|_| !self.has_settled[n]) {
            self.feet[n] = Foot::Steps {
                from: self.tips[n],
                to,
                share: FOLDS[0],
                lasts,
            };
        }
        self.has_settled[n] = !self.has_settled[n];
        self.blocked[n] = 0.0;
    }

    /// Where each foot in the air really is. A blow moves her body faster than a leg can follow if its foot stands on
    /// something, and a leg that is taken to be far from where it is can't make any step from there.
    fn find_tips(&mut self, rig: &Rig, limbs: &Limbs) {
        for (n, leg) in rig.legs.iter().enumerate() {
            let tip = self.body * limbs.tip(leg);
            let stands = matches!(self.feet[n], Foot::On(_));
            if stands && tip.distance(self.tips[n]) < LEFT_BEHIND * self.size {
                continue;
            }
            self.tips[n] = tip;
            if stands {
                self.feet[n] = Foot::Dangles;
            }
        }
    }

    /// Counts for how long each leg has been getting nowhere, and lets those out that are caught on her own body.
    fn find_lost(&mut self, rig: &Rig, limbs: &mut Limbs, dt: f32) {
        for (n, leg) in rig.legs.iter().enumerate() {
            let tip = self.body.inverse_transform_point(self.tips[n]);
            let (from, time) = self.lost[n];
            let is_fine = !self.has[n]
                || self.is_falling
                || matches!(self.feet[n], Foot::On(_))
                || self.is_home(rig, n)
                || time < LOST_FOR && tip.distance(from) > HARDLY_MOVES * self.size;
            self.lost[n] = if is_fine || time > LOST_FOR + GETS_BACK_IN {
                (tip, 0.0)
            } else {
                (from, time + dt)
            };
            let passes = self.lost[n].1 >= LOST_FOR;
            if passes {
                self.feet[n] = Foot::Dangles;
            }
            limbs.passes[leg.which] = passes;
        }
    }

    /// Goes on by one step.
    pub fn step(
        &mut self,
        rig: &Rig,
        wish: Wish,
        limbs: &mut Limbs,
        ground: &impl Ground,
        dt: f32,
    ) {
        self.find_tips(rig, limbs);
        self.check_feet(rig, ground);
        self.is_new = false;
        let pace = self.take_turns(rig, wish, dt);
        self.torn.iter_mut().for_each(|torn| *torn -= dt);
        if !self.is_falling || self.can_catch {
            self.start_steps(rig, limbs, wish, pace, ground);
        } else {
            self.feet.fill(Foot::Dangles);
        }
        for (n, leg) in rig.legs.iter().enumerate() {
            limbs.holds[leg.which] = !matches!(self.feet[n], Foot::Dangles);
        }
        limbs.start_step();
        self.find_lost(rig, limbs, dt);
        self.swing(rig, limbs, ground, dt);

        let on = self
            .feet
            .iter()
            .filter(|foot| matches!(foot, Foot::On(_)))
            .count();
        let held: Vec<(usize, Footing)> = (0..rig.legs.len())
            .filter_map(|n| Some((n, self.footing(n)?)))
            .collect();
        let is_torn = self.torn.iter().any(|&torn| torn > 0.0);
        self.is_falling = if self.is_falling {
            on < HOLDS_ON
        } else {
            on == 0 || is_torn && held.len() < HOLDS_ON
        };
        if self.is_falling {
            self.waved += dt;
            self.get_all_clear(rig, limbs, ground, dt);
            return;
        }

        let up = tilt_of(&held, self.body.rotation * Vec3::Y);
        let [least, most] = WAITS_FOR;
        let depth = self.depths.iter().copied().fold(0.0, f32::max);
        let free = (1.0 - (depth - least) / (most - least)).clamp(0.0, 1.0);
        let turn = turn_towards(self.body.rotation, up, TILTS * free.max(0.1) * dt);
        let up = turn * Vec3::Y;
        let turn = (Quat::from_axis_angle(up, wish.turn * dt) * turn).normalize();
        // Where her feet have her body, each on its own.
        let share = 1.0 / held.len() as f32;
        let wants: Vec3 = (held.iter())
            .map(|(n, footing)| (footing.at - turn * rig.legs[*n].joints[4]) * share)
            .sum();
        let off = wants - self.body.translation;
        let front = turn * Vec3::Z;
        let speed = wish.speed * self.size;
        // How far she is ahead of her feet. They have to catch up first.
        let ahead = -off.dot(front) * speed.signum() / (LEADS * self.size);
        let speed = speed * (1.0 - ahead).clamp(0.0, 1.0);
        // With few feet on something she takes care, and gives the others time to find a hold. She can always back out.
        let holds = (held.len() as f32 - HOLDS_ON as f32) / (CAREFUL - HOLDS_ON) as f32;
        let least = if held.len() < HOLDS_ON { 0.0 } else { 0.2 };
        let speed = if speed > 0.0 {
            speed * free * holds.clamp(least, 1.0)
        } else {
            speed
        };
        // On an edge her feet are far down on both sides, but her belly stays off it.
        let least = rig.height * CLEARS - self.depth(rig, turn, ground);
        let high = up * off.dot(up).max(least);
        let along = front * off.dot(front);
        // Her feet don't hold her back beyond that while she walks, or she would never get far enough to need a step.
        let back = if speed == 0.0 { along } else { Vec3::ZERO };
        let velocity =
            front * speed + high * RISES + (off - up * off.dot(up) - along + back) * FOLLOWS;
        let change = (velocity - self.velocity) * (HURRY * dt).min(1.0);
        // On a slippery floor she hardly gets going, and glides on. Her feet still carry her.
        let slips = |(_, footing): &(usize, Footing)| 1.0 - footing.sticks;
        let slips = held.iter().map(slips).sum::<f32>() * share;
        let slips = if up.y > FLOOR { slips } else { 0.0 };
        self.velocity += change - change.reject_from_normalized(up) * slips;
        let next = self.body.translation + self.velocity * dt;
        let next = self.make_room(next, turn, ground, dt);
        let next = Place::from_parts(next, turn);
        self.move_body(rig, limbs, next, ground, dt);
        self.get_all_clear(rig, limbs, ground, dt);
    }

    fn get_all_clear(&mut self, rig: &Rig, limbs: &mut Limbs, ground: &impl Ground, dt: f32) {
        for n in 0..rig.legs.len() {
            if self.has[n] {
                self.get_clear(rig, limbs, n, ground, dt);
            }
        }
    }

    /// Moves her body there, or as much of that as there is room for: her legs have to get out of each other's way
    /// first. Feet that aren't on anything come along with it.
    fn move_body(
        &mut self,
        rig: &Rig,
        limbs: &mut Limbs,
        next: Place,
        ground: &impl Ground,
        dt: f32,
    ) {
        let was = self.body;
        let in_air: Vec<(&Leg, f32)> = (rig.legs.iter().enumerate())
            .filter(|&(n, _)| self.has[n] && !matches!(self.feet[n], Foot::On(_)))
            .map(|(_, leg)| (leg, limbs.sunk(leg, was, ground).0))
            .collect();
        let mut waits = false;
        let half = was.translation.lerp(next.translation, 0.5);
        let ways = [
            next,
            Place::from_parts(next.translation, was.rotation),
            Place::from_parts(was.translation, next.rotation),
            Place::from_parts(half, was.rotation.slerp(next.rotation, 0.5)),
        ];
        let stands = |foot: &Foot| matches!(foot, Foot::On(_));
        for next in ways {
            let pushes = |&(leg, depth): &(&Leg, f32)| {
                let then = limbs.sunk(leg, next, ground).0;
                then > WAITS_FOR[0] && then > depth + 1e-4
            };
            if self.waited >= 0.0 && in_air.iter().any(pushes) {
                waits = true;
                continue;
            }
            let legs: Vec<(usize, Vec3, f32)> = (0..rig.legs.len())
                .filter(|&n| self.has[n] && stands(&self.feet[n]))
                .map(|n| {
                    let tip = next.inverse_transform_point(self.tips[n]);
                    (n, tip, rig.legs[n].fitting(tip, self.curls[n]))
                })
                .collect();
            let bends = |&(n, tip, curl): &(usize, Vec3, f32)| {
                let leg = &rig.legs[n];
                let then = limbs.depth(leg, leg.solve(tip, curl), next, ground).0;
                then > WAITS_FOR[1] && then > limbs.sunk(leg, was, ground).0 + 1e-4
            };
            if self.waited >= 0.0 && legs.iter().any(bends) {
                waits = true;
                continue;
            }
            match limbs.move_body(rig, &legs) {
                Ok(()) => {
                    for &(n, _, curl) in &legs {
                        self.curls[n] = curl;
                        self.blocked[n] = (self.blocked[n] - dt).max(0.0);
                    }
                    for (tip, foot) in self.tips.iter_mut().zip(&self.feet) {
                        if !stands(foot) {
                            *tip = next * was.inverse_transform_point(*tip);
                        }
                    }
                    self.body = next;
                    self.wait(waits, dt);
                    return;
                }
                Err((a, b)) => {
                    for (n, leg) in rig.legs.iter().enumerate() {
                        let is_hit = leg.segments.contains(&a) || leg.segments.contains(&b);
                        if is_hit && [Some(a), Some(b)].contains(&rig.abdomen) {
                            limbs.aside = leg.out.x.signum();
                        }
                        if is_hit && stands(&self.feet[n]) {
                            self.blocked[n] += dt;
                        }
                    }
                }
            }
        }
        self.velocity = Vec3::ZERO;
        self.wait(waits, dt);
    }

    /// Counts for how long her body waits for a leg, or has gone on without that.
    fn wait(&mut self, waits: bool, dt: f32) {
        self.waited = if waits {
            self.waited + dt
        } else {
            self.waited - self.waited.clamp(-dt, 0.5 * dt)
        };
        if self.waited > PATIENCE {
            self.waited = -PUSHES_ON;
        }
    }

    /// How far below her body the ground is, at its closest under her belly.
    fn depth(&self, rig: &Rig, turn: Quat, ground: &impl Ground) -> f32 {
        let far = 2.0 * rig.height;
        let from = self.body.translation;
        let spots = [(0.0, 0.0), (0.4, 0.0), (-0.4, 0.0), (0.0, 0.5), (0.0, -0.5)];
        (spots.iter())
            .filter_map(|&(x, z)| {
                let from = from + turn * Vec3::new(x, 0.0, z) * self.size;
                let found = ground.between(from, from - turn * Vec3::Y * far)?;
                Some(from.distance(found.at))
            })
            .fold(far, f32::min)
    }

    /// Keeps her body out of what is close to it.
    fn make_room(&mut self, at: Vec3, turn: Quat, ground: &impl Ground, dt: f32) -> Vec3 {
        let room = ROOM * self.size;
        let mut push = Vec3::ZERO;
        for x in [-1.0, 0.0, 1.0] {
            for y in [-1.0, 0.0, 1.0] {
                for z in [-1.0, 0.0, 1.0] {
                    let way = turn * Vec3::new(x, y, z).normalize_or_zero();
                    if way == Vec3::ZERO {
                        continue;
                    }
                    if let Some(found) = ground.between(at, at + way * room) {
                        // How far she would have to go along the normal.
                        let gap = (at - found.at).dot(found.normal);
                        let need = found.normal * (room - gap).max(0.0);
                        push = if need.length() > push.length() {
                            need
                        } else {
                            push
                        };
                    }
                }
            }
        }
        // Nor does she fall through between the threads of a web.
        if let Some((far, found)) = ground.threads(at, at, room).first() {
            let need = (at - found.at).normalize_or_zero() * (room - far);
            if need.length() > push.length() {
                push = need;
            }
        }
        // What is just at the end of a feeler is there in one step and gone in the next, and she would tremble.
        self.pushed += (push - self.pushed) * (STEADIES * dt).min(1.0);
        at + self.pushed * (8.0 * dt).min(1.0)
    }
}

/// Which way is up for somebody on these feet: away from the surface that they span between them, and a little away
/// from what each of them stands on. `was` is what it was before.
fn tilt_of(held: &[(usize, Footing)], was: Vec3) -> Vec3 {
    // They are in order around her, so this is the area of the shape between them, in the direction it faces.
    let around = held.iter().zip(held.iter().cycle().skip(1));
    let spanned: Vec3 = around.map(|((_, a), (_, b))| a.at.cross(b.at)).sum();
    let middle: Vec3 = held.iter().map(|(_, f)| f.normal).sum::<Vec3>() / held.len() as f32;
    let spanned = spanned.normalize_or_zero();
    // The area faces the other way if she turned over, which she never does.
    let spanned = if spanned.dot(was) < 0.0 {
        -spanned
    } else {
        spanned
    };
    (spanned * 0.7 + middle * 0.3)
        .try_normalize()
        .unwrap_or(was)
}
