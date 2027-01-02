//! What the feet of the one who walks stand on, and how well they hold. If that moves, they move with it. Whatever
//! hits them, and whatever jerks the ground away, pulls at their feet. Up to a point those hold. Past that they slide, and if
//! they slide too fast, they fall over, see `fallen.rs`.
//!
//! The feet of the spiderCreature hold in a similar way, see `spider/grip.rs`.

use crate::strides::Strides;
use glam::Vec3;
use sdfengine_core::rapier::rapier3d::prelude::*;
use sdfengine_core::{
    physics::{Body, FRICTION as USUAL, GRAVITY},
    rapier::BODY,
};

/// What is below a foot is looked for from this far above its sole to this far below it, in metres.
const ABOVE: f32 = 0.15;
const BELOW: f32 = 0.2;
/// Something that is suddenly this far from where it should be was put there, and nobody goes along with that. In metres.
const JUMPS: f32 = 0.5;
/// Slower than this, in metres a second, it only trembles.
const STILL: f32 = 0.02;
/// Even without holding on to anything, feet bear this share of the weight to any side, by friction.
const FRICTION: f32 = 0.8;
/// Nothing that gets closer more slowly than this is a hit, in metres a second.
const TOUCHES: f32 = 0.3;
/// How tall somebody is who stands upright, in metres.
const TALL: f32 = 2.0;
/// Where the body can be hit: how high above its soles, and how far it reaches there, in metres.
const HIT_AT: [(f32, f32); 5] = [
    (0.25, 0.18),
    (0.6, 0.2),
    (0.95, 0.35),
    (1.3, 0.35),
    (1.65, 0.35),
];

/// A place on a body that somebody stands on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hold {
    pub id: u32,
    version: u32,
    /// That place as the body sees it, and where it was last.
    on: Vec3,
    pub at: Vec3,
    /// How far it has moved since the time before that.
    moved: Vec3,
}

fn find(bodies: &[Body], id: u32) -> Option<&Body> {
    bodies.iter().find(|body| body.id == id)
}

/// The body below this place.
fn below<'a>(queries: &QueryPipeline, bodies: &'a [Body], at: Vec3) -> Option<&'a Body> {
    let ray = Ray::new(at + Vec3::Y * ABOVE, Vec3::NEG_Y);
    let (collider, _) = queries.cast_ray(&ray, ABOVE + BELOW, true)?;
    let data = queries.colliders.get(collider)?.user_data;
    (data & !0xFFFF_FFFF == BODY).then(|| find(bodies, data as u32))?
}

/// Whether there is something right below this place, a body or not.
pub(crate) fn is_on(queries: &QueryPipeline, at: Vec3) -> bool {
    let ray = Ray::new(at + Vec3::Y * ABOVE, Vec3::NEG_Y);
    queries.cast_ray(&ray, ABOVE + BELOW, true).is_some()
}

/// How well feet hold on to something, as a share of how well they usually do. What is slippery takes from their friction and
/// from their grip alike, or they would cling to ice.
pub(crate) fn sticks(body: &Body) -> f32 {
    (body.friction() / USUAL).min(1.0)
}

impl Hold {
    /// The same for whatever is below this place.
    pub fn below(queries: &QueryPipeline, bodies: &[Body], at: Vec3) -> Option<Self> {
        Self::on(below(queries, bodies, at)?, at)
    }

    /// A place on this body, unless that can't move.
    fn on(body: &Body, at: Vec3) -> Option<Self> {
        (!body.anchored).then(|| Self {
            id: body.id,
            version: body.version,
            on: body.to_local(at),
            at,
            moved: Vec3::ZERO,
        })
    }

    /// Goes to where the place is now, and returns how far that was.
    pub fn follow(&mut self, bodies: &[Body]) -> Vec3 {
        // The middle of something that lost a piece is elsewhere.
        let body = find(bodies, self.id).filter(|body| body.version == self.version);
        let moved = body.map_or(Vec3::ZERO, |body| body.to_world(self.on) - self.at);
        self.moved = if moved.length() > JUMPS {
            Vec3::ZERO
        } else {
            moved
        };
        self.at += self.moved;
        self.moved
    }

    /// How fast the place goes, and how fast it turns about the vertical.
    pub fn motion(&self, bodies: &[Body]) -> (Vec3, f32) {
        let body = find(bodies, self.id).filter(|body| !body.asleep);
        let motion = body.map(|body| (body.velocity_at(self.at), body.spin.y));
        motion
            .filter(|(velocity, _)| velocity.length() > STILL)
            .unwrap_or_default()
    }
}

/// What somebody stands on, and how that moves.
#[derive(Default)]
pub(crate) struct Ride {
    /// For each foot that stands, what is under it, if that can move.
    feet: [Option<Option<Hold>>; 2],
    /// The last thing that a foot stood on, for while both are in the air.
    last: Option<Hold>,
    /// How fast all of that goes.
    pub velocity: Vec3,
    /// How much of their usual hold it takes from them, from 0 to 1. See [`sticks`].
    slippery: f32,
}

impl Ride {
    fn holds(&mut self) -> impl Iterator<Item = &mut Hold> {
        self.feet
            .iter_mut()
            .flatten()
            .flatten()
            .chain(&mut self.last)
    }

    /// What they stand on, if that can move.
    pub fn hold(&self) -> Option<Hold> {
        self.feet.iter().flatten().flatten().next().copied()
    }

    /// How well their feet hold on to what they stand on, from 0 to 1 for as usual.
    pub fn sticks(&self) -> f32 {
        1.0 - self.slippery
    }

    /// Something about what is under each foot, and the mean of that for the body.
    fn shares(&self, of: impl Fn(&Hold) -> Vec3) -> ([Vec3; 2], Vec3) {
        let under = |hold: Option<Hold>| hold.as_ref().map_or(Vec3::ZERO, &of);
        let stand = self.feet.iter().flatten();
        let count = stand.clone().count();
        let middle = if count == 0 {
            under(self.last)
        } else {
            stand.map(|hold| under(*hold)).sum::<Vec3>() / count as f32
        };
        (self.feet.map(|foot| foot.map_or(middle, under)), middle)
    }

    /// Takes them to where what they stand on is now. Returns how much its speed has changed.
    pub fn carry(
        &mut self,
        queries: &QueryPipeline,
        bodies: &[Body],
        strides: &mut Strides,
    ) -> Vec3 {
        for hold in self.holds() {
            hold.follow(bodies);
        }
        let (feet, middle) = self.shares(|hold| hold.moved);
        strides.carry(queries, feet, middle, 0.0);
        let now = self.shares(|hold| hold.motion(bodies).0).1;
        now - std::mem::replace(&mut self.velocity, now)
    }

    /// Notes what their feet stand on after they moved, and takes them to where that will be after this step. What it
    /// really does then is made up for by the next [`carry`](Self::carry).
    pub fn foresee(
        &mut self,
        queries: &QueryPipeline,
        bodies: &[Body],
        strides: &mut Strides,
        dt: f32,
    ) {
        let soles = strides.soles();
        let stand = strides.footing().map(|leg| leg.stands);
        let under = [0, 1].map(|n| stand[n].then(|| below(queries, bodies, soles[n])));
        self.feet =
            [0, 1].map(|n| under[n].map(|body| body.and_then(|body| Hold::on(body, soles[n]))));
        let count = under.iter().flatten().count();
        if count > 0 {
            let under = under.iter().flatten();
            let sum: f32 = under.map(|body| body.map_or(1.0, sticks)).sum();
            self.slippery = 1.0 - sum / count as f32;
        }
        if let Some(under) = self.feet.iter().flatten().next() {
            self.last = *under;
        }
        self.velocity = self.shares(|hold| hold.motion(bodies).0).1;
        let (feet, middle) = self.shares(|hold| hold.motion(bodies).0 * dt);
        let turn = self.shares(|hold| Vec3::Y * hold.motion(bodies).1 * dt).1.y;
        strides.carry(queries, feet, middle, turn);
        for hold in self.holds() {
            hold.at += hold.motion(bodies).0 * dt;
        }
    }
}

/// How quickly feet stop somebody who was pushed, in metres per second squared. Anything that pushes them less than that doesn't
/// move them at all, and past it they slide. `grip` is how many times their weight each of the `feet` that stand holds besides
/// what friction does.
pub(crate) fn holds(feet: usize, grip: f32) -> f32 {
    // Somebody who runs has both in the air for a moment, and isn't any weaker then.
    (FRICTION + grip * feet.max(1) as f32) * GRAVITY.length()
}

/// Something that hits them, as what it does to their speed.
pub(crate) struct Hit {
    pub id: u32,
    pub at: Vec3,
    pub change: Vec3,
    /// The mass of what hit them.
    pub mass: f32,
}

/// Everything that is about to hit somebody in this step, who weighs `mass`. `own` is how fast they go, and `ground` how
/// fast what they stand on goes. They are so much `lower` than upright, in metres. Nothing hits them just because they walk into it.
pub(crate) fn hits(
    bodies: &[Body],
    soles: Vec3,
    lower: f32,
    (own, ground): (Vec3, Vec3),
    mass: f32,
    dt: f32,
) -> Vec<Hit> {
    let middle = soles + Vec3::Y;
    let hits = bodies.iter().filter_map(|body| {
        if body.asleep || body.anchored || body.is_fading() || body.foliage.is_some() {
            return None;
        }
        let fast = body.velocity.length() + own.length();
        let reach = 1.5 + 0.5 * body.piece.size().length() + fast * dt;
        if body.position.distance_squared(middle) > reach * reach {
            return None;
        }
        let worst = HIT_AT.iter().filter_map(|&(high, radius)| {
            let at = soles + Vec3::Y * (high * (1.0 - lower / TALL));
            let velocity = body.velocity_at(at);
            let now = body.piece.distance(body.to_local(at));
            // How quickly it gets closer to somebody who moves like this.
            let nears = |own: Vec3| {
                let then = body.to_local(at - (velocity - own) * dt);
                let then = body.piece.distance(then);
                if then < radius {
                    (now - then) / dt
                } else {
                    0.0
                }
            };
            let speed = nears(own).min(nears(ground));
            let way = (velocity - ground).try_normalize()?;
            // What they stand on doesn't hit them from below.
            (speed > TOUCHES && way.y < 0.7).then_some((at, way * speed))
        });
        let (at, towards) = worst.max_by(|a, b| a.1.length().total_cmp(&b.1.length()))?;
        // Everything that moves as one with it weighs in.
        let with_it = bodies.iter().filter(|b| b.cluster == body.cluster);
        let other = with_it.map(|b| b.piece.mass).sum::<f32>();
        Some(Hit {
            id: body.id,
            at,
            change: towards * (other / (other + mass)),
            mass: other,
        })
    });
    hits.collect()
}
