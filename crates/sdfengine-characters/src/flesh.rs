//! The body of a player as things that can be hit, cut and lost: the limbs of a ragdoll. Somebody on their feet is only a
//! capsule to the physics, and the game draws them by itself. So their limbs are put into the world while weapons do
//! their work, and taken out again before anything can bump into them. What was cut stays as it is for as long as they live,
//! and goes along with them into a tumble and out of it.
//!
//! When limbs come off, or somebody dies, they become those of a ragdoll like any other. See `lab/life.rs` for that.

use crate::{
    arms::Arm,
    enemies::{self, Health, Held},
    figure::{self, Place},
    lab::Stance,
    pose::Pose,
    ragdoll::{
        ARMS, FORE_ARMS, HANDS, HEAD, HIPS, KIND, LEGS, LIMBS, Ragdolls, SHOULDERS, SPINE2,
        UP_LEGS, fallen_player,
    },
};
use glam::{Mat3, Quat, Vec3};
use sdfengine_core::{
    behaviour::Behaviour,
    collections::{HashMap, HashSet},
    links::{Link, Member},
    physics::{Body, World},
};
use std::f32::consts::PI;

/// What somebody is made of, if that isn't just flesh and blood.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MadeOf {
    /// It is, but so flammable, where wood has 1.
    Flesh { flammable: f32 },
    /// Something rigid, which doesn't bleed.
    Other(Behaviour),
}

impl MadeOf {
    fn make(&self, body: &mut Body) {
        match self {
            Self::Flesh { flammable } => body.flammable = *flammable,
            Self::Other(now) => body.become_all(now),
        }
    }
}

/// What the limbs of players are as [`Member`]s, as long as they are theirs.
pub(crate) const OF_PLAYER: &str = "player";

const COUNT: usize = LIMBS.len();

/// Whether a limb of somebody is as it should be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Limb {
    #[default]
    Whole,
    /// Something was cut out of it, or off it.
    Cut,
    Lost,
}

pub(crate) struct Flesh {
    /// The number of the whole, as in [`Member::whole`].
    whole: u32,
    /// The ids that the limbs had at first, in the order of [`LIMBS`].
    first: Vec<u32>,
    /// What isn't in the world right now.
    bodies: Vec<Body>,
    members: Vec<(u32, Member)>,
    links: Vec<Link>,
    /// The version of each body when this last looked for wounds.
    known: Vec<(u32, u32)>,
    pub limbs: [Limb; COUNT],
    /// Whether all of them are in the world to be seen, and not only those that were cut.
    pub is_seen: bool,
}

/// What became of them since the last time.
pub(crate) struct Wounds {
    /// Whether anything was cut.
    pub carved: bool,
    /// What they are still able to do. `None` if nothing is left of them.
    pub health: Option<Health>,
}

impl Flesh {
    /// The limbs of the player with this [`seat`](crate::lab::Lab::seat), somewhere in the world.
    pub fn new(
        world: &mut World,
        seat: u32,
        at: Vec3,
        velocity: Vec3,
        made_of: Option<MadeOf>,
    ) -> Self {
        let first = world.add_doll(at, Quat::IDENTITY, fallen_player(seat), velocity);
        let whole = first[SPINE2];
        for (part, &id) in first.iter().enumerate() {
            world.members.insert(
                id,
                Member {
                    kind: OF_PLAYER,
                    whole,
                    part,
                    at: Vec3::ZERO,
                    turn: Quat::IDENTITY,
                    size: 1.0,
                    fades: false,
                    sticks: true,
                    sole: None,
                },
            );
        }
        let mut known: Vec<(u32, u32)> = first.iter().map(|id| (*id, 0)).collect();
        known.sort_unstable();
        let mut flesh = Self {
            whole,
            known,
            first,
            bodies: Vec::new(),
            members: Vec::new(),
            links: Vec::new(),
            limbs: [Limb::Whole; COUNT],
            is_seen: false,
        };
        if let Some(made_of) = made_of {
            flesh.make_of(world, made_of);
        }
        flesh
    }

    /// Turns what there is of them into something else. There is no way back to flesh.
    pub fn make_of(&mut self, world: &mut World, made_of: MadeOf) {
        let ids = self.ids(world);
        let there = (world.bodies.iter_mut()).filter(|body| ids.contains(&body.id));
        for body in there.chain(&mut self.bodies) {
            made_of.make(body);
        }
    }

    /// Whether any of them burns, or did.
    fn is_burnt(&self) -> bool {
        self.bodies.iter().any(|body| body.burn.is_some())
    }

    /// The id that a [limb](LIMBS) had at first.
    pub fn limb(&self, limb: usize) -> Option<u32> {
        self.first.get(limb).copied()
    }

    pub fn is_hurt(&self) -> bool {
        self.limbs.iter().any(|limb| *limb != Limb::Whole)
    }

    /// The ids of theirs that are in the world.
    fn ids(&self, world: &World) -> HashSet<u32> {
        let own = |part: &Member| part.kind == OF_PLAYER && part.whole == self.whole;
        let ids = world.members.iter().filter(|(_, part)| own(part));
        ids.map(|(id, _)| *id).collect()
    }

    /// Takes them out of the world.
    pub fn hide(&mut self, world: &mut World) {
        let ids = self.ids(world);
        if ids.is_empty() {
            return;
        }
        for mut body in (world.bodies).extract_if(.., |body| ids.contains(&body.id)) {
            // Nothing sticks to them from now on.
            body.cluster = body.id;
            self.bodies.push(body);
        }
        for id in &ids {
            (self.members).extend(world.members.shift_remove(id).map(|part| (*id, part)));
        }
        let is_theirs = |ids_of: &[u32; 2]| ids_of.iter().any(|id| ids.contains(id));
        (self.links).extend(world.links.extract_if(.., |link| is_theirs(&link.ids)));
        world.welds.retain(|weld| !is_theirs(&weld.ids));
    }

    /// Puts them back into the world, where they were.
    pub fn show(&mut self, world: &mut World) {
        world.bodies.append(&mut self.bodies);
        world.members.extend(self.members.drain(..));
        world.links.append(&mut self.links);
    }

    /// Puts only those into the world that were cut, for them to be seen and to bleed, or all if `shows_all` or if there is
    /// fire or soot on any. Nothing holds them together then, so they have to be [hidden](Self::hide) before the world makes its
    /// next step. Fire goes on here, as they miss that.
    pub fn show_changed(&mut self, world: &mut World, shows_all: bool) {
        if self.bodies.iter().any(|body| body.flammable > 0.0) {
            self.show(world);
            world.burn_late(&self.ids(world));
            self.hide(world);
        }
        self.is_seen = shows_all || self.is_burnt();
        let is_shown = |body: &&Body| self.is_seen || body.version > 0;
        let cut = self.bodies.iter().filter(is_shown);
        let cut: HashSet<u32> = cut.map(|body| body.id).collect();
        (world.bodies).extend(self.bodies.extract_if(.., |body| cut.contains(&body.id)));
        (world.members).extend(self.members.extract_if(.., |(id, _)| cut.contains(id)));
    }

    /// Moves all of them, where each belongs to the limb that is in one of these places. `motion` is how fast something in
    /// some place goes, and how fast it turns.
    pub fn place(
        &mut self,
        world: &mut World,
        places: &[Place; COUNT],
        motion: impl Fn(Vec3) -> (Vec3, Vec3),
    ) {
        let hidden: HashMap<u32, Member> = self.members.iter().copied().collect();
        let members = &world.members;
        for body in world.bodies.iter_mut().chain(&mut self.bodies) {
            let part = members.get(&body.id).or_else(|| hidden.get(&body.id));
            let Some(part) = part.filter(|p| p.kind == OF_PLAYER && p.whole == self.whole) else {
                continue;
            };
            (body.position, body.rotation) = on_limb(part, places[part.part]);
            (body.velocity, body.spin) = motion(body.position);
            body.asleep = false;
        }
    }

    /// Where those are that are shown, if the limbs are in these places.
    pub fn shown_places(&self, world: &World, places: &[Place; COUNT]) -> Vec<(u32, Place)> {
        if !self.is_hurt() && !self.is_seen {
            return Vec::new();
        }
        let parts = self.ids(world).into_iter();
        let parts = parts.filter_map(|id| Some((id, world.members.get(&id)?)));
        parts
            .map(|(id, part)| (id, on_limb(part, places[part.part])))
            .collect()
    }

    /// All that there is of them in the world, with the biggest part of each limb first.
    pub fn held(&self, world: &World) -> Vec<Held> {
        let more = self.ids(world);
        let more = more.iter().filter(|id| !self.first.contains(id));
        let ids = self.first.iter().chain(more);
        ids.filter_map(|id| {
            let i = world.bodies.iter().position(|body| body.id == *id)?;
            let part = world.members.get(id).filter(|p| p.kind == OF_PLAYER)?;
            Some((i, *part))
        })
        .collect()
    }

    /// Finds out what was done to them since the last time. Whatever came off is no longer theirs, and lies about like what
    /// was cut off any ragdoll. All of them have to be in the world.
    pub fn look(&mut self, world: &mut World) -> Wounds {
        let held = self.held(world);
        let mut now: Vec<(u32, u32)> = (held.iter())
            .map(|(i, _)| (world.bodies[*i].id, world.bodies[*i].version))
            .collect();
        now.sort_unstable();
        if now == self.known {
            let health = belly_of(world, &held).map(|belly| look_over(world, belly));
            return Wounds {
                carved: false,
                health,
            };
        }
        let health = belly_of(world, &held).map(|belly| look_over(world, belly));
        let stays = |i: usize| {
            let held = health.as_ref().map(|health| &health.held);
            held.is_some_and(|held| held.iter().any(|(other, _)| *other == i))
        };
        let mut off: HashSet<u32> = HashSet::default();
        for (i, _) in held.iter().filter(|(i, _)| !stays(*i)) {
            off.insert(world.bodies[*i].id);
        }
        disown(world, &off);
        self.limbs = std::array::from_fn(|limb| {
            let mut bits = held.iter().filter(|(i, p)| p.part == limb && stays(*i));
            match bits.next() {
                None => Limb::Lost,
                Some((i, _)) if world.bodies[*i].version == 0 => Limb::Whole,
                Some(_) => Limb::Cut,
            }
        });
        self.known = now
            .into_iter()
            .filter(|(id, _)| !off.contains(id))
            .collect();
        Wounds {
            carved: true,
            health,
        }
    }

    /// Makes them a ragdoll like any other, which has nothing to do with the player any more. Returns its number.
    pub fn give_up(mut self, world: &mut World) -> u32 {
        self.show(world);
        for part in world.members.values_mut() {
            if part.kind == OF_PLAYER && part.whole == self.whole {
                part.kind = KIND;
            }
        }
        self.whole
    }

    /// Takes them out of the world for good.
    pub fn remove(self, world: &mut World) {
        for id in self.ids(world) {
            world.remove(id);
        }
    }
}

/// Where a bit of a limb is that is in this place, and how it is turned.
fn on_limb(part: &Member, (at, turn): Place) -> Place {
    (at + turn * part.at, turn * part.turn)
}

/// The biggest part of the belly.
fn belly_of(world: &World, held: &[Held]) -> Option<u32> {
    let bellies = held.iter().filter(|(_, part)| part.part == HIPS);
    let bodies = bellies.map(|(i, _)| &world.bodies[*i]);
    let biggest = bodies.max_by(|a, b| a.piece.mass.total_cmp(&b.piece.mass).then(b.id.cmp(&a.id)));
    biggest.map(|body| body.id)
}

fn look_over(world: &World, belly: u32) -> Health {
    let index: HashMap<u32, usize> =
        (world.bodies.iter().enumerate().map(|(i, b)| (b.id, i))).collect();
    enemies::look_over(world, &index, belly)
}

/// Each group of these that hangs together becomes what is left of a ragdoll of its own.
fn disown(world: &mut World, off: &HashSet<u32>) {
    let mut left: Vec<u32> = off.iter().copied().collect();
    while let Some(first) = left.pop() {
        let mut group = vec![first];
        let mut next = 0;
        while let Some(&id) = group.get(next) {
            group.extend(world.linked_to(id).filter(|other| {
                let is_new = left.contains(other);
                left.retain(|id| id != other);
                is_new
            }));
            next += 1;
        }
        for id in group {
            if let Some(part) = world.members.get_mut(&id) {
                (part.kind, part.whole) = (KIND, first);
            }
        }
    }
}

/// A turn whose y axis is this, and whose x axis is as close to `side` as it can be.
fn along(y: Vec3, side: Vec3) -> Quat {
    let x = side.reject_from(y).try_normalize();
    let x = x.unwrap_or_else(|| y.any_orthonormal_vector());
    Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y)))
}

/// Where the limbs of a ragdoll are that holds itself like somebody with this stance and these arms, the left one first.
/// `facing` turns from the player, who looks along -z, to the world. [`figure`] says where the limbs are, but as all of them are
/// round, it doesn't mind how they are turned about themselves, and the joints of a ragdoll do.
pub fn places(stance: &Stance, arms: &[Arm; 2], facing: Quat) -> [Place; COUNT] {
    // A ragdoll faces +z.
    let around = Quat::from_rotation_y(PI);
    let faces = facing * around;
    let mut places = [(Vec3::ZERO, Quat::IDENTITY); COUNT];
    let legs = figure::legs(stance);
    let torso = figure::torso(stance, facing);
    for (limb, place) in legs.into_iter().chain(torso) {
        places[limb] = place;
    }
    for limb in [SPINE2, HEAD] {
        places[limb].1 *= around;
    }
    let left = Quat::from_rotation_y(stance.hips) * Vec3::X;
    for limb in UP_LEGS.into_iter().chain(LEGS) {
        places[limb].1 = along(places[limb].1 * Vec3::Y, left);
    }
    for (n, arm) in arms.iter().enumerate() {
        // Of the limbs, the right one comes first.
        let (limb, side) = (1 - n, if n == 0 { 1.0 } else { -1.0 });
        let held = figure::arm(n, arm, facing);
        for (limb, place) in held {
            places[limb] = place;
        }
        places[SHOULDERS[limb]].1 = faces;
        // The elbow is a hinge, and the front of the arm is where it bends to.
        let upper = (arm.elbow - arm.shoulder).normalize_or(Vec3::NEG_Y);
        let fore = (arm.hand - arm.elbow).normalize_or(upper);
        let front = (fore.reject_from_normalized(upper))
            .try_normalize()
            .or_else(|| {
                (faces * Vec3::Z)
                    .reject_from_normalized(upper)
                    .try_normalize()
            })
            .unwrap_or_else(|| upper.any_orthonormal_vector());
        let hinge = front.cross(upper * side);
        for (limb, way) in [(ARMS[limb], upper), (FORE_ARMS[limb], fore)] {
            let out = way * side;
            let turn = Mat3::from_cols(out, hinge, out.cross(hinge));
            places[limb].1 = Quat::from_mat3(&turn).normalize() * Pose::lies(limb);
        }
        if side > 0.0 {
            // The fingers of this one point the other way from where its y axis does.
            places[HANDS[limb]].1 *= Quat::from_rotation_x(PI);
        }
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lab::Lab, ragdoll::JOINTS};
    use sdfengine_core::{
        physics::World,
        saber::{Blade, Slash},
    };

    const DT: f32 = 1.0 / 60.0;

    fn stands(facing: Quat, hands: [Vec3; 2]) -> [Place; COUNT] {
        let (mut world, mut lab) = (World::default(), Lab::default());
        lab.add_walker(&mut world, Vec3::ZERO);
        let mut arms = None;
        for _ in 0..30 {
            lab.walk(&mut world, glam::Vec2::ZERO, false, DT);
            arms = lab.hold(&mut world, facing, hands.map(|hand| facing * hand));
            world.step(DT);
        }
        places(&lab.stance().unwrap(), &arms.unwrap(), facing)
    }

    #[test]
    fn the_limbs_of_somebody_on_their_feet_fit_together_as_those_of_a_ragdoll() {
        let hang = [-0.3, 0.3].map(|x| Vec3::new(x, 1.0, -0.15));
        let reach = [-0.12, 0.12].map(|x| Vec3::new(x, 1.45, -0.6));
        for facing in [0.0, 1.0, 3.0, 5.0].map(Quat::from_rotation_y) {
            for hands in [hang, reach] {
                let places = stands(facing, hands);
                for joint in &JOINTS {
                    let [a, b] = joint.limbs.map(|limb| {
                        let (at, turn) = places[limb];
                        let turn = turn * Pose::lies(limb).inverse();
                        let joint = Vec3::from_array(joint.at) - LIMBS[limb].at;
                        (at + turn * joint, turn)
                    });
                    let names = joint.limbs.map(|limb| LIMBS[limb].name);
                    let gap = a.0.distance(b.0);
                    assert!(gap < 0.05, "{names:?} are {gap} apart");
                    let bent = a.1.inverse() * b.1;
                    // The short way around.
                    let bent = (bent * bent.w.signum()).to_scaled_axis();
                    // Shoulders and wrists go any way.
                    if [UP_LEGS, FORE_ARMS].concat().contains(&joint.limbs[0])
                        && names[1].ends_with("Leg")
                    {
                        assert!(
                            bent.x > -0.05 && bent.with_x(0.0).length() < 0.1,
                            "{names:?}: {bent}"
                        );
                    }
                    if FORE_ARMS.contains(&joint.limbs[1]) {
                        let inwards = if joint.limbs[1] == FORE_ARMS[0] {
                            bent.y
                        } else {
                            -bent.y
                        };
                        assert!(
                            inwards > -0.01 && bent.with_y(0.0).length() < 0.1,
                            "{names:?}: {bent}"
                        );
                    }
                }
                // The left hand of somebody who faces this way is on their left.
                let left = facing * Vec3::NEG_X;
                assert!((places[HANDS[1]].0 - places[HANDS[0]].0).dot(left) > 0.1);
                assert!((places[HEAD].1 * Vec3::Z).dot(facing * Vec3::NEG_Z) > 0.9);
            }
        }
    }

    #[test]
    fn limbs_come_and_go_and_what_is_cut_off_stays() {
        let mut world = World::default();
        let crate_id = world.add_crate(Vec3::X * 9.0, Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
        let mut flesh = Flesh::new(&mut world, 0, Vec3::ZERO, Vec3::ZERO, None);
        let links = world.links.len();
        flesh.hide(&mut world);
        assert_eq!(
            (world.bodies.len(), world.links.len(), world.members.len()),
            (1, 0, 0)
        );
        flesh.show(&mut world);
        assert_eq!((world.bodies.len(), world.links.len()), (1 + COUNT, links));
        assert!(!flesh.look(&mut world).carved);

        // Down through the left forearm, which is stretched out to the side.
        let blade = |y: f32| Blade {
            hilt: Vec3::new(0.72, y, 0.6),
            dir: Vec3::NEG_Z,
            length: 1.2,
            thickness: 0.1,
            in_limbs: 0.05,
        };
        for n in 0..10 {
            let y = 1.9 - 0.07 * n as f32;
            let (from, to) = (blade(y), blade(y - 0.07));
            world.slash(&Slash { from, to });
        }
        let wounds = flesh.look(&mut world);
        let health = wounds.health.unwrap();
        assert!(wounds.carved && !health.is_dying && !health.is_lame);
        assert_eq!(flesh.limbs[FORE_ARMS[1]], Limb::Cut);
        assert_eq!(flesh.limbs[HANDS[1]], Limb::Lost);
        assert_eq!(
            flesh.limbs.iter().filter(|l| **l == Limb::Whole).count(),
            COUNT - 2
        );
        flesh.hide(&mut world);
        // The crate, and the hand with the rest of its forearm, which still hang together.
        assert_eq!((world.bodies.len(), world.links.len()), (3, 1));
        assert!(world.bodies.iter().any(|body| body.id == crate_id));
        assert!(world.members.values().all(|part| part.kind == KIND));
        flesh.show_changed(&mut world, false);
        assert_eq!(world.bodies.len(), 4);
    }
}
