//! The spiderCreature walks: on the ground, up walls and along ceilings. A level that has her parts in it, as
//! DungeonBuilder makes them, gets one that moves.
//!
//! `spider/gait.rs` says where her feet go and where that puts her body, `spider/neck.rs` how she holds her neck and
//! head, and `spider/rig.rs` how a leg bends. All of that is a pose, and her parts are pulled there. They stay
//! ordinary bodies, which hang together by links like the limbs of a ragdoll. So whatever is shot off falls, and she
//! walks on with the legs that are left. With too few of them, she drops for good.
//!
//! `spider/grip.rs` says how much her feet hold. Whoever pulls or hits harder than that has her come loose, and then
//! `spider/loose.rs` has her tumble like any other thing until her feet find something again. `spider/web.rs` hangs her on the
//! threads that she climbs on.

mod gait;
mod grip;
mod limbs;
mod loose;
mod motion;
mod neck;
mod rig;
mod shape;
mod web;
#[cfg(test)]
mod web_tests;

use crate::{enemies::closest, footing::sticks};
use gait::{Footing, Gait, Ground, On, Wish};
use glam::{Quat, Vec3};
use grip::Grip;
use limbs::Limbs;
use loose::Loose;
use motion::Motion;
use neck::Neck;
use rig::Rig;
use sdfengine_core::rapier::rapier3d::prelude::*;
use sdfengine_core::{
    collections::{HashMap, HashSet},
    links::{Link, Member},
    maths,
    physics::{Body, GRAVITY, World},
    random::Random,
    rapier::{BODY, Engine, SOLID, push, rapier3d::prelude::Pose as Place},
    rig::RigPart,
    solid::Solid,
    strings::{Grasp, Strings, Threads},
    structure::{Weld, is_firm},
};
use shape::Shapes;
use web::Web;

/// What a game can decide about her. Lengths and speeds are for the usual size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpiderRules {
    /// How fast she walks, in metres a second, and turns, in radians a second.
    pub speed: f32,
    pub turn: f32,
    /// She doesn't go further than about this from where she started, in metres.
    pub strays: f32,
    /// How long she walks before she stands still for a while, and how long that is, in seconds.
    pub walks_for: f32,
    pub rests_for: f32,
    /// How much each foot holds before it is torn off, where 1 is her own weight. What tears at them all is shared out.
    pub grip: f32,
    /// Pushed along a floor, she slides. Any faster than this she loses her footing, in metres a second.
    pub trips_at: f32,
    /// How deep she can be in something before she loses her footing and is pushed out, in metres.
    pub overlaps: f32,
    /// How long she lies on her back before she gets herself turned over, in seconds, more or less.
    pub gets_up: f32,
}

/// Whatever cuts more than this away around a joint takes the part off, in metres.
const NEAR_JOINT: f32 = 0.012;
/// How far a joint bends in any direction, in radians. Only once she is limp does that matter.
const BENDS: f32 = 3.1;
/// How quickly a part goes back to its place: this share of the way in a second.
const EAGER: f32 = 20.0;
/// The most that her muscles can change in a second, for the speed and the spin of a part.
const STRENGTH: (f32, f32) = (1800.0, 12000.0);
/// She needs this many legs, and at least this share of each part of one.
const NEEDS: usize = 4;
const LEAST: f32 = 0.5;
/// For how many seconds she turns the same way while she wanders about.
const TURNS_FOR: f32 = 3.0;
/// She turns away if this many feet find nothing to stand on.
const AT_EDGE: usize = 4;
/// But on something narrow they never all do. After so many seconds of that she walks on regardless, for that long.
const TURNS_AWAY_FOR: f32 = 6.0;
const DARES_FOR: f32 = 5.0;
/// Away from the edge she forgets that this many times as fast, or she would turn the wrong way at the next one.
const FORGETS: f32 = 4.0;
/// How quickly she gets from one way of turning to another: this share of the way in a second.
const STEERS: f32 = 4.0;

/// She was torn off, and didn't just lose her footing, if what did that would have thrown her at least this fast, in
/// metres a second.
const TORN: f32 = 0.5;

/// Her body may be as deep in something as the rules say, as walking brings her a little way into corners now and then,
/// and a leg this much deeper, in metres, as those get out by themselves. Something thin that goes right through her may
/// only be this deep in the middle of her. If it is more for so many seconds, she loses her footing, and the physics
/// pushes her out of there like any loose thing. About this many points of each of her bodies are looked at for that.
const LEGS_OVERLAP: f32 = 0.2;
const GOES_THROUGH: f32 = 0.08;
const OVERLAPS_FOR: f32 = 0.15;
const LOOKS_AT: usize = 80;
/// She doesn't get out of there any faster than this, in metres a second, or she would be shot across the room.
const PUSHED_OUT_AT: f32 = 4.0;

/// Nothing of her is further than this from the middle of her body, in metres.
const NEAR: f32 = 4.0;
/// Slower than this share of her speed she is stuck. After so many seconds of that she backs out, for this long.
const STUCK: f32 = 0.2;
const GIVES_UP: f32 = 0.6;
const BACKS_OUT: f32 = 1.5;

/// The word that the names of her parts start with, and what they are as [`Member`]s. The number of a part there is that of
/// the segment of her rig, all of which moves as one.
pub const KIND: &str = "spider";

/// All of them in a level.
#[derive(Default)]
pub struct Spiders {
    all: Vec<Spider>,
}

struct Spider {
    creature: usize,
    rig: Rig,
    gait: Gait,
    limbs: Limbs,
    /// Where each segment should be by now, in the world.
    places: Vec<Place>,
    /// The mass that each segment had at first.
    masses: Vec<f32>,
    is_limp: bool,
    home: Vec3,
    random: Random,
    /// The way that she turns now, from -1 to 1, and for how many more seconds.
    turns: (f32, f32),
    /// Whether she walks, and for how many more seconds.
    walks: (bool, f32),
    /// For how long she has been stuck, and for how many more seconds she backs out of there, in seconds.
    stuck: f32,
    backs_out: f32,
    /// To which side she turns away from an edge, and for how long already, in seconds. Below zero she walks on
    /// regardless for that long.
    edge: (f32, f32),
    /// How fast she turns right now, as a share of the most.
    steers: f32,
    grip: Grip,
    /// For how long something has been too deep in her, in seconds.
    overlaps: f32,
    /// Set as long as nothing holds her.
    loose: Option<Loose>,
    web: Web,
}

/// How one of them is doing.
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    /// The middle of her body, and which way is up for that.
    pub at: Vec3,
    pub up: Vec3,
    pub head: Vec3,
    pub head_up: Vec3,
    pub is_limp: bool,
    pub is_falling: bool,
}

/// The world, as her feet feel it: whatever is too heavy to be kicked aside, except herself.
struct Feet<'a> {
    engine: &'a Engine,
    bodies: &'a [Body],
    /// Where each body that she can stand on is in that list.
    firm: &'a HashMap<u32, usize>,
    around: Around<'a>,
    /// The nets, and the threads that are close to her.
    nets: &'a [Strings],
    threads: Threads,
    /// Which way is up for her. A thread has no side of its own, so she stands on it as she is.
    up: Vec3,
}

impl Feet<'_> {
    fn on_thread(&self, grasp: Grasp) -> Footing {
        let normal = self.up.reject_from_normalized(grasp.along);
        Footing {
            at: grasp.at,
            normal: normal.normalize_or(self.up),
            on: Some(On::Thread(grasp)),
            sticks: 1.0,
        }
    }
}

/// What she could stand on, as far as it is close to her.
struct Around<'a> {
    bodies: Vec<&'a Body>,
    solids: Vec<&'a Solid>,
    /// Whether there is flat ground below everything.
    ground: bool,
}

impl<'a> Around<'a> {
    fn new(world: &'a World, firm: &HashMap<u32, usize>, at: Vec3) -> Self {
        let is_near = |lo: Vec3, hi: Vec3| at.distance(at.clamp(lo, hi)) < NEAR;
        let bodies = firm.values().map(|&i| &world.bodies[i]);
        let solids = world.solids.iter();
        Self {
            bodies: bodies
                .filter(|body| is_near(body.bounds().0, body.bounds().1))
                .collect(),
            solids: solids.filter(|it| is_near(it.min, it.max)).collect(),
            ground: world.ground,
        }
    }

    /// How far a point is from the nearest surface, or how deep it is in something if that is below zero.
    fn gap(&self, at: Vec3) -> f32 {
        let bodies = self.bodies.iter();
        bodies
            .map(|body| body.piece.distance(body.to_local(at)))
            .chain(self.solids.iter().map(|solid| solid.surface(at).0))
            .chain(self.ground.then_some(at.y))
            .fold(f32::INFINITY, f32::min)
    }
}

impl Ground for Feet<'_> {
    fn between(&self, from: Vec3, to: Vec3) -> Option<Footing> {
        let firm = |_, collider: &Collider| match collider.user_data & !0xFFFF_FFFF {
            SOLID => true,
            BODY => self.firm.contains_key(&(collider.user_data as u32)),
            _ => false,
        };
        let filter = QueryFilter::new().predicate(&firm);
        let queries = self.engine.rapier.query_pipeline_with_filter(filter);
        let ray = Ray::new(from, to - from);
        let (collider, hit) = queries.cast_ray_and_get_normal(&ray, 1.0, true)?;
        let (at, normal) = (ray.point_at(hit.time_of_impact), hit.normal);
        let data = self.engine.rapier.colliders.get(collider)?.user_data;
        let body = (data & !0xFFFF_FFFF == BODY)
            .then(|| self.firm.get(&(data as u32)))
            .flatten()
            .map(|&i| &self.bodies[i]);
        let sticks = body.map_or(1.0, sticks);
        let on = (body.filter(|body| !body.anchored))
            .map(|body| On::Body(body.id, body.to_local(at), body.rotation.inverse() * normal));
        Some(Footing {
            at,
            normal,
            on,
            sticks,
        })
    }

    fn threads(&self, from: Vec3, to: Vec3, reach: f32) -> Vec<(f32, Footing)> {
        let found = self.threads.along([from, to], reach);
        let found = found.into_iter();
        found
            .map(|(far, grasp)| (far, self.on_thread(grasp)))
            .collect()
    }

    fn gap(&self, at: Vec3) -> f32 {
        self.around.gap(at)
    }

    fn moved(&self, footing: &Footing) -> Option<Footing> {
        let (id, at, normal) = match footing.on {
            None => return Some(*footing),
            Some(On::Thread(grasp)) => {
                let net = self.nets.iter().find(|net| net.id == grasp.net)?;
                return Some(self.on_thread(net.follow(&grasp)?));
            }
            Some(On::Body(id, at, normal)) => (id, at, normal),
        };
        let body = &self.bodies[*self.firm.get(&id)?];
        Some(Footing {
            at: body.to_world(at),
            normal: body.rotation * normal,
            on: footing.on,
            sticks: footing.sticks,
        })
    }
}

/// The bodies that feet can stand on, by their ids.
fn firm(world: &World) -> HashMap<u32, usize> {
    let is_firm = |body: &Body| {
        let light = !body.anchored && body.cluster == body.id && body.piece.mass < push::LIGHT;
        !light && !body.is_limb() && !body.is_fading() && !world.members.contains_key(&body.id)
    };
    let bodies = world.bodies.iter().enumerate();
    bodies
        .filter(|(_, body)| is_firm(body))
        .map(|(i, body)| (body.id, i))
        .collect()
}

impl Spiders {
    /// Finds the creatures among the [parts](sdfengine_core::level::Level::rig_parts) in a level that was just built, and takes
    /// them off whatever they were joined to. The level has to be read with [`CREATURES`](crate::CREATURES).
    pub fn awaken(world: &mut World, parts: &[RigPart]) -> Self {
        let parts: Vec<&RigPart> = parts.iter().filter(|part| part.kind == KIND).collect();
        if parts.is_empty() {
            return Self::default();
        }
        let mut creatures: Vec<usize> = parts.iter().map(|part| part.creature).collect();
        creatures.sort_unstable();
        creatures.dedup();
        let all = (creatures.into_iter())
            .filter_map(|creature| {
                let parts: Vec<RigPart> = (parts.iter())
                    .filter(|part| part.creature == creature)
                    .map(|&part| part.clone())
                    .collect();
                Spider::assemble(world, creature, &parts)
            })
            .collect();
        world.regroup();
        Self { all }
    }

    pub fn stances(&self) -> Vec<Stance> {
        self.all.iter().map(Spider::stance).collect()
    }

    /// Moves them all by one step, before the physics. They keep looking at the closest of `players`, if there are any.
    pub fn step(&mut self, world: &mut World, players: &[Vec3], rules: &SpiderRules, dt: f32) {
        if self.all.is_empty() {
            return;
        }
        let Some(engine) = world.engine.take() else {
            return;
        };
        let firm = firm(world);
        world.held.clear();
        let mut hangs = web::Hangs::default();
        for spider in self.all.iter_mut().filter(|spider| !spider.is_limp) {
            let held = spider.look_over(world);
            if spider.is_limp {
                continue;
            }
            let motion = Motion::of(held.iter().map(|&(i, _)| &world.bodies[i]));
            let feet = Feet {
                engine: &engine,
                bodies: &world.bodies,
                firm: &firm,
                around: Around::new(world, &firm, spider.gait.body.translation),
                nets: &world.strings,
                threads: Threads::near(world, spider.gait.body.translation, NEAR),
                up: spider.gait.body.rotation * Vec3::Y,
            };
            spider.feel(&held, &motion, &feet, rules, dt);
            // Before the first step of the physics there is nothing yet for her feet to feel.
            if engine.has_started() {
                let wish = if spider.loose.is_some() {
                    Wish::default()
                } else {
                    spider.wander(rules, dt)
                };
                let Spider {
                    gait, rig, limbs, ..
                } = spider;
                gait.step(rig, wish, limbs, &feet, dt);
                limbs.hang(rig, gait.body.rotation, dt);
                let at = gait.body.translation;
                let watches = closest(players, at).map(|player| player - at);
                limbs.move_neck(rig, gait.body.rotation, watches, dt);
            }
            let feet = spider.gait.stands_on();
            let ids = held.iter().map(|&(i, _)| world.bodies[i].id);
            (spider.web).hang(&feet, &spider.grip, &motion, ids, &mut hangs, dt);
            spider.pull(world, &held, motion, rules, dt);
        }
        world.hang_on_strings(&hangs.loads, &hangs.climbers);
        world.engine = Some(engine);
    }
}

impl Spider {
    /// Makes one of her parts, which are still wherever the level has them. Everything that moves as one stays joined,
    /// and links hold the rest together.
    fn assemble(world: &mut World, creature: usize, parts: &[RigPart]) -> Option<Self> {
        let mut bodies: HashMap<usize, Vec<usize>> = HashMap::default();
        for (i, body) in world.bodies.iter().enumerate() {
            bodies.entry(body.tower as usize).or_default().push(i);
        }
        let of = |part: usize| {
            bodies
                .get(&parts[part].carvable)
                .into_iter()
                .flatten()
                .copied()
        };
        let tip = |part: usize| {
            let RigPart { at, .. } = parts[part];
            let points = of(part).flat_map(|i| {
                let body = &world.bodies[i];
                body.piece.shell.iter().map(|&p| body.to_world(p))
            });
            points
                .max_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
                .unwrap_or(at)
        };
        let (rig, segments) = Rig::new(parts, tip)?;
        let root = parts.iter().find(|part| part.name == "body")?;
        let root = Place::from_parts(root.at, root.turn);

        let mut members: Vec<Vec<usize>> = vec![Vec::new(); rig.rest.len()];
        let mut bones: HashMap<u32, Member> = HashMap::default();
        for (part, &segment) in segments.iter().enumerate() {
            let place = root * rig.rest[segment];
            for i in of(part) {
                let body = &world.bodies[i];
                let within = place.inv_mul(&sdfengine_core::rapier::pose_of(body));
                let bone = Member {
                    kind: KIND,
                    whole: creature as u32,
                    part: segment,
                    at: within.translation,
                    turn: within.rotation,
                    size: 1.0,
                    fades: false,
                    // Spiders don't get caught in webs.
                    sticks: false,
                    sole: None,
                };
                bones.insert(body.id, bone);
                members[segment].push(i);
            }
        }
        if members.iter().any(Vec::is_empty) {
            return None;
        }
        // Whatever isn't in the same segment lets go, and doesn't make room for the other either.
        let apart = |ids: [u32; 2]| {
            let [a, b] = ids.map(|id| bones.get(&id).map(|bone| bone.part));
            (a.is_some() || b.is_some()) && a != b
        };
        world.ignore_overlaps(apart);
        let mut masses = Vec::new();
        let mut mains = Vec::new();
        for segment in &mut members {
            let mass = |&i: &usize| world.bodies[i].piece.mass;
            segment.sort_by(|a, b| mass(b).total_cmp(&mass(a)));
            masses.push(segment.iter().map(mass).sum());
            mains.push(segment[0]);
        }
        // Each part hangs on one other, whatever else it touches. Else small ones would hold on to each other when what
        // they are on is gone.
        world
            .welds
            .retain(|weld| !weld.ids.iter().any(|id| bones.contains_key(id)));
        for (segment, members) in members.iter().enumerate() {
            let main = members[0];
            for (part, _) in segments
                .iter()
                .enumerate()
                .filter(|(_, of)| **of == segment)
            {
                let above = rig::hangs_on(&parts[part].name)
                    .and_then(|name| parts.iter().position(|part| part.name == name))
                    .and_then(|above| of(above).next());
                for i in of(part) {
                    let above = above.unwrap_or(main);
                    if i != main && i != above {
                        let weld = tie(&world.bodies[above], &world.bodies[i]);
                        world.welds.push(weld);
                    }
                }
            }
            let cluster = world.bodies[main].id;
            for &i in members {
                let body = &mut world.bodies[i];
                body.cluster = cluster;
                (body.anchored, body.founded, body.unmoved) = (false, false, false);
                body.part
                    .get_or_insert(sdfengine_core::structure::Part::Cladding);
                // As long as it is whole, her shell bears any fall. What was shot or cut may break.
                body.borne = f32::INFINITY;
                body.wake();
                world.disturbed.push(body.id);
            }
        }
        for (segment, holder) in rig.holders.iter().enumerate() {
            let Some(holder) = holder else { continue };
            let joint = root * rig.rest[segment].translation;
            let ends = [mains[*holder], mains[segment]].map(|i| &world.bodies[i]);
            let places = ends.map(|body| {
                let back = body.rotation.inverse();
                (body.to_local(joint), back * root.rotation)
            });
            let gap = |side: usize| ends[side].piece.distance(places[side].0).max(0.0);
            let link = Link {
                ids: ends.map(|body| body.id),
                places,
                gaps: [gap(0), gap(1)],
                near: NEAR_JOINT,
                limits: [[-BENDS, BENDS]; 3],
            };
            world.links.push(link);
        }
        let pieces = (members.iter())
            .map(|segment| {
                let pieces = segment.iter().map(|&i| {
                    let body = &world.bodies[i];
                    let bone = &bones[&body.id];
                    (Place::from_parts(bone.at, bone.turn), body.piece.clone())
                });
                pieces.collect()
            })
            .collect();
        let shapes = Shapes::new(&rig, pieces);
        world.held.extend(bones.keys());
        world.members.extend(bones);
        let places = rig.rest.iter().map(|&place| root * place).collect();
        Some(Self {
            creature,
            gait: Gait::new(&rig, root),
            limbs: Limbs::new(&rig, shapes, Neck::new(creature as f32 * 1.7)),
            places,
            masses,
            is_limp: false,
            home: root.translation,
            random: Random::default(),
            turns: (0.0, 1.0),
            walks: (true, 2.0),
            stuck: 0.0,
            backs_out: 0.0,
            edge: (1.0, 0.0),
            steers: 0.0,
            grip: Grip::default(),
            overlaps: 0.0,
            loose: None,
            web: Web::default(),
            rig,
        })
    }

    fn stance(&self) -> Stance {
        let head = self
            .rig
            .head
            .map_or(self.gait.body, |head| self.places[head]);
        Stance {
            at: self.gait.body.translation,
            up: self.gait.body.rotation * Vec3::Y,
            head: head.translation,
            head_up: head.rotation * Vec3::Y,
            is_limp: self.is_limp,
            is_falling: self.gait.is_falling(),
        }
    }

    /// Finds everything that still hangs on her body, and which legs that leaves her with.
    fn look_over(&mut self, world: &World) -> Vec<(usize, Member)> {
        let mut clusters: HashMap<u32, Vec<usize>> = HashMap::default();
        let mut index: HashMap<u32, usize> = HashMap::default();
        let mut root: Option<usize> = None;
        for (i, body) in world.bodies.iter().enumerate() {
            let bone = world.members.get(&body.id);
            let Some(bone) =
                bone.filter(|bone| bone.kind == KIND && bone.whole == self.creature as u32)
            else {
                continue;
            };
            clusters.entry(body.cluster).or_default().push(i);
            index.insert(body.id, i);
            let is_bigger = |root: usize| body.piece.mass > world.bodies[root].piece.mass;
            if bone.part == 0 && root.is_none_or(is_bigger) {
                root = Some(i);
            }
        }
        let mut held = Vec::new();
        let mut seen: HashSet<u32> = HashSet::default();
        let mut next: Vec<u32> = root.map(|i| world.bodies[i].cluster).into_iter().collect();
        while let Some(cluster) = next.pop() {
            if !seen.insert(cluster) {
                continue;
            }
            for &i in clusters.get(&cluster).into_iter().flatten() {
                let id = world.bodies[i].id;
                held.push((i, world.members[&id]));
                let linked = world.linked_to(id).filter_map(|id| index.get(&id));
                next.extend(linked.map(|&i| world.bodies[i].cluster));
            }
        }
        let mut left = vec![0.0; self.masses.len()];
        for &(i, bone) in &held {
            left[bone.part] += world.bodies[i].piece.mass;
        }
        let is_there = |segment: usize| left[segment] >= LEAST * self.masses[segment];
        for (has, leg) in self.gait.has.iter_mut().zip(&self.rig.legs) {
            *has = leg.segments.iter().all(|&segment| is_there(segment));
        }
        for (gone, segment) in self.limbs.gone.iter_mut().zip(0..) {
            *gone = !is_there(segment);
        }
        let legs = self.gait.has.iter().filter(|has| **has).count();
        self.is_limp = !is_there(0) || legs < NEEDS;
        held
    }

    /// Notices what happened to her bodies since the last step: what tears at her feet, or where she is if they don't
    /// hold her.
    fn feel(
        &mut self,
        held: &[(usize, Member)],
        motion: &Motion,
        ground: &Feet,
        rules: &SpiderRules,
        dt: f32,
    ) {
        let bodies = ground.bodies;
        let is_stuck = self.is_stuck(bodies, held, &ground.around, rules.overlaps);
        self.overlaps = if is_stuck { self.overlaps + dt } else { 0.0 };
        (self.grip).feel(held.iter().map(|&(i, _)| &bodies[i]), motion, dt);
        if let Some(loose) = &self.loose {
            let parts: Vec<(&Body, Place)> = (held.iter())
                .map(|&(i, bone)| {
                    let within = Place::from_parts(bone.at, bone.turn);
                    (&bodies[i], self.places[bone.part] * within)
                })
                .collect();
            let body = loose::fit(self.gait.body, &parts, motion);
            self.gait.carry(body, motion.at(body.translation));
            self.gait.can_catch = loose.can_catch(motion) && !is_stuck;
        } else if self.overlaps > OVERLAPS_FOR {
            (0..self.gait.feet.len()).for_each(|foot| self.gait.let_go(foot));
        } else {
            let feet = self.gait.stands_on();
            if let Some(foot) = self.grip.gives_way(&feet, motion, rules.grip) {
                self.gait.let_go(foot);
            }
            let slides = self.grip.slide(&feet, motion, rules.grip, dt);
            if slides.length() > rules.trips_at {
                (0..self.gait.feet.len()).for_each(|foot| self.gait.let_go(foot));
            } else if slides != Vec3::ZERO
                && let Some(wall) = self.gait.slide(slides * dt, ground)
            {
                // Along that wall she can go on.
                self.grip.slides = slides - wall * slides.dot(wall).min(0.0);
            }
        }
    }

    /// Whether her body, her abdomen or a leg is too deep in something. Her neck and head are thin and get out of there by
    /// themselves. Once she is loose her legs don't count either: they give when she lies on them.
    fn is_stuck(
        &self,
        bodies: &[Body],
        held: &[(usize, Member)],
        around: &Around,
        overlaps: f32,
    ) -> bool {
        let trunk = [Some(0), self.rig.abdomen];
        let is_deep = |&(i, bone): &(usize, Member)| {
            let body = &bodies[i];
            let radius = body.piece.size().length() * 0.5;
            if around.gap(body.to_world(body.piece.box_centre())) > radius {
                return false;
            }
            // Where it really is, as something may keep it from where it should be.
            let within = Place::from_parts(bone.at, bone.turn);
            let at = sdfengine_core::rapier::pose_of(body) * within.inverse();
            let shell = &body.piece.shell;
            let every = shell.len().div_ceil(LOOKS_AT).max(1);
            let mut points = shell.iter().step_by(every).map(|&p| body.to_world(p));
            let mut middle = self.limbs.shapes().middle(bone.part, overlaps);
            points.any(|p| around.gap(p) < -overlaps)
                || middle.any(|p| around.gap(at * p) < -GOES_THROUGH)
        };
        let legs = &self.gait.depths;
        let is_leg_deep = legs.iter().any(|&depth| depth > overlaps + LEGS_OVERLAP);
        let mut trunk = (held.iter()).filter(|(_, bone)| trunk.contains(&Some(bone.part)));
        trunk.any(is_deep) || self.loose.is_none() && is_leg_deep
    }

    /// Has her muscles move her bodies to where her pose has them by now.
    fn pull(
        &mut self,
        world: &mut World,
        held: &[(usize, Member)],
        mut motion: Motion,
        rules: &SpiderRules,
        dt: f32,
    ) {
        let places = self.limbs.places(self.gait.body);
        let bodies = &mut world.bodies;
        if self.gait.is_falling() {
            let loose = self.loose.get_or_insert_with(|| {
                // What tore her off throws her.
                let slid = self.grip.slides != Vec3::ZERO;
                let (push, turn) = self.grip.take();
                motion.velocity += push / motion.mass;
                motion.spin += motion.inv_inertia * turn;
                Loose::start(slid || push.length() > TORN * motion.mass)
            });
            if self.overlaps > 0.0 {
                motion.velocity = motion.velocity.clamp_length_max(PUSHED_OUT_AT);
            }
            let rocks = loose.rock(&self.grip, &motion, self.gait.body, rules.gets_up, dt);
            motion.spin += motion.inv_inertia * rocks * dt;
            // Her last pose, with her body where it is now.
            let from: Vec<Place> = (self.limbs.was().iter())
                .map(|&place| self.gait.body * place)
                .collect();
            loose::drive(bodies, held, (&from, &places), &motion, dt);
        } else {
            if self.loose.take().is_some() {
                self.grip.take();
            }
            for &(i, bone) in held {
                let (from, to) = (self.places[bone.part], places[bone.part]);
                pull(&mut bodies[i], bone, from, to, dt);
            }
            // So they only touch what isn't fixed. As long as she is loose, she bumps into everything.
            world.held.extend(held.iter().map(|&(i, _)| bodies[i].id));
        }
        (self.grip).expect(held.iter().map(|&(i, _)| &bodies[i]), dt);
        self.places = places;
    }

    /// Where she goes: here and there, not too far from where she started, and with a rest now and then.
    fn wander(&mut self, rules: &SpiderRules, dt: f32) -> Wish {
        self.walks.1 -= dt;
        if self.walks.1 <= 0.0 {
            let walks = !self.walks.0;
            let usual = if walks {
                rules.walks_for
            } else {
                rules.rests_for
            };
            self.walks = (walks, usual * self.random.range(0.6, 1.4));
        }
        self.turns.1 -= dt;
        if self.turns.1 <= 0.0 {
            // Straight on every other time, or she would only go in circles.
            let turns = self.random.range(-1.0, 1.0) * self.random.range(0.0, 1.0).round();
            self.turns = (turns, TURNS_FOR * self.random.range(0.5, 1.5));
        }
        let body = self.gait.body;
        let to_home = self.home - body.translation;
        let mut turn = self.turns.0;
        if to_home.length() > rules.strays {
            let way = body.rotation.inverse() * to_home;
            turn = (2.0 * maths::atan2(way.x, way.z)).clamp(-1.0, 1.0);
        }
        let mut speed = rules.speed;
        let (side, time) = &mut self.edge;
        if *time < 0.0 {
            *time = (*time + dt).min(0.0);
        } else if self.gait.dangling() >= AT_EDGE {
            // Always to the same side, or she would tremble.
            if *time == 0.0 {
                *side = if turn < 0.0 { -1.0 } else { 1.0 };
            }
            (turn, speed) = (*side, 0.3 * speed);
            *time += dt;
            if *time > TURNS_AWAY_FOR {
                *time = -DARES_FOR;
            }
        } else {
            *time = (*time - FORGETS * dt).max(0.0);
        }
        if !self.walks.0 {
            self.steers = 0.0;
            return Wish::default();
        }
        // Wedged in somewhere, she backs out and goes another way.
        let is_stuck = self.gait.pace() < STUCK * speed;
        self.stuck = if is_stuck { self.stuck + dt } else { 0.0 };
        if self.stuck > GIVES_UP && self.backs_out <= 0.0 {
            self.backs_out = BACKS_OUT;
            let side = if self.random.range(-1.0, 1.0) < 0.0 {
                -1.0
            } else {
                1.0
            };
            self.turns = (side, 2.0 * BACKS_OUT);
        }
        if self.backs_out > 0.0 {
            self.backs_out -= dt;
            (turn, speed) = (self.turns.0, -0.6 * speed);
        }
        self.steers += (turn - self.steers) * (STEERS * dt).min(1.0);
        Wish {
            speed,
            turn: self.steers * rules.turn,
        }
    }
}

/// Joins a part to the one that it hangs on, wherever its surface is at the surface of that.
fn tie(above: &Body, part: &Body) -> Weld {
    let near = 0.7 * above.piece.cell.max(part.piece.cell);
    let pair = |p: Vec3| {
        let q = above.to_local(part.to_world(p));
        [above.piece.grip_point(q), part.piece.grip_point(p)]
    };
    let gap = |p: Vec3| {
        let q = above.to_local(part.to_world(p));
        above.piece.distance(q).abs()
    };
    let shell = || part.piece.shell.iter().copied();
    let touching = shell().filter(|&p| gap(p) < near).map(pair);
    let mut points: Vec<_> = touching.filter(|pair| is_firm(above, part, pair)).collect();
    if points.is_empty() {
        // It only just doesn't touch, as an eye might.
        let nearest = shell().min_by(|&a, &b| gap(a).total_cmp(&gap(b)));
        points.push(pair(nearest.unwrap_or(Vec3::ZERO)));
    }
    Weld::new([above.id, part.id], points)
}

/// How something turns from one to the other, as an axis times an angle.
fn turn_between(from: Quat, to: Quat) -> Vec3 {
    let way = to * from.inverse();
    let way = if way.w < 0.0 { -way } else { way };
    way.to_scaled_axis()
}

/// Pulls a part along with the place where its segment should be, as hard as her muscles can.
fn pull(body: &mut Body, bone: Member, from: Place, to: Place, dt: f32) {
    let place = |segment: Place| segment * Place::from_parts(bone.at, bone.turn);
    let (from, to) = (place(from), place(to));
    let velocity =
        (to.translation - from.translation) / dt + (from.translation - body.position) * EAGER;
    let spin = turn_between(from.rotation, to.rotation) / dt
        + turn_between(body.rotation, from.rotation) * EAGER;
    let (hard, twist) = STRENGTH;
    body.wake();
    body.velocity += (velocity - body.velocity).clamp_length_max(hard * dt);
    body.spin += (spin - body.spin).clamp_length_max(twist * dt);
    // She carries her own weight. The step adds this right away.
    body.velocity -= GRAVITY * dt;
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::{
        level::Level,
        piece::Piece,
        saber::{Blade, Slash},
    };

    pub const DT: f32 = 1.0 / 60.0;
    pub const RULES: SpiderRules = SpiderRules {
        speed: 1.0,
        turn: 0.4,
        strays: 100.0,
        walks_for: 1000.0,
        rests_for: 0.1,
        grip: 0.7,
        trips_at: 5.0,
        overlaps: 0.3,
        gets_up: 3.0,
    };

    /// Where she stands at first.
    pub const STARTS: Vec3 = Vec3::new(1.0, 0.0, 1.0);

    pub struct Scene {
        pub world: World,
        pub spiders: Spiders,
    }

    impl Scene {
        /// Her on the ground, in a room of these walls: the middle and the size of each.
        pub fn new(walls: &[(Vec3, Vec3)]) -> Self {
            let mut scene = Self::room();
            let bones = &scene.world.members;
            scene.world.bodies.retain(|b| bones.contains_key(&b.id));
            scene.world.solids.clear();
            let mut world = scene.world;
            world.ground = true;
            for &(at, size) in walls {
                let i = world.bodies.len();
                world.place(Piece::cuboid(size), at + STARTS, Quat::IDENTITY, true);
                world.bodies[i].anchored = true;
            }
            scene.spiders.all[0].turns = (0.0, 1e9);
            Self { world, ..scene }
        }

        pub fn step(&mut self) {
            self.spiders.step(&mut self.world, &[], &RULES, DT);
            self.world.step(DT);
        }

        pub fn at(&self) -> Stance {
            self.spiders.stances()[0]
        }

        /// The room that she walks about in.
        fn room() -> Self {
            Self::load(include_bytes!(
                "../../sdfengine-core/tests/data/spider-room.glb"
            ))
        }

        pub fn load(file: &[u8]) -> Self {
            let mut level = Level::from_glb_with(file, 1.0, crate::CREATURES).unwrap();
            assert_eq!(level.problems, Vec::<String>::new());
            let mut world = World::from_level(&mut level);
            let mut spiders = Spiders::awaken(&mut world, &level.rig_parts);
            assert_eq!(spiders.all.len(), 1);
            // Any other number here makes her walk another way, to see whether a test holds for more than one of them.
            let seed = std::env::var("SEED").map_or(0, |seed| seed.parse().unwrap());
            for _ in 0..seed {
                spiders.all[0].random.range(0.0, 1.0);
                spiders.all[0].walks.1 += 0.01;
            }
            Self { world, spiders }
        }

        /// How far the part that is furthest from its place is.
        pub fn off(&self) -> f32 {
            let spider = &self.spiders.all[0];
            let bodies = self.world.bodies.iter();
            let parts = bodies.filter_map(|b| Some((b, self.world.members.get(&b.id)?)));
            parts
                .map(|(body, bone)| (spider.places[bone.part] * bone.at).distance(body.position))
                .fold(0.0, f32::max)
        }
    }

    #[test]
    fn she_walks_on_the_ground_without_losing_anything() {
        let mut scene = Scene::new(&[]);
        let count = scene.world.bodies.len();
        for _ in 0..800 {
            scene.step();
            assert!(
                scene.off() < 0.12,
                "{} off at {:?}",
                scene.off(),
                scene.at()
            );
        }
        let stance = scene.at();
        assert!(stance.at.z > 10.0, "{stance:?}");
        assert!((1.0..1.6).contains(&stance.at.y), "{stance:?}");
        assert!(stance.up.y > 0.97 && stance.head_up.y > 0.99, "{stance:?}");
        assert_eq!(scene.world.bodies.len(), count);
    }

    #[test]
    fn she_climbs_a_wall_and_crosses_the_ceiling_with_her_head_up() {
        let mut scene = Scene::new(&[
            (Vec3::new(0.0, 6.0, 9.0), Vec3::new(40.0, 12.0, 2.0)),
            (Vec3::new(0.0, 13.0, -5.0), Vec3::new(40.0, 2.0, 30.0)),
        ]);
        let (mut on_wall, mut on_ceiling, mut tilted) = (0, 0, 0);
        for step in 0..60 * 40 {
            scene.step();
            let stance = scene.at();
            if step % 60 == 0 {
                println!("{:3} {stance:.2?} off {:.3}", step / 60, scene.off());
            }
            assert!(
                !stance.is_falling && !stance.is_limp,
                "{stance:?} at {step}"
            );
            // It may give way to a leg, or stretch out and start over, but not for long.
            tilted += i32::from(stance.head_up.y < 0.95);
            let (gap, a, b) = deepest(&scene);
            assert!(gap > -0.02, "{a} is {gap} in {b} at {step}");
            assert!(scene.off() < 0.15, "{} off at {step}", scene.off());
            on_wall += i32::from(stance.up.z < -0.9);
            on_ceiling += i32::from(stance.up.y < -0.95);
        }
        assert!(on_wall > 60 && on_ceiling > 120, "{on_wall} {on_ceiling}");
        println!("tilted {tilted}");
        assert!(tilted < 60 * 5, "{tilted}");
    }

    #[test]
    fn she_steps_like_a_spider_with_two_sets_of_four_legs() {
        let mut scene = Scene::new(&[]);
        let in_air = |scene: &Scene, leg: usize| {
            matches!(
                scene.spiders.all[0].gait.feet[leg],
                gait::Foot::Steps { .. }
            )
        };
        let (mut both, mut most, mut lifts) = (0, 0, [const { Vec::new() }; 8]);
        let mut was = [false; 8];
        for step in 0..900 {
            scene.step();
            if step < 120 {
                continue;
            }
            let is: [bool; 8] = std::array::from_fn(|leg| in_air(&scene, leg));
            // The ring of legs has those that take turns next to each other.
            both += (0..8).filter(|&n| is[n] && is[(n + 1) % 8]).count();
            most = most.max(is.iter().filter(|&&is| is).count());
            for n in 0..8 {
                if is[n] && !was[n] {
                    lifts[n].push(step as f32 * DT);
                }
            }
            was = is;
        }
        println!("both {both} most {most} {lifts:.2?}");
        assert!(most <= 4 && both <= 8, "{most} in the air, {both}");
        let counts = lifts.each_ref().map(Vec::len);
        assert!(counts.iter().all(|&count| (9..=12).contains(&count)));
        // From the back to the front, legs of one set follow each other: L4, then R3, L2 and R1.
        for lift in &lifts[3][1..4] {
            let next = |leg: usize| lifts[leg].iter().find(|&at| at >= lift).unwrap() - lift;
            let after = [5, 1, 7].map(next);
            assert!(after.is_sorted() && after[2] < 0.45, "{after:?}");
        }
    }

    /// How far a foot that stands on something is from there at most, given how far the leg gets.
    fn slips(scene: &Scene) -> f32 {
        let spider = &scene.spiders.all[0];
        let feet = spider.rig.legs.iter().enumerate();
        feet.filter(|&(n, _)| matches!(spider.gait.feet[n], gait::Foot::On(_)))
            .map(|(n, leg)| {
                let foot = spider.places[leg.segments[3]];
                let rest = spider.rig.rest[leg.segments[3]];
                (foot * rest.inverse_transform_point(leg.joints[4])).distance(spider.gait.tips[n])
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn she_climbs_over_the_top_of_a_wall_and_down_its_other_side() {
        let wall = (Vec3::new(0.0, 3.5, 9.0), Vec3::new(40.0, 7.0, 4.0));
        let mut scene = Scene::new(&[wall]);
        let (mut slipped, mut tilted, mut sides) = (0, 0, [0; 3]);
        let mut within = (0, 0.0f32);
        for step in 0..60 * 40 {
            // Straight on.
            let spider = &mut scene.spiders.all[0];
            let turn = spider.gait.body.rotation;
            let (front, left) = (turn * Vec3::Z, turn * Vec3::X);
            spider.turns.0 = (-3.0 * front.x * left.x).clamp(-1.0, 1.0);
            scene.step();
            let stance = scene.at();
            if step % 60 == 0 {
                println!("{:3} {stance:.2?} {:.2}", step / 60, slips(&scene));
            }
            assert!(!stance.is_falling && !stance.is_limp, "{stance:?}");
            tilted += i32::from(stance.head_up.y < 0.95);
            // A foot may take a moment to catch up.
            assert!(scene.off() < 0.35, "{} {step} {stance:?}", scene.off());
            slipped += i32::from(slips(&scene) > 0.1);
            let depth = inside(&scene).0;
            within = (within.0 + i32::from(depth > 0.05), within.1.max(depth));
            sides[0] += i32::from(stance.up.z < -0.9);
            sides[1] += i32::from(stance.at.y > 7.0 && stance.up.y > 0.9);
            sides[2] += i32::from(stance.up.z > 0.9);
        }
        println!("within {within:?} {sides:?} slipped {slipped} tilted {tilted}");
        assert!(sides.iter().all(|&side| side > 20), "{sides:?}");
        assert!(slipped < 90 && tilted < 60 * 5, "{slipped} {tilted}");
    }

    #[test]
    fn she_walks_around_the_edge_between_two_walls() {
        let pillar = (Vec3::new(0.0, 10.0, 9.0), Vec3::new(9.0, 20.0, 9.0));
        let mut scene = Scene::new(&[pillar]);
        let (mut slipped, mut tilted, mut sides) = (0, 0, [0; 3]);
        for step in 0..60 * 44 {
            // Up, and then level around the pillar.
            let up = scene.at();
            let spider = &mut scene.spiders.all[0];
            let front = spider.gait.body.rotation * Vec3::Z;
            let is_on_wall = up.up.y.abs() < 0.3 && up.at.y > 5.0;
            spider.turns.0 = if is_on_wall {
                (3.0 * front.y).clamp(-1.0, 1.0)
            } else {
                0.0
            };
            scene.step();
            let stance = scene.at();
            if step % 60 == 0 {
                println!("{:3} {stance:.2?} {:.2}", step / 60, slips(&scene));
            }
            assert!(!stance.is_falling && !stance.is_limp, "{stance:?}");
            tilted += i32::from(stance.head_up.y < 0.95);
            // A foot may take a moment to catch up.
            assert!(scene.off() < 0.35, "{} {step} {stance:?}", scene.off());
            slipped += i32::from(slips(&scene) > 0.1);
            sides[0] += i32::from(stance.up.z < -0.9);
            sides[1] += i32::from(stance.up.x.abs() > 0.9);
            sides[2] += i32::from(stance.up.z > 0.9);
        }
        println!("{sides:?} slipped {slipped} tilted {tilted}");
        assert!(sides[0] > 60 && sides[1] > 60, "{sides:?}");
        assert!(slipped < 90 && tilted < 60 * 5, "{slipped} {tilted}");
    }

    #[test]
    fn her_steps_are_sure_and_her_feet_unfold_on_the_way() {
        let mut scene = Scene::room();
        let rules = SpiderRules {
            strays: 11.0,
            ..RULES
        };
        let mut was = scene.spiders.all[0].gait.feet.clone();
        let mut landed = [0; 8];
        let (mut steps, mut again) = (0, 0);
        // How far the last joints curl in, in the middle and at the end of a step.
        let mut curls = [(0.0, 0.0); 2];
        for step in 0..60 * 180 {
            scene.spiders.step(&mut scene.world, &[], &rules, DT);
            scene.world.step(DT);
            let gait = &scene.spiders.all[0].gait;
            for n in 0..8 {
                let stands = |foot: gait::Foot| matches!(foot, gait::Foot::On(_));
                if let gait::Foot::Steps { share, .. } = gait.feet[n] {
                    if stands(was[n]) {
                        steps += 1;
                        // Not in a new round, but right after the last one: it didn't trust that.
                        again += i32::from(step - landed[n] < 15);
                    }
                    if share > 0.45 {
                        let sum = &mut curls[usize::from(share > 0.65)];
                        if !(0.65..0.9).contains(&share) {
                            *sum = (sum.0 + gait.curls[n], sum.1 + 1.0);
                        }
                    }
                } else if !stands(was[n]) {
                    landed[n] = step;
                }
            }
            was = gait.feet.clone();
        }
        let [middle, end] = curls.map(|(sum, count)| sum / count);
        println!("{steps} steps, {again} again, curls {middle} {end}");
        assert!(steps > 450 && again * 5 < steps, "{again} of {steps}");
        // How much differs a little from computer to computer, as her whole walk does.
        assert!(middle < 0.3 && end > middle + 0.1, "{middle} {end}");
    }

    /// The two of her segments that are furthest in each other right now, where they really are, and how far.
    fn deepest(scene: &Scene) -> (f32, usize, usize) {
        let spider = &scene.spiders.all[0];
        let mut places = spider.places.clone();
        for body in &scene.world.bodies {
            if let Some(bone) = scene.world.members.get(&body.id) {
                let from = Place::from_parts(bone.at, bone.turn);
                places[bone.part] = sdfengine_core::rapier::pose_of(body) * from.inverse();
            }
        }
        let shapes = spider.limbs.shapes();
        let pairs = shapes.others.iter().enumerate();
        pairs
            .flat_map(|(a, others)| others.iter().map(move |&b| (a, b)))
            .filter(|(a, b)| a < b)
            .map(|(a, b)| (shapes.gap(a, places[a], b, places[b]), a, b))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap()
    }

    /// The leg that is furthest inside of something that she doesn't stand on, and how far that is in metres. Her feet
    /// push into whatever they hold on to, so the last bit of them doesn't count.
    fn inside(scene: &Scene) -> (f32, usize) {
        let spider = &scene.spiders.all[0];
        let firm = firm(&scene.world);
        let around = Around::new(&scene.world, &firm, spider.gait.body.translation);
        let mut deepest = (0.0, 0);
        for body in &scene.world.bodies {
            let Some(bone) = scene.world.members.get(&body.id) else {
                continue;
            };
            let mut legs = spider.rig.legs.iter().enumerate();
            let Some((n, _)) = legs.find(|(_, leg)| leg.segments.contains(&bone.part)) else {
                continue;
            };
            let tip = spider.gait.tips[n];
            for &p in body.piece.shell.iter() {
                let at = body.to_world(p);
                let depth = -around.gap(at);
                if depth > deepest.0 && at.distance(tip) > 0.45 {
                    deepest = (depth, n);
                }
            }
        }
        deepest
    }

    #[test]
    fn she_wanders_about_her_room_and_no_part_goes_through_another() {
        let mut scene = Scene::room();
        let rules = SpiderRules {
            strays: 11.0,
            walks_for: 14.0,
            rests_for: 3.0,
            ..RULES
        };
        let count = scene.world.bodies.len();
        let (mut falls, mut furthest, mut walls, mut upside) = (0, 0.0f32, 0, 0);
        let (mut tilted, mut walked, mut overlaps) = (0, 0.0, 0);
        // For how many steps a leg was in a block, and how deep at most.
        let mut within = (0, 0.0f32);
        // How high her body has the feet that wait for their turn, summed up, and how many those are.
        let mut raised = (0.0, 0);
        // For how many steps she wanted to walk but didn't get anywhere, now and at most.
        let mut stands = (0, 0);
        let start = std::time::Instant::now();
        for step in 0..60 * 180 {
            scene.spiders.step(&mut scene.world, &[], &rules, DT);
            scene.world.step(DT);
            let stance = scene.at();
            if step % 120 == 0 {
                println!("{:3} {stance:.2?} off {:.3}", step / 60, scene.off());
            }
            falls += i32::from(stance.is_falling);
            furthest = furthest.max(stance.at.length());
            walls += i32::from(stance.up.y.abs() < 0.3);
            upside += i32::from(stance.up.y < -0.9);
            let (gap, a, b) = deepest(&scene);
            // For a moment a part may lag behind when a leg folds quickly.
            assert!(gap > -0.15, "{a} is {gap} in {b} at {step}, {stance:?}");
            overlaps += i32::from(gap < -0.02);
            let depth = inside(&scene).0;
            if !stance.is_falling {
                within = (within.0 + i32::from(depth > 0.05), within.1.max(depth));
            }
            let spider = &scene.spiders.all[0];
            let gait = &spider.gait;
            let is_caught = spider.walks.0 && gait.pace() < 0.05;
            stands.0 = if is_caught { stands.0 + 1 } else { 0 };
            stands.1 = stands.1.max(stands.0);
            for (foot, tip) in gait.feet.iter().zip(&gait.tips) {
                let high = gait.body.inverse_transform_point(*tip).y;
                if matches!(foot, gait::Foot::Dangles) && !stance.is_falling {
                    raised = (raised.0 + high, raised.1 + 1);
                }
            }
            // Her neck can get caught on a leg for a moment.
            tilted += i32::from(stance.head_up.y < 0.95);
            walked += scene.spiders.all[0].gait.pace() * DT;
            assert!(!stance.is_limp && stance.at.is_finite());
        }
        println!(
            "overlaps {overlaps} within {within:?} stuck {} raised {} of {} walked {walked} tilted {tilted} falls {falls} furthest {furthest} walls {walls} upside {upside}, {:?} a step",
            stands.1,
            raised.0 / raised.1 as f32,
            raised.1,
            start.elapsed() / (60 * 180)
        );
        assert_eq!(scene.world.bodies.len(), count);
        assert!(walked > 90.0 && tilted < 60 * 50, "{walked} {tilted}");
        assert!(overlaps < 30, "{overlaps}");
        // They were up to 1.25 m deep in there while only their tips felt for it.
        assert!(within.0 < 600 && within.1 < 0.4, "{within:?}");
        assert!(stands.1 < 60 * 10, "{stands:?}");
        // Her feet are 1.36 m below her body when she stands.
        assert!(raised.0 / (raised.1 as f32) > -0.9, "{raised:?}");
        // Where she goes differs from computer to computer, so she may not get to the ceiling here.
        assert!(falls < 120 && furthest < 25.0 && walls > 30);
    }

    /// Her on a wall, or on the ceiling next to it, where she walked by herself.
    fn up_there(is_there: impl Fn(Vec3) -> bool) -> Scene {
        let mut scene = Scene::new(&[
            (Vec3::new(0.0, 6.0, 9.0), Vec3::new(40.0, 12.0, 2.0)),
            (Vec3::new(0.0, 13.0, -5.0), Vec3::new(40.0, 2.0, 30.0)),
        ]);
        for _ in 0..60 * 40 {
            scene.step();
            if is_there(scene.at().up) {
                (0..90).for_each(|_| scene.step());
                return scene;
            }
        }
        panic!("she never got there: {:?}", scene.at());
    }

    /// Hits her body, so hard that she would fly this fast if nothing held her.
    fn hit(scene: &mut Scene, velocity: Vec3) {
        let held = &scene.world.held;
        let hers = || (scene.world.bodies.iter()).filter(|b| held.contains(&b.id));
        let mass: f32 = hers().map(|b| b.piece.mass).sum();
        let members = &scene.world.members;
        let body = hers().filter(|b| members[&b.id].part == 0);
        let body = body.max_by(|a, b| a.piece.mass.total_cmp(&b.piece.mass));
        let (id, at) = body.map(|b| (b.id, b.position)).unwrap();
        let push = velocity * mass;
        scene
            .world
            .push([(id, push, at.cross(push))].into_iter(), DT);
    }

    /// Hits her like that, and lets her go on for 15 s. Returns whether that made her come loose, and how long it took
    /// her to get a hold of something again, in seconds.
    fn after_hit(scene: &mut Scene, velocity: Vec3) -> (bool, f32) {
        let count = |scene: &Scene| (scene.world.bodies.len(), scene.world.welds.len());
        let before = count(scene);
        // In the middle of a step she may stand on fewer feet, and then much less is enough.
        while scene.spiders.all[0].gait.stands_on().len() < 4 {
            scene.step();
        }
        hit(scene, velocity);
        let (mut loose, mut lowest, mut deep) = (0, 1.0f32, 0);
        for step in 0..60 * 15 {
            scene.step();
            let stance = scene.at();
            lowest = lowest.min(stance.up.y);
            loose = if stance.is_falling { step + 1 } else { loose };
            assert!(!stance.is_limp && stance.at.is_finite(), "{stance:?}");
            assert!(stance.at.y > 0.2, "{stance:?}");
            let (gap, a, b) = deepest(scene);
            // A blow may press two parts into each other for a moment, but they don't stay there.
            deep = if gap < -0.25 { deep + 1 } else { 0 };
            assert!(gap > -0.5 && deep < 6, "{a} is {gap} in {b} at {step}");
        }
        println!(
            "{velocity:.1?}: loose for {loose}, lowest {lowest:.2}, {:.2?}",
            scene.at()
        );
        // Nothing came off her, and she raised no dust.
        assert_eq!(count(scene), before);
        assert_eq!(scene.world.effects.len(), 0);
        (loose > 0, loose as f32 * DT)
    }

    #[test]
    fn a_hard_hit_tears_her_off_and_she_gets_up_again() {
        for (is_there, holds, tears) in [
            // On a wall, on the ceiling, and on the ground.
            ((|up| up.z < -0.9) as fn(Vec3) -> bool, 1.0, 4.0),
            (|up| up.y < -0.95, 0.6, 3.0),
            (|up| up.y > 0.95, 1.0, 8.0),
        ] {
            let up = |scene: &Scene| {
                let up = scene.at().up;
                if up.y > 0.5 {
                    up * 0.5 + Vec3::X * 0.9
                } else {
                    up
                }
            };
            let mut scene = up_there(is_there);
            let push = up(&scene) * holds;
            assert!(!after_hit(&mut scene, push).0, "{push}");
            let mut scene = up_there(is_there);
            let push = up(&scene) * tears;
            let (is_loose, time) = after_hit(&mut scene, push);
            assert!(is_loose && time < 14.0, "{push}: {time}");
        }
    }

    /// Pushes her along the ground, so hard that she would go this fast if nothing held her. Returns how far she gets in
    /// 4 s, and for how many steps she was loose.
    fn pushed(velocity: Vec3, grip: f32, walls: &[(Vec3, Vec3)]) -> (f32, usize) {
        let mut scene = Scene::new(walls);
        scene.spiders.all[0].walks = (false, 1e9);
        (0..60).for_each(|_| scene.step());
        let start = scene.at().at;
        hit(&mut scene, velocity);
        let rules = SpiderRules { grip, ..RULES };
        let mut loose = 0;
        for step in 0..60 * 4 {
            scene.spiders.step(&mut scene.world, &[], &rules, DT);
            scene.world.step(DT);
            loose += usize::from(scene.at().is_falling);
            assert!(
                scene.off() < 0.5 || loose > 0 || step < 20,
                "{}",
                scene.off()
            );
        }
        let far = (scene.at().at - start).with_y(0.0).length();
        println!("{velocity}: {far} m with a grip of {grip}, loose for {loose}");
        (far, loose)
    }

    #[test]
    fn pushed_along_the_ground_she_slides_before_she_tumbles() {
        // Her feet hold against a light push, and brake a harder one.
        let (far, loose) = pushed(Vec3::X * 0.5, 0.7, &[]);
        assert!(far < 0.01 && loose == 0, "{far} {loose}");
        let (far, loose) = pushed(Vec3::X * 4.0, 0.7, &[]);
        assert!((0.03..0.5).contains(&far) && loose == 0, "{far} {loose}");
        // With nothing but friction she gets further, up to a wall.
        let (far, loose) = pushed(Vec3::X * 4.0, 0.0, &[]);
        assert!((0.5..1.5).contains(&far) && loose == 0, "{far} {loose}");
        let wall = (Vec3::new(3.2, 2.0, 0.0), Vec3::new(1.0, 4.0, 10.0));
        let (short, loose) = pushed(Vec3::X * 4.0, 0.0, &[wall]);
        assert!(short < 0.8 * far && loose == 0, "{short} {loose}");
        // Faster than `trips_at` she falls over.
        let (_, loose) = pushed(Vec3::X * 8.0, 0.7, &[]);
        assert!(loose > 30, "{loose}");
    }

    /// Her on a wide floor, which may be of ice.
    fn on_floor(is_ice: bool) -> Scene {
        let mut scene = Scene::new(&[(Vec3::new(0.0, -0.5, 0.0), Vec3::new(60.0, 1.0, 60.0))]);
        scene.world.ground = false;
        let floor = scene.world.bodies.last_mut().unwrap();
        floor.surface_friction = is_ice.then_some(0.05);
        scene
    }

    #[test]
    fn on_ice_she_slides_far_and_hardly_gets_going() {
        let [usual, ice] = [false, true].map(|is_ice| {
            let mut scene = on_floor(is_ice);
            scene.spiders.all[0].walks = (false, 1e9);
            (0..60).for_each(|_| scene.step());
            // A push.
            let start = scene.at().at;
            hit(&mut scene, Vec3::X * 2.0);
            let (mut off, mut loose) = (0.0f32, 0);
            for _ in 0..60 * 4 {
                scene.step();
                off = off.max(scene.off());
                loose += usize::from(scene.at().is_falling);
            }
            let pushed = scene.at().at.distance(start);
            // Her own steps.
            let mut scene = on_floor(is_ice);
            scene.spiders.all[0].walks = (false, 1e9);
            (0..60).for_each(|_| scene.step());
            scene.spiders.all[0].walks = (true, 1e9);
            let mut was = scene.at().at;
            let mut gets = [0.0; 12];
            for get in &mut gets {
                for _ in 0..60 {
                    scene.step();
                    off = off.max(scene.off());
                    loose += usize::from(scene.at().is_falling);
                }
                *get = scene.at().at.distance(was);
                was = scene.at().at;
            }
            scene.spiders.all[0].walks = (false, 1e9);
            (0..60 * 4).for_each(|_| scene.step());
            let glides = scene.at().at.distance(was);
            println!("ice {is_ice}: pushed {pushed}, each second {gets:.2?}, then {glides}, off {off}, loose {loose}");
            (pushed, gets, glides, loose)
        });
        assert!(ice.0 > 3.0 * usual.0 && ice.1[0] < 0.5 * usual.1[0]);
        // She takes a while to stop anywhere, as she slows down by herself.
        assert!(ice.2 > usual.2 + 1.0, "in metres");
        assert!(ice.1[11] > 0.5 * usual.1[11], "she gets there in the end");
        assert_eq!((usual.3, ice.3), (0, 0));
    }

    #[test]
    fn on_her_back_she_waves_her_legs_until_she_has_turned_over() {
        let (mut on_back, mut waved) = (0, 0.0);
        // Now and then she happens to land on her feet, so one fall says little.
        for _ in 0..3 {
            let mut scene = up_there(|up| up.y < -0.95);
            (0..on_back % 50).for_each(|_| scene.step());
            // Without a hold she drops onto her back.
            (0..8).for_each(|n| scene.spiders.all[0].gait.let_go(n));
            let mut was = Vec::new();
            for _ in 0..60 * 15 {
                scene.step();
                let (stance, gait) = (scene.at(), &scene.spiders.all[0].gait);
                let tips: Vec<Vec3> = (gait.tips.iter())
                    .map(|&tip| gait.body.inverse_transform_point(tip))
                    .collect();
                if stance.is_falling && stance.up.y < -0.5 && stance.at.y < 1.5 {
                    on_back += 1;
                    let pairs = was.iter().zip(&tips);
                    let far = pairs.map(|(a, b): (&Vec3, &Vec3)| a.distance(*b));
                    waved += far.sum::<f32>() / 8.0;
                }
                was = tips;
            }
            assert!(!scene.at().is_falling);
        }
        println!("on her back for {on_back} steps, waved {waved}");
        assert!(on_back > 3 * 60, "{on_back}");
        // In metres a second, for every leg.
        assert!(waved / (on_back as f32 * DT) > 0.8, "{waved}");
    }

    #[test]
    fn the_fewer_feet_she_has_on_something_the_easier_she_comes_off() {
        let motion = Motion {
            mass: 1.0,
            centre: Vec3::Y,
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            inv_inertia: glam::Mat3::IDENTITY,
        };
        let feet: Vec<(usize, Footing)> = (0..8)
            .map(|n| {
                let way = Quat::from_rotation_y(n as f32 * std::f32::consts::FRAC_PI_4);
                let (at, normal) = (way * Vec3::X * 2.0, Vec3::Y);
                (
                    n,
                    Footing {
                        at,
                        normal,
                        on: None,
                        sticks: 1.0,
                    },
                )
            })
            .collect();
        // The least pull straight up, as a share of her weight, that tears a foot off.
        let holds = |feet: &[(usize, Footing)]| {
            (1..200).map(|n| n as f32 * 0.1).find(|&pull| {
                let mut grip = Grip::pulled_by(-GRAVITY * pull);
                grip.gives_way(feet, &motion, 0.7).is_some()
            })
        };
        let opposite: Vec<_> = feet.iter().step_by(2).copied().collect();
        let (all, half) = (holds(&feet).unwrap(), holds(&opposite).unwrap());
        // That many times 0.7, and her own weight.
        assert!(
            (all - 6.6).abs() < 0.15 && (half - 3.8).abs() < 0.15,
            "{all} {half}"
        );
        // Her weight alone never does, not even on one foot on the ceiling.
        let hangs = (
            0,
            Footing {
                at: Vec3::Y * 3.0,
                normal: Vec3::NEG_Y,
                on: None,
                sticks: 1.0,
            },
        );
        assert_eq!(
            Grip::pulled_by(Vec3::ZERO).gives_way(&[hangs], &motion, 0.7),
            None
        );
    }

    /// Something appears in her, this far from the middle of her body, and she goes on for 12 s. Returns for how long she
    /// was loose, in seconds, and whether she is still stuck in the end.
    fn overlapped(at: Vec3, size: Vec3) -> (f32, bool) {
        let mut scene = Scene::new(&[]);
        (0..60).for_each(|_| scene.step());
        let i = scene.world.bodies.len();
        let at = scene.at().at + at;
        (scene.world).place(Piece::cuboid(size), at, Quat::IDENTITY, true);
        scene.world.bodies[i].anchored = true;
        let count = scene.world.bodies.len();
        let (mut loose, mut fastest) = (0, 0.0f32);
        for _ in 0..4 * 12 {
            // Over a quarter of a second, as she may slip free all at once.
            let was = scene.at().at;
            for _ in 0..15 {
                scene.step();
                loose += i32::from(scene.at().is_falling);
            }
            fastest = fastest.max(scene.at().at.distance(was) * 4.0);
        }
        let firm = firm(&scene.world);
        let around = Around::new(&scene.world, &firm, scene.at().at);
        let spider = &mut scene.spiders.all[0];
        let held = spider.look_over(&scene.world);
        let is_stuck = spider.is_stuck(&scene.world.bodies, &held, &around, RULES.overlaps);
        println!(
            "loose for {loose}, {is_stuck}, at most {fastest} m/s, {:?}",
            scene.at()
        );
        // She is pushed, not shot, and nothing breaks.
        assert!(fastest < 9.0, "{fastest}");
        assert_eq!(scene.world.bodies.len(), count);
        (loose as f32 * DT, is_stuck)
    }

    #[test]
    fn stuck_in_something_she_loses_her_footing_and_is_pushed_out() {
        for (at, size) in [
            // A big block around her side, a thin plate right through her, and a pillar.
            (Vec3::new(1.5, 0.0, 0.0), Vec3::new(3.0, 4.0, 6.0)),
            (Vec3::new(0.2, 0.0, 0.0), Vec3::new(0.3, 4.0, 4.0)),
            (Vec3::new(0.0, 1.0, 0.4), Vec3::new(0.8, 5.0, 0.8)),
        ] {
            let (loose, is_stuck) = overlapped(at, size);
            assert!(loose > 0.1 && loose < 10.0, "{at} {loose}");
            assert!(!is_stuck, "{at}");
        }
        // Just beside her.
        let (loose, _) = overlapped(Vec3::new(0.0, 2.5, 0.0), Vec3::new(1.0, 3.0, 1.0));
        assert_eq!(loose, 0.0);
    }

    #[test]
    fn crates_knock_her_about_but_every_leg_stays_in_use() {
        let mut scene = Scene::room();
        let rules = SpiderRules {
            strays: 11.0,
            ..RULES
        };
        let mut random = Random::default();
        let mut crates = std::collections::VecDeque::new();
        let (until, end) = (60 * 20, 60 * 50);
        // When each foot last stood on something.
        let mut stood = [0; 8];
        for step in 0..end {
            if step > 120 && step < until && step % 40 == 0 {
                let spider = &scene.spiders.all[0];
                let leg = random.range(0.0, 7.99) as usize;
                let at = spider.places[spider.rig.legs[leg].segments[1 + leg % 2]].translation;
                let (x, z) = (random.range(-1.0, 1.0), random.range(-1.0, 1.0));
                let way = Vec3::new(x, random.range(-0.3, 0.1), z).normalize();
                let cube = sdfengine_core::props::Cube::default();
                (scene.world).add_cube(at - way * 4.0, Quat::IDENTITY, cube, way * 30.0);
                crates.push_back(scene.world.bodies.last().unwrap().id);
                if crates.len() > 12 {
                    scene.world.remove(crates.pop_front().unwrap());
                }
            }
            scene.spiders.step(&mut scene.world, &[], &rules, DT);
            scene.world.step(DT);
            let gait = &scene.spiders.all[0].gait;
            for (foot, stood) in gait.feet.iter().zip(&mut stood) {
                if matches!(foot, gait::Foot::On(_)) && !gait.is_falling() {
                    *stood = step;
                }
            }
        }
        println!("{:?}, feet stood at {stood:?} of {end}", scene.at());
        // Some of them used to hang in the air from then on, or she lay there for good.
        let idle = stood.iter().filter(|&&stood| stood < end - 60 * 20);
        assert!(idle.count() == 0, "{stood:?}");
    }

    #[test]
    fn a_pillar_that_she_is_driven_into_may_break_but_never_vanishes() {
        let mut scene = Scene::room();
        let pillar = Vec3::new(11.25, 4.5, 5.5);
        let far = |b: &&Body| b.position.distance(pillar);
        let bodies = scene.world.bodies.iter();
        let tower = bodies.min_by(|a, b| far(a).total_cmp(&far(b)));
        let tower = tower.unwrap().tower;
        let rules = SpiderRules {
            strays: 11.0,
            ..RULES
        };
        let mut random = Random::default();
        // With these throws it did vanish once.
        (0..14).for_each(|_| _ = random.range(0.0, 1.0));
        let mut was = f32::INFINITY;
        let mut crates = std::collections::VecDeque::new();
        for step in 0..60 * 12 {
            if step > 120 && step % 20 == 0 {
                // Crates, thrown at her from the other side of her than the pillar.
                let at = scene.at().at;
                let way = (pillar.with_y(at.y) - at).normalize_or(Vec3::X);
                let mut aside = || random.range(-0.3, 0.3);
                let way = (way + Vec3::new(aside(), aside(), aside())).normalize();
                let from = at - way * 5.0;
                let cube = sdfengine_core::props::Cube::default();
                (scene.world).add_cube(from, Quat::IDENTITY, cube, way * 30.0);
                crates.push_back(scene.world.bodies.last().unwrap().id);
                if crates.len() > 12 {
                    scene.world.remove(crates.pop_front().unwrap());
                }
            }
            scene.spiders.step(&mut scene.world, &[], &rules, DT);
            scene.world.step(DT);
            let pieces = scene.world.bodies.iter().filter(|b| b.tower == tower);
            let mass: f32 = pieces.map(|b| b.piece.mass).sum();
            // It weighs 90, and all of that went in a single step.
            assert!(
                mass > was - 10.0 || was.is_infinite(),
                "{was} {mass} at {step}"
            );
            was = mass;
        }
        println!("the pillar has {was} left");
    }

    #[test]
    fn she_keeps_looking_at_the_player_and_around_now_and_then() {
        let mut scene = Scene::room();
        let rules = SpiderRules {
            strays: 11.0,
            walks_for: 14.0,
            rests_for: 3.0,
            ..RULES
        };
        let (mut looks, mut level, mut off_side, mut steps) = (0, 0, 0, 0);
        let mut worst = (0.0f32, 0);
        for step in 0..60 * 120 {
            // Somebody who walks past in front of the room, and looks in.
            let time = step as f32 * DT;
            let player = Vec3::new(10.0 * maths::sin(0.1 * time), 1.65, 9.0);
            (scene.spiders).step(&mut scene.world, &[player], &rules, DT);
            scene.world.step(DT);
            let (gap, a, b) = deepest(&scene);
            assert!(gap > -0.15, "{a} is {gap} in {b} at {step}");
            let spider = &scene.spiders.all[0];
            let head = spider.rig.head.unwrap();
            let turned = spider.places[head].rotation * spider.rig.rest[head].rotation.inverse();
            let from = spider.places[head].translation + Vec3::Y * 0.2;
            let off = (turned * Vec3::Z).angle_between(player - from);
            if step < 120 {
                continue;
            }
            steps += 1;
            looks += i32::from(off < 0.2);
            if off > 0.6 {
                off_side += 1;
                level += i32::from((turned * Vec3::Y).y > 0.98);
            }
            worst = if off > worst.0 { (off, step) } else { worst };
        }
        println!("looks {looks} aside {off_side} level {level} of {steps}, worst {worst:?}");
        // For a third of the time she looks around.
        assert!(looks * 10 > steps * 3, "{looks} of {steps}");
        assert!(
            off_side * 20 > steps && level * 10 > off_side * 3,
            "{level} of {off_side}"
        );
    }

    /// What a part hangs on, by their names.
    fn above(name: &str) -> Option<String> {
        let (kind, rest) = name.split_once('-').unwrap_or((name, ""));
        Some(match kind {
            "body" => return None,
            "waist" | "coxa" | "jaw" => "body".into(),
            "femur" => format!("coxa-{rest}"),
            "tibia" => format!("femur-{rest}"),
            "foot" => format!("tibia-{rest}"),
            "abdomen" => "waist".into(),
            "spinneret" | "hourglass" => "abdomen".into(),
            "fang" => format!("jaw-{rest}"),
            "neck" if rest == "1" => "body".into(),
            "neck" => format!("neck-{}", rest.parse::<u32>().unwrap() - 1),
            "head" => "neck-12".into(),
            _ => "head".into(),
        })
    }

    /// Whether a part hangs on another one, or on something that does.
    fn is_below(name: &str, other: &str) -> bool {
        std::iter::successors(Some(name.to_string()), |name| above(name)).any(|it| it == other)
    }

    /// Her in a room of nothing but the ground, standing still, and the name of each part by the tower of its body.
    fn standing() -> (Scene, HashMap<u32, String>) {
        let file = include_bytes!("../../sdfengine-core/tests/data/spider-room.glb");
        let level = Level::from_glb_with(file, 1.0, crate::CREATURES).unwrap();
        let names = (level.rig_parts.iter())
            .map(|part| (part.carvable as u32, part.name.clone()))
            .collect();
        let mut scene = Scene::new(&[]);
        scene.spiders.all[0].walks = (false, 1e9);
        (0..3).for_each(|_| scene.step());
        (scene, names)
    }

    fn body_of(scene: &Scene, names: &HashMap<u32, String>, name: &str) -> u32 {
        let bodies = scene.world.bodies.iter();
        let mut hers = bodies.filter(|b| scene.world.members.contains_key(&b.id));
        hers.find(|b| names[&b.tower] == name).unwrap().id
    }

    #[test]
    fn what_hangs_on_a_part_comes_off_with_it_and_nothing_else_does() {
        let (_, names) = standing();
        let parts: Vec<&String> = names.values().filter(|name| *name != "body").collect();
        assert_eq!(parts.len(), 67);
        // Those on her left are like those on her right.
        for name in parts.into_iter().filter(|name| !name.contains("-R")) {
            let (mut scene, names) = standing();
            let gone = body_of(&scene, &names, name);
            scene.world.remove(gone);
            (0..2).for_each(|_| scene.step());
            for body in &scene.world.bodies {
                if let Some(other) = names.get(&body.tower) {
                    let is_held = scene.world.held.contains(&body.id);
                    assert_eq!(is_held, !is_below(other, name), "{other} without {name}");
                }
            }
        }
    }

    #[test]
    fn what_hangs_on_a_part_that_is_cut_stays_with_the_piece_that_it_touches() {
        // Across its middle. What is below that hangs on the lower piece, and both of them land on the ground.
        for (name, below) in [
            ("femur-L1", "tibia-L1"),
            ("jaw-L", "fang-L"),
            ("abdomen", "hourglass"),
        ] {
            let (mut scene, names) = standing();
            let id = body_of(&scene, &names, name);
            let body = scene.world.bodies.iter().find(|b| b.id == id).unwrap();
            let (at, size) = (body.to_world(body.piece.box_centre()), body.piece.size());
            let along = body.rotation * Vec3::AXES[size.max_position()];
            let side = along.any_orthonormal_vector();
            let reach = 0.5 * size.length();
            let blade = |far: f32| Blade {
                hilt: at - side * reach + along.cross(side) * far,
                dir: side,
                length: 2.0 * reach,
                thickness: 0.02,
                in_limbs: 0.02,
            };
            let slash = Slash {
                from: blade(-reach),
                to: blade(reach),
            };
            assert!(scene.world.slash(&slash));
            (0..150).for_each(|_| scene.step());
            let of = |name: &str| -> Vec<&Body> {
                let bodies = scene.world.bodies.iter();
                bodies
                    .filter(|b| names.get(&b.tower).is_some_and(|it| it == name))
                    .collect()
            };
            let pieces = of(name);
            let held = pieces
                .iter()
                .filter(|b| scene.world.held.contains(&b.id))
                .count();
            assert!(
                pieces.len() >= 2 && held == 1,
                "{name}: {held} of {}",
                pieces.len()
            );
            for part in of(below) {
                assert!(!scene.world.held.contains(&part.id), "{below}");
                // It hangs on one thing only.
                let links = scene
                    .world
                    .linked_to(part.id)
                    .filter(|&id| pieces.iter().any(|b| b.id == id));
                let welds = (scene.world.welds.iter()).filter(|weld| weld.ids[1] == part.id);
                assert!(links.count() + welds.count() <= 1);
            }
            // However what came off lies there, its lowest point is on the ground: it neither hangs in the air nor falls
            // through.
            let bodies = scene.world.bodies.iter();
            let lowest = bodies
                .filter(|b| names.contains_key(&b.tower) && !scene.world.held.contains(&b.id))
                .flat_map(|b| b.piece.shell.iter().map(|&p| b.to_world(p).y))
                .fold(f32::INFINITY, f32::min);
            println!("{name} {lowest}");
            assert!(lowest.abs() < 0.1, "{name}: {lowest}");
            assert!(!scene.at().is_limp && !scene.at().is_falling);
        }
    }

    #[test]
    fn she_rolls_up_on_the_side_of_a_wall_next_to_her() {
        // It is on her left, within reach of the feet there.
        let wall = (Vec3::new(3.0, 5.0, 0.0), Vec3::new(2.0, 10.0, 60.0));
        let mut scene = Scene::new(&[wall]);
        let mut most: f32 = 0.0;
        for step in 0..600 {
            // A little towards it.
            scene.spiders.all[0].turns.0 = if step < 100 { 0.5 } else { 0.0 };
            scene.step();
            let stance = scene.at();
            if step % 60 == 0 {
                println!("{:3} {stance:.2?}", step / 60);
            }
            most = most.max(-stance.up.x);
        }
        println!("ups {most}");
        assert!(most > 0.4, "{most}");
    }

    #[test]
    fn she_goes_on_without_two_legs_and_drops_without_five() {
        let mut scene = Scene::new(&[]);
        let cut = |scene: &mut Scene, leg: usize| {
            let segment = scene.spiders.all[0].rig.legs[leg].segments[1];
            let bones = &scene.world.members;
            let part = bones.iter().find(|(_, bone)| bone.part == segment);
            let id = *part.unwrap().0;
            scene.world.remove(id);
        };
        for leg in [0, 5] {
            cut(&mut scene, leg);
        }
        for _ in 0..430 {
            scene.step();
        }
        let stance = scene.at();
        assert!(!stance.is_limp && stance.at.z > 4.0, "{stance:?}");
        for leg in [2, 3, 7] {
            cut(&mut scene, leg);
        }
        for _ in 0..240 {
            scene.step();
        }
        assert!(scene.at().is_limp);
        let body = scene.world.bodies.iter();
        let body = body.filter(|b| scene.world.members.get(&b.id).is_some_and(|b| b.part == 0));
        for part in body {
            assert!(part.position.y < 1.0, "{}", part.position);
        }
    }
}
