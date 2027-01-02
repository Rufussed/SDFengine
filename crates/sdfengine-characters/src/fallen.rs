//! The one who walks after they lost their footing. They tumble as a ragdoll with some tension left in its muscles: those
//! pull each joint towards a crouch with the arms up, but only so hard, and can't move the body as a whole. Once it
//! lies still they get up with the help of their arms, see `rising.rs`.

use crate::{
    enemies::{self, Held},
    footing::Hold,
    pose::Pose,
    ragdoll::{FALLEN_PLAYER, HIPS, JOINTS, KIND, LIMBS, Ragdolls, SPINE2},
    rising::{self, Rising},
};
use glam::{Mat3, Quat, Vec3};
use sdfengine_core::{
    links::Member,
    maths,
    physics::{Body, World},
    rapier::{Engine, push, rapier3d::prelude::Ray},
};

/// What the joints of somebody hold with all of their strength, in newton metres, and how quickly they go back to where
/// they should be: this share of the way in a second. And which share of the missing speed they make up for in a step,
/// as each limb has several of them.
const TORQUE: f32 = 150.0;
const EAGER: f32 = 10.0;
const SHARE: f32 = 0.3;
/// How much of that is left once they lie on something, and how quickly it goes, per second.
const SLACK: f32 = 0.3;
const SLACKENS: f32 = 2.0;
/// Whoever moves slower than this lies still, in metres a second, compared to what is under them.
const LIES: f32 = 1.5;
/// And whoever touches nothing for this long doesn't, in seconds.
const BOUNCES: f32 = 0.2;
/// They stand up wherever they are after this long, in seconds, or somebody could be stuck for ever.
const AT_LAST: f32 = 5.0;
/// How long they wait if there was no room, in seconds.
const TRIES_AGAIN: f32 = 0.5;
/// The belly or the chest of somebody who gets up is further than this from its place if something knocked them over
/// again, in metres.
const KNOCKED: f32 = 0.9;
/// How far their chest is above the ground while they lie there, in metres.
const LIES_AT: f32 = 0.17;
/// They don't come up ahead of where they lie if the ground there is higher or lower by this, in metres.
const STEP: f32 = 0.3;

/// What somebody is like who falls.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Toughness {
    /// How tense their muscles are, where 0 is a ragdoll and 1 as strong as people are.
    pub tension: f32,
    /// How long they lie still before they get up, and how long that takes, in seconds.
    pub lies_for: f32,
    pub rises_for: f32,
}

pub(crate) struct Fallen {
    limbs: Vec<u32>,
    /// Where their feet were last.
    feet: Vec3,
    time: f32,
    /// For how long they have lain still, and since when they haven't touched anything.
    lay_for: f32,
    in_air: f32,
    tension: f32,
    rises: Option<GetsUp>,
}

/// Somebody who is getting up.
struct GetsUp {
    rising: Rising,
    /// Where their feet were said to be when they started.
    from: Vec3,
    time: f32,
    places: [(Vec3, Quat); LIMBS.len()],
    hold: Option<Hold>,
}

/// What becomes of somebody who fell.
pub(crate) enum Next {
    /// They are still down, with their feet about here.
    Down(Vec3),
    /// They stand here again.
    Up(Vec3),
}

impl Fallen {
    /// Somebody who stood or ran like this loses their footing. `velocity` is that of the whole body, and `spin` how it
    /// tips over, in radians a second.
    pub fn new(world: &mut World, pose: &Pose, velocity: Vec3, spin: Vec3) -> Self {
        let limbs = world.add_doll(pose.root, Quat::IDENTITY, FALLEN_PLAYER, velocity);
        let places = pose.places();
        for (id, (at, turn)) in limbs.iter().zip(places) {
            if let Some(body) = world.bodies.iter_mut().find(|body| body.id == *id) {
                (body.position, body.rotation) = (at, turn);
                body.velocity = velocity + spin.cross(at - pose.root);
                body.spin = spin;
            }
        }
        Self {
            limbs,
            feet: pose.root,
            time: 0.0,
            lay_for: 0.0,
            in_air: 0.0,
            tension: 1.0,
            rises: None,
        }
    }

    /// The id that a [limb](LIMBS) had at first.
    pub fn limb(&self, limb: usize) -> Option<u32> {
        self.limbs.get(limb).copied()
    }

    pub fn remove(self, world: &mut World) {
        for limb in self.limbs {
            world.remove(limb);
        }
    }

    /// Goes on by one step. `faces` is where they look, as an angle about y from +z.
    pub fn step(
        &mut self,
        world: &mut World,
        engine: &Engine,
        tough: &Toughness,
        faces: f32,
        dt: f32,
    ) -> Next {
        self.time += dt;
        let held: Vec<Held> = (self.limbs.iter().enumerate())
            .filter_map(|(part, id)| {
                let i = world.bodies.iter().position(|body| body.id == *id)?;
                let limb = Member {
                    kind: KIND,
                    whole: self.limbs[SPINE2],
                    part,
                    at: Vec3::ZERO,
                    turn: Quat::IDENTITY,
                    size: 1.0,
                    fades: false,
                    sticks: true,
                    sole: None,
                };
                Some((i, limb))
            })
            .collect();
        let chest = held.iter().find(|(_, limb)| limb.part == SPINE2);
        let chest = chest.map(|&(i, _)| (world.bodies[i].position, world.bodies[i].velocity));
        let Some((chest, velocity)) = chest else {
            return Next::Up(self.feet);
        };
        let feet = chest - Vec3::Y * LIES_AT;
        self.feet = feet;

        if let Some(rises) = &mut self.rises {
            if rises.step(world, engine, &held, tough.rises_for, faces, dt) {
                let (from, to) = (rises.from, rises.rising.feet);
                if rises.time >= tough.rises_for {
                    return Next::Up(to);
                }
                // The camera looks at that, so it goes there little by little.
                let share = enemies::ease(rises.time / tough.rises_for);
                return Next::Down(from.lerp(to, share));
            }
            (self.rises, self.lay_for) = (None, 0.0);
        }
        let under = enemies::with_obstacles(engine, &world.bodies, |queries| {
            Hold::below(queries, &world.bodies, feet)
        });
        let ground = under.map_or(Vec3::ZERO, |hold| hold.motion(&world.bodies).0);
        self.in_air = if enemies::rests(engine, world, &held) {
            0.0
        } else {
            self.in_air + dt
        };
        let lies = self.in_air < BOUNCES && velocity.distance(ground) < LIES;
        self.lay_for = if lies { self.lay_for + dt } else { 0.0 };
        let left = if self.in_air < BOUNCES { SLACK } else { 1.0 };
        self.tension += (left - self.tension) * (SLACKENS * dt).min(1.0);
        tense(&mut world.bodies, &held, self.tension * tough.tension, dt);

        if self.lay_for >= tough.lies_for {
            self.rises = GetsUp::new(world, engine, &held, feet);
            if self.rises.is_none() {
                self.lay_for = tough.lies_for - TRIES_AGAIN;
            }
        }
        // Not as long as they still fall.
        if self.time > AT_LAST && self.rises.is_none() && self.in_air < BOUNCES {
            return Next::Up(feet);
        }
        Next::Down(feet)
    }
}

impl GetsUp {
    /// Somebody who starts to get up from how they lie, unless there is no room. `from` is where their feet are now.
    fn new(world: &World, engine: &Engine, held: &[Held], from: Vec3) -> Option<Self> {
        let (belly, turns) = Pose::turns_of(&world.bodies, held)?;
        let lay = Pose::of(belly, 1.0, turns);
        let yaw = rising::faces(turns[SPINE2]);
        // They come up a little ahead of where their belly is. In front of a wall they have to push themselves back.
        let ahead = Quat::from_rotation_y(yaw) * Vec3::NEG_Z * rising::BELLY;
        let (feet, hold) = enemies::with_obstacles(engine, &world.bodies, |queries| {
            let way = Ray::new(belly, ahead);
            let is_free = queries.cast_ray(&way, 1.0, true).is_none();
            let there = || enemies::find_room(queries, belly + ahead, 1.0);
            let level = |feet: &Vec3| (feet.y - from.y).abs() < STEP;
            let feet = (is_free.then(there).flatten().filter(level))
                .or_else(|| enemies::find_room(queries, belly, 1.0))?;
            Some((feet, Hold::below(queries, &world.bodies, feet)))
        })?;
        Some(Self {
            rising: Rising::new(lay, feet, yaw),
            from,
            time: 0.0,
            places: lay.places(),
            hold,
        })
    }

    /// Returns whether they are still at it.
    fn step(
        &mut self,
        world: &mut World,
        engine: &Engine,
        held: &[Held],
        lasts: f32,
        faces: f32,
        dt: f32,
    ) -> bool {
        // What they are on may move.
        if let Some(hold) = &mut self.hold {
            let moved = hold.follow(&world.bodies);
            self.from += moved;
            self.rising.feet += moved;
            self.rising.lay.root += moved;
        }
        let is_off = |&(i, limb): &Held| {
            let off = world.bodies[i].position.distance(self.places[limb.part].0);
            matches!(limb.part, SPINE2 | HIPS) && off > KNOCKED
        };
        if held.iter().any(is_off) {
            return false;
        }
        // They look ahead again by the time they stand, and turn there once their hands are off the ground.
        if self.time > self.rising.turns_from() * lasts {
            let turn = faces - self.rising.yaw;
            let turn = maths::atan2(maths::sin(turn), maths::cos(turn));
            let left = (lasts - self.time).max(dt);
            self.rising.yaw += turn * (dt / left).min(1.0);
        }
        self.time += dt;
        let places = self.rising.pose(self.time / lasts.max(dt)).places();
        for &(i, limb) in held {
            let (from, to) = (self.places[limb.part], places[limb.part]);
            let body = &mut world.bodies[i];
            enemies::pull(body, limb, from, to, dt);
            enemies::hold_back(engine, body);
        }
        self.places = places;
        true
    }
}

/// Turns the limbs on both sides of each joint towards how they are in a crouch. Both get the same push the other way
/// around, so this never turns the body as a whole.
fn tense(bodies: &mut [Body], held: &[Held], tension: f32, dt: f32) {
    let crouch = Pose::crouching();
    let most = TORQUE / push::CONCRETE * tension * dt;
    for joint in &JOINTS {
        let index = joint
            .limbs
            .map(|limb| held.iter().find(|(_, part)| part.part == limb));
        let [Some(&(a, _)), Some(&(b, _))] = index else {
            continue;
        };
        let turns = [a, b].map(|i| bodies[i].rotation);
        let should = [0, 1].map(|n| crouch.turns[joint.limbs[n]] * Pose::lies(joint.limbs[n]));
        // Where the second one should be for how the first one is.
        let should = turns[0] * should[0].inverse() * should[1];
        let way = enemies::turn_between(turns[1], should);
        let missing = way * EAGER - (bodies[b].spin - bodies[a].spin);
        let eases = [a, b].map(|i| {
            let axes = Mat3::from_quat(bodies[i].rotation);
            axes * bodies[i].piece.inv_inertia * axes.transpose()
        });
        let push = (eases[0] + eases[1]).inverse() * missing * SHARE;
        let push = push.clamp_length_max(most);
        for (i, push, eases) in [(a, -push, eases[0]), (b, push, eases[1])] {
            bodies[i].wake();
            bodies[i].spin += eases * push;
        }
    }
}
