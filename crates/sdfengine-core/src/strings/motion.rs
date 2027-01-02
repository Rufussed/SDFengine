//! How threads move. As in `elastic/motion.rs`, this is position based dynamics (XPBD) in many small steps, and the bodies
//! that they touch or hang from move along in those, so that both push each other.

use super::{Holder, Section, Strings};
use crate::{
    collections::HashMap,
    elastic::contact::{
        FRICTION, Fixed, Holding, MARGIN, Moving, WAKES, Way, answer, hand_on, move_along, overlap,
    },
    maths,
    movers::{self, Mover},
    physics::{Body, GRAVITY, World},
};
use glam::{Quat, Vec3};

/// How many small steps go into one. With fewer, strings are softer than their stiffness says.
pub(super) const SUBSTEPS: usize = 16;
/// Masses are in cubic metres of concrete, which weigh this much, in kilograms.
pub(super) const CONCRETE: f32 = 2400.0;
/// How quickly the air slows threads down, as a share of their speed in each second.
const AIR: f32 = 0.9;
/// Silk swallows most of a blow. Besides what always pulls back, something that is this many times as stiff does so too,
/// but gets used to any length, in about this many seconds.
const SWALLOWS: f32 = 3.0;
const SETTLES: f32 = 0.2;
/// Nothing moves faster than this, in metres a second.
const MAX_SPEED: f32 = 80.0;
/// A net that is slower than this for that long falls asleep, in metres a second and seconds.
const SLEEP_SPEED: f32 = 0.03;
const SLEEP_DELAY: f32 = 1.0;
/// How many places along a section are tested against other things.
pub(super) const SAMPLES: usize = 4;
/// The threads that are this close to somebody who walks are solid to them, in metres.
const NEAR_WALKER: f32 = 1.0;

/// The places along a section that are tested, and how far along they are, from 0 to 1.
pub(super) fn samples([a, b]: [Vec3; 2]) -> impl Iterator<Item = (Vec3, f32)> {
    (0..SAMPLES).map(move |k| {
        let share = (k as f32 + 0.5) / SAMPLES as f32;
        (a.lerp(b, share), share)
    })
}

/// How far a place is from a body, and the way out, as that sees it. `None` if it is further than `margin`.
pub(super) fn surface_of(body: &Body, local: Vec3, margin: f32) -> Option<(f32, Vec3)> {
    if body.is_stone() {
        let far = local.length() - body.radius;
        return (far < margin).then(|| (far, local.normalize_or(Vec3::Y)));
    }
    body.piece.near_surface(local, margin)
}

/// What is near one net.
struct Around {
    /// For each of its points that is held by a body: the number of that in the list of bodies.
    carriers: Vec<Option<usize>>,
    /// The sections near each body, and whether it sticks to threads at all. Then those near each solid, by their numbers.
    /// The ground is `GROUND`.
    bodies: Vec<(usize, Vec<u32>, bool)>,
    fixed: Vec<(usize, Vec<u32>)>,
    /// The same for each of the world's pushers.
    pushers: Vec<(usize, Vec<u32>)>,
    /// Whether something that moves touches it.
    is_moved: bool,
    /// How fast it was at the start of the step.
    speed: f32,
}

const GROUND: usize = usize::MAX;

/// Everything that moves along with the nets in the small steps.
pub(super) struct Ghosts {
    movers: Vec<Mover>,
    mover_of: Vec<usize>,
    ways: Vec<Way>,
}

impl Ghosts {
    fn moving(&mut self, body: usize, dt: f32) -> Moving<'_> {
        let mover = self.mover_of[body];
        Moving {
            mover: &mut self.movers[mover],
            way: &mut self.ways[mover],
            dt,
        }
    }

    /// Where a body is now, and how it is turned.
    pub(super) fn pose(&self, body: &Body, number: usize) -> (Vec3, Quat) {
        let mover = self.mover_of[number];
        let way = &self.ways[mover];
        let arm = way.turn * (body.position - way.start);
        (self.movers[mover].position + arm, way.turn * body.rotation)
    }
}

impl Strings {
    fn top_speed(&self) -> f32 {
        let squares = self.nodes.iter().map(|n| n.velocity.length_squared());
        squares.fold(0.0, f32::max).sqrt()
    }

    /// The sections that may touch something in this box within the next step.
    fn near(&self, (lo, hi): (Vec3, Vec3), margin: f32) -> Vec<u32> {
        let near = self.sections.iter().enumerate().filter(|(_, section)| {
            let [a, b] = self.places(section);
            overlap((a.min(b), a.max(b)), (lo, hi), margin)
        });
        near.map(|(n, _)| n as u32).collect()
    }

    /// Leaves out the sections of these that are nowhere near the material, such as all those in the middle of a big ring.
    /// `is_near` is given the middle of one and how far it can be from that.
    fn only_near(&self, mut found: Vec<u32>, is_near: impl Fn(Vec3, f32) -> bool) -> Vec<u32> {
        found.retain(|&n| {
            let section = &self.sections[n as usize];
            let [a, b] = self.places(section);
            // What sticks to something may be stretched away from that.
            section.stuck.iter().any(Option::is_some)
                || is_near(a.midpoint(b), 0.5 * a.distance(b) + section.radius)
        });
        found
    }

    fn look_around(&self, world: &World, index: &HashMap<u32, usize>, dt: f32) -> Around {
        let carriers = self.nodes.iter().map(|node| match node.held?.by {
            Holder::Body(id) => index.get(&id).copied(),
            _ => None,
        });
        let speed = self.top_speed();
        let bounds = self.bounds();
        let margin = MARGIN + speed * dt;
        let mut bodies = Vec::new();
        for (i, body) in world.bodies.iter().enumerate() {
            if self.climbers.contains(&body.id) {
                continue;
            }
            let turning = body.spin.length() * body.piece.size().length();
            let margin = margin + (body.velocity.length() + turning) * dt;
            if overlap(bounds, body.bounds(), margin) {
                let near = self.only_near(self.near(body.bounds(), margin), |middle, reach| {
                    surface_of(body, body.to_local(middle), reach + margin).is_some()
                });
                let limb = world.members.get(&body.id);
                let sticks = limb.is_none_or(|limb| limb.sticks);
                bodies.extend((!near.is_empty()).then_some((i, near, sticks)));
            }
        }
        let mut fixed = Vec::new();
        for (s, solid) in world.solids.iter().enumerate() {
            let space = (solid.min, solid.max);
            if !self.asleep && overlap(bounds, space, margin) {
                let near = self.only_near(self.near(space, margin), |middle, reach| {
                    solid.surface(middle).0 < reach + margin
                });
                fixed.extend((!near.is_empty()).then_some((s, near)));
            }
        }
        if world.ground && !self.asleep && bounds.0.y < margin {
            let below = (Vec3::NEG_INFINITY, Vec3::INFINITY.with_y(0.0));
            fixed.push((GROUND, self.near(below, margin)));
        }
        let mut pushers = Vec::new();
        for (n, pusher) in world.pushers.iter().enumerate() {
            let [a, b] = pusher.ends;
            let space = (a.min(b) - pusher.radius, a.max(b) + pusher.radius);
            if overlap(bounds, space, margin) || self.is_stuck_to(Holder::Pusher(pusher.id)) {
                let mut near = self.near(space, margin);
                self.add_stuck(Holder::Pusher(pusher.id), &mut near);
                pushers.extend((!near.is_empty()).then_some((n, near)));
            }
        }
        Around {
            carriers: carriers.collect(),
            bodies,
            fixed,
            pushers,
            is_moved: false,
            speed,
        }
    }

    /// Whether anything that moves is near enough to wake it.
    fn is_disturbed(&self, around: &Around, ghosts: &Ghosts) -> bool {
        let near = around.bodies.iter().map(|(i, ..)| *i);
        let held = around.carriers.iter().copied().flatten();
        !around.pushers.is_empty()
            || near.chain(held).any(|i| {
                let mover = &ghosts.movers[ghosts.mover_of[i]];
                mover.inv_mass > 0.0 && mover.velocity.length() + mover.spin.length() > 0.02
            })
    }

    /// Lets every point go on by itself, and those that are held with what holds them.
    fn drift(&mut self, world: &World, around: &Around, ghosts: &Ghosts, dt: f32) {
        for (node, carrier) in self.nodes.iter_mut().zip(&around.carriers) {
            (node.before, node.moved) = (node.at, Vec3::ZERO);
            if let (Some(hold), Some(carrier)) = (node.held, *carrier) {
                let (middle, turn) = ghosts.pose(&world.bodies[carrier], carrier);
                node.shift(middle + turn * hold.place - node.before);
            } else if node.inv_mass > 0.0 {
                node.velocity += (GRAVITY + node.pulled * node.inv_mass) * dt;
                node.shift(node.velocity * dt);
            }
        }
    }

    /// How hard a section pulls for each metre that it is stretched by.
    fn pull_of(&self, section: &Section) -> f32 {
        let area = std::f32::consts::PI * section.radius * section.radius;
        let stiffness = self.silks[section.silk].stiffness * 1000.0 / CONCRETE;
        stiffness * area / section.rest * (1.0 + SWALLOWS)
    }

    /// Pulls in everything that is stretched.
    fn pull_together(&mut self, around: &Around, ghosts: &mut Ghosts, dt: f32) {
        for section in &self.sections {
            let [a, b] = section.ends.map(|n| n as usize);
            let way = self.nodes[b].at - self.nodes[a].at;
            let length = way.length();
            // What both springs of a thread together pull towards.
            let rest = (section.rest + SWALLOWS * section.used_to) / (1.0 + SWALLOWS);
            let excess = length - rest;
            if excess <= 0.0 {
                continue;
            }
            let way = way / length;
            let pull = self.pull_of(section) * dt * dt;
            let mut gives = 1.0 / pull;
            for n in [a, b] {
                gives += match around.carriers[n] {
                    Some(body) => ghosts.moving(body, dt).gives(self.nodes[n].at, way),
                    None => self.nodes[n].inv_mass,
                };
            }
            let push = way * (excess / gives);
            for (n, push) in [(a, push), (b, -push)] {
                let node = &mut self.nodes[n];
                match around.carriers[n] {
                    Some(body) => ghosts.moving(body, dt).pushed(node.at, push),
                    None => node.shift(push * node.inv_mass),
                }
            }
        }
    }

    /// Whether one of the ends of a section is held by this. It may go into that.
    fn is_held_by(&self, section: &Section, holder: Holder) -> bool {
        let mut ends = section.ends.iter().map(|&n| self.nodes[n as usize].held);
        ends.any(|held| held.is_some_and(|hold| hold.by == holder))
    }

    /// How easily a place on a section gives way, and how far it moved in this small step.
    pub(super) fn motion_at(&self, section: &Section, share: f32) -> (f32, Vec3) {
        let [a, b] = section.ends.map(|n| &self.nodes[n as usize]);
        let (u, v) = (1.0 - share, share);
        let gives = u * u * a.inv_mass + v * v * b.inv_mass;
        (gives, a.moved * u + b.moved * v)
    }

    pub(super) fn shove(&mut self, section: &Section, share: f32, push: Vec3) {
        for (n, weight) in section.ends.into_iter().zip([1.0 - share, share]) {
            let node = &mut self.nodes[n as usize];
            node.shift(push * (weight * node.inv_mass));
        }
    }

    /// Keeps a place on a section out of something, and from sliding along that.
    fn push_off(
        &mut self,
        section: &Section,
        (p, share): (Vec3, f32),
        (depth, out): (f32, Vec3),
        other: &mut impl Holding,
        dt: f32,
    ) {
        let (gives, moved) = self.motion_at(section, share);
        let total = gives + other.gives(p, out);
        if gives <= 0.0 {
            return;
        }
        let slid = moved - other.moved(p);
        let push = answer(depth, out, slid, total, dt);
        let along = slid.reject_from_normalized(out);
        let total = gives + other.gives(p, along.normalize_or_zero());
        let push = push - (along / total).clamp_length_max(FRICTION * push.length());
        self.shove(section, share, push);
        other.pushed(p, -push);
    }

    fn push_apart(&mut self, world: &World, around: &mut Around, ghosts: &mut Ghosts, dt: f32) {
        for (i, near, sticks) in &around.bodies {
            let body = &world.bodies[*i];
            for &n in near {
                let section = self.sections[n as usize];
                if self.is_held_by(&section, Holder::Body(body.id)) {
                    continue;
                }
                let holder = Holder::Body(body.id);
                for (k, (_, share)) in samples([Vec3::ZERO; 2]).enumerate() {
                    let (middle, turn) = ghosts.pose(body, *i);
                    if let Some(place) = section.place_on(k, holder) {
                        let mut moving = ghosts.moving(*i, dt);
                        around.is_moved |= moving.mover.inv_mass > 0.0;
                        self.hold_on(&section, share, middle + turn * place, &mut moving, dt);
                    }
                    let [a, b] = self.places(&section);
                    let p = a.lerp(b, share);
                    let (middle, turn) = ghosts.pose(body, *i);
                    let local = turn.inverse() * (p - middle);
                    let Some((far, out)) = surface_of(body, local, section.radius) else {
                        continue;
                    };
                    let mut moving = ghosts.moving(*i, dt);
                    if moving.mover.inv_mass > 0.0 {
                        around.is_moved = true;
                    } else {
                        moving.way.wakes |= around.speed > WAKES;
                    }
                    let depth = section.radius - far;
                    self.push_off(&section, (p, share), (depth, turn * out), &mut moving, dt);
                    if *sticks {
                        self.stick(n, k, holder, local + out * depth);
                    }
                }
            }
        }
        for (n, near) in &around.pushers {
            let pusher = &world.pushers[*n];
            let mut left = pusher.force * dt * dt;
            let [from, to] = pusher.ends;
            let way = to - from;
            for &n in near {
                let section = self.sections[n as usize];
                for (k, (_, share)) in samples([Vec3::ZERO; 2]).enumerate() {
                    if let Some(place) = section.place_on(k, Holder::Pusher(pusher.id)) {
                        self.pull_at(pusher, &section, share, from + place, dt);
                    }
                    let [a, b] = self.places(&section);
                    let p = a.lerp(b, share);
                    let along = (p - from).dot(way) / way.length_squared().max(1e-9);
                    let off = p - (from + way * along.clamp(0.0, 1.0));
                    let depth = pusher.radius + section.radius - off.length();
                    let (gives, moved) = self.motion_at(&section, share);
                    let sticks = pusher.sticks > 0.0 && self.is_sticky(&section);
                    // Whoever it sticks to feels what the thread pushes back with. Others don't, so how hard they push is
                    // all that stops them from going through it.
                    let most = if sticks { f32::INFINITY } else { left };
                    if depth <= 0.0 || gives <= 0.0 || most <= 0.0 {
                        continue;
                    }
                    let out = off.normalize_or(Vec3::NEG_Y);
                    let push = answer(depth, out, moved, gives, dt).clamp_length_max(most);
                    left -= push.length();
                    self.shove(&section, share, push);
                    if sticks {
                        // Else the threads in front of them would only ever pull, and drag them along by themselves.
                        self.note_pull(pusher.id, push, Vec3::ZERO, dt);
                        self.stick(n, k, Holder::Pusher(pusher.id), p + out * depth - from);
                    }
                }
            }
        }
        // Last, so that nothing is pushed into the ground.
        for (s, near) in &around.fixed {
            for &n in near {
                let section = self.sections[n as usize];
                if *s != GROUND && self.is_held_by(&section, Holder::Solid(*s as u32)) {
                    continue;
                }
                let holder = match *s {
                    GROUND => Holder::Ground,
                    s => Holder::Solid(s as u32),
                };
                for (k, (_, share)) in samples([Vec3::ZERO; 2]).enumerate() {
                    if let Some(place) = section.place_on(k, holder) {
                        self.hold_on(&section, share, place, &mut Fixed, dt);
                    }
                    let [a, b] = self.places(&section);
                    let p = a.lerp(b, share);
                    let (far, out) = match *s {
                        GROUND => (p.y, Vec3::Y),
                        s => world.solids[s].surface(p),
                    };
                    let depth = section.radius - far;
                    if depth > 0.0 {
                        self.push_off(&section, (p, share), (depth, out), &mut Fixed, dt);
                        self.stick(n, k, holder, p + out * depth);
                    }
                }
            }
        }
    }

    fn take_speeds(&mut self, dt: f32) {
        for node in &mut self.nodes {
            let velocity = node.moved / dt;
            node.velocity = if velocity.is_finite() {
                velocity.clamp_length_max(MAX_SPEED)
            } else {
                node.at = node.before;
                Vec3::ZERO
            };
        }
    }

    /// Lets the threads get used to how long they are.
    fn settle(&mut self, dt: f32) {
        let share = 1.0 - maths::exp(-dt / SETTLES);
        for section in &mut self.sections {
            let [a, b] = section.ends.map(|n| self.nodes[n as usize].at);
            let length = a.distance(b).max(section.rest);
            section.used_to += (length - section.used_to) * share;
        }
    }

    /// Slows down the swinging.
    fn calm(&mut self, dt: f32) {
        let air = maths::exp(-AIR * dt);
        for node in &mut self.nodes {
            node.velocity *= air;
        }
    }
}

impl World {
    pub(super) fn move_strings(&mut self, nets: &mut [Strings], dt: f32) {
        let index: HashMap<u32, usize> =
            (self.bodies.iter().enumerate().map(|(i, b)| (b.id, i))).collect();
        let (movers, mover_of) = movers::gather(&self.bodies);
        let ways = movers.iter().map(Way::new).collect();
        let mut ghosts = Ghosts {
            movers,
            mover_of,
            ways,
        };
        let mut active = Vec::new();
        for net in nets {
            let around = net.look_around(self, &index, dt);
            if net.is_disturbed(&around, &ghosts) {
                net.wake();
            }
            net.pulls.clear();
            net.reached = self.reached_by_walker(net);
            if !net.asleep {
                active.push((net, around));
            }
        }
        if active.is_empty() {
            return;
        }
        let step = dt / SUBSTEPS as f32;
        for _ in 0..SUBSTEPS {
            move_along(&mut ghosts.movers, &mut ghosts.ways, step);
            for (net, around) in &mut active {
                net.drift(self, around, &ghosts, step);
                net.pull_together(around, &mut ghosts, step);
                net.push_apart(self, around, &mut ghosts, step);
                net.take_speeds(step);
                net.settle(step);
            }
        }
        for (net, around) in &mut active {
            net.come_off(self, &index, &ghosts);
            net.calm(dt);
            net.still_for = if net.top_speed() > SLEEP_SPEED || around.is_moved {
                0.0
            } else {
                net.still_for + dt
            };
            if net.still_for > SLEEP_DELAY {
                net.asleep = true;
                for node in &mut net.nodes {
                    node.velocity = Vec3::ZERO;
                }
            }
            if net.bounds().0.y < super::ABYSS {
                net.sweep();
                net.version += 1;
                net.weigh();
            }
        }
        hand_on(&ghosts.movers, &ghosts.ways, self);
    }

    /// The sections that somebody who walks may bump into.
    fn reached_by_walker(&self, net: &Strings) -> Vec<u32> {
        let bounds = net.bounds();
        let mut found = Vec::new();
        for pusher in &self.pushers {
            let [a, b] = pusher.ends;
            let space = (a.min(b), a.max(b));
            let reach = pusher.radius + NEAR_WALKER;
            if overlap(bounds, space, reach) {
                found.extend(net.near(space, reach));
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}
