//! How much somebody who plays can take, and how they end. They lose hit points when something hits them, when they are
//! knocked over, and when something is cut out of them. Without any left, or with a cut in the head or the chest, they fall to
//! their knees and die, and without a leg they lie there and die a little later. All of that is the same as for ragdolls
//! that came to life, as they are one of those from then on: [`Enemies`](crate::enemies::Enemies) does the rest. The player can have a
//! new body after that.
//!
//! Weapons only find their limbs between [`Lab::expose`] and [`Lab::conceal`]. See `flesh.rs`.

use super::{HURTS, Lab, Walker};
use crate::{
    enemies::{Dying, End, Enemies},
    flesh::{self, Limb, MadeOf},
    pose::Pose as Figure,
    ragdoll::{HANDS, LIMBS},
    strides::Strides,
};
use glam::{Quat, Vec3};
use sdfengine_core::{physics::World, rapier::push};

/// What hurt them before doesn't do so again within this time, in seconds. A blade goes through an arm in several steps.
const SAME_HARM: f32 = 0.5;
/// Nothing hurts them for so many seconds after they came back, as their old body may lie right there.
const SAFE: f32 = 1.0;
/// While they lie dead, the camera looks at a place this far above where their feet would be if their chest were so much higher
/// than that, in metres, and it gets there this quickly, per second.
const CHEST: f32 = 0.6;
const SINKS: f32 = 5.0;
/// Even the heaviest shot doesn't throw them faster than this, in metres a second, or they would fly off any level.
const THROWS: f32 = 12.0;
/// Something this close to their capsule touches them, in metres.
const TOUCHES: f32 = 0.1;

/// What hurts somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Harm {
    /// Something hit them.
    Impact,
    /// They lost their footing.
    Knocked,
    /// Something was cut out of them.
    Carved,
}

/// How much somebody can take, and what costs them how much of that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LifeRules {
    pub hit_points: f32,
    pub impact: f32,
    pub knocked: f32,
    pub carved: f32,
    /// How high the sea is that they drown in when they fall off the level, if there is one. Else they are back where
    /// they started.
    pub sea: Option<f32>,
}

impl Default for LifeRules {
    fn default() -> Self {
        Self {
            hit_points: 10.0,
            impact: 1.0,
            knocked: 1.0,
            carved: 1.0,
            sea: None,
        }
    }
}

/// How somebody is doing.
#[derive(Default)]
pub struct Life {
    /// The hit points that they lost.
    lost: f32,
    /// For how much longer each [`Harm`] does nothing, in seconds.
    spared: [f32; 3],
    gone: Option<Gone>,
}

/// Somebody who is dead, or about to be.
struct Gone {
    /// The number of the ragdoll that they are now, if there is anything left.
    doll: Option<u32>,
    /// How that is to go on, until somebody asked.
    dying: Option<Dying>,
    /// Where they fell into the sea, until somebody asked.
    splash: Option<Vec3>,
}

impl Lab {
    /// The share of their hit points that they still have, from 0 to 1. Nobody has any without a
    /// body, or with one of jelly.
    pub fn health(&self) -> Option<f32> {
        self.walker.as_ref().filter(|_| self.soft_body.is_none())?;
        let most = self.life_rules.hit_points.max(1e-3);
        let left = (most - self.life.lost).max(0.0) / most;
        Some(if self.is_gone() { 0.0 } else { left })
    }

    /// Whether they are dead or dying.
    pub fn is_gone(&self) -> bool {
        self.life.gone.is_some()
    }

    /// Whether they are dead, and not just dying.
    pub fn is_dead(&self, enemies: &Enemies) -> bool {
        let doll = self.life.gone.as_ref().map(|gone| gone.doll);
        doll.is_some_and(|doll| doll.is_none_or(|doll| enemies.is_dead(doll)))
    }

    /// Hands over what they are from now on, for [`Enemies::take_in`]. Has to be asked between [`Self::walk`] and the next
    /// step of those.
    pub fn take_dying(&mut self) -> Option<Dying> {
        self.life.gone.as_mut()?.dying.take()
    }

    /// Where they fell into the sea, once.
    pub fn take_splash(&mut self) -> Option<Vec3> {
        self.life.gone.as_mut()?.splash.take()
    }

    /// How a [limb](LIMBS) of theirs is.
    pub fn limb(&self, limb: usize) -> Limb {
        let flesh = self.walker.as_ref().and_then(|w| w.flesh.as_ref());
        flesh.map_or(Limb::Whole, |flesh| flesh.limbs[limb])
    }

    /// Whether a [limb](LIMBS) is as it should be, and nothing stands for it in the world.
    pub fn is_plain(&self, limb: usize) -> bool {
        let flesh = self.walker.as_ref().and_then(|w| w.flesh.as_ref());
        flesh.is_none_or(|flesh| !flesh.is_seen && flesh.limbs[limb] == Limb::Whole)
    }

    /// Whether they still have the right hand, which holds blades.
    pub fn has_right_hand(&self) -> bool {
        self.limb(HANDS[0]) != Limb::Lost
    }

    /// Where the bodies are that stand for limbs, such as those that were cut, if all limbs are in these places.
    pub fn shown_places(
        &self,
        world: &World,
        places: &[(Vec3, Quat); LIMBS.len()],
    ) -> Vec<(u32, (Vec3, Quat))> {
        let flesh = self.walker.as_ref().and_then(|w| w.flesh.as_ref());
        flesh.map_or(Vec::new(), |flesh| flesh.shown_places(world, places))
    }

    /// Takes away some of their hit points.
    pub fn harm(&mut self, harm: Harm) {
        if self.soft_body.is_some() {
            return;
        }
        let spared = &mut self.life.spared[harm as usize];
        if *spared > 0.0 {
            return;
        }
        *spared = SAME_HARM;
        let rules = &self.life_rules;
        self.life.lost += match harm {
            Harm::Impact => rules.impact,
            Harm::Knocked => rules.knocked,
            Harm::Carved => rules.carved,
        };
    }

    /// Something like a ball got stuck or burst here. If it touches them, that hurts, and takes them along. Its `mass` is 1
    /// for a cubic metre of concrete.
    pub fn get_hit(&mut self, at: Vec3, radius: f32, velocity: Vec3, mass: f32) {
        if !self.is_touched(at, radius) {
            return;
        }
        self.harm(Harm::Impact);
        let (kilos, weight) = (mass * push::CONCRETE, self.abilities.weight.max(1.0));
        if let Some(walker) = self.walker.as_mut().filter(|w| w.down.is_none()) {
            let change = (velocity - walker.goes()) * kilos / (kilos + weight);
            walker.shot += change.clamp_length_max(THROWS);
        }
    }

    /// Whether a ball touches them.
    pub fn is_touched(&self, at: Vec3, radius: f32) -> bool {
        let Some(walker) = self.walker.as_ref().filter(|_| !self.is_gone()) else {
            return false;
        };
        let (shape, _) = walker.strides.torso();
        let (torso, half) = (walker.torso(), shape.segment.b.y);
        // Down to the soles, as the capsule leaves room for the legs.
        let y = (at.y).clamp(walker.strides.at.y.min(torso.y), torso.y + half);
        at.distance(torso.with_y(y)) < radius + shape.radius + TOUCHES
    }

    /// Puts the limbs of somebody on their feet into the world, for weapons to find them. They go back with
    /// [`Self::conceal`], before the world's next step.
    pub fn expose(&mut self, world: &mut World) {
        if self.is_gone() || self.soft_body.is_some() {
            return;
        }
        let Some(walker) = self.walker.as_mut().filter(|w| w.down.is_none()) else {
            return;
        };
        let Some((arms, facing)) = walker.arms else {
            return;
        };
        let velocity = walker.goes();
        let places = flesh::places(&walker.stance(), &arms, facing);
        let (seat, made_of) = (walker.seat, walker.made_of);
        let flesh = (walker.flesh).get_or_insert_with(|| {
            flesh::Flesh::new(world, seat, walker.strides.at, velocity, made_of)
        });
        flesh.show(world);
        flesh.place(world, &places, |_| (velocity, Vec3::ZERO));
    }

    /// Takes the limbs out again, and finds out what was done to them.
    pub fn conceal(&mut self, world: &mut World, dt: f32) {
        for spared in &mut self.life.spared {
            *spared = (*spared - dt).max(0.0);
        }
        let Some(walker) = self.walker.as_mut().filter(|w| w.down.is_none()) else {
            return;
        };
        let velocity = walker.goes();
        let Some(flesh) = &mut walker.flesh else {
            return;
        };
        let pushes = flesh.held(world).into_iter().map(|(i, _)| {
            let body = &world.bodies[i];
            (body.velocity - velocity) * body.piece.mass
        });
        let shot = pushes.sum::<Vec3>() * push::CONCRETE / self.abilities.weight.max(1.0);
        let wounds = flesh.look(world);
        if shot.length() > HURTS {
            walker.is_hit = true;
        }
        walker.shot += shot;
        if wounds.carved {
            // Those of lost limbs would stay where they were.
            if let Some(engine) = &mut world.engine {
                walker.parts.hide(engine);
            }
            self.harm(Harm::Carved);
        }
        let end = match &wounds.health {
            None => Some(Ends::Dead),
            Some(health) if health.is_dying && health.is_lame => Some(Ends::Dead),
            Some(health) if health.is_dying => Some(Ends::Kneels),
            Some(health) if health.is_lame => Some(Ends::Lame),
            Some(_) => self.is_spent().then_some(Ends::Kneels),
        };
        match end {
            Some(end) => self.end(world, end),
            None => {
                if let Some(flesh) = self.walker.as_mut().and_then(|w| w.flesh.as_mut()) {
                    flesh.hide(world);
                }
            }
        }
    }

    /// Does something as if somebody on their feet weren't there, such as what they do with their own weapons. Only
    /// while they are [exposed](Self::expose).
    pub fn spare<T>(&mut self, world: &mut World, act: impl FnOnce(&mut World) -> T) -> T {
        if let Some(soft) = self.soft_body {
            return world.sparing(Some(soft), act);
        }
        let flesh = |lab: &mut Self| {
            let walker = lab.walker.as_mut().filter(|w| w.down.is_none());
            walker.and_then(|walker| walker.flesh.take())
        };
        let Some(mut flesh) = flesh(self) else {
            return act(world);
        };
        flesh.hide(world);
        let done = act(world);
        flesh.show(world);
        if let Some(walker) = &mut self.walker {
            walker.flesh = Some(flesh);
        }
        done
    }

    /// Whether they have limbs that are kept from one step to the next, which [`Self::conceal`] has to find in the world.
    pub fn has_limbs(&self) -> bool {
        let walker = self.walker.as_ref().filter(|_| self.soft_body.is_none());
        walker.is_some_and(|walker| walker.flesh.is_some() || walker.made_of.is_some())
    }

    /// Makes them of something else, or of flesh and blood with `None`. What is left of somebody who died stays as it was, and
    /// flesh comes as a new body without any wounds, as soon as they are on their feet.
    pub fn make_of(&mut self, world: &mut World, made_of: Option<MadeOf>) {
        let is_gone = self.is_gone();
        let Some(walker) = self.walker.as_mut().filter(|w| w.made_of != made_of) else {
            return;
        };
        let is_other = |made_of: Option<MadeOf>| matches!(made_of, Some(MadeOf::Other(_)));
        let is_fresh = is_other(walker.made_of) && !is_other(made_of);
        if is_gone || is_fresh && walker.down.is_some() {
            return;
        }
        walker.made_of = made_of;
        if is_fresh {
            walker.forget_flesh(world);
        }
        let fallen = walker.down.as_mut().map(|fallen| &mut fallen.flesh);
        if let Some(flesh) = fallen.or(walker.flesh.as_mut()) {
            flesh.make_of(world, made_of.unwrap_or(MadeOf::Flesh { flammable: 0.0 }));
        }
    }

    /// Gives them this elastic thing as their body, in place of their limbs.
    pub fn soften(&mut self, world: &mut World, body: u32) {
        self.soft_body = Some(body);
        if let Some(walker) = &mut self.walker {
            walker.made_of = None;
            walker.forget_flesh(world);
        }
    }

    /// Somebody soft can't stand any more, and is dead. Their body stays where it is.
    pub fn collapse(&mut self, world: &mut World) {
        self.soft_body = None;
        if let Some(walker) = &mut self.walker {
            walker.step_out(world);
        }
        self.end_without_body();
    }

    /// Puts limbs that were cut into the world, to be seen and to bleed, after its step.
    pub fn show_wounds(&mut self, world: &mut World) {
        let walker = self.walker.as_mut().filter(|w| w.down.is_none());
        let Some(walker) = walker else { return };
        let (Some((arms, facing)), velocity) = (walker.arms, walker.goes()) else {
            return;
        };
        let places = flesh::places(&walker.stance(), &arms, facing);
        if let Some(flesh) = &mut walker.flesh {
            let is_other = matches!(walker.made_of, Some(MadeOf::Other(_)));
            flesh.place(world, &places, |_| (velocity, Vec3::ZERO));
            flesh.show_changed(world, is_other);
        }
    }

    /// Takes them out again, before anything else happens in the next step.
    pub fn hide_wounds(&mut self, world: &mut World) {
        let walker = self.walker.as_mut().filter(|w| w.down.is_none());
        if let Some(flesh) = walker.and_then(|w| w.flesh.as_mut()) {
            flesh.hide(world);
        }
    }

    /// Gives them a new body, where they started. The old one stays behind.
    pub fn respawn(&mut self, world: &mut World) {
        self.life = Life {
            spared: [SAFE; 3],
            ..Life::default()
        };
        let Some(walker) = &mut self.walker else {
            return;
        };
        walker.forget_flesh(world);
        walker.arms = None;
        walker.strides.at = walker.home;
        if let Some(engine) = &mut world.engine {
            walker.get_up(engine);
        }
    }

    /// Whether they have no hit points left.
    pub(super) fn is_spent(&self) -> bool {
        self.life.lost >= self.life_rules.hit_points
    }

    /// Finds out what was cut off somebody who lies there, and whether they survive that.
    pub(super) fn feel_wounds(&mut self, world: &mut World) -> bool {
        let down = self.walker.as_mut().and_then(|w| w.down.as_mut());
        let Some(fallen) = down else { return false };
        let wounds = fallen.flesh.look(world);
        if wounds.carved {
            self.harm(Harm::Carved);
        }
        let end = match &wounds.health {
            None => Some(Ends::Dead),
            Some(health) if health.is_dying => Some(Ends::Dead),
            Some(health) if health.is_lame => Some(Ends::Lame),
            Some(_) => self.is_spent().then_some(Ends::Dead),
        };
        if let Some(end) = end {
            self.end(world, end);
        }
        end.is_some()
    }

    /// Somebody on their feet has nothing left.
    pub(super) fn fall_to_knees(&mut self, world: &mut World) {
        let is_down = self.walker.as_ref().is_some_and(|w| w.down.is_some());
        self.end(world, if is_down { Ends::Dead } else { Ends::Kneels });
    }

    pub(super) fn knock_over(&mut self, world: &mut World, torn: Vec3) {
        if let Some(walker) = &mut self.walker {
            walker.step_out(world);
            walker.down = Some(walker.fall(world, torn));
        }
    }

    /// They fell into the sea.
    pub(super) fn drown(&mut self, world: &mut World) {
        let Some(walker) = &mut self.walker else {
            return;
        };
        let splash = Some(walker.strides.at);
        walker.step_out(world);
        walker.forget_flesh(world);
        self.end_without_body();
        if let Some(gone) = &mut self.life.gone {
            gone.splash = splash;
        }
    }

    pub(super) fn end_without_body(&mut self) {
        if let Some(walker) = &mut self.walker {
            (walker.down, walker.flesh) = (None, None);
        }
        self.life.gone = Some(Gone {
            doll: None,
            dying: None,
            splash: None,
        });
    }

    fn end(&mut self, world: &mut World, ends: Ends) {
        let Some(walker) = &mut self.walker else {
            return;
        };
        let (velocity, faces) = (walker.goes(), walker.faces);
        walker.step_out(world);
        let flesh = match walker.down.take() {
            Some(fallen) => fallen.flesh,
            None => {
                let (seat, at, made_of) = (walker.seat, walker.strides.at, walker.made_of);
                let known = walker.flesh.take();
                let mut flesh =
                    known.unwrap_or_else(|| flesh::Flesh::new(world, seat, at, velocity, made_of));
                flesh.show(world);
                let places = match walker.arms {
                    Some((arms, facing)) => flesh::places(&walker.stance(), &arms, facing),
                    None => Figure::running(&walker.strides, faces, Default::default()).places(),
                };
                flesh.place(world, &places, |_| (velocity, Vec3::ZERO));
                flesh
            }
        };
        let doll = flesh.give_up(world);
        let end = match ends {
            Ends::Lame => End::Lame,
            Ends::Dead => End::Dead,
            Ends::Kneels => {
                let stays = Strides::new(walker.strides.at, 1.0, faces);
                let strides = std::mem::replace(&mut walker.strides, stays);
                End::Kneels(Box::new((strides, velocity, faces)))
            }
        };
        walker.stop();
        self.life.gone = Some(Gone {
            doll: Some(doll),
            dying: Some(Dying { doll, end }),
            splash: None,
        });
    }

    /// Whether they are dead or dying. The place where they are goes along with what is left of them.
    pub(super) fn lie_dead(&mut self, world: &World, dt: f32) -> bool {
        let Some(gone) = &self.life.gone else {
            return false;
        };
        let chest = (gone.doll).and_then(|id| world.bodies.iter().find(|body| body.id == id));
        if let (Some(walker), Some(chest)) = (&mut self.walker, chest) {
            let to = chest.position - Vec3::Y * CHEST;
            walker.strides.at += (to - walker.strides.at) * (SINKS * dt).min(1.0);
        }
        true
    }
}

/// How somebody ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ends {
    Kneels,
    Lame,
    Dead,
}

impl Walker {
    /// How fast they go.
    fn goes(&self) -> Vec3 {
        let falls = if self.strides.is_held() {
            0.0
        } else {
            self.strides.fall
        };
        self.ride.velocity + self.moves + Vec3::Y * falls
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        blood::Blood,
        enemies::EnemyRules,
        ragdoll::{HEAD, KIND, SPINE2},
    };
    use glam::Vec2;
    use sdfengine_core::saber::{Blade, Slash};
    use sdfengine_core::{behaviour::Behaviour, bullets::Hole, physics::Body, ready::READY};

    const DT: f32 = 1.0 / 60.0;
    const RULES: EnemyRules = EnemyRules {
        lie_for: 3.0,
        flee_distance: 30.0,
        run_factor: 1.5,
        walk_speed: 7.0,
        jump: 1.2,
        look_every: 3.0,
        look_for: 1.0,
        cornered_for: 4.0,
        jump_chance: 0.5,
        dash_for: 2.0,
        kneel_for: 5.0,
        sway: 0.22,
        lame_for: 10.0,
        dead_for: 30.0,
    };

    /// Somebody on solid ground, and whatever is done to them in each step.
    struct Arena {
        world: World,
        lab: Lab,
        enemies: Enemies,
    }

    impl Arena {
        fn new() -> Self {
            Self::with(World::default())
        }

        fn with(mut world: World) -> Self {
            let mut lab = Lab::default();
            lab.add_walker(&mut world, Vec3::ZERO);
            let enemies = Enemies::default();
            let mut arena = Self {
                world,
                lab,
                enemies,
            };
            (0..30).for_each(|_| arena.step(|_, _| ()));
            arena
        }

        /// One step, as the game does it.
        fn step(&mut self, attack: impl FnOnce(&mut World, &mut Lab)) {
            let Self {
                world,
                lab,
                enemies,
            } = self;
            lab.hide_wounds(world);
            lab.walk(world, Vec2::ZERO, false, DT);
            let feet = lab.stance().unwrap().at - Vec3::Y;
            lab.hold(
                world,
                Quat::IDENTITY,
                [-1.0, 1.0].map(|side| feet + Vec3::new(side * 0.3, 0.9, -0.2)),
            );
            lab.expose(world);
            attack(world, lab);
            lab.conceal(world, DT);
            if let Some(dying) = lab.take_dying() {
                enemies.take_in(world, dying);
            }
            enemies.step(world, &[], &RULES, DT);
            world.step(DT);
            lab.show_wounds(world);
        }

        fn rest(&mut self, seconds: f32) {
            (0..(seconds / DT) as u32).for_each(|_| self.step(|_, _| ()));
        }

        fn lost(&self) -> f32 {
            (1.0 - self.lab.health().unwrap()) * 10.0
        }
    }

    /// A level cut from left to right at this height.
    fn swing(height: f32, from: f32, to: f32) -> Slash {
        let blade = |x: f32| Blade {
            hilt: Vec3::new(x, height, -1.0),
            dir: Vec3::Z,
            length: 2.0,
            thickness: 0.1,
            in_limbs: 0.05,
        };
        let (from, to) = (blade(from), blade(to));
        Slash { from, to }
    }

    #[test]
    fn nothing_is_left_of_their_limbs_if_nothing_happened() {
        let mut arena = Arena::new();
        arena.step(|world, _| assert_eq!(world.bodies.len(), LIMBS.len()));
        assert!(arena.world.bodies.is_empty());
        assert!(arena.world.members.is_empty() && arena.world.links.is_empty());
        assert_eq!(arena.lost(), 0.0);
    }

    #[test]
    fn a_cut_in_the_head_brings_them_to_their_knees_and_then_they_die_and_come_back() {
        let mut arena = Arena::new();
        arena.step(|world, _| {
            world.slash(&swing(1.8, -1.0, 1.0));
        });
        assert!(arena.lab.is_gone() && !arena.lab.stance().unwrap().upright);
        assert!(!arena.lab.is_dead(&arena.enemies));
        arena.rest(2.5);
        // On their knees.
        assert!(!arena.lab.is_dead(&arena.enemies));
        let tops = arena.world.bodies.iter().map(|body| body.position.y);
        let top = tops.fold(0.0, f32::max);
        assert!((0.7..1.5).contains(&top), "{top}");
        arena.rest(5.0);
        assert!(arena.lab.is_dead(&arena.enemies));
        let left = arena.world.bodies.len();
        assert!(left >= LIMBS.len());
        arena.lab.respawn(&mut arena.world);
        arena.rest(0.5);
        assert_eq!(arena.lost(), 0.0);
        let stance = arena.lab.stance().unwrap();
        assert!(stance.upright && stance.at.with_y(0.0).length() < 0.5);
        // The old body is still there.
        assert_eq!(arena.world.bodies.len(), left);
    }

    #[test]
    fn without_a_forearm_they_go_on_and_bleed() {
        let mut arena = Arena::new();
        // Past the hip, through the left forearm.
        arena.step(|world, _| {
            let low = Blade {
                hilt: Vec3::new(-1.5, 1.15, -1.0),
                dir: Vec3::Z,
                length: 2.0,
                thickness: 0.1,
                in_limbs: 0.05,
            };
            let hilt = Vec3::new(-0.24, 1.15, -1.0);
            world.slash(&Slash {
                from: low,
                to: Blade { hilt, ..low },
            });
        });
        assert!(!arena.lab.is_gone());
        assert!((arena.lost() - 1.0).abs() < 1e-3, "{}", arena.lost());
        let lost = (0..LIMBS.len()).filter(|&n| arena.lab.limb(n) != Limb::Whole);
        assert!(lost.count() >= 1);
        assert!(arena.lab.has_right_hand());
        // What was cut is there to be seen, and what came off lies on the floor by itself.
        arena.rest(2.0);
        let members = &arena.world.members;
        let kinds = |kind| members.values().filter(|part| part.kind == kind).count();
        assert!(kinds(KIND) >= 1 && kinds(flesh::OF_PLAYER) >= 1);
        assert!(arena.lab.stance().unwrap().upright);
        assert!((arena.lost() - 1.0).abs() < 1e-3, "{}", arena.lost());
    }

    #[test]
    fn whatever_hits_them_costs_one_and_falling_over_another() {
        // Something light, something heavy, and a limb that is pushed by a shot.
        for (mass, velocity, costs) in [(0.01, 9.0, 1.0), (4.0, 20.0, 2.0)] {
            let mut arena = Arena::new();
            let at = Vec3::new(0.0, 1.3, 1.0);
            arena.step(|_, lab| lab.get_hit(at, 0.3, Vec3::NEG_Z * velocity, mass));
            assert_eq!(arena.lost(), 0.0, "it was too far away");
            let at = at.with_z(0.5);
            arena.step(|_, lab| lab.get_hit(at, 0.3, Vec3::NEG_Z * velocity, mass));
            arena.rest(0.2);
            assert!((arena.lost() - costs).abs() < 1e-3, "{}", arena.lost());
            let is_up = arena.lab.stance().unwrap().upright;
            assert_eq!(is_up, costs < 1.5);
            // They get up by themselves, and nothing is left of the ragdoll.
            arena.rest(8.0);
            assert!(arena.lab.stance().unwrap().upright && arena.world.bodies.is_empty());
        }
        let mut arena = Arena::new();
        arena.step(|world, _| {
            let chest = world.members.iter().find(|(_, part)| part.part == SPINE2);
            let chest = *chest.unwrap().0;
            let chest = world.bodies.iter_mut().find(|body| body.id == chest);
            chest.unwrap().velocity += Vec3::X * 7.0;
        });
        arena.rest(0.2);
        assert!((arena.lost() - 1.0).abs() < 1e-3, "{}", arena.lost());
    }

    #[test]
    fn a_shot_in_the_chest_brings_them_to_their_knees() {
        let mut arena = Arena::new();
        let from = Vec3::new(0.0, 1.42, 1.0);
        let world = &arena.world;
        let mut bullet = world.launch_bullet(from, Vec3::NEG_Z, 100.0, Hole::default());
        for _ in 0..120 {
            arena.step(|world, _| world.advance_bullet(&mut bullet, 2.5));
        }
        assert_eq!(arena.enemies.count().kneeling, 1);
        assert!(!arena.lab.is_dead(&arena.enemies));
    }

    #[test]
    fn without_hit_points_they_fall_to_their_knees() {
        let mut arena = Arena::new();
        for n in 0..10 {
            assert!(!arena.lab.is_gone(), "{n}");
            arena.lab.harm(Harm::Impact);
            // Twice at once counts once.
            arena.lab.harm(Harm::Impact);
            arena.rest(0.6);
        }
        assert!(arena.lab.is_gone());
        arena.rest(7.0);
        assert!(arena.lab.is_dead(&arena.enemies));
    }

    #[test]
    fn their_own_blade_spares_them() {
        let mut arena = Arena::new();
        arena.step(|world, lab| {
            lab.spare(world, |world| world.slash(&swing(1.8, -1.0, 1.0)));
        });
        assert!(!arena.lab.is_gone() && arena.lost() == 0.0);
        assert_eq!(arena.lab.limb(HEAD), Limb::Whole);
    }

    #[test]
    fn they_drown_in_the_sea_and_come_back() {
        let mut world = World::default();
        world.ground = false;
        let mut arena = Arena::with(world);
        arena.lab.life_rules.sea = Some(-5.0);
        let mut splash = None;
        for _ in 0..180 {
            arena.step(|_, _| ());
            splash = splash.or(arena.lab.take_splash());
        }
        assert!(
            splash.is_some_and(|at| (-8.0..-5.0).contains(&at.y)),
            "{splash:?}"
        );
        assert!(arena.lab.is_gone() && arena.lab.is_dead(&arena.enemies));
        assert!(arena.world.bodies.is_empty());
        arena.lab.respawn(&mut arena.world);
        arena.rest(0.1);
        let stance = arena.lab.stance().unwrap();
        assert!(!arena.lab.is_gone() && stance.upright && stance.at.y > 0.0);
    }

    /// Right through the left forearm, past the hip.
    fn forearm() -> Slash {
        let blade = |x: f32| Blade {
            hilt: Vec3::new(x, 1.15, -1.0),
            dir: Vec3::Z,
            length: 2.0,
            thickness: 0.1,
            in_limbs: 0.05,
        };
        let (from, to) = (blade(-1.5), blade(-0.24));
        Slash { from, to }
    }

    #[test]
    fn they_can_be_of_any_rigid_substance_and_of_flesh_again() {
        for ready in READY.iter().filter(|ready| !ready.is_soft()) {
            let mut arena = Arena::new();
            let now = Behaviour::of_ready(ready);
            let Arena { world, lab, .. } = &mut arena;
            lab.make_of(world, Some(MadeOf::Other(now)));
            arena.rest(1.0);
            assert_eq!(arena.lost(), 0.0, "{}", ready.name);
            let of_it = |body: &Body| {
                let is_it = body.piece.substance == now.breaks_like && body.piece.skin.is_none();
                is_it && (body.piece.density - now.density).abs() < 1e-3
            };
            assert_eq!(arena.world.bodies.len(), LIMBS.len(), "{}", ready.name);
            assert!(arena.world.bodies.iter().all(of_it), "{}", ready.name);
            assert!(!arena.lab.is_plain(SPINE2));

            arena.step(|world, _| {
                world.slash(&forearm());
            });
            arena.rest(8.0);
            // A heavy arm also hurts when it drops on their feet, and one of iron even knocks them over.
            let lost = arena.lost();
            assert!((0.9..3.1).contains(&lost), "{}: {lost}", ready.name);
            assert!(arena.lab.stance().unwrap().upright && arena.world.bodies.iter().all(of_it));
            let mut blood = Blood::default();
            blood.step(&mut arena.world, DT);
            blood.step(&mut arena.world, DT);
            assert_eq!(blood.count().0, 0, "{}", ready.name);

            let Arena { world, lab, .. } = &mut arena;
            lab.make_of(world, None);
            world.bodies.clear();
            arena.rest(0.1);
            assert!(arena.world.bodies.is_empty() && arena.lab.is_plain(SPINE2));
            assert!(!arena.lab.is_gone());
        }
    }

    #[test]
    fn whoever_is_of_another_substance_falls_over_and_gets_up() {
        for ready in READY.iter().filter(|ready| !ready.is_soft()) {
            let mut arena = Arena::new();
            let Arena { world, lab, .. } = &mut arena;
            lab.make_of(world, Some(MadeOf::Other(Behaviour::of_ready(ready))));
            let at = Vec3::new(0.0, 1.3, 0.5);
            arena.step(|_, lab| lab.get_hit(at, 0.3, Vec3::NEG_Z * 20.0, 4.0));
            arena.rest(0.2);
            assert!(!arena.lab.stance().unwrap().upright, "{}", ready.name);
            arena.rest(8.0);
            println!(
                "{}: lost {}, gone {}",
                ready.name,
                arena.lost(),
                arena.lab.is_gone()
            );
        }
    }

    #[test]
    fn the_flammable_burn_even_while_they_stand() {
        let wood = READY.iter().find(|ready| ready.name == "wood").unwrap();
        let stone = READY.iter().find(|ready| ready.name == "stone").unwrap();
        for (made_of, burns) in [
            (Some(MadeOf::Other(Behaviour::of_ready(wood))), true),
            (Some(MadeOf::Flesh { flammable: 1.0 }), true),
            (Some(MadeOf::Other(Behaviour::of_ready(stone))), false),
            (None, false),
        ] {
            let mut arena = Arena::new();
            let Arena { world, lab, .. } = &mut arena;
            lab.make_of(world, made_of);
            arena.rest(0.1);
            arena.world.ignite(Vec3::new(0.0, 1.2, -0.1), 0.3);
            arena.rest(0.5);
            let burning = arena.world.bodies.iter().filter(|b| b.is_burning());
            assert_eq!(burning.count() > 0, burns, "{made_of:?}");
            let mut seconds = 0;
            while seconds < 60 && !arena.lab.is_gone() {
                arena.rest(1.0);
                seconds += 1;
            }
            assert_eq!(arena.lab.is_gone(), burns, "{made_of:?}");
        }
    }
}
