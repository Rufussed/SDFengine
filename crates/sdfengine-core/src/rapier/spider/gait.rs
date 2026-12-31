//! Her steps. A foot that has fallen too far behind is pulled in towards the body and reaches out again in an arc, and
//! whatever it touches there is its new footing: the ground, a wall, a ceiling, or the far side of an edge. The
//! body goes where its feet are. It is as high above each of them as when she stands, and tilted as they are: if those
//! on one side stand higher, that side goes up. So she climbs walls without knowing what a wall is.

use super::{
    Place,
    rig::{Leg, Rig},
};
use glam::{Quat, Vec3};

/// These lengths and speeds are for a body that is this high above the ground, in metres, and grow with it.
const USUAL_HEIGHT: f32 = 1.36;
/// A foot this far from where it would stand takes a step, and one that is this far away does so even if others
/// are in the air.
const STEP: f32 = 0.5;
const URGENT: f32 = 1.3;
/// How long a step takes at least and at most, in seconds.
const LASTS: [f32; 2] = [0.24, 0.5];
/// How far ahead of its place a foot is put down at most.
const AHEAD: f32 = 0.75;
/// How close to the hip a foot is pulled in on its way, how high above the hip, and how high above its new place
/// it is stretched out before it comes down.
const TUCKS: f32 = 0.75;
const TUCK_HEIGHT: f32 = 0.75;
const REACHES_OVER: f32 = 1.3;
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
/// How many feet can be in the air at the same time.
const MOST_IN_AIR: usize = 4;
/// She needs this many on something to hold on.
const HOLDS_ON: usize = 3;
/// The body goes to where its feet have it at this pace: this share of the way in a second. Along the way that
/// she walks, and away from the ground.
const FOLLOWS: f32 = 2.5;
const RISES: f32 = 6.0;
/// She slows down when her body is this far ahead of her feet.
const LEADS: f32 = 0.9;
const TILTS: f32 = 3.5;
/// The body keeps this far from everything, from its middle.
const ROOM: f32 = 1.0;
/// How far off its surface a foot may be before it isn't on it any more.
const SLIPS: f32 = 0.2;
const FALLS: f32 = 9.81;
/// How quickly she turns her feet to the ground while she falls.
const RIGHTS_ITSELF: f32 = 2.5;

/// Something to stand on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Footing {
    pub at: Vec3,
    pub normal: Vec3,
    /// The body that it is on, if that can move, and the place and the normal as that sees it.
    pub on: Option<(u32, Vec3, Vec3)>,
}

/// What she can feel of the world around her.
pub(super) trait Ground {
    /// The first surface on the way from one point to another.
    fn between(&self, from: Vec3, to: Vec3) -> Option<Footing>;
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
    /// Finds nothing to stand on, or isn't there.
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
    /// Which legs she still has.
    pub has: Vec<bool>,
    velocity: Vec3,
    /// How much bigger than usual she is.
    size: f32,
    is_falling: bool,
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
            })
        };
        Self {
            body,
            feet: tips.iter().map(foot).collect(),
            has: vec![true; tips.len()],
            tips,
            velocity: Vec3::ZERO,
            size: rig.height / USUAL_HEIGHT,
            is_falling: false,
        }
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

    /// Looks for something to stand on along the arc that a leg can reach, around `place`.
    fn feel(&self, leg: &Leg, body: Place, place: Vec3, ground: &impl Ground) -> Option<Footing> {
        let hip = leg.joints[0];
        let to = body.inverse_transform_point(place);
        let level = (to - hip).with_y(0.0);
        let arc = FEELS.map(|(out, up)| body * (hip + level * out + Vec3::Y * (up * self.size)));
        let mut from = body * hip;
        // Not through a wall that is right next to her.
        for next in arc {
            if let Some(found) = ground.between(from, next) {
                // Its back would be on the inside of something that she is stuck in.
                let is_near = found.at.distance(body * hip) < leg.reach() * 0.95;
                return is_near.then_some(found);
            }
            from = next;
        }
        None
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
                let now = ground.moved(footing)?;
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

    /// Starts steps, for those feet that are furthest behind first.
    fn start_steps(&mut self, rig: &Rig, wish: Wish, ground: &impl Ground) {
        let count = rig.legs.len();
        let up = self.body.rotation * Vec3::Y;
        let velocity = |at: Vec3| {
            let out = at - self.body.translation;
            self.velocity + (up * wish.turn).cross(out)
        };
        let mut late: Vec<(f32, usize)> = (0..count)
            .filter(|&n| self.has[n])
            .filter_map(|n| match self.feet[n] {
                Foot::On(footing) => {
                    let place = self.body * rig.legs[n].joints[4];
                    let off = footing.at - place;
                    // Those that are ahead of their place are about to get closer.
                    let behind = off.dot(velocity(place).normalize_or_zero()) < 0.0;
                    let far = off.length() / self.size * if behind { 1.0 } else { 0.7 };
                    (far > STEP).then_some((far, n))
                }
                Foot::Dangles => Some((f32::INFINITY, n)),
                Foot::Steps { .. } => None,
            })
            .collect();
        late.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (far, n) in late {
            let steps = |n: usize| matches!(self.feet[n], Foot::Steps { .. });
            let in_air = (0..count).filter(|&n| steps(n)).count();
            let next = [(n + 1) % count, (n + count - 1) % count];
            // Its neighbours hold her up while it is in the air.
            let waits = in_air >= MOST_IN_AIR || next.into_iter().any(steps);
            if waits && far < URGENT {
                continue;
            }
            let leg = &rig.legs[n];
            let speed = velocity(self.body * leg.joints[4]);
            let quick = (speed.length() / (2.5 * self.size)).min(1.0);
            let lasts = LASTS[1] + (LASTS[0] - LASTS[1]) * quick;
            // Where her body will be by then, and the foot half a step ahead of its place.
            let turn = Quat::from_axis_angle(up, wish.turn * lasts);
            let body = Place::from_parts(
                self.body.translation + self.velocity * lasts,
                turn * self.body.rotation,
            );
            let ahead = (speed * 0.45).clamp_length_max(AHEAD * self.size);
            let place = body * leg.joints[4] + ahead;
            // Not over an edge, if there is something closer by.
            let found = self
                .feel(leg, body, place, ground)
                .or_else(|| self.feel(leg, self.body, self.body * leg.joints[4], ground));
            self.feet[n] = match (found, self.feet[n]) {
                (Some(to), _) => Foot::Steps {
                    from: self.tips[n],
                    to,
                    share: 0.0,
                    lasts,
                },
                // Better a bad footing than none.
                (None, Foot::On(footing)) => Foot::On(footing),
                (None, _) => Foot::Dangles,
            };
        }
    }

    /// Moves the feet that are in the air. The first thing that one touches on its way down is where it stays.
    fn swing(&mut self, rig: &Rig, ground: &impl Ground, dt: f32) {
        let up = self.body.rotation * Vec3::Y;
        for (n, leg) in rig.legs.iter().enumerate() {
            let hip = self.body * leg.joints[0];
            match self.feet[n] {
                Foot::On(footing) => self.tips[n] = footing.at,
                Foot::Dangles => {
                    let hangs = leg.joints[0].lerp(leg.joints[4], 0.75) + Vec3::Y * 0.2 * self.size;
                    let to = self.body * hangs;
                    self.tips[n] = self.tips[n].lerp(to, (5.0 * dt).min(1.0));
                }
                Foot::Steps {
                    from,
                    to,
                    share,
                    lasts,
                } => {
                    let share = (share + dt / lasts).min(1.0);
                    let out = (to.at - hip).reject_from_normalized(up);
                    let out = out.normalize_or(self.body.rotation * leg.out);
                    let tucked = hip + (out * TUCKS + up * TUCK_HEIGHT) * self.size;
                    // From above, and from off the wall if that is what it is.
                    let over =
                        to.at + (to.normal + up * 0.35).normalize_or(up) * REACHES_OVER * self.size;
                    // Quickly in, and it slows down again before it touches.
                    let t = share * share * (3.0 - 2.0 * share);
                    let s = 1.0 - t;
                    let next = from * (s * s * s)
                        + tucked * (3.0 * s * s * t)
                        + over * (3.0 * s * t * t)
                        + to.at * (t * t * t);
                    let next = self.body * leg.around(self.body.inverse_transform_point(next));
                    let touched = if share > 0.5 {
                        let way = next - self.tips[n];
                        let past = way.normalize_or_zero() * (0.03 * self.size);
                        ground.between(self.tips[n], next + past)
                    } else {
                        None
                    };
                    self.feet[n] = match touched {
                        Some(touched) => Foot::On(touched),
                        None if share >= 1.0 => Foot::On(to),
                        None => Foot::Steps {
                            from,
                            to,
                            share,
                            lasts,
                        },
                    };
                    self.tips[n] = touched.map_or(next, |touched| touched.at);
                }
            }
        }
    }

    /// Goes on by one step.
    pub fn step(&mut self, rig: &Rig, wish: Wish, ground: &impl Ground, dt: f32) {
        self.check_feet(rig, ground);
        self.start_steps(rig, wish, ground);
        self.swing(rig, ground, dt);

        let on = self
            .feet
            .iter()
            .filter(|foot| matches!(foot, Foot::On(_)))
            .count();
        let held: Vec<(usize, Footing)> = (0..rig.legs.len())
            .filter_map(|n| Some((n, self.footing(n)?)))
            .collect();
        self.is_falling = held.len() < HOLDS_ON || on == 0;
        if self.is_falling {
            self.fall(ground, dt);
            return;
        }

        let up = tilt_of(&held, self.body.rotation * Vec3::Y);
        let turn = turn_towards(self.body.rotation, up, TILTS * dt);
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
        let high = up * off.dot(up);
        let along = front * off.dot(front);
        // Her feet don't hold her back beyond that while she walks, or she would never get far enough to need a step.
        let back = if speed == 0.0 { along } else { Vec3::ZERO };
        let velocity = front * speed + high * RISES + (off - high - along + back) * FOLLOWS;
        self.velocity += (velocity - self.velocity) * (10.0 * dt).min(1.0);
        let next = self.body.translation + self.velocity * dt;
        self.body = Place::from_parts(self.make_room(next, turn, ground, dt), turn);
    }

    /// Keeps her body out of what is close to it.
    fn make_room(&self, at: Vec3, turn: Quat, ground: &impl Ground, dt: f32) -> Vec3 {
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
        at + push * (8.0 * dt).min(1.0)
    }

    fn fall(&mut self, ground: &impl Ground, dt: f32) {
        self.velocity += Vec3::NEG_Y * FALLS * dt;
        let from = self.body.translation;
        let mut next = from + self.velocity * dt;
        let below = Vec3::NEG_Y * (0.5 * self.size);
        if let Some(found) = ground.between(from, next + below)
            && self.velocity.dot(found.normal) < 0.0
        {
            // On her belly, until her feet find something.
            self.velocity = Vec3::ZERO;
            next = from;
        }
        let turn = turn_towards(self.body.rotation, Vec3::Y, RIGHTS_ITSELF * dt);
        self.body = Place::from_parts(next, turn);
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
