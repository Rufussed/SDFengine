//! Where something elastic touches other things: the ground, bodies, somebody who walks, and other elastic things.
//!
//! The bodies are moved by a physics engine that knows nothing of this. So for the length of a step they move along
//! here as well, in the same small steps, and are pushed by what they touch. What that adds up to is given to the real
//! ones at the end, before the engine moves them. That way a heavy crate on light jelly comes to rest.

use super::{Elastic, NONE, lattice::weights, motion::stretch, skin::Anchor};
use crate::{
    collections::HashMap,
    maths,
    movers::{self, Mover},
    physics::{Body, GRAVITY, World},
    piece::Bounds,
};
use glam::{IVec3, Mat3, Quat, Vec3};

/// How well things grip each other: which share of the push along a contact holds against sliding.
pub(crate) const FRICTION: f32 = 0.7;
/// The same for the ground. Jelly is sticky.
const GRIP: f32 = 1.0;
/// How far ahead contacts are looked for, in metres, besides how far things move in a step.
pub(crate) const MARGIN: f32 = 0.05;
/// What is pushed out of something gets no faster than this by it, in metres a second.
const PUSH_OUT: f32 = 2.0;
/// Something elastic that moves faster than this wakes what it touches, in metres a second.
pub(crate) const WAKES: f32 = 0.25;

/// A point at a cut is only tested against this many cells across it. Where more are in the same place, something is so
/// crumpled that testing all of them would take forever.
const MOST_ACROSS: usize = 4;

/// A capsule that pushes elastic things away with a limited force, such as the body of somebody who walks.
#[derive(Clone, Copy, Debug)]
pub struct Pusher {
    /// Tells it from the others, for as long as it is there. Only matters to what sticks to it.
    pub id: u32,
    pub ends: [Vec3; 2],
    pub radius: f32,
    /// In kilonewtons, over the density of concrete in tonnes: what moves a cubic metre of that by 1 m/s in a second.
    pub force: f32,
    /// How well sticky threads hold on to it, as a share of how well they do to anything else.
    pub sticks: f32,
}

/// A body as it moves along here.
struct Ghost {
    /// Which of the world's bodies it is, and which mover carries it.
    body: usize,
    mover: usize,
    /// The points of an elastic thing that may touch it: the number of that, and of its anchor.
    near: Vec<(usize, u32)>,
}

/// How far a mover has come since the start of the step, and what pushed it.
pub(crate) struct Way {
    pub start: Vec3,
    pub turn: Quat,
    pub impulse: Vec3,
    pub moment: Vec3,
    pub wakes: bool,
    pub touched: bool,
}

impl Way {
    pub fn new(mover: &Mover) -> Self {
        Self {
            start: mover.position,
            turn: Quat::IDENTITY,
            impulse: Vec3::ZERO,
            moment: Vec3::ZERO,
            wakes: false,
            touched: false,
        }
    }
}

/// A point of one elastic thing that may touch another one, or the other side of a cut in the same one.
struct Pair {
    one: usize,
    anchor: u32,
    other: usize,
    element: u32,
    /// Where it is in that element, from 0 to 1 along each axis.
    share: Vec3,
}

pub(super) struct Touching {
    ghosts: Vec<Ghost>,
    movers: Vec<Mover>,
    ways: Vec<Way>,
    /// Points that may touch the ground or a solid, as the number of the thing, the anchor and the solid. The
    /// ground is `NONE`.
    fixed: Vec<(usize, u32, u32)>,
    pairs: Vec<Pair>,
    pushers: Vec<(Pusher, Vec<(usize, u32)>)>,
    /// How fast each elastic thing was at the start of the step.
    speeds: Vec<f32>,
}

pub(crate) fn overlap(a: Bounds, b: Bounds, margin: f32) -> bool {
    (a.0 - margin).cmple(b.1).all() && (b.0 - margin).cmple(a.1).all()
}

fn holds(bounds: Bounds, p: Vec3, margin: f32) -> bool {
    p.cmpge(bounds.0 - margin).all() && p.cmple(bounds.1 + margin).all()
}

/// Which elements of something elastic are near a place.
struct Whereabouts {
    size: f32,
    cells: HashMap<IVec3, Vec<u32>>,
}

impl Whereabouts {
    fn new(elastic: &Elastic, area: Bounds) -> Self {
        let size = elastic.length() * 1.3;
        let mut cells: HashMap<IVec3, Vec<u32>> = HashMap::default();
        for (n, element) in elastic.elements.iter().enumerate() {
            let (lo, hi) = elastic.bounds_of(element);
            if !overlap((lo, hi), area, 0.0) {
                continue;
            }
            let (lo, hi) = (lo.max(area.0), hi.min(area.1));
            let (lo, hi) = (
                (lo / size).floor().as_ivec3(),
                (hi / size).floor().as_ivec3(),
            );
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        let cell = cells.entry(IVec3::new(x, y, z)).or_default();
                        cell.push(n as u32);
                    }
                }
            }
        }
        Self { size, cells }
    }

    /// The element that a point is in, and where.
    fn find(&self, elastic: &Elastic, p: Vec3) -> Option<(u32, Vec3)> {
        self.find_all(elastic, p).next()
    }

    /// The same for all of them, as the sides of a cut can be in each other.
    fn find_all(&self, elastic: &Elastic, p: Vec3) -> impl Iterator<Item = (u32, Vec3)> {
        let cell = self.cells.get(&(p / self.size).floor().as_ivec3());
        cell.into_iter().flatten().filter_map(move |&n| {
            let element = &elastic.elements[n as usize];
            if !holds(elastic.bounds_of(element), p, 0.0) {
                return None;
            }
            let share = elastic.locate(n, p, Vec3::splat(0.5))?;
            let is_in =
                share.cmpge(Vec3::splat(-0.01)).all() && share.cmple(Vec3::splat(1.01)).all();
            is_in.then_some((n, share))
        })
    }
}

impl Elastic {
    /// Where in an element a point is, from 0 to 1 along each axis if it is inside. `guess` is where to start.
    pub(super) fn locate(&self, element: u32, p: Vec3, guess: Vec3) -> Option<Vec3> {
        let element = &self.elements[element as usize];
        let places = element.corners.map(|n| self.nodes[n as usize].at);
        let (mut share, p) = (guess, p - self.origin);
        for _ in 0..4 {
            let sides = [Vec3::ONE - share, share];
            let mut at = Vec3::ZERO;
            let mut slopes = [Vec3::ZERO; 3];
            for (k, place) in places.iter().enumerate() {
                let part = Vec3::new(sides[k & 1].x, sides[k >> 1 & 1].y, sides[k >> 2 & 1].z);
                at += *place * part.element_product();
                for (axis, slope) in slopes.iter_mut().enumerate() {
                    let across = part[(axis + 1) % 3] * part[(axis + 2) % 3];
                    *slope += *place * if k >> axis & 1 == 1 { across } else { -across };
                }
            }
            let slopes = Mat3::from_cols(slopes[0], slopes[1], slopes[2]);
            let square = maths::powi(self.length(), 3);
            if slopes.determinant().abs() < 1e-3 * square {
                return None;
            }
            let off = slopes.inverse() * (p - at);
            share = (share + off).clamp(Vec3::splat(-2.0), Vec3::splat(3.0));
            if off.length_squared() < 1e-5 {
                break;
            }
        }
        Some(share)
    }

    /// The distance from a point in an element to the surface, negative inside, and the way out.
    fn surface_in(&self, element: u32, share: Vec3) -> (f32, Vec3) {
        let element = &self.elements[element as usize];
        let rest = self.corner + (element.cell.as_vec3() + share) * self.length();
        let slope = |axis: Vec3| {
            let step = axis * self.cell;
            self.rest_distance(rest + step) - self.rest_distance(rest - step)
        };
        let out = Vec3::new(slope(Vec3::X), slope(Vec3::Y), slope(Vec3::Z));
        // The way that a surface faces turns against the stretching.
        let places = element.corners.map(|n| self.nodes[n as usize].at);
        let axes = stretch(&places, self.length());
        let out = axes.inverse().transpose() * out;
        let out = if out.is_finite() {
            out
        } else {
            element.turn * out
        };
        (self.rest_distance(rest), out.normalize_or_zero())
    }

    /// Whether a point of an element is in material that belongs to that, and isn't where this corner of the mesh is
    /// anyway in the shape at rest.
    fn is_across(&self, anchor: u32, element: u32, share: Vec3) -> bool {
        let lo = self.elements[element as usize].cell.as_vec3();
        let within = ((lo + share) * self.per as f32).floor();
        if within.cmplt(Vec3::ZERO).any() || within.cmpge(self.dims.as_vec3()).any() {
            return false;
        }
        let rest = self.corner + (lo + share) * self.length();
        let apart = rest.distance(self.skin.rest[anchor as usize]);
        self.element_of[self.index(within.as_uvec3())] == element && apart > 0.5 * self.cell
    }

    fn anchor(&self, number: u32) -> Anchor {
        self.skin.anchors[number as usize]
    }

    /// How easily a point gives way.
    pub(super) fn give(&self, anchor: &Anchor) -> f32 {
        let element = &self.elements[anchor.element as usize];
        let corners = element.corners.iter().zip(&anchor.weights);
        corners
            .map(|(&n, w)| w * w * self.nodes[n as usize].inv_mass)
            .sum()
    }

    /// Moves a point by giving it this much of a push, as a mass times a distance.
    pub(super) fn shove(&mut self, anchor: &Anchor, push: Vec3) {
        let corners = self.elements[anchor.element as usize].corners;
        for (n, weight) in corners.into_iter().zip(anchor.weights) {
            let node = &mut self.nodes[n as usize];
            node.at += push * (weight * node.inv_mass);
        }
    }

    /// How far a point came in this small step.
    fn moved(&self, anchor: &Anchor) -> Vec3 {
        let corners = self.elements[anchor.element as usize].corners;
        let mut moved = Vec3::ZERO;
        for (n, weight) in corners.into_iter().zip(anchor.weights) {
            let node = &self.nodes[n as usize];
            moved += (node.at - node.before) * weight;
        }
        moved
    }

    /// Whether a point of its surface is closer to a place than this.
    pub(crate) fn is_near(&self, p: Vec3, reach: f32) -> bool {
        holds(self.bounds(), p, reach)
            && (self.skin.probes.iter())
                .any(|&n| self.place(&self.anchor(n)).distance_squared(p) < reach * reach)
    }

    /// Whether it touches a body, or nearly does.
    fn touches(&self, body: &Body, reach: f32) -> bool {
        let bounds = body.bounds();
        overlap(self.bounds(), bounds, reach)
            && self.skin.probes.iter().any(|&n| {
                let p = self.place(&self.anchor(n));
                holds(bounds, p, reach) && body.piece.distance(body.to_local(p)) < reach
            })
    }
}

/// How hard two things that are `depth` into each other have to be pushed apart along `out`. `slid` is how far one moved
/// against the other, and `gives` how easily both give way. As a mass times a distance.
pub(crate) fn answer(depth: f32, out: Vec3, slid: Vec3, gives: f32, dt: f32) -> Vec3 {
    let closing = (-slid.dot(out)).max(0.0);
    out * (depth.min(closing + PUSH_OUT * dt) / gives)
}

impl Touching {
    /// Finds everything that may touch within the next step.
    pub fn find(world: &World, elastics: &[Elastic], dt: f32) -> Self {
        let (movers, mover_of) = movers::gather(&world.bodies);
        let ways = movers.iter().map(Way::new).collect();
        let bounds: Vec<Bounds> = elastics.iter().map(Elastic::bounds).collect();
        let speeds: Vec<f32> = elastics.iter().map(Elastic::top_speed).collect();
        // Where the points are that are tested.
        let points: Vec<Vec<(u32, Vec3)>> = (elastics.iter())
            .map(|e| {
                let probes = e.skin.probes.iter();
                probes.map(|&n| (n, e.place(&e.anchor(n)))).collect()
            })
            .collect();
        let near = |area: Bounds, speed: f32| {
            let mut found = Vec::new();
            for (e, points) in points.iter().enumerate() {
                let margin = MARGIN + (speeds[e] + speed) * dt;
                if overlap(bounds[e], area, margin) {
                    let within = points.iter().filter(|(_, p)| holds(area, *p, margin));
                    found.extend(within.map(|&(n, _)| (e, n)));
                }
            }
            found
        };
        let mut ghosts = Vec::new();
        for (i, body) in world.bodies.iter().enumerate() {
            let speed = body.velocity.length() + body.spin.length() * body.piece.size().length();
            let near = near(body.bounds(), speed);
            if !near.is_empty() {
                ghosts.push(Ghost {
                    body: i,
                    mover: mover_of[i],
                    near,
                });
            }
        }
        let mut fixed = Vec::new();
        for (e, points) in points
            .iter()
            .enumerate()
            .filter(|(e, _)| !elastics[*e].asleep)
        {
            let margin = MARGIN + speeds[e] * dt;
            if world.ground {
                let low = points.iter().filter(|(_, p)| p.y < margin);
                fixed.extend(low.map(|&(n, _)| (e, n, NONE)));
            }
            for (s, solid) in world.solids.iter().enumerate() {
                if overlap(bounds[e], (solid.min, solid.max), margin) {
                    let close = points.iter().filter(|(_, p)| solid.surface(*p).0 < margin);
                    fixed.extend(close.map(|&(n, _)| (e, n, s as u32)));
                }
            }
        }
        let mut pairs = Vec::new();
        for other in 0..elastics.len() {
            for one in (0..elastics.len()).filter(|&one| one != other) {
                let both_sleep = elastics[one].asleep && elastics[other].asleep;
                if both_sleep || !overlap(bounds[one], bounds[other], MARGIN) {
                    continue;
                }
                let area = (
                    bounds[one].0.max(bounds[other].0) - MARGIN,
                    bounds[one].1.min(bounds[other].1) + MARGIN,
                );
                let thing = &elastics[other];
                let whereabouts = Whereabouts::new(thing, area);
                let within = points[one].iter().filter(|(_, p)| holds(area, *p, 0.0));
                // Where it will be, as something that has not touched the other yet may be in it soon.
                pairs.extend(within.filter_map(|&(anchor, p)| {
                    let velocity = elastics[one].velocity_of(&elastics[one].anchor(anchor));
                    let ahead = p + (velocity - thing.nodes[0].velocity) * dt;
                    let (element, share) =
                        (whereabouts.find(thing, p)).or_else(|| whereabouts.find(thing, ahead))?;
                    Some(Pair {
                        one,
                        anchor,
                        other,
                        element,
                        share,
                    })
                }));
            }
        }
        for (one, elastic) in elastics.iter().enumerate().filter(|(_, e)| !e.asleep) {
            if elastic.skin.at_cuts.is_empty() {
                continue;
            }
            let whereabouts = Whereabouts::new(elastic, bounds[one]);
            for &number in &elastic.skin.at_cuts {
                let anchor = elastic.anchor(number);
                let within = whereabouts.find_all(elastic, elastic.place(&anchor));
                let others = within.filter(|(element, _)| *element != anchor.element);
                pairs.extend(others.take(MOST_ACROSS).map(|(element, share)| Pair {
                    one,
                    anchor: number,
                    other: one,
                    element,
                    share,
                }));
            }
        }
        let pushers = (world.pushers.iter())
            .map(|pusher| {
                let [a, b] = pusher.ends;
                let area = (a.min(b) - pusher.radius, a.max(b) + pusher.radius);
                (*pusher, near(area, 0.0))
            })
            .filter(|(_, near)| !near.is_empty())
            .collect();
        Self {
            ghosts,
            movers,
            ways,
            fixed,
            pairs,
            pushers,
            speeds,
        }
    }

    /// Wakes what something that moves may touch.
    pub fn rouse(&self, elastics: &mut [Elastic]) {
        for ghost in &self.ghosts {
            let mover = &self.movers[ghost.mover];
            if mover.inv_mass > 0.0 && mover.velocity.length() + mover.spin.length() > 0.02 {
                for (e, _) in &ghost.near {
                    elastics[*e].wake();
                }
            }
        }
        for (e, _) in self.pushers.iter().flat_map(|(_, near)| near) {
            elastics[*e].wake();
        }
        for pair in &self.pairs {
            for (a, b) in [(pair.one, pair.other), (pair.other, pair.one)] {
                if elastics[a].asleep && elastics[b].top_speed() > WAKES {
                    elastics[a].wake();
                }
            }
        }
    }

    /// Whether something that may move touches this elastic thing, so that it can't fall asleep yet.
    pub fn is_moved(&self, elastic: usize) -> bool {
        self.ghosts.iter().any(|ghost| {
            self.ways[ghost.mover].touched
                && self.movers[ghost.mover].inv_mass > 0.0
                && ghost.near.iter().any(|(e, _)| *e == elastic)
        })
    }

    pub fn move_bodies(&mut self, dt: f32) {
        move_along(&mut self.movers, &mut self.ways, dt);
    }

    pub fn push_apart(&mut self, world: &World, elastics: &mut [Elastic], dt: f32) {
        self.push_bodies(world, elastics, dt);
        for (pusher, near) in &self.pushers {
            push_with(pusher, near, elastics, dt);
        }
        self.push_pairs(elastics, dt);
        // Last, so that nothing is pushed into the ground.
        let alike = |a: &(usize, u32, u32), b: &(usize, u32, u32)| (a.0, a.2) == (b.0, b.2);
        for points in self.fixed.chunk_by(alike) {
            let (e, _, solid) = points[0];
            if !elastics[e].asleep {
                push_off(&mut elastics[e], points, dt, |p| match solid {
                    NONE => (p.y, Vec3::Y),
                    s => world.solids[s as usize].surface(p),
                });
            }
        }
    }

    fn push_bodies(&mut self, world: &World, elastics: &mut [Elastic], dt: f32) {
        for ghost in &self.ghosts {
            let body = &world.bodies[ghost.body];
            let mut moving = Moving {
                mover: &mut self.movers[ghost.mover],
                way: &mut self.ways[ghost.mover],
                dt,
            };
            let arm = body.position - moving.way.start;
            for points in ghost.near.chunk_by(|a, b| a.0 == b.0) {
                let e = points[0].0;
                let elastic = &mut elastics[e];
                if elastic.asleep {
                    continue;
                }
                let mut holds = Holds::new(elastic);
                for &(_, n) in points {
                    let anchor = elastic.anchor(n);
                    let p = elastic.place(&anchor);
                    let rotation = moving.way.turn * body.rotation;
                    let middle = moving.mover.position + moving.way.turn * arm;
                    let local = rotation.inverse() * (p - middle);
                    let touch = if body.is_stone() {
                        let far = local.length();
                        let out = local.normalize_or(Vec3::Y);
                        (far < body.radius).then(|| (body.radius - far, out))
                    } else {
                        body.piece.penetration(local)
                    };
                    let Some((depth, out)) = touch else {
                        continue;
                    };
                    let out = rotation * out;
                    let gives = elastic.give(&anchor) + moving.gives(p, out);
                    if gives <= 0.0 {
                        continue;
                    }
                    let slid = elastic.moved(&anchor) - moving.moved(p);
                    let push = answer(depth, out, slid, gives, dt);
                    holds.shove(elastic, &anchor, push);
                    moving.pushed(p, -push);
                    let is_held = moving.mover.inv_mass == 0.0;
                    moving.way.wakes |= is_held && self.speeds[e] > WAKES;
                }
                holds.hold(elastic, FRICTION, &mut moving);
            }
        }
    }

    fn push_pairs(&mut self, elastics: &mut [Elastic], dt: f32) {
        for pair in &mut self.pairs {
            let (one, other) = (&elastics[pair.one], &elastics[pair.other]);
            let anchor = one.anchor(pair.anchor);
            let p = one.place(&anchor);
            let Some(share) = other.locate(pair.element, p, pair.share) else {
                continue;
            };
            // Further out, the element says nothing about where it is.
            if share.cmplt(Vec3::splat(-0.5)).any() || share.cmpgt(Vec3::splat(1.5)).any() {
                continue;
            }
            pair.share = share;
            if pair.one == pair.other && !one.is_across(pair.anchor, pair.element, share) {
                continue;
            }
            let (distance, out) = other.surface_in(pair.element, share);
            if distance >= 0.0 || out == Vec3::ZERO {
                continue;
            }
            let facing = Anchor {
                element: pair.element,
                weights: weights(share),
            };
            let still = |e: &Elastic, give: f32| if e.asleep { 0.0 } else { give };
            let gives = still(one, one.give(&anchor)) + still(other, other.give(&facing));
            if gives <= 0.0 {
                continue;
            }
            let slid = one.moved(&anchor) - other.moved(&facing);
            let push = answer(-distance, out, slid, gives, dt);
            let along = slid.reject_from_normalized(out) / gives;
            // Each point only gets a part, as others next to it do the same.
            let push = push - (along * 0.3).clamp_length_max(FRICTION * push.length());
            for (e, anchor, push) in [(pair.one, anchor, push), (pair.other, facing, -push)] {
                if !elastics[e].asleep {
                    elastics[e].shove(&anchor, push);
                }
            }
        }
    }

    /// Hands the pushes on to the real bodies.
    pub fn pass_on(self, world: &mut World) {
        hand_on(&self.movers, &self.ways, world);
    }
}

/// Lets everything that can move go on by itself for a small step.
pub(crate) fn move_along(movers: &mut [Mover], ways: &mut [Way], dt: f32) {
    for (mover, way) in movers.iter_mut().zip(ways) {
        if mover.inv_mass > 0.0 {
            mover.velocity += GRAVITY * dt;
            mover.position += mover.velocity * dt;
            way.turn = (Quat::from_scaled_axis(mover.spin * dt) * way.turn).normalize();
        }
    }
}

/// Gives what pushed the movers to the real bodies, and wakes those that were hit.
pub(crate) fn hand_on(movers: &[Mover], ways: &[Way], world: &mut World) {
    let touched = (ways.iter().zip(movers)).filter(|(way, _)| way.touched);
    let mut pushes: Vec<(u32, Vec3, Vec3)> = Vec::new();
    let mut woken = Vec::new();
    for (way, mover) in touched {
        let body = &world.bodies[mover.members[0]];
        if mover.inv_mass > 0.0 {
            // The moment was taken where it was at each time, which is close enough to where it is now.
            let drifted = mover.position - way.start;
            pushes.push((
                body.id,
                way.impulse,
                way.moment - drifted.cross(way.impulse) * 0.5,
            ));
        } else if way.wakes && !body.anchored {
            woken.push(body.cluster);
        }
    }
    if !pushes.is_empty() {
        world.push(pushes.into_iter(), 1.0 / 60.0);
    }
    for cluster in woken {
        world.wake_cluster(cluster);
    }
}

/// What holds the corners of a lattice against sliding, from the pushes that it got.
///
/// This is about the corners and not the points that touch: several of those hang on each corner, and each would undo a
/// little of what the others did, so that things crept along.
struct Holds {
    /// The push on each corner, as a mass times a distance.
    pushes: Vec<Vec3>,
    corners: Vec<u32>,
}

impl Holds {
    fn new(elastic: &Elastic) -> Self {
        Self {
            pushes: vec![Vec3::ZERO; elastic.nodes.len()],
            corners: Vec::new(),
        }
    }

    /// Pushes a point, and takes note of that.
    fn shove(&mut self, elastic: &mut Elastic, anchor: &Anchor, push: Vec3) {
        elastic.shove(anchor, push);
        let corners = elastic.elements[anchor.element as usize].corners;
        for (n, weight) in corners.into_iter().zip(anchor.weights) {
            let sum = &mut self.pushes[n as usize];
            if *sum == Vec3::ZERO && weight > 0.0 {
                self.corners.push(n);
            }
            *sum += push * weight.max(0.0);
        }
    }

    /// Keeps the corners from sliding along the other thing.
    fn hold(self, elastic: &mut Elastic, friction: f32, other: &mut impl Holding) {
        for n in self.corners {
            let push = self.pushes[n as usize];
            let size = push.length();
            let node = &mut elastic.nodes[n as usize];
            if size <= 0.0 || node.inv_mass == 0.0 {
                continue;
            }
            let place = elastic.origin + node.at;
            let slid = node.at - node.before - other.moved(place);
            let along = slid.reject_from_normalized(push / size);
            let gives = node.inv_mass + other.gives(place, along.normalize_or_zero());
            let hold = -(along / gives).clamp_length_max(friction * size);
            node.at += hold * node.inv_mass;
            other.pushed(place, -hold);
        }
    }
}

/// What something elastic slides along.
pub(crate) trait Holding {
    /// How far it moves at a place in this small step.
    fn moved(&self, place: Vec3) -> Vec3;
    /// How easily it gives way there, in a direction.
    fn gives(&self, place: Vec3, way: Vec3) -> f32;
    /// It is pushed there, by a mass times a distance.
    fn pushed(&mut self, place: Vec3, push: Vec3);
}

/// The ground, and what is as fixed.
pub(crate) struct Fixed;

impl Holding for Fixed {
    fn moved(&self, _: Vec3) -> Vec3 {
        Vec3::ZERO
    }

    fn gives(&self, _: Vec3, _: Vec3) -> f32 {
        0.0
    }

    fn pushed(&mut self, _: Vec3, _: Vec3) {}
}

/// A body on its way through a step.
pub(crate) struct Moving<'a> {
    pub mover: &'a mut Mover,
    pub way: &'a mut Way,
    pub dt: f32,
}

impl Holding for Moving<'_> {
    fn moved(&self, place: Vec3) -> Vec3 {
        self.mover.velocity_at(place - self.mover.position) * self.dt
    }

    fn gives(&self, place: Vec3, way: Vec3) -> f32 {
        let lever = (place - self.mover.position).cross(way);
        self.mover.inv_mass + lever.dot(self.mover.inv_inertia * lever)
    }

    fn pushed(&mut self, place: Vec3, push: Vec3) {
        let (mover, way) = (&mut *self.mover, &mut *self.way);
        let impulse = push / self.dt;
        way.touched = true;
        way.impulse += impulse;
        way.moment += place.cross(impulse);
        if mover.inv_mass > 0.0 {
            let (velocity, spin) = (mover.velocity, mover.spin);
            mover.push(place - mover.position, impulse);
            mover.position += (mover.velocity - velocity) * self.dt;
            let turn = Quat::from_scaled_axis((mover.spin - spin) * self.dt);
            way.turn = (turn * way.turn).normalize();
        }
    }
}

/// Keeps points of something elastic out of something that never moves, and from sliding along it.
fn push_off(
    elastic: &mut Elastic,
    points: &[(usize, u32, u32)],
    dt: f32,
    surface: impl Fn(Vec3) -> (f32, Vec3),
) {
    let mut holds = Holds::new(elastic);
    for &(_, n, _) in points {
        let anchor = elastic.anchor(n);
        let (distance, out) = surface(elastic.place(&anchor));
        let gives = elastic.give(&anchor);
        if distance < 0.0 && gives > 0.0 {
            let slid = elastic.moved(&anchor);
            holds.shove(elastic, &anchor, answer(-distance, out, slid, gives, dt));
        }
    }
    holds.hold(elastic, GRIP, &mut Fixed);
}

/// Pushes the points near a capsule out of it, as far as its force goes.
fn push_with(pusher: &Pusher, near: &[(usize, u32)], elastics: &mut [Elastic], dt: f32) {
    let mut left = pusher.force * dt * dt;
    let [a, b] = pusher.ends;
    let way = b - a;
    for &(e, n) in near {
        let elastic = &mut elastics[e];
        let anchor = elastic.anchor(n);
        let p = elastic.place(&anchor);
        let share = (p - a).dot(way) / way.length_squared().max(1e-9);
        let off = p - (a + way * share.clamp(0.0, 1.0));
        let depth = pusher.radius - off.length();
        let gives = elastic.give(&anchor);
        if depth <= 0.0 || gives <= 0.0 || left <= 0.0 {
            continue;
        }
        let push = (depth.min(PUSH_OUT * dt) / gives).min(left);
        left -= push;
        elastic.shove(&anchor, off.normalize_or(Vec3::NEG_Y) * push);
    }
}

impl World {
    /// Whether something elastic is within reach of a ball.
    pub(crate) fn touches_elastic(&self, p: Vec3, reach: f32) -> bool {
        self.elastics.iter().any(|e| e.is_near(p, reach))
    }

    /// Whether a body lies on something elastic, or leans on it.
    pub(crate) fn leans_on_elastic(&self, body: &Body) -> bool {
        const REACH: f32 = 0.06;
        self.elastics.iter().any(|e| e.touches(body, REACH))
    }
}
