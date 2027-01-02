//! Where all of her parts are, as her body sees them, and which movements that leaves room for. A movement that would
//! push one part into another doesn't happen, so nothing ever goes through anything else. Whoever wanted it then has to
//! find another way.

use super::{
    Place,
    gait::Ground,
    neck::{Bend, Neck},
    rig::{Leg, Rig},
    shape::{FAR, Shapes},
};
use glam::{Quat, Vec3};
use sdfengine_core::maths;
use sdfengine_core::random::Random;

/// Parts stay this far apart, in metres. They follow their places with a little delay, so this can't be much less.
const MARGIN: f32 = 0.03;
/// How deep a leg can be in what is around her, in metres, before it has to get out of there. The last bit of a foot
/// doesn't count, as long as this, if it holds on to something, and less of it if it doesn't.
pub(super) const SINKS: f32 = 0.02;
const HOLDS: f32 = 0.35;
const HANGS_FREE: f32 = 0.1;
/// How far a joint of a leg that doesn't stand can get in a step, in metres. Its parts can't follow any quicker, as when
/// the knee would flip over.
const QUICKEST: f32 = 0.5;
/// The pieces of the neck and the head are close to each other anyway, and hardly lag behind.
const IN_NECK: f32 = 0.008;
/// The neck looks for a way to bend that leaves this much room.
const AIRY: f32 = 0.15;
/// How much it matters to the neck to bend in its usual way, next to having room.
const USUAL: f32 = 0.004;
/// And how much it matters that it isn't twisted for her to look where she wants to.
const WOUND_UP: f32 = 0.01;
/// How many ways to bend it tries in a step, and how quickly it changes from one to another: this share of the way in
/// a second.
const TRIES: usize = 4;
const CHANGES: f32 = 3.0;
/// The fastest that it makes up for how her body turns, in radians a second.
const TURNS: f32 = 3.0;
/// If it can't go on for this long, in seconds, it stretches out and starts over.
const CAUGHT: f32 = 1.0;
/// If it is this far behind, in radians, it stretches out, and how quickly, as a share of all the way in a second.
const LEFT_BEHIND: f32 = 0.5;
const UNROLLS: f32 = 1.2;
/// How quickly each joint of the neck does its part of that, in radians a second, how much it wriggles if it is caught on
/// something, and how many ways it tries in a step.
const UNBENDS: f32 = 0.8;
const WRIGGLE: f32 = 2.0;
const WRIGGLES: usize = 8;
/// Nothing of it turns or moves faster than this, in radians and metres a second, or it couldn't keep up.
const SPEEDS: (f32, f32) = (12.0, 5.0);
/// How many other ways to move it tries when it can't.
const SQUEEZES: usize = 3;
/// The abdomen hangs down by up to this much, in radians.
const SAGS: f32 = 0.3;
/// How quickly it does that: this share of the way in a second.
const HANGS: f32 = 6.0;

/// Two segments that would run into each other.
pub(super) type Hit = (usize, usize);

pub(super) struct Limbs {
    shapes: Shapes,
    /// Where each segment is, as her body sees it.
    places: Vec<Place>,
    /// Where they were before this step.
    before: Vec<Place>,
    /// The gap between each two segments, one row after another.
    gaps: Vec<f32>,
    /// Whether each is a part of the neck or the head.
    in_neck: Vec<bool>,
    /// Segments that were shot off aren't in the way.
    pub gone: Vec<bool>,
    /// Whether each leg has something to hold on to, or is on its way there.
    pub holds: [bool; 8],
    /// Which legs may pass through other parts of her, as they can't get out of there any other way.
    pub passes: [bool; 8],
    /// To which side the abdomen makes room for a leg that hit it, from -1 to 1. It forgets that in time.
    pub aside: f32,
    /// How far the abdomen hangs down, as an axis times an angle.
    sags: Vec3,
    neck: Neck,
    /// How her body is turned, as far as her neck has followed that by now.
    turn: Quat,
    /// The best way to bend the neck that it knows of.
    goal: Bend,
    /// Whether the neck is on its way to straight out of her body.
    unrolls: bool,
    /// For how long it couldn't go on, in seconds.
    caught: f32,
    random: Random,
}

impl Limbs {
    pub fn new(rig: &Rig, shapes: Shapes, neck: Neck) -> Self {
        let count = rig.rest.len();
        let mut limbs = Self {
            shapes,
            places: rig.rest.clone(),
            before: rig.rest.clone(),
            gaps: vec![FAR; count * count],
            in_neck: (0..count)
                .map(|n| rig.neck.contains(&n) || rig.head == Some(n))
                .collect(),
            gone: vec![false; count],
            holds: [true; 8],
            passes: [false; 8],
            turn: Quat::IDENTITY,
            goal: neck.bend,
            sags: Vec3::ZERO,
            aside: 0.0,
            neck,
            unrolls: false,
            caught: 0.0,
            random: Random::default(),
        };
        for a in 0..count {
            for n in 0..limbs.shapes.others[a].len() {
                let b = limbs.shapes.others[a][n];
                let places = &limbs.places;
                limbs.gaps[a * count + b] = limbs.shapes.gap(a, places[a], b, places[b]);
            }
        }
        limbs
    }

    pub fn shapes(&self) -> &Shapes {
        &self.shapes
    }

    /// How far apart two segments have to stay.
    fn margin(&self, a: usize, b: usize) -> f32 {
        if self.in_neck[a] && self.in_neck[b] {
            IN_NECK
        } else {
            MARGIN
        }
    }

    /// Where all of her segments are in the world.
    pub fn places(&self, body: Place) -> Vec<Place> {
        self.places.iter().map(|&place| body * place).collect()
    }

    /// Where they were before this step, as her body saw them.
    pub fn was(&self) -> &[Place] {
        &self.before
    }

    /// Calls `visit` with each two segments that could run into each other if these ones move to other places.
    fn each_gap(&self, moved: &[(usize, Place)], mut visit: impl FnMut(Hit, f32) -> bool) {
        for (n, &(a, at)) in moved.iter().enumerate() {
            if self.gone[a] {
                continue;
            }
            for &b in &self.shapes.others[a] {
                if self.gone[b] {
                    continue;
                }
                let also = moved.iter().position(|&(segment, _)| segment == b);
                if also.is_some_and(|also| also < n) {
                    continue;
                }
                let to = also.map_or(self.places[b], |also| moved[also].1);
                if !visit((a, b), self.shapes.gap(a, at, b, to)) {
                    return;
                }
            }
        }
    }

    /// Moves these segments, unless one of them would run into something. Where two are too close already, they can
    /// still move apart.
    fn move_to(&mut self, moved: &[(usize, Place)]) -> Result<(), Hit> {
        let count = self.places.len();
        let mut hit = None;
        let mut gaps = Vec::new();
        self.each_gap(moved, |(a, b), gap| {
            if gap < self.margin(a, b) && gap < self.gaps[a * count + b] {
                hit = Some((a, b));
            }
            gaps.push((a, b, gap));
            hit.is_none()
        });
        if let Some(hit) = hit {
            return Err(hit);
        }
        for (a, b, gap) in gaps {
            self.gaps[a * count + b] = gap;
            self.gaps[b * count + a] = gap;
        }
        for &(segment, place) in moved {
            self.places[segment] = place;
        }
        Ok(())
    }

    /// How deep a leg with its parts there is in what is around her, if her body is at `body`, and where.
    pub fn depth(
        &self,
        leg: &Leg,
        places: [Place; 4],
        body: Place,
        ground: &impl Ground,
    ) -> (f32, Vec3) {
        let tip = body * leg.tip_of(places[3]);
        let end = if self.holds[leg.which] {
            HOLDS
        } else {
            HANGS_FREE
        };
        (leg.segments.into_iter().zip(places).enumerate())
            .map(|(n, (segment, place))| {
                let holds = |p: Vec3| n == 3 && p.distance(tip) < end;
                (self.shapes).depth(segment, body * place, holds, |p| ground.gap(p))
            })
            .fold((0.0, tip), |a, b| if b.0 > a.0 { b } else { a })
    }

    /// The same for a leg as it is now.
    pub fn sunk(&self, leg: &Leg, body: Place, ground: &impl Ground) -> (f32, Vec3) {
        self.depth(leg, leg.segments.map(|n| self.places[n]), body, ground)
    }

    /// Where the tip of a leg is now, as her body sees it.
    pub fn tip(&self, leg: &Leg) -> Vec3 {
        leg.tip_of(self.places[leg.segments[3]])
    }

    /// Whether a leg with its tip there wouldn't be in anything.
    pub fn is_clear(
        &self,
        leg: &Leg,
        (tip, curl): (Vec3, f32),
        body: Place,
        ground: &impl Ground,
    ) -> bool {
        self.depth(leg, leg.solve(tip, curl), body, ground).0 < SINKS
    }

    /// Starts another step.
    pub fn start_step(&mut self) {
        self.before.clone_from(&self.places);
    }

    /// Moves one leg, so that its tip is there as her body sees it. Returns whether nothing was in the way: neither
    /// another part of her, nor what is around her. Out of something that it is in already, it can still move.
    pub fn move_leg(
        &mut self,
        leg: &Leg,
        (tip, curl): (Vec3, f32),
        body: Place,
        ground: &impl Ground,
    ) -> bool {
        let places = leg.solve(tip, curl);
        let is_too_quick = (leg.segments.into_iter().zip(places))
            .any(|(n, place)| place.translation.distance(self.before[n].translation) > QUICKEST);
        if is_too_quick {
            return false;
        }
        let depth = self.depth(leg, places, body, ground).0;
        if depth > SINKS && depth > self.sunk(leg, body, ground).0 - 1e-4 {
            return false;
        }
        let moved: Vec<(usize, Place)> = leg.segments.into_iter().zip(places).collect();
        if self.passes[leg.which] {
            for &(segment, place) in &moved {
                self.places[segment] = place;
            }
            // So that whatever it is in now lets it out again.
            let (count, mut gaps) = (self.places.len(), Vec::new());
            self.each_gap(&moved, |(a, b), gap| {
                gaps.push((a, b, gap));
                true
            });
            for (a, b, gap) in gaps {
                (self.gaps[a * count + b], self.gaps[b * count + a]) = (gap, gap);
            }
            return true;
        }
        self.move_to(&moved).is_ok()
    }

    /// Moves her body while her feet stay where they are, so that each of these legs gets its tip there as her body sees
    /// it.
    pub fn move_body(&mut self, rig: &Rig, legs: &[(usize, Vec3, f32)]) -> Result<(), Hit> {
        let mut moved = Vec::new();
        for &(n, tip, curl) in legs {
            let leg = &rig.legs[n];
            moved.extend(leg.segments.into_iter().zip(leg.solve(tip, curl)));
        }
        self.move_to(&moved)
    }

    /// Lets the abdomen hang down a little to wherever down is, as it is heavy, unless a leg is in its way. It swings aside for that.
    pub fn hang(&mut self, rig: &Rig, turn: Quat, dt: f32) {
        let (Some(waist), Some(abdomen)) = (rig.waist, rig.abdomen) else {
            return;
        };
        let down = turn.inverse() * Vec3::NEG_Y;
        let sags = Vec3::NEG_Z.cross(down) * (1.0 - self.aside.abs()) + Vec3::Y * self.aside;
        let sags = sags * SAGS;
        self.aside -= self.aside.clamp(-dt, dt);
        let sags = self.sags + (sags - self.sags) * (HANGS * dt).min(1.0);
        let sag = Quat::from_scaled_axis(sags);
        let half = Quat::IDENTITY.slerp(sag, 0.5);
        let hinge = rig.rest[waist].translation;
        let moved = [(waist, half), (abdomen, sag)].map(|(segment, turn)| {
            let from = rig.rest[segment];
            let at = hinge + half * (from.translation - hinge);
            let place = Place::from_parts(at, (turn * from.rotation).normalize());
            (segment, place)
        });
        if self.move_to(&moved).is_ok() {
            self.sags = sags;
        }
    }

    /// Where a neck like this puts the segments of it and the head, as her body sees them.
    fn held(neck: &mut Neck, rig: &Rig, turn: Quat, dt: f32) -> Vec<(usize, Place)> {
        let mut places = rig.rest.clone();
        let body = Place::from_rotation(turn);
        neck.hold(rig, body, &mut places, dt);
        (rig.neck.iter().chain(&rig.head))
            .map(|&segment| (segment, body.inv_mul(&places[segment])))
            .collect()
    }

    /// How bad it would be to bend the neck like that: for every gap that is small, and for being unusual.
    fn cost(&self, rig: &Rig, turn: Quat, bend: Bend) -> f32 {
        let mut neck = self.neck.clone();
        neck.bend = bend;
        // What counts is where the head will be once it looks where she wants to.
        neck.start_over();
        let held = Self::held(&mut neck, rig, turn, 0.0);
        let mut cost = USUAL * bend.unlike(Bend::default()) + WOUND_UP * maths::powi(neck.twist, 2);
        self.each_gap(&held, |(a, b), gap| {
            let airy = AIRY.min(5.0 * self.margin(a, b));
            cost += (airy - gap).max(0.0) * AIRY / airy;
            true
        });
        cost
    }

    /// Brings the neck a little closer to straight out of her body, each joint by itself. Returns whether it is there.
    fn unroll(&mut self, rig: &Rig, dt: f32) -> bool {
        let chain: Vec<usize> = rig.neck.iter().chain(&rig.head).copied().collect();
        let mut before = Quat::IDENTITY;
        let bent: Vec<Quat> = (chain.iter())
            .map(|&n| {
                let turned = self.places[n].rotation * rig.rest[n].rotation.inverse();
                let bent = before.inverse() * turned;
                before = turned;
                bent
            })
            .collect();
        if bent
            .iter()
            .all(|bent| bent.angle_between(Quat::IDENTITY) < 0.02)
        {
            return true;
        }
        for n in 0..WRIGGLES {
            // First all of it. If that is blocked, then only a part of it, and it wriggles to get free.
            let random = &mut self.random;
            let one = random.range(0.0, chain.len() as f32) as usize;
            let other = random.range(0.0, chain.len() as f32) as usize;
            let part = if n == 0 {
                0..=chain.len()
            } else {
                one.min(other)..=one.max(other)
            };
            let wriggles = if n < 2 { 0.0 } else { WRIGGLE * dt };
            let (mut turned, mut end) = (Quat::IDENTITY, rig.rest[chain[0]].translation);
            let mut moved = Vec::new();
            for (n, &segment) in chain.iter().enumerate() {
                let mut bent = bent[n];
                if part.contains(&n) {
                    let share = UNBENDS * dt / bent.angle_between(Quat::IDENTITY).max(1e-4);
                    bent = bent.slerp(Quat::IDENTITY, share.min(1.0));
                    bent = Quat::from_scaled_axis(random.in_ball() * wriggles) * bent;
                }
                turned = (turned * bent).normalize();
                let rest = rig.rest[segment];
                moved.push((segment, Place::from_parts(end, turned * rest.rotation)));
                if let Some(&next) = chain.get(n + 1) {
                    end += turned * (rig.rest[next].translation - rest.translation);
                }
            }
            if self.move_to(&moved).is_ok() {
                return false;
            }
        }
        false
    }

    /// Goes on with what the neck and the head do, or waits if there is no room for that. She watches whoever is at
    /// `watches`, seen from the middle of her body but not turned with it.
    pub fn move_neck(&mut self, rig: &Rig, turn: Quat, watches: Option<Vec3>, dt: f32) {
        if rig.head.is_none() {
            return;
        }
        self.neck.watches = watches;
        let mut best = self.cost(rig, turn, self.goal);
        for n in 0..TRIES {
            // One close to the best, and one from anywhere.
            let bend = self.goal.varied(&mut self.random, n % 2 == 1);
            let cost = self.cost(rig, turn, bend);
            if cost < best - 1e-3 {
                (best, self.goal) = (cost, bend);
            }
        }
        let off = self.turn.angle_between(turn);
        if off > LEFT_BEHIND || self.caught > CAUGHT {
            (self.unrolls, self.caught) = (true, 0.0);
        }
        if self.unrolls {
            if self.unroll(rig, dt) {
                // Straight out of her body it looks the same however she is turned.
                (self.unrolls, self.turn) = (false, turn);
                self.neck.bend.straight = 1.0;
                self.neck.start_over();
            }
            return;
        }
        let straight = self.neck.bend.straight;
        let bend = self.neck.bend;
        let mut towards = bend.towards(self.goal, (CHANGES * dt).min(1.0));
        towards.straight = (straight - UNROLLS * dt).max(0.0);
        let follows = self.turn.slerp(turn, (TURNS * dt / off.max(1e-4)).min(1.0));
        let whole = dt;
        // If it can't go on with everything, then with some of it, or else it looks for a little more room.
        let mut ways = vec![
            (towards, follows, dt, true),
            (bend, follows, dt, true),
            (towards, follows, dt, false),
            (bend, follows, dt, false),
            (towards, follows, 0.0, true),
            (bend, follows, 0.0, true),
            (towards, self.turn, 0.0, true),
        ];
        let looser = Bend {
            straight: (straight + UNROLLS * dt).min(1.0),
            ..bend
        };
        ways.push((looser, self.turn, 0.0, true));
        for _ in 0..SQUEEZES {
            let other = bend.varied(&mut self.random, true);
            let other = bend.towards(other, (CHANGES * dt).min(1.0));
            ways.push((other, self.turn, 0.0, true));
        }
        for (bend, turn, dt, may_tilt) in ways {
            let mut neck = self.neck.clone();
            (neck.bend, neck.may_tilt) = (bend, may_tilt);
            let moved = Self::held(&mut neck, rig, turn, dt);
            let is_slow = moved.iter().all(|&(segment, place)| {
                let was = self.places[segment];
                place.rotation.angle_between(was.rotation) < SPEEDS.0 * whole
                    && place.translation.distance(was.translation) < SPEEDS.1 * whole
            });
            if is_slow && self.move_to(&moved).is_ok() {
                (self.neck, self.turn) = (neck, turn);
                // Not looking around as she would is fine, but her head hangs as long as the neck isn't quite bent.
                let hangs = straight > 0.0 && bend.straight >= straight;
                let is_caught = hangs || dt == 0.0 && watches.is_some();
                self.caught = if is_caught { self.caught + whole } else { 0.0 };
                return;
            }
        }
        self.caught += whole;
    }
}
