//! Somebody who walks about among the pieces and gets knocked over by them, and the crates and ragdolls of the
//! experiment with Rapier. Masses are as elsewhere: 1 is a cubic metre of concrete.

pub mod life;

use crate::{
    arms::{self, Arm},
    crouch,
    enemies::Enemies,
    fallen::{Fallen, Next, Toughness},
    figure,
    flesh::{Flesh, Limb, MadeOf},
    footing::{self, Ride},
    grasp::{self, Grasp},
    hanging::{self, Hanging},
    heave::{Heave, STOOPS},
    leap::Leap,
    parts::{self, Parts},
    pose::{Gait, Pose as Figure},
    ragdoll::{DOLL, HEAD, Ragdolls},
    spider::Spiders,
    strides::{self, Footing, Strides, Style},
    thud::Thud,
};
use glam::{Quat, Vec2, Vec3};
use life::{Harm, Life, LifeRules};
use sdfengine_core::rapier::rapier3d::{parry::query::ShapeCastOptions, prelude::*};
use sdfengine_core::{
    elastic::Pusher,
    maths,
    physics::{Body, World},
    rapier::{
        BODY, Engine,
        push::{self, Strength},
        rapier3d::prelude::Pose,
    },
    snow::Foot,
    solid::Solid,
    strings::Pull,
};
use std::f32::consts::PI;

/// The walker, in metres and metres a second.
const RADIUS: f32 = 0.35;
/// How high their middle is while they stand.
const MIDDLE: f32 = 1.0;
pub(crate) const WALK_SPEED: f32 = 7.0;
/// How many times faster running is than walking.
pub const RUNNING: f32 = 2.0;
/// How high a jump from the ground goes, and how much further each one in the air, in metres. There can be
/// any number of those.
const JUMP: f32 = 2.0;
const AIR_JUMP: f32 = 3.0;
/// How long the body is pressed down before it leaves the ground, in seconds.
const DIPS_FOR: f32 = 0.12;
const FALLS: f32 = 9.81;
/// Only something as level as this can be stood on, as the height of its normal.
const LEVEL: f32 = 0.5;
/// Seconds after leaving the ground in which a jump still counts as one from there.
const GROUNDED_FOR: f32 = 0.1;
/// The walker pushes with their shoulders, this far above their middle, in metres.
const SHOULDERS: f32 = 0.4;
/// How much the walker weighs, in kilograms, and how many times that each of their feet holds on to what it stands on,
/// besides friction. That is as much as those of the spiderCreature hold.
const WEIGHT: f32 = 80.0;
const GRIP: f32 = 0.7;
/// How quickly their speed changes, on their feet and in the air, in metres per second squared.
const HURRY: f32 = 30.0;
const AIR_HURRY: f32 = 12.0;
/// Whoever slides faster than this over what they stand on falls over, in metres a second.
const TRIPS_AT: f32 = 5.0;
/// Whoever runs into something heavy faster than this does so with all of their weight, in metres a second. Slower than
/// that, they only push.
const BUMPS: f32 = 1.5;
/// What they stand on feels their weight, but something light no more than this many times its own.
const PRESSES: f32 = 2.0;
/// Whoever lands or jumps wakes up what is below them if that gets at least this much faster, in metres a second.
const STIRS: f32 = 0.1;
/// Whatever they hold and pull towards them doesn't hit them if that is no faster than this, in metres a second.
const COMES: f32 = 3.0;
/// Something light that hits them doesn't do so again within this time, in seconds.
const SAME_HIT: f32 = 0.1;
/// Whatever changes their speed by more than this hurts, in metres a second.
const HURTS: f32 = 1.0;
/// Nothing knocks somebody over who got up less than this long ago, in seconds. Else whatever lay on them would do so again.
const FINDS_FEET: f32 = 0.7;
/// How quickly somebody tips over who loses their footing, in radians a second for each metre a second of what
/// did that, and at most.
const TIPS: f32 = 0.8;
const TIPS_MOST: f32 = 5.0;
/// From this speed on they run with all of their limbs, in metres a second.
const BRISK: f32 = 8.0;
/// A ball around the sole of a foot that does so, and how far the body reaches into something elastic, in metres.
const SOLE: f32 = 0.12;
const LEANS: f32 = 0.06;

/// For the first player, the ids of what the walker pushes elastic things and strings with: their body, and the soles of their feet.
const PUSHERS: [u32; 3] = [0, 1, 2];
/// How well sticky threads hold on to somebody who walks, as a share of how well they do to other things. Clothes give
/// way, and with this they can struggle out of a web that a crate hangs in for good.
const CLINGS: f32 = 0.3;
/// How fast a web drags them over the ground at most, as a share of what makes them fall over.
const DRAGS: f32 = 0.6;
/// How much faster somebody gets who hangs in a web and throws their body forward or back, in metres a second.
const PUMPS: f32 = 1.0;
/// How hard a sticky web has to pull at somebody on their feet who walks away from it until they tear loose, in newtons. By
/// then it is stretched about as far as they can stretch it.
const TEARS_LOOSE: f32 = 1000.0;
/// How high they can jump while they are stuck in a web, as a share of how high they usually do.
const STUCK_JUMP: f32 = 0.05;

/// Below this height, in metres, somebody who fell off the level is back where they started. Low enough to see them
/// fall for four seconds.
const LOST: f32 = -80.0;

/// What the walker is able to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Abilities {
    /// In metres a second, and how many times faster it is to run.
    pub walk_speed: f32,
    pub running: f32,
    /// How high a jump from the ground goes, and how much further each one in the air, in metres.
    pub jump: f32,
    pub air_jump: f32,
    /// How long they press their body down before a jump from the ground, in seconds.
    pub dips_for: f32,
    /// How they walk.
    pub style: Style,
    /// How hard they push, with their body and arms together, in newtons.
    pub push: f32,
    /// How many times harder they push and pull what they grasp with their hands.
    pub shoves: f32,
    /// How much they weigh, in kilograms, and how many times that each foot holds before they slide.
    pub weight: f32,
    pub grip: f32,
    /// How fast they slide before they fall over, in metres a second.
    pub trips_at: f32,
    /// How much faster they get with each stroke when they swing in a web, in metres a second. See `hanging.rs`.
    pub pumps: f32,
    /// How hard a sticky web has to pull at them until they tear loose, when they walk away from it on their feet, in newtons.
    pub tears_loose: f32,
    /// How high they can jump while they are stuck in one, as a share of how high they usually do.
    pub stuck_jump: f32,
    /// How quickly they get faster and slower, on their feet and in the air, in metres per second squared.
    pub hurry: f32,
    pub air_hurry: f32,
    /// How tense their muscles are while they tumble: 0 for a ragdoll, 1 for as strong as people are.
    pub tension: f32,
    /// How long they lie still before they get up, and how long that takes, in seconds.
    pub lies_for: f32,
    pub rises_for: f32,
}

impl Default for Abilities {
    fn default() -> Self {
        Self {
            walk_speed: WALK_SPEED,
            running: RUNNING,
            jump: JUMP,
            air_jump: AIR_JUMP,
            dips_for: DIPS_FOR,
            style: Style::default(),
            push: push::NEWTONS,
            shoves: grasp::SHOVES,
            weight: WEIGHT,
            grip: GRIP,
            trips_at: TRIPS_AT,
            pumps: PUMPS,
            tears_loose: TEARS_LOOSE,
            stuck_jump: STUCK_JUMP,
            hurry: HURRY,
            air_hurry: AIR_HURRY,
            tension: 1.0,
            lies_for: 0.8,
            rises_for: 2.6,
        }
    }
}

/// Somebody who walks about, or lies on the ground for a while.
pub struct Walker {
    /// See [`Lab::seat`].
    seat: u32,
    /// The torso, which is all of them that walls stop.
    body: RigidBodyHandle,
    collider: ColliderHandle,
    /// Whether they want to crouch. They stay down for as long as there is no room above them.
    pub crouches: bool,
    /// What their hands are on.
    grasp: Grasp,
    parts: Parts,
    strides: Strides,
    /// Where they were put first, which is where they come back to.
    home: Vec3,
    /// Where they face, as an angle about y from +z.
    faces: f32,
    /// How long the last step was, in seconds.
    dt: f32,
    /// What is left for the arms once the body has pushed.
    strength: Strength,
    /// The velocity that they try to have by now. See [`Abilities::hurry`].
    velocity: Vec3,
    /// How fast they really go over what they stand on, and the part of that which others gave them.
    moves: Vec3,
    shove: Vec3,
    /// How fast their own steps make them slide on something slippery: their legs go faster or slower than they do. That
    /// never knocks them over.
    slip: Vec3,
    /// How fast their legs took them in the last step.
    legs: Vec3,
    /// How hard sticky threads pull at them, as what that does to their speed in a second.
    tugged: Vec3,
    /// To which side of them that is, if it sticks to them. See [`Pull::side`].
    web_side: Vec3,
    /// What they do about it while their feet are on nothing.
    hanging: Hanging,
    /// How hard they press on what they stand on, besides their weight.
    thud: Thud,
    /// What they stand on, and how well.
    ride: Ride,
    /// The ids of light things that hit them just now, and for how much longer those don't count again, in seconds.
    struck: Vec<(u32, f32)>,
    /// For how much longer nothing knocks them over, in seconds.
    finds_feet: f32,
    /// After they lost their footing, until they are up again.
    down: Option<Fallen>,
    /// Their limbs, once something came close enough to hurt them. While they are down, those are in there.
    flesh: Option<Flesh>,
    made_of: Option<MadeOf>,
    /// What shots did to their speed since the last step, in metres a second, and whether anything hurt them in this one.
    shot: Vec3,
    is_hit: bool,
    /// Where their arms are, in the world, and the turn from them to there.
    arms: Option<([Arm; 2], Quat)>,
}

/// A push that something gets from the walker: which body, where, and the impulse.
type Push = (u32, Vec3, Vec3);

/// What a step of the walker does to everything else.
#[derive(Default)]
struct Wake {
    /// The ids of the bodies that they bump into.
    bumped: Vec<u32>,
    /// And of those that they land on or push off from, if that is enough to move them.
    stirred: Vec<u32>,
    pushes: Vec<Push>,
}

/// What there is to draw about the walker.
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    /// The middle of the body: 1 m above the ground, and a little less while the legs are spread.
    pub at: Vec3,
    /// Whether they are on their feet. If not, a ragdoll lies in their place.
    pub upright: bool,
    pub grounded: bool,
    pub speed: f32,
    /// The right and the left leg.
    pub legs: [Footing; 2],
    /// Where the hips face, as an angle about y from +z. The torso faces where the walker looks.
    pub hips: f32,
    /// How the torso leans to where they go. See [`Strides::leaned`].
    pub lean: Quat,
    /// How the body is bent while they hang in a web, from 1 for forward to -1 for back. The legs are bent already, and `lean`
    /// too. See `hanging.rs`.
    pub bend: f32,
    /// How far they crouch: 0 is upright, and 1 all the way down. The rest is lowered and bent for that already.
    pub ducked: f32,
    /// How far the body is pressed down before a jump, and how far it is stretched right after that, both from 0 to 1.
    pub coiled: f32,
    pub released: f32,
    /// How far they lean to push something, up to 1, or to pull it, down to -1. Like a crouch, that is in the rest already.
    pub heaves: f32,
    /// How far each leg is through its two steps, in turns: it is right ahead and comes down at 0.
    pub turns: [f32; 2],
}

#[derive(Default)]
pub struct Lab {
    pub walker: Option<Walker>,
    pub enemies: Enemies,
    pub spiders: Spiders,
    pub abilities: Abilities,
    /// The elastic thing that is the walker's body, if they are soft. That pushes others by itself, and takes up
    /// blows, so they never lose their footing.
    pub soft_body: Option<u32>,
    /// Tells several players apart who walk in the same world, counted from 0. What they leave in it goes by that: what they
    /// push webs with, their footprints, and the ragdolls that they become. Set it before [`Self::add_walker`].
    pub seat: u32,
    /// What hurts them, and how much they can take.
    pub life_rules: LifeRules,
    /// How they are doing.
    pub life: Life,
}

impl Lab {
    /// Puts a walker and a pyramid of crates in front of the skyscraper scene's building, which is 50 m wide,
    /// and dolls and more crates on its roof, above them.
    pub fn furnish_skyscraper(&mut self, world: &mut World) {
        self.add_walker(world, Vec3::new(-10.0, 0.0, 48.0));
        stack_crates(world, Vec3::new(0.0, 0.0, 36.0), 6);
        // Somebody to shoot at. They stand asleep, until something hits them.
        for i in 0..3 {
            let at = Vec3::new(-14.0 - 2.5 * i as f32, 0.02, 38.0);
            for limb in world.add_doll(at, Quat::IDENTITY, DOLL, Vec3::ZERO) {
                if let Some(body) = world.bodies.iter_mut().find(|b| b.id == limb) {
                    body.asleep = true;
                }
            }
        }
        for i in 0..5 {
            let at = Vec3::new(-16.0 + 8.0 * i as f32, 81.0, 22.0);
            world.add_doll(at, Quat::from_rotation_y(i as f32), DOLL, Vec3::ZERO);
            stack_crates(world, at + Vec3::new(4.0, 0.0, 0.0), 2);
        }
    }

    /// Puts a walker into the snowy garden, which is 20 m wide, and two ragdolls that get up and run
    /// away once they lay there for a while.
    pub fn furnish_garden(&mut self, world: &mut World) {
        self.add_walker(world, Vec3::new(0.0, 0.0, 8.0));
        for (x, z) in [(-2.5, 0.5), (2.0, -2.5)] {
            let turn = Quat::from_rotation_x(-1.2);
            world.add_doll(Vec3::new(x, 0.6, z), turn, DOLL, Vec3::ZERO);
        }
    }

    /// Puts a walker between the snow and the sand, a ragdoll that gets up in each, and a few crates to throw about.
    pub fn furnish_beach(&mut self, world: &mut World) {
        self.add_walker(world, Vec3::new(0.0, 0.0, 9.0));
        for x in [-3.5, 3.5] {
            let turn = Quat::from_rotation_x(-1.2);
            world.add_doll(Vec3::new(x, 0.6, 0.0), turn, DOLL, Vec3::ZERO);
        }
        for (at, size) in [((-6.7, 2.6, -10.0), 0.6), ((6.7, 2.6, -10.0), 0.6)] {
            let turn = Quat::from_rotation_y(0.5);
            world.add_crate(Vec3::from(at), turn, Vec3::splat(size), Vec3::ZERO);
        }
    }

    /// Puts a walker in front of the three flights of stairs, and two ragdolls that run up two of them.
    pub fn furnish_stairs(&mut self, world: &mut World) {
        self.add_walker(world, Vec3::new(0.0, 0.0, 7.0));
        for x in [-5.5, 5.5] {
            let turn = Quat::from_rotation_x(-1.2);
            world.add_doll(Vec3::new(x, 0.6, 3.5), turn, DOLL, Vec3::ZERO);
        }
    }

    /// Puts a walker in front of the cube of jelly, and crates that fall on it from above, with a few more to push.
    pub fn furnish_jelly(&mut self, world: &mut World) {
        self.add_walker(world, Vec3::new(0.0, 0.0, 6.0));
        for (at, size) in [((-0.3, 3.6, 0.1), 0.8), ((0.35, 5.5, -0.2), 0.6)] {
            let turn = Quat::from_rotation_y(0.4 + size);
            world.add_crate(at.into(), turn, Vec3::splat(size), Vec3::ZERO);
        }
        stack_crates(world, Vec3::new(0.0, 0.0, -4.5), 2);
    }

    /// Puts a walker in front of the spider webs, drops crates into the one that lies flat, throws one into the upright
    /// one, which is sticky, and stacks a few to push.
    pub fn furnish_web(&mut self, world: &mut World) {
        self.add_walker(world, Vec3::new(0.0, 0.0, 9.0));
        for (at, size) in [((6.3, 5.0, 0.2), 0.8), ((7.0, 7.5, -0.5), 0.6)] {
            let turn = Quat::from_rotation_y(0.4 + size);
            world.add_crate(at.into(), turn, Vec3::splat(size), Vec3::ZERO);
        }
        let (at, turn) = (Vec3::new(1.6, 4.6, 4.0), Quat::from_rotation_y(0.3));
        world.add_crate(at, turn, Vec3::splat(0.6), Vec3::new(0.0, 2.0, -8.0));
        stack_crates(world, Vec3::new(-7.0, 0.0, 3.0), 2);
    }

    /// Puts a walker in front of the web in the big hoop, where they see all of it, with a few crates to throw.
    pub fn furnish_hoop(&mut self, world: &mut World) {
        self.add_walker(world, Vec3::new(0.0, 0.0, 27.0));
        stack_crates(world, Vec3::new(-6.0, 0.0, 22.0), 2);
    }

    /// Puts somebody at `feet` who can be told where to go. If there is somebody already, they go there. Only
    /// with Rapier.
    pub fn add_walker(&mut self, world: &mut World, feet: Vec3) {
        let Some(engine) = &mut world.engine else {
            return;
        };
        if let Some(walker) = &mut self.walker {
            walker.stop();
            walker.strides = Strides::new(feet, 1.0, walker.faces);
            walker.straighten(engine);
            let place = Pose::from_translation(walker.torso());
            engine.rapier.bodies[walker.body].set_position(place, true);
            return;
        }
        let strides = Strides::new(feet, 1.0, PI);
        let (shape, middle) = strides::torso(1.0);
        let body =
            RigidBodyBuilder::kinematic_position_based().translation(feet + Vec3::Y * middle);
        let body = engine.rapier.insert_body(body);
        let shape = ColliderBuilder::new(SharedShape::new(shape)).solver_groups(push::gentle());
        let collider = engine.rapier.insert_collider(shape, Some(body));
        self.walker = Some(Walker {
            body,
            collider,
            seat: self.seat,
            crouches: false,
            grasp: Grasp::default(),
            parts: Parts::new(engine),
            strides,
            home: feet,
            faces: PI,
            dt: 0.0,
            strength: Strength::default(),
            velocity: Vec3::ZERO,
            moves: Vec3::ZERO,
            shove: Vec3::ZERO,
            slip: Vec3::ZERO,
            legs: Vec3::ZERO,
            tugged: Vec3::ZERO,
            web_side: Vec3::ZERO,
            hanging: Hanging::default(),
            thud: Thud::default(),
            ride: Ride::default(),
            struck: Vec::new(),
            finds_feet: 0.0,
            down: None,
            flesh: None,
            made_of: None,
            shot: Vec3::ZERO,
            is_hit: false,
            arms: None,
        });
    }

    /// Takes the walker out of the world.
    pub fn remove_walker(&mut self, world: &mut World) {
        let Some(mut walker) = self.walker.take() else {
            return;
        };
        walker.forget_flesh(world);
        let Some(engine) = &mut world.engine else {
            return;
        };
        walker.parts.remove(engine);
        engine.rapier.remove_body_with_colliders(walker.body, true);
    }

    /// The place to drop somebody from who should be at `at`: that is it, unless there is nothing below. Then it is
    /// as close to that as the widest floor of the level goes, less a few steps.
    pub fn above_floor(world: &World, at: Vec3) -> Vec3 {
        const FROM_EDGE: f32 = 3.0;
        let is_below = |solid: &Solid| solid.stops_ball(at, Vec3::NEG_Y, 0.0).is_some();
        if world.ground || world.solids.iter().any(is_below) {
            return at;
        }
        let floors = world.solids.iter().filter_map(|solid| {
            let slab = solid.slab()?;
            Some(((solid.min + solid.max) * 0.5, slab))
        });
        let widest = floors.max_by(|a, b| a.1.width.total_cmp(&b.1.width));
        let Some((middle, slab)) = widest else {
            return at;
        };
        let middle = middle.with_y(at.y.max(slab.top));
        let way = at.with_y(middle.y) - middle;
        // How far along the way there the first side is.
        let shares = slab.sides.iter().filter_map(|side| {
            let along = |p: Vec3| side.x * p.x + side.y * p.z;
            let room = (side.z - along(middle) - FROM_EDGE).max(0.0);
            (along(way) > 1e-6).then(|| room / along(way))
        });
        middle + way * shares.fold(1.0, f32::min)
    }

    /// Whether the walker fell off the level. They are back where they started then, or drown if there is a sea.
    fn catch_fallen(&mut self, world: &mut World) -> bool {
        let lost = self.life_rules.sea.unwrap_or(LOST);
        let Some(walker) = self.walker.as_mut().filter(|w| w.strides.at.y < lost) else {
            return false;
        };
        if self.life_rules.sea.is_some() {
            self.drown(world);
            return true;
        }
        walker.forget_flesh(world);
        walker.strides.at = walker.home;
        if let Some(engine) = &mut world.engine {
            walker.get_up(engine);
        }
        true
    }

    /// Has the walker crouch, or stand up as soon as there is room for that.
    pub fn crouch(&mut self, crouches: bool) {
        if let Some(walker) = &mut self.walker {
            walker.crouches = crouches;
        }
    }

    /// Has the walker hold on to whatever their left and right hand reach in front of them, for as long as `grasps` is set
    /// for each. Going towards it then pushes it, and going back pulls.
    pub fn grasp(&mut self, grasps: [bool; 2]) {
        if let Some(walker) = &mut self.walker {
            walker.grasp.wants = grasps;
        }
    }

    /// Where the limbs of that ragdoll are.
    #[cfg(test)]
    pub(crate) fn fallen_places(&self, world: &World) -> Option<Vec<(Vec3, Quat)>> {
        let fallen = &self.walker.as_ref()?.down.as_ref()?.flesh;
        let limb = |n| {
            world
                .bodies
                .iter()
                .find(|body| Some(body.id) == fallen.limb(n))
        };
        (0..crate::ragdoll::LIMBS.len())
            .map(|n| limb(n).map(|body| (body.position, body.rotation)))
            .collect()
    }

    /// The head of the ragdoll that lies in place of the walker, if they were knocked over.
    pub fn fallen_head(&self) -> Option<u32> {
        self.walker.as_ref()?.down.as_ref()?.flesh.limb(HEAD)
    }

    pub fn stance(&self) -> Option<Stance> {
        let stance = self.walker.as_ref()?.stance();
        Some(Stance {
            upright: stance.upright && !self.is_gone(),
            ..stance
        })
    }

    /// Has the walker reach for these places with the left and the right hand, after they moved. `facing` turns
    /// from the player to the world. Returns how far the arms get, unless the walker lies on the ground.
    pub fn hold(&mut self, world: &mut World, facing: Quat, hands: [Vec3; 2]) -> Option<[Arm; 2]> {
        let is_gone = self.is_gone();
        let walker = self.walker.as_mut()?;
        let front = facing * Vec3::NEG_Z;
        walker.faces = maths::atan2(front.x, front.z);
        let feet = walker.strides.middle() - Vec3::Y * MIDDLE;
        let lean = walker.strides.lean();
        let is_up = walker.down.is_none() && !is_gone;
        // Nothing else is pushed with those.
        let mut holds = [false; 2];
        let dt = walker.dt;
        let arms = is_up.then(|| {
            let stance = walker.stance();
            let mut own: Vec<_> = figure::torso(&stance, facing).into();
            own.extend(figure::legs(&stance));
            let mut reach = |side: f32, hand: Vec3| {
                let n = usize::from(side > 0.0);
                let shoulder = shoulder_at(feet, lean, facing, side);
                let laid = walker.grasp.laid(n, shoulder, facing, dt);
                let hand = (laid.as_ref()).map_or(hand, |laid| hand.lerp(laid.wrist, laid.share));
                let mut arm = arms::reach(world, shoulder, hand, facing, side, &own);
                if let Some(laid) = laid {
                    holds[n] = true;
                    arm = arms::lay_on(arm, &laid, facing, side);
                }
                own.extend(figure::arm(n, &arm, facing));
                arm
            };
            // The right one holds the weapon, so the left one makes room for it.
            let right = reach(1.0, hands[1]);
            [reach(-1.0, hands[0]), right]
        });
        walker.arms = arms.map(|arms| (arms, facing));
        for arm in arms.iter().flatten() {
            arms::wake_touched(world, arm);
        }
        if let Some(engine) = &mut world.engine {
            if let Some([left, right]) = &arms {
                walker.follow(engine, &figure::arm(0, left, facing));
                walker.follow(engine, &figure::arm(1, right, facing));
            }
            for ((arm, wanted), holds) in arms.iter().flatten().zip(hands).zip(holds) {
                if !holds {
                    arms::press(engine, &world.bodies, arm, wanted, &mut walker.strength);
                }
            }
        }
        arms
    }

    /// Moves the walker by one step, before the physics. `go` is the way on the ground: 1 long
    /// to walk, and up to [`Abilities::running`] to run.
    pub fn walk(&mut self, world: &mut World, go: Vec2, jump: bool, dt: f32) {
        if self.lie_dead(world, dt) || self.catch_fallen(world) || self.feel_wounds(world) {
            return;
        }
        // One after the other, as the engine has to go back to the world.
        let Some(walker) = &mut self.walker else {
            return;
        };
        let Some(mut engine) = world.engine.take() else {
            return;
        };
        let able = &self.abilities;
        let is_soft = self.soft_body.is_some();
        let (mut is_gone, mut harms) = (false, Vec::new());
        let mut torn = None;
        let mut wake = Wake::default();
        if let Some(mut fallen) = walker.down.take() {
            let tough = Toughness {
                tension: able.tension,
                lies_for: able.lies_for,
                rises_for: able.rises_for,
            };
            match fallen.step(world, &engine, &tough, walker.faces, dt) {
                Next::Down(feet) => {
                    walker.strides.at = feet;
                    walker.down = Some(fallen);
                }
                Next::Up(feet) => {
                    let mut flesh = fallen.flesh;
                    if flesh.is_hurt() {
                        flesh.hide(world);
                        walker.flesh = Some(flesh);
                    } else {
                        flesh.remove(world);
                    }
                    walker.strides.at = feet;
                    walker.get_up(&mut engine);
                }
                Next::Gone => is_gone = true,
            }
        } else if let Some(by) = walker.feel(&engine, world, able, is_soft, dt, &mut wake.pushes) {
            torn = Some(by);
            harms.push(Harm::Knocked);
        } else {
            step_walker(
                &mut engine,
                &world.bodies,
                walker,
                able,
                go,
                jump,
                dt,
                &mut wake,
            );
            for (n, leg) in walker.strides.footing().iter().enumerate() {
                world.tread(Foot::Walker(2 * walker.seat as usize + n), leg.boot());
            }
            if !is_soft {
                walker.lean_on_elastics(world, able);
            }
        }
        if std::mem::take(&mut walker.is_hit) {
            harms.insert(0, Harm::Impact);
        }
        world.engine = Some(engine);
        for harm in harms {
            self.harm(harm);
        }
        if is_gone {
            self.end_without_body();
        } else if self.is_spent() {
            self.fall_to_knees(world);
        } else if let Some(torn) = torn {
            self.knock_over(world, torn);
        }
        let is_light = |b: &&Body| b.piece.mass < push::STIRS;
        for id in wake.bumped {
            // It can be pushed from the next step on.
            let light = |b: &&Body| b.id == id && b.asleep && is_light(b);
            if let Some(cluster) = world.bodies.iter().find(light).map(|b| b.cluster) {
                world.wake_cluster(cluster);
            }
        }
        for id in wake.stirred {
            let asleep = |b: &&Body| b.id == id && b.asleep && !b.anchored;
            if let Some(cluster) = world.bodies.iter().find(asleep).map(|b| b.cluster) {
                world.wake_cluster(cluster);
            }
        }
        // What is heavy and rests stays at rest, or a wall could come down when somebody runs into it.
        let moves = |(id, ..): &Push| world.bodies.iter().any(|b| b.id == *id && !b.asleep);
        wake.pushes.retain(moves);
        if !wake.pushes.is_empty() {
            let pushes = wake.pushes.into_iter();
            world.push(pushes.map(|(id, at, by)| (id, by, at.cross(by))), dt);
        }
    }
}

/// A pyramid of crates, with the middle of its lowest row at `foot`.
pub fn stack_crates(world: &mut World, foot: Vec3, rows: usize) {
    for row in 0..rows {
        let count = rows - row;
        for n in 0..count {
            let across = (n as f32 - (count - 1) as f32 * 0.5) * 1.05;
            let at = foot + Vec3::new(across, 0.5 + row as f32, 0.0);
            world.add_crate(at, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
        }
    }
}

/// Where a shoulder is of somebody whose torso leans like this, above `feet`. `side` is -1 for the left one.
fn shoulder_at(feet: Vec3, lean: Quat, facing: Quat, side: f32) -> Vec3 {
    let shoulder = facing * (arms::SHOULDER * Vec3::new(side, 1.0, 1.0));
    feet + Strides::leaned(lean, shoulder)
}

impl Walker {
    /// The ids of what they push with. No other player has the same.
    fn pushers(&self) -> [u32; 3] {
        PUSHERS.map(|id| PUSHERS.len() as u32 * self.seat + id)
    }

    /// Which way they face.
    fn ahead(&self) -> Vec3 {
        Vec3::new(maths::sin(self.faces), 0.0, maths::cos(self.faces))
    }

    /// How their torso leans, from walking and from swinging in a web.
    fn lean(&self) -> Quat {
        hanging::leans(self.hanging.bend, self.ahead())[0] * self.strides.lean()
    }

    /// The left and the right shoulder, and the turn from the player to the world.
    fn shoulders(&self) -> ([Vec3; 2], Quat) {
        let facing = Quat::from_rotation_y(self.faces + PI);
        let feet = self.strides.middle() - Vec3::Y * MIDDLE;
        let lean = self.strides.lean();
        let at = [-1.0, 1.0].map(|side| shoulder_at(feet, lean, facing, side));
        (at, facing)
    }

    fn stance(&self) -> Stance {
        let bend = self.hanging.bend;
        Stance {
            at: self.strides.middle(),
            upright: self.down.is_none(),
            grounded: self.is_grounded(),
            speed: self.moves.length(),
            legs: (self.strides.footing()).map(|leg| hanging::leg(leg, bend, self.ahead())),
            hips: self.strides.hips(),
            lean: self.lean(),
            bend,
            ducked: self.strides.squat.share(),
            coiled: self.strides.leap.coiled(),
            released: self.strides.leap.released(),
            heaves: self.strides.heave.share(),
            turns: self.strides.turns(),
        }
    }

    /// This lasts for a moment, as somebody who runs over rubble is in the air all the time.
    fn is_grounded(&self) -> bool {
        self.strides.in_air < GROUNDED_FOR
    }

    /// Everything of them that others bump into.
    fn colliders(&self) -> impl Iterator<Item = ColliderHandle> {
        std::iter::once(self.collider).chain(self.parts.colliders())
    }

    /// Where the middle of the torso is.
    fn torso(&self) -> Vec3 {
        self.strides.at + Vec3::Y * self.strides.torso().1
    }

    /// Gives the torso the shape of somebody who stands upright, after they crouched.
    fn straighten(&self, engine: &mut Engine) {
        if let Some(collider) = engine.rapier.colliders.get_mut(self.collider) {
            collider.set_shape(SharedShape::new(strides::torso(1.0).0));
        }
    }

    /// Takes their limbs out of the world for good.
    fn forget_flesh(&mut self, world: &mut World) {
        let fallen = self.down.take().map(|fallen| fallen.flesh);
        for flesh in fallen.into_iter().chain(self.flesh.take()) {
            flesh.remove(world);
        }
    }

    /// Takes whatever there is of them away from where others bump into it.
    fn step_out(&self, world: &mut World) {
        if let Some(engine) = &mut world.engine {
            engine.rapier.bodies[self.body].set_enabled(false);
            self.parts.hide(engine);
        }
    }

    /// Moves the colliders of those of these limbs that they still have. Each arm has that of the other side, which is
    /// just alike. Rapier goes through them in their order, so swapping them would play out differently.
    fn follow(&self, engine: &mut Engine, places: &[(usize, figure::Place)]) {
        for &(limb, place) in places {
            let lost = (self.flesh.as_ref()).is_some_and(|f| f.limbs[limb] == Limb::Lost);
            if !lost {
                self.parts.follow(engine, &[(figure::swapped(limb), place)]);
            }
        }
    }

    /// Forgets how they moved.
    fn stop(&mut self) {
        (self.velocity, self.moves) = (Vec3::ZERO, Vec3::ZERO);
        (self.shove, self.slip, self.legs) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        self.tugged = Vec3::ZERO;
        self.hanging = Hanging::default();
        self.ride = Ride::default();
        self.grasp.let_go();
        self.strides.heave = Heave::default();
        self.strides.leap = Leap::default();
    }

    /// Goes along with what they stand on, and feels what hits them. If that is too much for their feet, returns how
    /// fast that would make them. Adds what hit them to `pushes`, as it is slowed down by that.
    fn feel(
        &mut self,
        engine: &Engine,
        world: &World,
        able: &Abilities,
        is_soft: bool,
        dt: f32,
        pushes: &mut Vec<Push>,
    ) -> Option<Vec3> {
        let bodies = &world.bodies;
        let mut jolt = Vec3::ZERO;
        if self.strides.is_held() {
            let queries = engine.rapier.query_pipeline_with_filter(self.obstacles());
            jolt = self.ride.carry(&queries, bodies, &mut self.strides);
        }
        self.finds_feet = (self.finds_feet - dt).max(0.0);
        if is_soft || self.finds_feet > 0.0 {
            return None;
        }
        let mass = able.weight / push::CONCRETE;
        let ground = self.ride.velocity;
        let mut change = std::mem::take(&mut self.shot);
        for (_, left) in &mut self.struck {
            *left -= dt;
        }
        self.struck.retain(|(_, left)| *left > 0.0);
        for hit in footing::hits(
            bodies,
            self.strides.at,
            self.strides.squat.lower(),
            (ground + self.moves, ground),
            mass,
            dt,
        ) {
            if self.grasp.is_on(hit.id) && hit.change.length() < COMES {
                continue;
            }
            if hit.mass < push::LIGHT {
                // It may take it another step to get here and bounce off, but that is still the same hit.
                if self.struck.iter().any(|(id, _)| *id == hit.id) {
                    continue;
                }
                self.struck.push((hit.id, SAME_HIT));
            }
            change += hit.change;
            self.is_hit |= hit.change.length() > HURTS;
            // Light things bounce off by themselves, as Rapier sees to that.
            if hit.mass >= push::LIGHT {
                pushes.push((hit.id, hit.at, -hit.change * mass));
            }
        }
        let pulls = self.pushers().map(|id| world.pull_of_strings(id));
        let tug = (pulls.iter()).fold(Pull::default(), |sum, pull| sum.plus(pull));
        self.tugged = tug.force / mass;
        self.web_side = tug.side;
        let mut pull = self.tugged.with_y(0.0) * dt;
        if !self.strides.is_held() {
            // In the air they have nothing to push against, so first that stops them, or they'd go on through the web.
            let way = self.velocity.normalize_or_zero();
            let stopped = way * (-pull.dot(way)).clamp(0.0, self.velocity.length());
            self.velocity -= stopped;
            pull += stopped;
        }
        // A web drags them along, but by itself never so fast that they fall over.
        let most = self.shove.length().max(DRAGS * able.trips_at);
        self.shove = (self.shove + pull).clamp_length_max(most);
        let is_pulled = self.tugged != Vec3::ZERO;
        self.hanging.feel(is_pulled, self.strides.is_held(), dt);
        if is_pulled && !self.strides.is_held() {
            self.strides.fall += self.tugged.y * dt;
            let slower = self.hanging.slows(dt);
            self.hanging.swing(self.moves.length(), dt);
            self.strides.fall *= slower;
            self.shove *= slower;
        }
        // If the ground goes off below them, they stay behind, unless their feet hold.
        self.shove += (change - jolt).with_y(0.0);
        let mut slides = change.with_y(0.0).length();
        if self.strides.is_held() {
            self.shove = self.brake(self.shove, able, dt);
            slides = self.shove.length();
        }
        // Something that comes down on them counts too.
        let trips = maths::hypot(slides, change.y.min(0.0)) > able.trips_at;
        trips.then_some(change - jolt)
    }

    /// What their feet leave of a slide after this step.
    fn brake(&self, slide: Vec3, able: &Abilities, dt: f32) -> Vec3 {
        let legs = self.strides.footing();
        let stand = legs.iter().filter(|leg| leg.stands).count();
        let holds = footing::holds(stand, able.grip) * self.ride.sticks();
        slide.clamp_length_max((slide.length() - holds * dt).max(0.0))
    }

    /// Loses their footing. `torn` is what did that, as how much it changed their speed.
    fn fall(&mut self, world: &mut World, torn: Vec3) -> Fallen {
        let strides = &self.strides;
        let gait = Gait {
            // The right leg is furthest ahead when it comes down, which is a quarter through its swing.
            phase: (strides.turns()[0] + 0.25).fract(),
            share: (self.moves.length() / BRISK).min(1.0),
            looks: 0.0,
        };
        let pose = Figure::running(strides, self.faces, gait);
        let own = self.moves + torn + Vec3::Y * strides.fall;
        let tips = (Vec3::Y.cross(torn) * TIPS).clamp_length_max(TIPS_MOST);
        let velocity = self.ride.velocity + own;
        let flesh = self.flesh.take();
        let flesh = flesh
            .unwrap_or_else(|| Flesh::new(world, self.seat, pose.root, velocity, self.made_of));
        let fallen = Fallen::new(world, flesh, &pose, velocity, tips);
        self.stop();
        fallen
    }

    /// Everything that can be in their way, or under their feet.
    fn obstacles(&self) -> QueryFilter<'static> {
        let not_limbs = InteractionGroups::new(Group::ALL, !arms::ARMS, InteractionTestMode::And);
        (QueryFilter::new())
            .exclude_rigid_body(self.body)
            .groups(not_limbs)
    }

    /// Leaves what they stood on, and keeps the speed that it had.
    fn leave(&mut self) {
        let Ride { velocity, .. } = std::mem::take(&mut self.ride);
        self.shove += velocity.with_y(0.0);
        self.strides.fall += velocity.y;
    }

    /// Dents what is elastic with their feet, and pushes that and strings with their body.
    fn lean_on_elastics(&self, world: &mut World, able: &Abilities) {
        if world.elastics.is_empty() && world.strings.is_empty() {
            return;
        }
        let (shape, _) = self.strides.torso();
        // Bent over, they press against the web with another part of them.
        let soles = self.strides.at;
        let along = |end: Vec3| soles + Strides::leaned(self.lean(), self.torso() + end - soles);
        world.pushers.push(Pusher {
            id: self.pushers()[0],
            ends: [along(shape.segment.a), along(shape.segment.b)],
            radius: shape.radius + LEANS,
            force: able.push / push::CONCRETE,
            sticks: CLINGS * self.hanging.sticks(),
        });
        let is_held = self.strides.is_held();
        if !is_held && world.strings.is_empty() {
            return;
        }
        let mut soles = self.strides.soles();
        if self.hanging.bend != 0.0 {
            soles = self.stance().legs.map(|leg| hanging::sole(&leg));
        }
        for (id, sole) in self.pushers()[1..].iter().zip(soles) {
            world.pushers.push(Pusher {
                id: *id,
                // Its lowest point is a little below the sole, so that it presses.
                ends: [sole + Vec3::Y * (SOLE * 0.5); 2],
                radius: SOLE,
                // Each presses with all of their weight. In the air they don't, but can still be stuck to something.
                force: if is_held {
                    able.weight * (FALLS + self.thud.presses()) / push::CONCRETE
                } else {
                    0.0
                },
                sticks: CLINGS * self.hanging.sticks(),
            });
        }
    }

    /// Stands up where the ragdoll in its place was.
    fn get_up(&mut self, engine: &mut Engine) {
        self.stop();
        self.strides = Strides::new(self.strides.at, 1.0, self.faces);
        self.strides.in_air = 0.0;
        self.finds_feet = FINDS_FEET;
        self.straighten(engine);
        let place = Pose::from_translation(self.torso());
        let body = &mut engine.rapier.bodies[self.body];
        body.set_enabled(true);
        body.set_position(place, true);
        self.down = None;
    }
}

/// How far below the walker there is something to stand on, if that is within `reach`.
pub(crate) fn ground_below(
    queries: &QueryPipeline,
    shape: &dyn Shape,
    at: Vec3,
    reach: f32,
) -> Option<f32> {
    let options = ShapeCastOptions::with_max_time_of_impact(reach);
    let pose = Pose::from_translation(at);
    let (_, hit) = queries.cast_shape(&pose, Vec3::NEG_Y, shape, options)?;
    (hit.normal1.y > LEVEL).then_some(hit.time_of_impact)
}

/// Moves their hands to what they can hold, and has them lean if they want to go `ahead` or back while they do. Returns how hard
/// they push that, see [`Grasp::effort`].
fn take_hold(engine: &Engine, bodies: &[Body], walker: &mut Walker, ahead: Vec3, dt: f32) -> f32 {
    walker.dt = dt;
    let (shoulders, facing) = walker.shoulders();
    let can =
        walker.is_grounded() && !walker.hanging.is_held() && !walker.strides.leap.has_started();
    let is_solid = |handle, _: &_| !engine.is_thread(handle);
    let solid = walker.obstacles().predicate(&is_solid);
    let queries = engine.rapier.query_pipeline_with_filter(solid);
    let strides = &mut walker.strides;
    let stoops = STOOPS * (1.0 - strides.heave.stoops());
    (walker.grasp).step(&queries, bodies, shoulders, stoops, facing, can, dt);
    let upright = strides.at.y + arms::SHOULDER.y - strides.squat.lower();
    strides.heave.low = walker.grasp.low(upright);
    let effort = walker.grasp.effort(ahead, walker.ahead());
    walker.strides.heave.wants = if effort == 0.0 { 0.0 } else { effort.signum() };
    effort
}

/// Moves somebody who is on their feet or jumps, and notes in `wake` what that does to others.
#[allow(clippy::too_many_arguments)]
fn step_walker(
    engine: &mut Engine,
    bodies: &[Body],
    walker: &mut Walker,
    able: &Abilities,
    go: Vec2,
    jump: bool,
    dt: f32,
    wake: &mut Wake,
) {
    // First they press their body down, and jump when it lets go. In the air there is nothing to press against.
    let is_grounded = walker.is_grounded();
    let leap = &mut walker.strides.leap;
    if jump && is_grounded && !walker.hanging.is_held() {
        leap.start();
    }
    // They also jump if the ground is suddenly gone.
    let has_started = leap.has_started();
    let jump = if has_started {
        leap.coil(able.dips_for, dt) || !is_grounded
    } else {
        jump
    };
    // How much faster upwards they get in this step, and so what is under them downwards.
    let mut off = 0.0;
    let leaps_at = (2.0 * FALLS * able.jump).sqrt();
    if has_started && is_grounded {
        // As long as they press themselves down, they push. Without that, all at once.
        off = leaps_at * (dt / able.dips_for.max(dt));
    }
    if jump {
        walker.strides.leap.release();
        let height = if has_started || is_grounded {
            able.jump
        } else {
            able.air_jump
        };
        let height = height * walker.hanging.jump(able.stuck_jump);
        // The second part makes up for the length of the steps.
        walker
            .strides
            .jump((2.0 * FALLS * height).sqrt() + 0.5 * FALLS * dt);
        walker.leave();
        walker.strides.in_air = GROUNDED_FOR;
    }
    walker.strides.style = able.style;
    let was_held = walker.strides.is_held();
    // Nobody gets up where it is too low, but threads give way.
    let is_solid = |handle, _: &_| !engine.is_thread(handle);
    let overhead = walker.obstacles().predicate(&is_solid);
    let overhead = engine.rapier.query_pipeline_with_filter(overhead);
    walker.strides.squat.wants = walker.crouches
        || walker.strides.squat.share() > 0.0 && !walker.strides.can_rise(&overhead);
    let (fastest, full_speed) = if walker.strides.squat.wants {
        (1.0, able.style.pace(able.walk_speed) * crouch::SPEED)
    } else {
        (able.running, able.walk_speed)
    };
    let ahead = Vec3::new(go.x, 0.0, go.y).clamp_length_max(fastest);
    let hurry = if was_held { able.hurry } else { able.air_hurry };
    // The harder a web holds them back, the slower they get on.
    let pulled = -walker.tugged.dot(ahead.normalize_or_zero()) * able.weight;
    let against = pulled / able.push.max(1.0);
    // Only away from it: who walks on into it stretches it as well, but doesn't get through like that.
    // The web may lift them a little as it pulls.
    let backs_off = walker.is_grounded() && walker.web_side.dot(ahead) < 0.0;
    (walker.hanging).strain(backs_off && pulled > able.tears_loose, dt);
    let mut wanted = ahead * full_speed * (1.0 - against.clamp(0.0, 1.0));
    let front = walker.ahead();
    let stroke = (walker.hanging).pump(ahead.dot(front), able.pumps, dt);
    walker.shove += front * stroke;
    if walker.hanging.is_held() && !walker.hanging.jumps() {
        // With nothing under their feet, that is all they can do, unless they jump.
        wanted = Vec3::ZERO;
    }
    let front = walker.ahead();
    let effort = take_hold(engine, bodies, walker, ahead, dt);
    let ground = walker.ride.velocity;
    if effort != 0.0 {
        // Their legs go on even if nothing moves, but not faster than they can.
        let treads = walker.grasp.treads(front, effort, ground);
        wanted = front * treads.clamp(-full_speed, full_speed);
    }
    let missing = wanted - walker.velocity;
    walker.velocity += missing.clamp_length_max(hurry * dt);

    let mut hits = Vec::new();
    let from = walker.strides.at;
    let was_ducked = walker.strides.squat.share();
    let aside = parts::pushed_out(engine, walker.colliders());
    // The threads that they hang in pull at them, and aren't a wall as well, or they could never swing.
    let engine_now = &*engine;
    let is_wall = |handle, _: &_| !engine_now.is_thread(handle);
    let mut obstacles = walker.obstacles();
    if walker.hanging.is_held() {
        obstacles = obstacles.predicate(&is_wall);
    }
    let queries = (engine_now.rapier).query_pipeline_with_filter(obstacles);
    // Their feet slide with it, or they would only sway.
    let slid = walker.shove * dt;
    (walker.strides).carry(&queries, [slid; 2], slid, 0.0);
    let was = walker.strides.at;
    (walker.strides).go(
        &queries,
        walker.velocity,
        aside,
        walker.faces,
        dt,
        &mut hits,
    );
    // On ice their legs go as fast as they like, but the rest of them hardly does.
    let legs = ((walker.strides.at - was) / dt - aside).with_y(0.0);
    let faster = legs - std::mem::replace(&mut walker.legs, legs);
    if was_held && walker.strides.is_held() {
        walker.slip -= faster * (1.0 - walker.ride.sticks());
        walker.slip = walker.brake(walker.slip, able, dt);
    }
    let slips = walker.slip * dt;
    (walker.strides).carry(&queries, [slips; 2], slips, 0.0);

    if effort != 0.0 {
        // What they hold says where their body gets to. Past that, their feet slip.
        let (shoulders, _) = walker.shoulders();
        let leads = walker.grasp.leads(shoulders, front, effort, ground) + aside;
        let back = (leads * dt - (walker.strides.at - was)).with_y(0.0);
        (walker.strides).carry(&queries, [back; 2], back, 0.0);
    }

    let before = std::mem::replace(
        &mut walker.moves,
        (walker.strides.at - from).with_y(0.0) / dt,
    );
    let is_held = walker.strides.is_held();
    if is_held {
        (walker.ride).foresee(&queries, bodies, &mut walker.strides, dt);
        if !was_held {
            walker.shove -= walker.ride.velocity.with_y(0.0);
        }
    } else if was_held {
        walker.leave();
    } else if let Some(dir) = walker.shove.try_normalize() {
        // A wall in the air stops them too.
        let should = (walker.shove + walker.slip + walker.velocity).dot(dir);
        if walker.moves.dot(dir) < 0.25 * should {
            walker.shove *= 0.5;
        }
    }

    let lands = walker.strides.landed;
    if lands > 0.0 || off > 0.0 {
        // Threads swing down by themselves, and only hold on for longer if they are pushed as well.
        let is_solid = |handle, _: &_| !engine_now.is_thread(handle);
        let solid = walker.obstacles().predicate(&is_solid);
        let solid = engine_now.rapier.query_pipeline_with_filter(solid);
        let [right, left] = walker.strides.soles();
        let under = [walker.strides.at, right, left];
        if !(under.into_iter()).any(|at| footing::is_on(&solid, at)) {
            off = 0.0;
        } else if lands > 0.0 {
            walker.thud.land(lands + walker.ride.velocity.y);
        }
    }
    walker.thud.step(is_held, off, dt);

    walker.follow(engine, &figure::legs(&walker.stance()));
    let rapier = &mut engine.rapier;
    if walker.strides.squat.share() != was_ducked
        && let Some(collider) = rapier.colliders.get_mut(walker.collider)
    {
        collider.set_shape(SharedShape::new(walker.strides.torso().0));
    }
    walker.strength = Strength::fresh(able.push, dt);
    let mass_of = |id: u32| {
        let body = bodies.iter().find(|b| b.id == id)?;
        let with_it = bodies.iter().filter(|b| b.cluster == body.cluster);
        Some(with_it.map(|b| b.piece.mass).sum::<f32>())
    };
    let mass = able.weight / push::CONCRETE;
    let hold = walker.ride.hold().filter(|_| is_held);
    if let Some(dir) = ahead.try_normalize() {
        let high = MIDDLE + SHOULDERS - walker.strides.squat.lower();
        let shoulders = from + Vec3::Y * high + dir * RADIUS;
        let speed = ahead.length() * full_speed;
        // Not what they stand on.
        for hit in hits.iter().filter(|hit| hit.hit.normal1.y.abs() < LEVEL) {
            let Some(collider) = rapier.colliders.get(hit.handle) else {
                continue;
            };
            let id =
                (collider.user_data & !0xFFFF_FFFF == BODY).then_some(collider.user_data as u32);
            let parent = collider.parent();
            let Some(body) = parent.and_then(|handle| rapier.bodies.get_mut(handle)) else {
                continue;
            };
            // Something low is pushed at its middle.
            let at = shoulders.with_y(shoulders.y.min(body.center_of_mass().y));
            // Whoever comes running hits it with all of their weight, once.
            let closing = (before - body.linvel()).dot(dir);
            if closing > BUMPS
                && let Some((id, other)) = id.and_then(|id| Some((id, mass_of(id)?)))
                && other >= push::LIGHT
            {
                let by = dir * (closing * mass * other / (mass + other));
                wake.pushes.push((id, at, by));
            }
            let had = walker.strength;
            walker.strength.push(body, at, dir, speed);
            // Their feet push what they stand on the other way.
            let used = had.spent_until(&walker.strength);
            if let Some(hold) = hold.filter(|_| used > 0.0) {
                wake.pushes.push((hold.id, hold.at, -dir * used));
            }
        }
    }
    if effort != 0.0 {
        let newtons = able.push * able.shoves;
        // Not before they lean into it, or it would run over their feet.
        let effort = effort * walker.strides.heave.share().abs();
        let stands_on = hold.and_then(|hold| bodies.iter().find(|b| b.id == hold.id));
        let but = stands_on.map(|body| body.cluster);
        let used = (walker.grasp).heave(engine, bodies, front, effort, ground, newtons, but, dt);
        // What they stand on gets the same the other way, but only as much as their feet hold.
        let most = footing::holds(2, able.grip) * walker.ride.sticks() * mass * dt;
        if let Some(hold) = hold.filter(|_| used > 0.0) {
            let by = front * (-effort.signum() * used.min(most));
            wake.pushes.push((hold.id, hold.at, by));
        }
        // What is too heavy for them may as well stay asleep.
        let moves = push::STIRS * newtons / push::NEWTONS;
        let held = walker.grasp.held();
        wake.stirred
            .extend(held.filter(|id| mass_of(*id).is_some_and(|mass| mass < moves)));
    }
    let rapier = &mut engine.rapier;
    if let Some((hold, other)) = hold.and_then(|hold| Some((hold, mass_of(hold.id)?))) {
        let weighs = mass.min(PRESSES * other) * FALLS;
        // Something light is down before they have passed on all of it.
        let thud = mass * other / (mass + other) * walker.thud.presses();
        let kicks = (walker.strides.landed).max(if off > 0.0 { leaps_at } else { 0.0 });
        if mass * kicks > STIRS * other {
            wake.stirred.push(hold.id);
        }
        let presses = (weighs + thud) * dt;
        wake.pushes.push((hold.id, hold.at, Vec3::NEG_Y * presses));
    }
    rapier.bodies[walker.body].set_next_kinematic_translation(walker.torso());
    let owners = (hits.iter())
        .filter_map(|hit| rapier.colliders.get(hit.handle))
        .filter(|c| c.user_data & !0xFFFF_FFFF == BODY);
    wake.bumped.extend(owners.map(|c| c.user_data as u32));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ragdoll::fallen_player, testing::hexagon};
    use sdfengine_core::{
        level::Level,
        saber::{Blade, Slash},
    };
    use std::f32::consts::FRAC_PI_2;

    const DT: f32 = 1.0 / 60.0;

    /// One of our blocks, 6 x 4 x 6 m, with a slot 4 m wide cut out of its top, on solid ground.
    fn world() -> (World, Lab) {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(6.0, 4.0, 6.0), 0.0);
        assert!(world.bodies[0].piece.carve_box(
            Vec3::Y * 2.0,
            Quat::IDENTITY,
            Vec3::new(2.0, 2.0, 4.0)
        ));
        world.bodies[0].piece.recentre();
        world.bodies[0].position.y = -world.bodies[0].piece.min.y;
        (world, Lab::default())
    }

    fn run(world: &mut World, lab: &mut Lab, go: Vec2, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            lab.walk(world, go, false, DT);
            world.step(DT);
        }
    }

    #[test]
    fn two_players_stop_each_other_and_leave_nothing_behind() {
        let mut world = World::default();
        let mut labs = [0, 1].map(|seat| Lab {
            seat,
            ..Lab::default()
        });
        for (lab, x) in labs.iter_mut().zip([-1.5, 1.5]) {
            lab.add_walker(&mut world, Vec3::X * x);
        }
        let pushers = labs
            .each_ref()
            .map(|lab| lab.walker.as_ref().unwrap().pushers());
        assert!(pushers[0].iter().all(|id| !pushers[1].contains(id)));
        let step = |world: &mut World, labs: &mut [Lab; 2]| {
            for (lab, go) in labs.iter_mut().zip([Vec2::X, Vec2::NEG_X]) {
                lab.walk(world, go, false, DT);
            }
            world.step(DT);
        };
        // They get past each other in the end, but not through.
        for _ in 0..120 {
            step(&mut world, &mut labs);
            let [one, other] = labs.each_ref().map(|lab| lab.stance().unwrap().at);
            assert!(one.distance(other) > 2.0 * RADIUS - 0.1, "{one} {other}");
        }

        // The second one leaves while lying on the ground.
        let walker = labs[1].walker.as_mut().unwrap();
        let fallen = walker.fall(&mut world, Vec3::X);
        walker.down = Some(fallen);
        let is_theirs = |body: &Body| body.tower == fallen_player(1);
        assert!(world.bodies.iter().any(is_theirs));
        labs[1].remove_walker(&mut world);
        assert!(!world.bodies.iter().any(is_theirs) && labs[1].stance().is_none());
    }

    #[test]
    fn the_walker_jumps_from_the_ground_and_again_and_again_in_the_air() {
        // On endless ground, and on the solid floor of a level.
        let level = include_bytes!("../../sdfengine-core/tests/data/skyscraper.glb");
        for is_level in [false, true] {
            let (mut world, mut lab) = world();
            if is_level {
                world = World::from_level(&mut Level::from_glb(level).unwrap());
            }
            lab.add_walker(&mut world, Vec3::new(8.0, 0.0, 48.0));
            lab.abilities.dips_for = 0.0;
            run(&mut world, &mut lab, Vec2::ZERO, 0.5);
            assert!(lab.stance().unwrap().grounded);
            let height = |lab: &Lab| lab.stance().unwrap().at.y;
            let ground = height(&lab);
            let mut from = ground;
            for rise in [JUMP, AIR_JUMP, AIR_JUMP, AIR_JUMP] {
                let mut top = from;
                // Up to the highest point, where the next one starts.
                for step in 0..200 {
                    lab.walk(&mut world, Vec2::ZERO, step == 0, DT);
                    world.step(DT);
                    let now = height(&lab);
                    if now < top {
                        break;
                    }
                    top = now;
                }
                assert!((top - from - rise).abs() < 0.1, "{from} to {top}");
                from = top;
            }
            run(&mut world, &mut lab, Vec2::ZERO, 4.0);
            assert!((height(&lab) - ground).abs() < 0.05);
        }
    }

    #[test]
    fn somebody_who_falls_off_a_platform_is_back_at_the_start() {
        let mut world = World::default();
        world.ground = false;
        world.solids = vec![Solid::from_triangles(&hexagon(20.0, 5.0)).unwrap()];
        let mut lab = Lab::default();
        let home = Vec3::new(10.0, 0.0, 0.0);
        assert_eq!(Lab::above_floor(&world, home + Vec3::Y), home + Vec3::Y);
        lab.add_walker(&mut world, home);
        let mut lowest = 0.0_f32;
        let mut back = false;
        for _ in 0..900 {
            // They run off the edge, and stand still once they are back.
            let go = if back { Vec2::ZERO } else { Vec2::X };
            lab.walk(&mut world, go, false, DT);
            world.step(DT);
            let y = lab.stance().unwrap().at.y;
            back |= lowest < -50.0 && y > -1.0;
            lowest = lowest.min(y);
        }
        assert!(back && lowest > LOST - 5.0, "{lowest}");
        let stance = lab.stance().unwrap();
        assert!(
            stance.at.distance(home + Vec3::Y) < 0.1 && stance.upright,
            "{}",
            stance.at
        );

        // Somebody who is dropped from outside lands on the platform, on the side where they were.
        for at in [
            Vec3::new(0.0, 14.0, 62.0),
            Vec3::new(-81.0, 30.0, 129.0),
            Vec3::new(50.0, -9.0, 0.0),
        ] {
            let to = Lab::above_floor(&world, at);
            assert!(
                world.solids[0].slab().unwrap().spans(to) && to.y >= 0.0,
                "{to}"
            );
            assert!(
                to.dot(at.with_y(0.0)) > 0.0 && to.with_y(0.0).length() > 10.0,
                "{to}"
            );
        }
    }

    #[test]
    fn a_crate_and_a_doll_lie_in_a_slot() {
        let (mut world, mut lab) = world();
        let turn = Quat::from_rotation_x(0.5);
        world.add_crate(Vec3::new(-1.0, 5.0, 0.0), turn, Vec3::ONE, Vec3::ZERO);
        world.add_doll(Vec3::new(1.0, 4.0, 0.0), Quat::IDENTITY, DOLL, Vec3::ZERO);
        run(&mut world, &mut lab, Vec2::ZERO, 8.0);
        // The bottom of the slot is at 2 m, and a crate reaches 0.5 m below its middle.
        let height = world.bodies[1].position.y;
        assert!((height - 2.5).abs() < 0.02, "crate at {height}");
        for limb in &world.bodies[2..] {
            let at = limb.position;
            assert!(at.y > 2.0 && at.y < 3.0, "bone at {at}");
        }
    }

    #[test]
    fn a_walker_is_stopped_by_walls_and_walks_through_holes() {
        for (x, stops) in [(-2.6, true), (0.0, false)] {
            let (mut world, mut lab) = world();
            // At the height of the bottom of the slot, on a crate.
            let (at, size) = (Vec3::new(x, 0.95, 5.0), Vec3::new(2.0, 1.9, 3.8));
            world.add_crate(at, Quat::IDENTITY, size, Vec3::ZERO);
            lab.add_walker(&mut world, Vec3::new(x, 2.0, 5.5));
            run(&mut world, &mut lab, Vec2::NEG_Y, 1.2);
            let Stance { at, upright, .. } = lab.stance().unwrap();
            assert!(upright);
            assert_eq!(at.z > 3.0, stops, "at {at}");
        }
    }

    #[test]
    fn an_outstretched_arm_pushes_a_crate_and_does_not_stop_the_walker() {
        let mut world = World::default();
        world.add_crate(
            Vec3::new(0.2, 1.5, -1.0),
            Quat::IDENTITY,
            Vec3::new(0.4, 3.0, 0.4),
            Vec3::ZERO,
        );
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::ZERO);
        let mut top = 0.0_f32;
        for step in 0..60 {
            lab.walk(&mut world, Vec2::ZERO, false, DT);
            // Slowly, from beside the hip to straight ahead.
            let at = Vec3::new(0.24, 1.55, -0.62 * (step as f32 / 30.0).min(1.0));
            let arms = lab.hold(&mut world, Quat::IDENTITY, [Vec3::new(-0.3, 1.0, 0.0), at]);
            // At first it would be in their own shoulder.
            assert!(step < 4 || arms.unwrap()[1].hand.distance(at) < 0.02);
            world.step(DT);
            top = top.max(-world.bodies[0].to_world(Vec3::ZERO).z);
        }
        let at = lab.stance().unwrap().at;
        assert!(at.with_y(0.0).length() < 0.01, "the walker stays: {at}");
        assert!(top < 1.01, "too far away to be reached: {top}");
        // Now they walk up to it with the arm stretched out.
        for _ in 0..75 {
            lab.walk(&mut world, Vec2::NEG_Y * 0.2, false, DT);
            let at = lab.stance().unwrap().at + Vec3::new(0.2, 0.55, -0.6);
            lab.hold(&mut world, Quat::IDENTITY, [at, at]);
            world.step(DT);
        }
        let body = &world.bodies[0];
        assert!((body.rotation * Vec3::Y).z < -0.05 || body.position.z < -1.1);
        assert!(lab.stance().unwrap().at.z < -0.5);
    }

    /// Somebody walks around a tower, close to it, with a lightsaber straight ahead.
    #[test]
    fn cutting_around_the_foot_of_a_tower_does_not_push_it_about() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(14.0, 70.0, 14.0), 0.0);
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::new(-7.5, 0.0, 7.6));
        let mut last: Option<Blade> = None;
        for step in 0..800 {
            // Turns at each corner, and leans against the wall all the time.
            let side = Quat::from_rotation_y((step / 200) as f32 * FRAC_PI_2);
            let at = lab.stance().unwrap().at;
            let along = (side.inverse() * at).x;
            let go = side * Vec3::new(if along < 7.5 { 1.0 } else { 0.0 }, 0.0, -0.6);
            lab.walk(&mut world, Vec2::new(go.x, go.z), false, DT);
            let feet = lab.stance().unwrap().at - Vec3::Y;
            let hands = [Vec3::new(-0.3, 1.0, 0.1), Vec3::new(0.24, 1.55, -0.55)];
            let hands = hands.map(|hand| feet + side * hand);
            let hilt = lab.hold(&mut world, side, hands).unwrap()[1].hand;
            let blade = Blade {
                hilt,
                dir: side * Vec3::NEG_Z,
                length: 2.0,
                thickness: 0.1,
                in_limbs: 0.05,
            };
            if let Some(from) = last.filter(|last| last.moved(&blade) < 3.0) {
                world.slash(&Slash { from, to: blade });
            }
            last = Some(blade);
            world.step(DT);
            let tower = &world.bodies[0];
            let tilt = maths::acos((tower.rotation * Vec3::Y).y.min(1.0)).to_degrees();
            assert!(
                tilt < 0.1 && tower.velocity.length() < 0.1,
                "step {step}: {tilt} degrees, {}, player at {feet}",
                tower.velocity
            );
        }
        assert!(world.bodies[0].piece.mass < 13_690.0, "it is cut");
    }

    /// A cube of jelly, 1.2 m wide.
    fn jelly(world: &mut World) {
        use sdfengine_core::{
            elastic::{Elastic, Elasticity},
            piece::Piece,
        };
        let cube = Piece::with_cell(Vec3::splat(1.2), 0.05);
        let at = Vec3::new(0.0, 0.6, -1.6);
        let cube = Elastic::new(&cube, at, Quat::IDENTITY, Elasticity::default(), Some(0.42));
        world.add_elastic(cube, 0);
    }

    #[test]
    fn the_walker_stands_on_jelly_and_dents_it() {
        let mut world = World::default();
        jelly(&mut world);
        let mut lab = Lab::default();
        run(&mut world, &mut lab, Vec2::ZERO, 1.0);
        let top = |world: &World| world.elastics[0].bounds().1.y;
        let before = top(&world);
        lab.add_walker(&mut world, Vec3::new(0.0, 1.3, -1.6));
        let mut heights = Vec::new();
        for _ in 0..180 {
            lab.walk(&mut world, Vec2::ZERO, false, DT);
            world.step(DT);
            heights.push(lab.stance().unwrap().at.y - MIDDLE);
        }
        let stance = lab.stance().unwrap();
        let sinks = before - heights[179];
        assert!(stance.upright && stance.grounded);
        assert!((0.01..0.3).contains(&sinks), "sinks by {sinks}");
        let late = &heights[120..];
        let sway = late
            .iter()
            .fold(0.0_f32, |far, h| far.max((h - heights[179]).abs()));
        assert!(sway < 0.03, "still moves by {sway}");
    }

    #[test]
    fn the_walker_pushes_jelly_along() {
        let mut world = World::default();
        jelly(&mut world);
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::ZERO);
        run(&mut world, &mut lab, Vec2::NEG_Y * 0.5, 2.0);
        let (at, jelly) = (lab.stance().unwrap().at.z, world.elastics[0].centre().z);
        // It is too heavy to slide away, but it gives way and stops them.
        println!("walker {at}, jelly {jelly}");
        assert!(
            jelly < -1.6 && at > jelly,
            "walker at {at}, jelly at {jelly}"
        );
    }

    /// Somebody who jumps once on something soft. Returns how far below `top` their feet are while they just stand
    /// there, as they push off, and as they land.
    fn jumps_on(world: &mut World, top: Vec3) -> [f32; 3] {
        let mut lab = Lab::default();
        lab.add_walker(world, top);
        run(world, &mut lab, Vec2::ZERO, 3.0);
        let feet = |lab: &Lab| lab.walker.as_ref().unwrap().strides.at.y;
        let stands = top.y - feet(&lab);
        let (mut deepest, mut flew) = ([stands; 2], 0.0_f32);
        for n in 0..240 {
            lab.walk(world, Vec2::ZERO, n == 0, DT);
            world.step(DT);
            let deep = top.y - feet(&lab);
            flew = flew.max(-deep);
            let deepest = &mut deepest[usize::from(flew > 1.0)];
            *deepest = deepest.max(deep);
        }
        assert!(flew > 1.0 && lab.stance().unwrap().upright, "{flew}");
        [stands, deepest[0], deepest[1]]
    }

    #[test]
    fn a_landing_presses_harder_than_standing_there() {
        let mut world = World::default();
        jelly(&mut world);
        (0..60).for_each(|_| world.step(DT));
        let top = world.elastics[0].bounds().1.y;
        let jelly = jumps_on(&mut world, Vec3::new(0.0, top, -1.6));
        let [stands, off, lands] = jelly;
        println!("below the top, in metres: {jelly:.3?}");
        assert!(off > stands + 0.03 && lands > stands + 0.05, "{jelly:?}");
    }

    /// A net of strings every 40 cm, 4 m wide, between places that are `u` and `v` along it.
    fn net(world: &mut World, stickiness: f32, place: impl Fn(f32, f32) -> Vec3) {
        use sdfengine_core::strings::{Plan, Silk};
        let mut ends = Vec::new();
        for n in 0..=10 {
            for m in 0..10 {
                let (row, a, b) = (n as f32 * 0.4, m as f32 * 0.4, m as f32 * 0.4 + 0.4);
                ends.push([place(row, a), place(row, b)]);
                ends.push([place(a, row), place(b, row)]);
            }
        }
        let silk = Silk {
            stickiness,
            ..Silk::default()
        };
        world.add_strings(&Plan::new(&ends, silk), 0);
        // The blocks at the corners hold the points there, and one more each.
        assert_eq!(world.strings[0].count_held(), 8);
    }

    fn block(world: &mut World, middle: Vec3) {
        world.place(
            sdfengine_core::piece::Piece::cuboid(Vec3::splat(0.5)),
            middle,
            Quat::IDENTITY,
            true,
        );
        world.bodies.last_mut().unwrap().anchored = true;
    }

    #[test]
    fn a_web_holds_back_who_walks_into_it_and_springs_back() {
        let mut world = World::default();
        for (x, y) in [(-2.25, 0.25), (2.25, 0.25), (-2.25, 4.25), (2.25, 4.25)] {
            block(&mut world, Vec3::new(x, y, -2.0));
        }
        net(&mut world, 0.0, |u, v| Vec3::new(u - 2.0, v + 0.1, -2.0));
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::ZERO);
        run(&mut world, &mut lab, Vec2::NEG_Y, 3.0);
        let (at, web) = (lab.stance().unwrap().at.z, world.strings[0].bounds().0.z);
        println!("walker {at}, web {web}");
        assert!(web < -2.2 && at > -4.5, "walker at {at}, web at {web}");
        run(&mut world, &mut lab, Vec2::Y, 2.0);
        run(&mut world, &mut lab, Vec2::ZERO, 3.0);
        let web = world.strings[0].bounds().0.z;
        assert!(web > -2.1, "web at {web}");
    }

    #[test]
    fn a_web_that_lies_flat_carries_who_lands_on_it() {
        let mut world = World::default();
        for (x, z) in [(-2.25, -2.0), (2.25, -2.0), (-2.25, 2.0), (2.25, 2.0)] {
            block(&mut world, Vec3::new(x, 3.0, z));
        }
        net(&mut world, 0.0, |u, v| Vec3::new(u - 2.0, 3.0, v - 2.0));
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::new(0.1, 3.3, 0.1));
        for _ in 0..8 {
            run(&mut world, &mut lab, Vec2::ZERO, 0.5);
            println!("{:?}", lab.stance().unwrap().at);
        }
        let stance = lab.stance().unwrap();
        assert!(stance.upright && stance.at.y > 2.0, "{}", stance.at);
    }

    /// How long it takes somebody to get 2 m away from a web that they ran into, in seconds, and whether they fell over.
    fn gets_away(stickiness: f32, tears_loose: f32) -> (f32, bool) {
        let mut world = World::default();
        for (x, y) in [(-2.25, 0.25), (2.25, 0.25), (-2.25, 4.25), (2.25, 4.25)] {
            block(&mut world, Vec3::new(x, y, -2.0));
        }
        net(&mut world, stickiness, |u, v| {
            Vec3::new(u - 2.0, v + 0.1, -2.0)
        });
        let mut lab = Lab::default();
        lab.abilities.tears_loose = tears_loose;
        lab.add_walker(&mut world, Vec3::ZERO);
        run(&mut world, &mut lab, Vec2::NEG_Y, 1.5);
        let (mut time, mut fell) = (0.0, false);
        while time < 20.0
            && (lab.stance().unwrap().at.z < 0.0
                || PUSHERS
                    .iter()
                    .any(|id| world.pull_of_strings(*id) != Default::default()))
        {
            lab.walk(&mut world, Vec2::Y, false, DT);
            world.step(DT);
            time += DT;
            let stance = lab.stance().unwrap();
            fell |= !stance.upright;
        }
        println!("{stickiness}, {tears_loose} N: {time} s, fell {fell}");
        (time, fell)
    }

    #[test]
    fn a_sticky_web_holds_on_to_who_runs_into_it_until_they_tear_loose() {
        // Only as the glue itself gives way.
        let (dry, _) = gets_away(0.0, f32::INFINITY);
        let (sticky, _) = gets_away(10_000.0, f32::INFINITY);
        let (glue, _) = gets_away(100_000.0, f32::INFINITY);
        assert!(dry < 1.0 && sticky > dry + 0.3 && sticky < 10.0);
        assert!(glue >= 20.0);
        // With their feet on the ground they tear loose even from that.
        let (torn, fell) = gets_away(100_000.0, TEARS_LOOSE);
        assert!(torn < 3.0 && !fell, "{torn}");
    }

    #[test]
    fn who_jumps_into_a_sticky_web_hangs_in_it_and_cant_just_jump_out() {
        // However often they try, unless they are allowed to jump as high as ever.
        for (share, every) in [(STUCK_JUMP, 30), (STUCK_JUMP, 8), (1.0, 30)] {
            let (mut world, mut lab) = caught(10_000.0);
            lab.abilities.stuck_jump = share;
            let before = lab.stance().unwrap().at;
            run(&mut world, &mut lab, Vec2::ZERO, 2.0);
            let at = lab.stance().unwrap().at;
            assert!(at.y > 2.5 && at.distance(before) < 0.1, "{before} {at}");
            let out = (0..600).find(|n| {
                lab.walk(&mut world, Vec2::Y, n % every == 0, DT);
                world.step(DT);
                let stance = lab.stance().unwrap();
                stance.at.z > 0.0 || stance.grounded
            });
            let at = lab.stance().unwrap().at;
            println!("{share} of a jump, every {every} steps: out after {out:?} steps, at {at}");
            assert_eq!(out.is_some(), share == 1.0, "{share} {every}: {at}");
        }
    }

    /// Scene 19 as it was made, without the spider.
    fn hoop() -> World {
        let file = include_bytes!("../../sdfengine-core/tests/data/hoop-web.glb");
        let mut level = Level::from_glb_with(file, 1.0, crate::CREATURES).unwrap();
        let mut world = World::from_level(&mut level);
        crate::spider::Spiders::awaken(&mut world, &level.rig_parts);
        let hers = std::mem::take(&mut world.members);
        world.bodies.retain(|b| !hers.contains_key(&b.id));
        world
    }

    #[test]
    fn a_web_with_wide_gaps_catches_who_jumps_into_it() {
        // Its rings are a metre apart, so only one or two touch them.
        for x in [-3.0, 0.3, 6.0] {
            let (mut world, mut lab) = (hoop(), Lab::default());
            lab.add_walker(&mut world, Vec3::new(x, 6.0, 1.5));
            run(&mut world, &mut lab, Vec2::NEG_Y, 0.5);
            run(&mut world, &mut lab, Vec2::ZERO, 2.0);
            let before = lab.stance().unwrap().at;
            run(&mut world, &mut lab, Vec2::ZERO, 1.0);
            let at = lab.stance().unwrap().at;
            assert!(before.distance(at) < 0.3, "still, {before} {at}");
            assert!(at.y > 4.5 && at.z.abs() < 1.0, "in the web, {at}");
            // Out again by swinging in its rhythm.
            let (mut was, mut go) = (at.z, Vec2::NEG_Y);
            let out = (0..900).find(|_| {
                lab.walk(&mut world, go, false, DT);
                world.step(DT);
                let at = lab.stance().unwrap().at;
                go = if at.z <= was { Vec2::NEG_Y } else { Vec2::Y };
                was = at.z;
                at.y < 2.0 || at.z.abs() > 4.0
            });
            println!("{x}: hung at {at:.1}, out after {out:?} steps");
            assert!(out.is_some_and(|steps| steps > 60), "{out:?}");
        }
    }

    #[test]
    fn who_walks_and_jumps_into_the_hoop_gets_stuck_until_they_back_away() {
        for x in [-3.0, 0.3, 6.0] {
            let (mut world, mut lab) = (hoop(), Lab::default());
            lab.add_walker(&mut world, Vec3::new(x, 0.05, 6.0));
            let mut jumps = [None; 2];
            for n in 0..240 {
                let z = lab.stance().unwrap().at.z;
                // Once in front of the hoop, and again in the air.
                let now = match jumps {
                    [None, _] => z < 2.6,
                    [Some(first), None] => n - first > 27,
                    _ => false,
                };
                if let Some(jump) = jumps.iter_mut().find(|j| j.is_none()).filter(|_| now) {
                    *jump = Some(n);
                }
                lab.walk(&mut world, Vec2::NEG_Y, now, DT);
                world.step(DT);
            }
            let at = lab.stance().unwrap().at;
            assert!(at.z.abs() < 1.5 && at.y > 1.0, "{at}");
            // They stand on the hoop, or on a thread.
            let out = (0..180).find(|_| {
                lab.walk(&mut world, Vec2::Y, false, DT);
                world.step(DT);
                lab.stance().unwrap().at.z > 2.5
            });
            println!("{x}: stuck at {at:.1}, out after {out:?} steps");
            assert!(out.is_some(), "{}", lab.stance().unwrap().at);
        }
    }

    /// Somebody who was caught by a web in the air and hangs in it, still.
    fn caught(stickiness: f32) -> (World, Lab) {
        let mut world = World::default();
        for (x, y) in [(-2.25, 2.25), (2.25, 2.25), (-2.25, 6.25), (2.25, 6.25)] {
            block(&mut world, Vec3::new(x, y, -2.0));
        }
        net(&mut world, stickiness, |u, v| {
            Vec3::new(u - 2.0, v + 2.1, -2.0)
        });
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::new(0.0, 3.5, -1.2));
        run(&mut world, &mut lab, Vec2::NEG_Y, 0.3);
        run(&mut world, &mut lab, Vec2::ZERO, 3.0);
        (world, lab)
    }

    /// Hangs in a web like that for up to 20 s and does what `keys` says, from the time and how fast they move forward: -z.
    /// Returns when they are out, and how far they swung in each second, in metres.
    fn swings(stickiness: f32, keys: impl Fn(f32, f32) -> f32) -> (Option<f32>, Vec<f32>) {
        let (mut world, mut lab) = caught(stickiness);
        let (mut was, mut far) = (lab.stance().unwrap().at, Vec::new());
        let mut ends = [was.z; 2];
        let mut forward = 0.0;
        for n in 0..1200 {
            let time = n as f32 * DT;
            lab.walk(&mut world, Vec2::NEG_Y * keys(time, forward), false, DT);
            world.step(DT);
            let stance = lab.stance().unwrap();
            forward = (was.z - stance.at.z) / DT;
            was = stance.at;
            ends = [ends[0].min(was.z), ends[1].max(was.z)];
            if n % 60 == 59 {
                far.push(ends[1] - ends[0]);
                ends = [was.z; 2];
            }
            if stance.grounded || stance.at.y < 1.5 {
                return (Some(time), far);
            }
        }
        (None, far)
    }

    #[test]
    fn who_hangs_in_a_web_gets_out_by_swinging_in_its_rhythm() {
        // Forward as long as they swing forward, and back as they swing back.
        let (out, far) = swings(
            10_000.0,
            |_, forward| if forward >= 0.0 { 1.0 } else { -1.0 },
        );
        println!("in its rhythm: out after {out:?} s, {far:.2?}");
        assert!(out.is_some_and(|time| (2.0..15.0).contains(&time)));
        assert!(far[1] > 1.2 * far[0], "it builds up");
        // Much too quickly, and only once.
        for (what, keys) in [
            (
                "wild",
                (|time, _| if time % 0.5 < 0.25 { 1.0 } else { -1.0 }) as fn(f32, f32) -> f32,
            ),
            ("once", |_, _| 1.0),
        ] {
            let (out, far) = swings(10_000.0, keys);
            println!("{what}: out after {out:?} s, {far:.2?}");
            assert!(
                out.is_none() && far[10..].iter().all(|far| *far < 0.3),
                "{what}"
            );
        }
    }

    #[test]
    fn who_hangs_folds_to_a_v_and_arches_back() {
        for (key, way) in [(1.0, 1.0), (-1.0, -1.0)] {
            let (mut world, mut lab) = caught(10_000.0);
            run(&mut world, &mut lab, Vec2::NEG_Y * key, 0.3);
            let stance = lab.stance().unwrap();
            assert!((stance.bend - way).abs() < 1e-3, "{}", stance.bend);
            // They look along -z here. The head and the feet of a fold are ahead of the hips, and of an arch behind them.
            let [(_, hips), _, (_, head)] = figure::torso(&stance, Quat::IDENTITY);
            for (name, at) in [
                ("head", head.0),
                ("right", stance.legs[0].ankle),
                ("left", stance.legs[1].ankle),
            ] {
                let ahead = (hips.0.z - at.z) * way;
                assert!(ahead > 0.1, "{name} at {key}: {ahead}");
            }
        }
    }

    /// How far somebody who walks against a box of this size gets it in three seconds.
    fn pushed(size: Vec3) -> f32 {
        let mut world = World::default();
        world.add_crate(
            Vec3::new(0.0, size.y * 0.5, -1.2),
            Quat::IDENTITY,
            size,
            Vec3::ZERO,
        );
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::ZERO);
        for _ in 0..180 {
            lab.walk(&mut world, Vec2::NEG_Y, false, DT);
            let at = lab.stance().unwrap().at;
            let hands = [-0.2, 0.2].map(|x| at + Vec3::new(x, 0.3, -0.6));
            lab.hold(&mut world, Quat::IDENTITY, hands);
            world.step(DT);
        }
        -1.2 - world.bodies[0].position.z
    }

    #[test]
    fn the_walker_pushes_with_2000_newtons() {
        // Wood weighs 480 kg per cubic metre, and rubs with 0.6 of its weight: it takes 2800 N to push a cube
        // of 1 m, and 1450 N for one of 0.8 m.
        let (heavy, light) = (pushed(Vec3::ONE), pushed(Vec3::splat(0.8)));
        assert!(heavy.abs() < 0.1, "a big crate moved by {heavy}");
        assert!(light > 1.0, "a small one only by {light}");
    }

    #[test]
    fn a_forearm_pushes_what_it_leans_on() {
        let mut world = World::default();
        // A post of 150 kg, beside the middle of the forearm and out of the way of the body.
        let size = Vec3::new(0.6, 3.5, 0.15);
        world.add_crate(
            Vec3::new(0.68, 1.75, -0.47),
            Quat::IDENTITY,
            size,
            Vec3::ZERO,
        );
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::ZERO);
        for _ in 0..60 {
            lab.walk(&mut world, Vec2::X * 0.03, false, DT);
            let at = lab.stance().unwrap().at;
            let hands = [Vec3::new(-0.3, 0.0, 0.0), Vec3::new(0.24, 0.55, -0.62)];
            lab.hold(&mut world, Quat::IDENTITY, hands.map(|hand| at + hand));
            world.step(DT);
        }
        let post = &world.bodies[0];
        let top = post.to_world(Vec3::Y * 1.7).x;
        assert!(top > 0.72, "its top got to {top}");
    }

    #[test]
    fn running_is_much_faster_than_walking() {
        let far = |go: Vec2| {
            let mut world = World::default();
            let mut lab = Lab::default();
            lab.add_walker(&mut world, Vec3::ZERO);
            // They take a moment to get that fast.
            run(&mut world, &mut lab, go, 1.0);
            let from = lab.stance().unwrap().at.x;
            run(&mut world, &mut lab, go, 2.0);
            lab.stance().unwrap().at.x - from
        };
        let (walked, ran) = (far(Vec2::X), far(Vec2::X * RUNNING));
        // Both are slower than what is wanted, as their feet take time.
        let pace = |speed: f32| Style::default().pace(speed) * 2.0;
        assert!((walked - pace(WALK_SPEED)).abs() < 1.0, "{walked}");
        assert!((ran - pace(WALK_SPEED * RUNNING)).abs() < 1.5, "{ran}");
        assert!(ran > 1.5 * walked, "{walked}, {ran}");
    }

    #[test]
    fn a_falling_piece_knocks_the_walker_over() {
        let mut world = World::default();
        let mut lab = Lab::default();
        lab.add_walker(&mut world, Vec3::ZERO);
        let piece = sdfengine_core::piece::Piece::cuboid(Vec3::new(3.0, 1.0, 3.0));
        world.place(piece, Vec3::new(1.0, 9.0, 0.0), Quat::IDENTITY, false);
        run(&mut world, &mut lab, Vec2::ZERO, 2.5);
        let upright = lab.stance().unwrap().upright;
        assert!(!upright);
        run(&mut world, &mut lab, Vec2::X, 5.0);
        let upright = lab.stance().unwrap().upright;
        assert!(upright);
    }

    #[test]
    fn crates_stay_stacked_on_a_floor_from_a_level() {
        let level = include_bytes!("../../sdfengine-core/tests/data/skyscraper.glb");
        let mut world = World::from_level(&mut Level::from_glb(level).unwrap());
        stack_crates(&mut world, Vec3::new(0.0, 0.0, 40.0), 5);
        run(&mut world, &mut Lab::default(), Vec2::ZERO, 5.0);
        let crates = world.bodies.iter().filter(|b| b.is_prop());
        let top = crates.map(|b| b.position.y);
        let top = top.fold(0.0, f32::max);
        assert!((top - 4.5).abs() < 0.05, "top crate at {top}");
    }
}
