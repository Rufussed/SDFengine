//! The physics engine Rapier moves the bodies.
//!
//! Carving, cracking, welds, castle walls and fading stay as they are and still work on
//! [`World::bodies`]. In each step the bodies are copied to Rapier, which finds the contacts, works out how
//! everything moves, and has its results copied back. Bodies that move as one (see `movers.rs`) are one
//! rigid body with several colliders. Anything that Rapier can do by itself, such as crates and ragdolls,
//! can be added to [`Engine::rapier`] and collides with the pieces. Doors and ragdolls hang on its joints, see
//! `rapier/joints.rs`.

pub mod afloat;
mod dispatch;
mod joints;
pub mod push;
pub mod shape;

use crate::{
    collections::{HashMap, HashSet},
    elastic::Elastic,
    movers::{self, Mover},
    physics::{Body, Contact, GRAVITY, World},
    solid::Solid,
    strings::Strings,
    timing,
};
use dispatch::FieldDispatcher;
use glam::{Mat3, Quat, Vec3};
use joints::Joints;
use rapier3d::{
    parry::query::{DefaultQueryDispatcher, QueryDispatcher},
    prelude::*,
};
use shape::Field;

pub use rapier3d;

/// Rapier is made for things about a metre across, and measures its tolerances in this. In metres.
const TYPICAL_SIZE: f32 = 1.0;
/// Twice what is usual. With less, pieces that are squeezed between much heavier ones are thrown out far too
/// fast, and heaps take much longer to come to rest.
const SUBSTEPS: usize = 8;
/// Speeds and places that differ by less than this are the same.
const SAME: f32 = 1e-5;
/// Groups of at least this many bodies are kept when some of them change, if their mass stays the same but for
/// this share of it.
const MANY: usize = 16;
const SAME_MASS: f32 = 0.02;
/// How quickly limbs stop turning, as a share of their spin per second.
const LIMB_DAMPING: f32 = 0.5;
/// Something that moves further than this in one step is stopped before it gets into anything, or it could be on the
/// other side of a thin wall by then. For crates and ragdolls in metres, and for everything else, which is heavier and
/// breaks what it hits, as a share of how thin it is.
const LEAPS: f32 = 0.08;
const LEAPS_THIN: f32 = 0.4;
/// A contact further apart than this was only found because of that, in metres.
const AHEAD: f32 = 0.02;

/// What a collider stands for, in its `user_data`. Anything that isn't ours has 0.
pub const BODY: u128 = 1 << 40;
pub const SOLID: u128 = 2 << 40;

/// One collider of a rigid body.
struct Member {
    id: u32,
    version: u32,
    /// The distance between its grid nodes, which shrinks when it fades.
    cell: f32,
    collider: ColliderHandle,
    /// Its place within the rigid body.
    place: Pose,
}

/// A rigid body for a group of bodies that move as one.
struct Group {
    handle: RigidBodyHandle,
    /// What it touches, once that was worked out.
    kind: Option<Kind>,
    /// Not light, as in `push.rs`.
    is_heavy: bool,
    /// Whether any of it isn't a leaf. See [`collides`].
    is_firm: bool,
    mass: f32,
    members: Vec<Member>,
    /// How Rapier left it, to notice when something else changes that.
    velocity: Vec3,
    spin: Vec3,
    friction: f32,
}

pub struct Engine {
    /// Everything that Rapier knows. More can be added here, but leave the colliders with `user_data` alone.
    pub rapier: PhysicsWorld,
    groups: HashMap<u32, Group>,
    joints: Joints,
    /// The hulls of elastic things, by their ids. See [`Engine::follow_elastics`].
    hulls: HashMap<u32, ColliderHandle>,
    /// The threads of nets near whoever walks, by the ids of the nets. See [`Engine::follow_strings`].
    threads: HashMap<u32, ColliderHandle>,
    solids: usize,
    /// Where the time of the last step went, in milliseconds: copying, finding contacts, and solving.
    pub times: [f32; 3],
}

impl Engine {
    /// Whether it has seen the bodies yet, which takes a first step.
    pub fn has_started(&self) -> bool {
        !self.groups.is_empty()
    }

    /// The collider of a body, if it has one.
    pub fn collider_of(&self, body: &Body) -> Option<ColliderHandle> {
        let group = self.groups.get(&body.cluster)?;
        let member = group.members.iter().find(|m| m.id == body.id)?;
        Some(member.collider)
    }

    /// The rigid body that moves a body, and everything that is one with it.
    pub fn rigid_of(&self, body: &Body) -> Option<RigidBodyHandle> {
        Some(self.groups.get(&body.cluster)?.handle)
    }
}

impl Default for Engine {
    fn default() -> Self {
        let mut rapier = PhysicsWorld::new();
        rapier.gravity = GRAVITY;
        rapier.integration_parameters.length_unit = TYPICAL_SIZE;
        rapier.integration_parameters.num_solver_iterations = SUBSTEPS;
        rapier.narrow_phase =
            NarrowPhase::with_query_dispatcher(FieldDispatcher.chain(DefaultQueryDispatcher));
        Self {
            rapier,
            groups: HashMap::default(),
            joints: Joints::default(),
            hulls: HashMap::default(),
            threads: HashMap::default(),
            solids: 0,
            times: [0.0; 3],
        }
    }
}

/// Milliseconds since some moment. There is no clock in WebAssembly itself.
fn clock() -> f32 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::{sync::OnceLock, time::Instant};
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64() as f32 * 1e3
    }
    #[cfg(target_arch = "wasm32")]
    0.0
}

pub fn pose_of(body: &Body) -> Pose {
    Pose::from_parts(body.position, body.rotation)
}

fn is_close(a: Vec3, b: Vec3) -> bool {
    (a - b).abs().max_element() < SAME * (1.0 + a.abs().max_element())
}

impl Engine {
    /// Makes Rapier's world the same as ours.
    fn follow(
        &mut self,
        bodies: &[Body],
        held_up: &HashSet<u32>,
        solids: &[Solid],
        ground: bool,
        dt: f32,
    ) {
        if self.solids == 0 {
            self.add_solids(solids, ground);
        }
        let (movers, _) = movers::gather(bodies);
        let mut old = std::mem::take(&mut self.groups);
        for mover in &movers {
            let cluster = bodies[mover.members[0]].cluster;
            // Something that broke or woke up starts afresh. Rapier begins each step with the pushes of the
            // last one, and those of a building that rested on it would send it flying.
            let held = mover.inv_mass == 0.0;
            let is_same = |group: &Group| {
                if !held && !self.rapier.bodies[group.handle].is_dynamic() {
                    return false;
                }
                let same = |(m, &i): (&Member, &usize)| {
                    (m.id, m.version) == (bodies[i].id, bodies[i].version)
                };
                group.members.len() == mover.members.len()
                    && group.members.iter().zip(&mover.members).all(same)
            };
            let group = match old.swap_remove(&cluster) {
                Some(group) if is_same(&group) => Some(group),
                Some(group) => self.renew(group, mover, bodies),
                None => None,
            };
            let group = group.unwrap_or_else(|| self.add_group(mover, bodies));
            let group = self.update(group, mover, bodies, held_up, dt);
            self.groups.insert(cluster, group);
        }
        // Whatever is left has gone, or lost or gained a part and was made anew.
        for group in old.into_values() {
            self.rapier.remove_body_with_colliders(group.handle, true);
        }
    }

    /// Puts the hulls of elastic things where they are, for whoever walks to stand on and be stopped by. Nothing else
    /// touches those, as `elastic.rs` moves the bodies away itself.
    pub(crate) fn follow_elastics(&mut self, elastics: &[Elastic]) {
        let gone: Vec<u32> = (self.hulls.keys().copied())
            .filter(|id| !elastics.iter().any(|e| e.id == *id && !e.has_bones()))
            .collect();
        for id in gone {
            if let Some(handle) = self.hulls.swap_remove(&id) {
                self.rapier.remove_collider(handle);
            }
        }
        // Creatures have something simpler to bump into, and can't stand on themselves.
        for elastic in elastics.iter().filter(|e| !e.has_bones()) {
            let known = self.hulls.get(&elastic.id).copied();
            if known.is_some() && elastic.asleep {
                continue;
            }
            let (corners, triangles) = elastic.hull();
            if triangles.is_empty() {
                continue;
            }
            let Ok(shape) = SharedShape::trimesh(corners, triangles) else {
                continue;
            };
            if let Some(collider) = known.and_then(|c| self.rapier.colliders.get_mut(c)) {
                collider.set_shape(shape);
                continue;
            }
            let collider = ColliderBuilder::new(shape).collision_groups(hull_groups());
            let handle = self.rapier.colliders.insert(collider);
            self.hulls.insert(elastic.id, handle);
        }
    }

    /// The same for the threads of nets, but only for those that somebody who walks is near.
    pub(crate) fn follow_strings(&mut self, nets: &[Strings]) {
        let gone: Vec<u32> = (self.threads.keys().copied())
            .filter(|id| !nets.iter().any(|net| net.id == *id && net.is_reached()))
            .collect();
        for id in gone {
            if let Some(handle) = self.threads.swap_remove(&id) {
                self.rapier.remove_collider(handle);
            }
        }
        for net in nets.iter().filter(|net| net.is_reached()) {
            let (corners, triangles) = net.hull();
            let Ok(shape) = SharedShape::trimesh(corners, triangles) else {
                continue;
            };
            let known = self.threads.get(&net.id).copied();
            if let Some(collider) = known.and_then(|c| self.rapier.colliders.get_mut(c)) {
                collider.set_shape(shape);
                continue;
            }
            let collider = ColliderBuilder::new(shape).collision_groups(hull_groups());
            let handle = self.rapier.colliders.insert(collider);
            self.threads.insert(net.id, handle);
        }
    }

    /// Whether a collider is a net of threads, which nobody would take for a wall.
    pub fn is_thread(&self, collider: ColliderHandle) -> bool {
        self.threads.values().any(|known| *known == collider)
    }

    fn add_solids(&mut self, solids: &[Solid], ground: bool) {
        for (i, solid) in solids.iter().enumerate() {
            let shape = SharedShape::new(Field::Solid(solid.clone()));
            let collider = ColliderBuilder::new(shape).user_data(SOLID | i as u128);
            let collider = collider.collision_groups(Kind::Standing.touches());
            self.rapier.colliders.insert(collider.friction(1.0));
        }
        if ground {
            let floor = SharedShape::halfspace(Vec3::Y);
            let collider = ColliderBuilder::new(floor).user_data(SOLID | 0xFFFF_FFFF);
            let collider = collider.collision_groups(Kind::Standing.touches());
            self.rapier.colliders.insert(collider.friction(1.0));
        }
        self.solids = solids.len() + usize::from(ground);
    }

    /// Swaps the colliders of the few members of a big group that changed. Making them all anew takes long for a tree
    /// with thousands of leaves, and a fire changes some of it all the time. Removes the group if it isn't like that.
    fn renew(&mut self, mut group: Group, mover: &Mover, bodies: &[Body]) -> Option<Group> {
        let held = mover.inv_mass == 0.0;
        let was_held = !self.rapier.bodies[group.handle].is_dynamic();
        let mass = mass_of(mover, bodies);
        let mut known: HashMap<u32, Member> = group.members.drain(..).map(|m| (m.id, m)).collect();
        let is_known = |i: &&usize| {
            let member = known.get(&bodies[**i].id);
            member.is_some_and(|m| m.version == bodies[**i].version)
        };
        let same = mover.members.iter().filter(is_known).count();
        let most = known.len().max(mover.members.len());
        // Rapier begins with the pushes of the last step, which are only right for something as heavy as it was.
        let is_as_heavy = held || (mass - group.mass).abs() < SAME_MASS * group.mass;
        let is_alike = held == was_held
            && is_as_heavy
            && most >= MANY
            && same * 8 >= most * 7
            && group.is_heavy == is_heavy(mover)
            && group.is_firm == is_firm(mover, bodies);
        let anchor = mover.members.iter().find(is_known).filter(|_| is_alike);
        let Some(&anchor) = anchor else {
            self.rapier.remove_body_with_colliders(group.handle, true);
            return None;
        };
        let pose = pose_of(&bodies[anchor]) * known[&bodies[anchor].id].place.inverse();
        let members = mover.members.iter().map(|&i| {
            let body = &bodies[i];
            match known.swap_remove(&body.id) {
                Some(member) if member.version == body.version => member,
                old => {
                    if let Some(old) = old {
                        self.rapier.remove_collider(old.collider);
                    }
                    self.add_member(group.handle, pose, body, group.is_heavy, group.is_firm)
                }
            }
        });
        group.members = members.collect();
        for gone in known.into_values() {
            self.rapier.remove_collider(gone.collider);
        }
        // Makes `update` set the mass, and what the new colliders touch.
        (group.mass, group.friction, group.kind) = (mass, f32::NAN, None);
        Some(group)
    }

    fn add_group(&mut self, mover: &Mover, bodies: &[Body]) -> Group {
        let first = &bodies[mover.members[0]];
        // A group of several starts out unturned.
        let pose = match mover.members[..] {
            [_] => pose_of(first),
            _ => Pose::from_parts(mover.position, Quat::IDENTITY),
        };
        let builder = RigidBodyBuilder::dynamic()
            .pose(pose)
            .can_sleep(false)
            .angular_damping(if first.is_limb() { LIMB_DAMPING } else { 0.0 });
        let handle = self.rapier.bodies.insert(builder);
        let (is_heavy, is_firm) = (is_heavy(mover), is_firm(mover, bodies));
        let members = mover.members.iter();
        let members =
            members.map(|&i| self.add_member(handle, pose, &bodies[i], is_heavy, is_firm));
        let members = members.collect();
        // Not a number, so that `update` sets everything.
        Group {
            handle,
            kind: None,
            is_heavy,
            is_firm,
            mass: mass_of(mover, bodies),
            members,
            velocity: Vec3::NAN,
            spin: Vec3::NAN,
            friction: f32::NAN,
        }
    }

    /// Gives a body its place in a group, and a collider if it needs one. `pose` is that of the group.
    fn add_member(
        &mut self,
        handle: RigidBodyHandle,
        pose: Pose,
        body: &Body,
        is_heavy: bool,
        is_firm: bool,
    ) -> Member {
        let place = pose.inv_mul(&pose_of(body));
        let collider = if collides(body, is_firm) {
            let (friction, bounce) = (body.friction(), body.is_stone());
            let collider = ColliderBuilder::new(shape_of(body))
                .position(place)
                .density(0.0)
                .friction(friction)
                .friction_combine_rule(CoefficientCombineRule::Min)
                .restitution(if bounce { crate::physics::BOUNCE } else { 0.0 })
                .restitution_combine_rule(CoefficientCombineRule::Max)
                .solver_groups(push::groups_of(is_heavy))
                .user_data(BODY | u128::from(body.id));
            self.rapier.insert_collider(collider, Some(handle))
        } else {
            ColliderHandle::invalid()
        };
        Member {
            id: body.id,
            version: body.version,
            cell: body.piece.cell,
            collider,
            place,
        }
    }

    /// Passes on what changed about a group since the last step.
    fn update(
        &mut self,
        mut group: Group,
        mover: &Mover,
        bodies: &[Body],
        held_up: &HashSet<u32>,
        dt: f32,
    ) -> Group {
        let is_new = group.friction.is_nan();
        let first = &bodies[mover.members[0]];
        let single = mover.members.len() == 1;
        let mut changed = is_new;
        for (member, &i) in group.members.iter_mut().zip(&mover.members) {
            let body = &bodies[i];
            let collider = self.rapier.colliders.get(member.collider);
            if collider.is_some_and(|collider| collider.friction() != body.friction()) {
                // Somebody made it more or less slippery.
                self.rapier.colliders[member.collider].set_friction(body.friction());
            }
            if member.cell == body.piece.cell {
                continue;
            }
            // It fades.
            member.cell = body.piece.cell;
            changed = true;
            if let Some(collider) = self.rapier.colliders.get_mut(member.collider) {
                collider.set_shape(shape_of(body));
            }
        }
        let kind = if held_up.contains(&first.id) {
            Kind::Creature
        } else if group.is_heavy && mover.inv_mass == 0.0 {
            Kind::Standing
        } else {
            Kind::Loose
        };
        if group.kind != Some(kind) {
            group.kind = Some(kind);
            for member in &group.members {
                if let Some(collider) = self.rapier.colliders.get_mut(member.collider) {
                    collider.set_collision_groups(kind.touches());
                }
            }
        }
        let Some(rigid) = self.rapier.bodies.get_mut(group.handle) else {
            return group;
        };
        let held = mover.inv_mass == 0.0;
        if held && rigid.is_dynamic() {
            // One that wakes up is made anew, as dynamic.
            rigid.set_body_type(RigidBodyType::Fixed, true);
        }
        if changed && !held {
            let turn = Mat3::from_quat(*rigid.rotation());
            let inertia = turn.transpose() * mover.inv_inertia.inverse() * turn;
            let centre = rigid.position().inverse_transform_point(mover.position);
            let centre = if single { Vec3::ZERO } else { centre };
            let mass = MassProperties::with_inertia_matrix(centre, 1.0 / mover.inv_mass, inertia);
            rigid.set_additional_mass_properties(mass, true);
        }
        // Something may have moved it, such as a wall that lets a block slide out.
        let should = pose_of(first) * group.members[0].place.inverse();
        let turned = should.rotation.dot(*rigid.rotation()).abs() < 1.0 - 1e-5;
        if turned || !is_close(should.translation, rigid.translation()) {
            rigid.set_position(should, true);
        }
        if !held {
            // Rapier adds the gravity itself.
            let (velocity, spin) = (mover.velocity - GRAVITY * dt, mover.spin);
            if !(is_close(velocity, group.velocity) && is_close(spin, group.spin)) {
                rigid.set_linvel(velocity, true);
                rigid.set_angvel(spin, true);
            }
            let leap = mover.velocity.length() * dt;
            let looks_ahead = leap > leaps(mover, bodies);
            rigid.set_soft_ccd_prediction(if looks_ahead { leap } else { 0.0 });
            if looks_ahead {
                // Has Rapier look at all of its way for what could be there.
                for member in &group.members {
                    self.rapier.colliders.get_mut(member.collider);
                }
            }
        }
        group.friction = first.friction();
        group
    }

    /// Everything that touches one of our bodies, and how hard each contact pushed in
    /// the last step.
    fn contacts(&self, bodies: &[Body], solved: bool) -> (Vec<Contact>, Vec<Vec3>) {
        let index: HashMap<u32, usize> =
            bodies.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        let owner = |collider: &Collider| {
            let number = (collider.user_data & 0xFFFF_FFFF) as u32;
            match collider.user_data & !0xFFFF_FFFF {
                BODY => index.get(&number).map(|&i| (Some(i), None)),
                SOLID => Some((None, Some(number as usize))),
                _ => None,
            }
        };
        let (mut contacts, mut impulses) = (Vec::new(), Vec::new());
        for pair in self.rapier.narrow_phase.contact_pairs() {
            let sides = [pair.collider1, pair.collider2].map(|c| self.rapier.colliders.get(c));
            let [Some(one), Some(two)] = sides else {
                continue;
            };
            let (Some(first), Some(second)) = (owner(one), owner(two)) else {
                continue;
            };
            let swapped = first.0.is_none();
            let (a, (b, solid)) = if swapped {
                (second.0, first)
            } else {
                (first.0, second)
            };
            let Some(a) = a else { continue };
            // Before they moved, if they did.
            let body = &bodies[a];
            let manifolds = if solved {
                pair.solver_manifolds()
            } else {
                pair.manifolds()
            };
            for manifold in manifolds {
                let normal = if swapped {
                    manifold.local_n2
                } else {
                    manifold.local_n1
                };
                // Ours point towards `a`.
                let normal = body.rotation * -normal;
                // Rapier solves only the few points of a flat side that matter most. The others keep the push of the
                // last step in which they were among those, so they would count for more than there is.
                let solver = &manifold.data.solver_contacts;
                let was_solved =
                    |n: usize| solver.iter().any(|c| c.contact_indices()[0] as usize == n);
                let points = manifold.points.iter().enumerate();
                let points =
                    points.filter(|&(n, p)| !solved || p.data.impulse != 0.0 && was_solved(n));
                let points: Vec<_> = points.map(|(_, point)| point).collect();
                // It tells the friction of the whole side, and only that of the last substep. What rests gets the same
                // from all of them. In a blow they differ, so that says little then.
                let last: f32 = points.iter().map(|p| p.data.warmstart_impulse).sum();
                let whole: f32 = points.iter().map(|p| p.data.impulse).sum();
                let steady = last * SUBSTEPS as f32 / whole.max(1e-6);
                let steady = steady.min(1.0 / steady.max(1e-6));
                let along = points.first().filter(|_| last > 0.0);
                let along = along.map_or(Vec3::ZERO, |p| p.data.warmstart_tangent_world / last);
                let along = along * if swapped { -steady } else { steady };
                for point in points {
                    let on_a = if swapped {
                        point.local_p2
                    } else {
                        point.local_p1
                    };
                    contacts.push(Contact {
                        a,
                        b,
                        solid,
                        point: body.to_world(on_a),
                        normal,
                        depth: -point.dist,
                    });
                    impulses.push((normal + along) * point.data.impulse);
                }
            }
        }
        (contacts, impulses)
    }

    /// Whether anything that isn't ours touches a body and moves.
    fn pushed_by_others(&self, bodies: &[Body]) -> Vec<u32> {
        let mut pushed = Vec::new();
        for body in bodies.iter().filter(|b| b.asleep && !b.anchored) {
            let Some(group) = self.groups.get(&body.cluster) else {
                continue;
            };
            if group.is_heavy {
                continue;
            }
            for member in group.members.iter().filter(|m| m.id == body.id) {
                let mut pairs = self.rapier.narrow_phase.contact_pairs_with(member.collider);
                let moves = pairs.any(|pair| {
                    let other = if pair.collider1 == member.collider {
                        pair.collider2
                    } else {
                        pair.collider1
                    };
                    let other = self.rapier.colliders.get(other);
                    let other = other.filter(|c| c.user_data == 0).and_then(|c| c.parent());
                    other.is_some_and(|h| self.rapier.bodies[h].linvel().length() > 1.0)
                        && pair.has_any_active_contact()
                });
                if moves {
                    pushed.push(body.cluster);
                }
            }
        }
        pushed
    }
}

/// The group of the hulls of elastic things, and what goes for everything that doesn't touch those.
const HULLS: rapier3d::geometry::Group = rapier3d::geometry::Group::GROUP_6;

fn hull_groups() -> InteractionGroups {
    let all = rapier3d::geometry::Group::ALL;
    InteractionGroups::new(HULLS, all, InteractionTestMode::And)
}

/// Creatures that hold themselves up only touch what is in the first of these, and are in the other one themselves.
/// So the limbs of one don't get in each other's way, and don't push against what she stands on.
const MOVABLE: rapier3d::geometry::Group = rapier3d::geometry::Group::GROUP_7;
const CREATURES: rapier3d::geometry::Group = rapier3d::geometry::Group::GROUP_8;

/// What a body is to creatures.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Part of one that holds itself up.
    Creature,
    /// Something heavy that rests. Their feet stand on it, but the rest goes right through.
    Standing,
    /// Anything else. It bumps into them.
    Loose,
}

impl Kind {
    fn touches(self) -> InteractionGroups {
        let all = rapier3d::geometry::Group::ALL;
        let (is, touches) = match self {
            Self::Creature => (CREATURES, MOVABLE),
            Self::Standing => (all & !MOVABLE, !HULLS),
            Self::Loose => (all, !HULLS),
        };
        InteractionGroups::new(is, touches, InteractionTestMode::And)
    }
}

fn is_heavy(mover: &Mover) -> bool {
    mover.inv_mass * push::LIGHT <= 1.0
}

fn is_firm(mover: &Mover, bodies: &[Body]) -> bool {
    let mut members = mover.members.iter();
    members.any(|&i| bodies[i].foliage.is_none())
}

fn mass_of(mover: &Mover, bodies: &[Body]) -> f32 {
    mover.members.iter().map(|&i| bodies[i].piece.mass).sum()
}

/// How far something may move in one step before it has to look ahead, in metres.
fn leaps(mover: &Mover, bodies: &[Body]) -> f32 {
    let of = |&i: &usize| {
        let body = &bodies[i];
        if body.is_prop() {
            return LEAPS;
        }
        LEAPS_THIN * body.piece.size().min_element()
    };
    mover.members.iter().map(of).fold(0.0, f32::max)
}

/// Whether a body bumps into things. Leaves that hang on a branch give way to everything, and a tree can have
/// thousands. Once they are loose they do, or they would fall through the ground.
fn collides(body: &Body, is_firm: bool) -> bool {
    body.foliage.is_none() || !is_firm
}

fn shape_of(body: &Body) -> SharedShape {
    if body.is_stone() {
        SharedShape::ball(body.radius)
    } else {
        SharedShape::new(Field::Piece(body.piece.clone()))
    }
}

impl World {
    /// What was stopped just before it got into something hits it in the next step. That has to be with all of its
    /// speed, or nothing would break, so this gives that back, and moves it up to where they touch. Props never break
    /// anything. Returns which movers those are.
    fn hit_later(
        &mut self,
        movers: &mut [Mover],
        mover_of: &[usize],
        before: &[(Vec3, Vec3)],
        contacts: &[Contact],
        impulses: &mut [Vec3],
        dt: f32,
    ) -> Vec<usize> {
        let is_early = |c: &Contact| {
            let mut sides = [Some(c.a), c.b].into_iter().flatten();
            c.depth < -AHEAD && !sides.any(|i| self.bodies[i].is_prop())
        };
        if !contacts.iter().any(is_early) {
            return Vec::new();
        }
        // Those that touch nothing yet, and for which share of this step they can go on like that.
        let mut free = vec![1.0_f32; movers.len()];
        let mut flies = vec![false; movers.len()];
        for c in contacts.iter().filter(|c| is_early(c)) {
            let velocity = |m: usize| {
                let (velocity, spin) = before[m];
                velocity + spin.cross(c.point - movers[m].position)
            };
            let (a, b) = (mover_of[c.a], c.b.map(|b| mover_of[b]));
            let closing = (b.map_or(Vec3::ZERO, velocity) - velocity(a)).dot(c.normal) * dt;
            let share = (-c.depth / closing.max(1e-6)).min(1.0);
            for m in [Some(a), b].into_iter().flatten() {
                (flies[m], free[m]) = (true, free[m].min(share));
            }
        }
        for c in contacts.iter().filter(|c| !is_early(c)) {
            for i in [Some(c.a), c.b].into_iter().flatten() {
                flies[mover_of[i]] = false;
            }
        }
        for (c, impulse) in contacts.iter().zip(impulses) {
            if !is_early(c) {
                continue;
            }
            *impulse = Vec3::ZERO;
            let (a, b) = (mover_of[c.a], c.b.map(|b| mover_of[b]));
            for (one, other) in [(Some(a), b), (b, Some(a))] {
                let Some(one) = one.filter(|&m| flies[m] && movers[m].inv_mass > 0.0) else {
                    continue;
                };
                // What it pushed feels that in the next step too.
                let lost = (before[one].0 - movers[one].velocity) / movers[one].inv_mass;
                (movers[one].velocity, movers[one].spin) = before[one];
                if let Some(other) = other.filter(|&m| !flies[m]) {
                    let by = lost * movers[other].inv_mass;
                    movers[other].velocity -= by;
                }
            }
        }
        let waits = (0..movers.len()).filter(|&m| flies[m] && movers[m].inv_mass > 0.0);
        let waits: Vec<usize> = waits.collect();
        for &m in &waits {
            movers[m].carry(&mut self.bodies, free[m] * dt);
        }
        waits
    }

    /// Finds where the bodies touch anything, without moving them.
    pub(crate) fn contacts_now(&mut self, dt: f32) -> Vec<Contact> {
        let _time = timing::span("physics: finding contacts");
        let Some(mut engine) = self.engine.take() else {
            return Vec::new();
        };
        let start = clock();
        engine.follow(&self.bodies, &self.held, &self.solids, self.ground, dt);
        engine.follow_joints(&self.bodies, &self.hinges, &self.links);
        engine.follow_elastics(&self.elastics);
        engine.follow_strings(&self.strings);
        let followed = clock();
        // A step that takes no time only finds the contacts.
        engine.rapier.integration_parameters.dt = 0.0;
        engine.rapier.step();
        let (contacts, _) = engine.contacts(&self.bodies, false);
        for cluster in engine.pushed_by_others(&self.bodies) {
            self.wake_cluster(cluster);
        }
        engine.times[0] += followed - start;
        engine.times[1] += clock() - followed;
        self.engine = Some(engine);
        contacts
    }

    /// Works out how everything moves this step, and moves it.
    pub(crate) fn move_bodies(&mut self, dt: f32) {
        let _time = timing::span("physics: moving bodies");
        let Some(mut engine) = self.engine.take() else {
            return;
        };
        let start = clock();
        engine.follow(&self.bodies, &self.held, &self.solids, self.ground, dt);
        engine.follow_joints(&self.bodies, &self.hinges, &self.links);
        engine.follow_elastics(&self.elastics);
        engine.follow_strings(&self.strings);
        let followed = clock();
        engine.rapier.integration_parameters.dt = dt;
        engine.rapier.step();
        engine.times[0] += followed - start;
        engine.times[2] += clock() - followed;

        let (contacts, mut impulses) = engine.contacts(&self.bodies, true);
        let (mut movers, mover_of) = movers::gather(&self.bodies);
        let before: Vec<(Vec3, Vec3)> = movers.iter().map(|m| (m.velocity, m.spin)).collect();
        let mut after = Vec::with_capacity(movers.len());
        for mover in &mut movers {
            let cluster = self.bodies[mover.members[0]].cluster;
            let Some(group) = engine.groups.get_mut(&cluster) else {
                after.push(None);
                continue;
            };
            let rigid = &engine.rapier.bodies[group.handle];
            (group.velocity, group.spin) = (rigid.linvel(), rigid.angvel());
            if mover.inv_mass > 0.0 {
                (mover.velocity, mover.spin) = (group.velocity, group.spin);
            }
            after.push(Some((*rigid.position(), rigid.center_of_mass())));
        }
        let waits = self.hit_later(
            &mut movers,
            &mover_of,
            &before,
            &contacts,
            &mut impulses,
            dt,
        );
        let pushed = |id: u32| {
            let i = self.bodies.iter().position(|b| b.id == id)?;
            let (mover, (velocity, _)) = (&movers[mover_of[i]], before[mover_of[i]]);
            if mover.inv_mass == 0.0 {
                return None;
            }
            let mut touched = Vec3::ZERO;
            for (contact, &impulse) in contacts.iter().zip(&impulses) {
                if contact.a == i {
                    touched += impulse;
                } else if contact.b == Some(i) {
                    touched -= impulse;
                }
            }
            Some(((mover.velocity - velocity) / mover.inv_mass, touched))
        };
        let torn = joints::torn_doors(&self.hinges, pushed, dt);
        let (breaks, stopped) =
            self.find_breaks(&movers, &mover_of, &before, &contacts, &impulses, dt);
        for (m, mover) in movers.iter_mut().enumerate() {
            let Some((pose, centre)) =
                after[m].filter(|_| !stopped.contains(&m) && !waits.contains(&m))
            else {
                continue;
            };
            if mover.inv_mass > 0.0 {
                let cluster = self.bodies[mover.members[0]].cluster;
                let members = &engine.groups[&cluster].members;
                for (&i, member) in mover.members.iter().zip(members) {
                    let place = pose * member.place;
                    self.bodies[i].position = place.translation;
                    self.bodies[i].rotation = place.rotation;
                }
                mover.position = centre;
            }
            self.settle(mover, dt);
        }
        for door in torn {
            self.tear_off(door);
        }
        self.engine = Some(engine);
        self.finish_solve(breaks, &movers, &contacts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::Piece;

    const DT: f32 = 1.0 / 60.0;

    fn run(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            world.step(DT);
        }
    }

    #[test]
    fn a_tower_that_loses_one_side_topples_and_comes_to_rest() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.3);
        for x in [-6.0, -1.5, 2.5] {
            let mut shot = world.launch(Vec3::new(x, 15.0, 80.0), Vec3::NEG_Z, 3.0, 1000.0);
            while !shot.finished() {
                world.advance_shot(&mut shot, 5.0);
            }
        }
        run(&mut world, 20.0);
        for body in &world.bodies {
            assert!(body.bounds().1.y < 35.0, "still {} high", body.bounds().1);
            let lowest = body.piece.shell.iter().map(|&p| body.to_world(p).y);
            let lowest = lowest.fold(f32::INFINITY, f32::min);
            assert!(lowest > -0.1, "sank to {lowest}");
            assert!(body.asleep, "speed {} spin {}", body.velocity, body.spin);
        }
    }

    /// A block falls through a hole in a slab, which it couldn't if the slab were simplified to a box.
    #[test]
    fn holes_are_really_there() {
        let mut world = World::default();
        let mut slab = Piece::cuboid(Vec3::new(10.0, 2.0, 10.0));
        slab.carve_cylinder(Vec3::NEG_Y * 5.0, Vec3::Y * 5.0, 2.5);
        slab.recentre();
        world.place(slab, Vec3::Y * 1.0, Quat::IDENTITY, true);
        let block = Piece::cuboid(Vec3::splat(2.0));
        world.place(block, Vec3::Y * 6.0, Quat::IDENTITY, false);
        run(&mut world, 3.0);
        let height = world.bodies[1].position.y;
        assert!((height - 1.0).abs() < 0.05, "the block is at {height}");
    }
}
