//! Breaks whatever carries too much, in any direction: the thin neck of a side arm, a slab that hangs
//! over the edge of a pile of rubble, or a beam that lands on its middle.
//!
//! Everything that is joined is divided into blocks of a few metres (`blocks.rs`). Then it is swept
//! from six sides, and once outwards from what it stands on. At every step of a sweep, some part of
//! it is ahead of the front. All forces on that part have to pass through the joints that the front
//! cuts through, so what those bear is known exactly, including leverage. Each joint is only looked
//! at a few times, so a whole skyscraper takes about a millisecond.
//!
//! What stands on the ground is checked when it is carved, or when something lands on it. The way it
//! is carried isn't known, only that it is, so the parts that rest on the ground themselves are left
//! out. Something loose is checked when it is hit or comes to rest. There the solver knows the force
//! at every contact, and something in free fall bears nothing at all.

use crate::{
    blocks::Patch,
    chunks,
    collections::HashMap,
    maths,
    movers::Mover,
    physics::{Body, CRACK_PAUSE, Contact, Effect, GRAVITY, World},
    piece::{Bounds, Piece},
    solid::PLANTED,
    timing,
};
use glam::{Mat3, Vec3};

/// Something shears off more easily than it is crushed, by this factor.
const SHEAR: f32 = 0.6;
/// Seconds between checks of standing buildings. What is overloaded holds on for this long at most, and
/// a ball that goes through ten walls isn't followed by ten checks.
const PAUSE: f32 = 0.25;
/// Checking a tree with thousands of leaves takes long, so those wait for longer: a second for so many parts.
/// Fires damage them all the time.
const PARTS_PER_SECOND: f32 = 1000.0;
/// The solver stops things within one step. Really they give way a little, which takes about this
/// long, in seconds, and spreads the blow.
const BLOW: f32 = 0.5;
/// Nothing breaks off that is smaller than this many times the smallest piece there can be.
const LEAST_PART: f32 = 3.0;
/// Only what is narrow for what it carries can break: the volume of the smaller side has to be this many
/// times that of a cube as wide as the break. Otherwise anything heavy that stands on a corner would
/// lose that corner.
const NARROW: f32 = 3.0;
/// A section is a prop if at least this share of the force through it presses its sides together.
const PRESSED: f32 = 0.7;
/// Something is only checked again once it bears this many times more than the last time.
const MORE: f32 = 1.25;
/// Loose things are checked from this load on, where 1 is that of lying still.
const LEAST_LOAD: f32 = 0.5;
/// It is a blow, and not just weight, from this load on.
const HARD: f32 = 1.5;
/// The most things that break in one step.
const MAX_BREAKS: usize = 2;
/// At a crumble of 1, this many more cracks follow the first.
const MOST_CRACKS: f32 = 6.0;
/// Grid nodes that one break may crumble, to keep phones fast.
const CRUMBLE_BUDGET: usize = 400_000;
/// Something this close to the ground rests on it, in metres.
const NEAR: f32 = 0.5;

/// A force on a body. The unit is the weight of a mass of 1.
struct Load {
    body: usize,
    point: Vec3,
    force: Vec3,
}

/// A block, in the world.
struct Lump {
    body: usize,
    centre: Vec3,
    middle: Vec3,
    half: Vec3,
    mass: f32,
    /// Whether the ground carries it.
    rooted: bool,
    /// All forces on it, and their moment about the origin.
    force: Vec3,
    torque: Vec3,
}

/// Where a link is, to break it there.
#[derive(Clone, Copy)]
enum Place {
    /// Inside a body, in the box between two corners, and square to an axis.
    Inside(usize, Bounds, usize),
    /// At a weld.
    Between(usize, [usize; 2]),
}

/// A patch of material that joins two lumps, in the world.
struct Link {
    lumps: [usize; 2],
    place: Place,
    centre: Vec3,
    /// From the first lump to the second, or zero if it faces all ways.
    normal: Vec3,
    /// From the middle to two of its edges.
    edges: [Vec3; 2],
    area: f32,
    /// What it can carry. The unit is the weight of a mass of 1.
    capacity: f32,
    /// The mean square distance from its middle, along the axes of its body...
    spread: Vec3,
    /// ...which are these.
    turn: Mat3,
    toughness: f32,
}

/// Lumps and links of everything that is joined to each other.
#[derive(Default)]
struct Lattice {
    lumps: Vec<Lump>,
    links: Vec<Link>,
    /// The lumps of each link once more, close together. Sweeps mostly need only those.
    ends: Vec<[u32; 2]>,
    /// The first lump of each body, by its index in the world.
    first: HashMap<usize, usize>,
    /// Of what most of it is made of.
    density: f32,
    /// The least of all links.
    toughness: f32,
    /// Whether it may be about to tip over what props it up. That is left whole then, or it would drop
    /// straight down onto its stump and stay there.
    tipping: bool,
}

/// The links that carry some part of a lattice.
struct Section {
    /// How many times too much they carry.
    overload: f32,
    links: Vec<usize>,
    /// The way to the smaller side. The ground counts as the bigger one.
    towards_part: Vec3,
}

/// A flat cut through a body, as it sees that: a point on it, the way across, and the box it stays in.
type Cut = (Vec3, Vec3, Bounds);

/// A break that is about to happen. Bodies move about in the list, so this has their ids.
pub struct Break {
    cuts: Vec<(u32, Vec<Cut>)>,
    /// The ids and versions of the bodies on both sides of it.
    versions: Vec<(u32, u32)>,
    /// Points of welds that come loose, as the first of the two bodies sees them.
    loosened: Vec<([u32; 2], Vec3)>,
    tower: u32,
    point: Vec3,
    towards_part: Vec3,
    width: f32,
    crumble: f32,
}

impl World {
    /// Checks the standing buildings that were carved since the last time, but not too often. Each
    /// breaks where it can't carry itself, one step later: doing both at once would take too long.
    pub fn check_joints(&mut self, dt: f32) {
        let _time = timing::span("breaking: what is too thin");
        self.check_pause = (self.check_pause - dt).max(0.0);
        if !self.planned.is_empty() {
            for failure in std::mem::take(&mut self.planned) {
                // If something else changed it in the meantime, it is about to be checked again.
                if self.is_current(&failure) {
                    self.break_apart(failure);
                }
            }
            return;
        }
        if self.unchecked.is_empty() || self.check_pause > 0.0 {
            return;
        }
        self.check_pause = PAUSE;
        let changed = std::mem::take(&mut self.unchecked);
        let mut anchored: Vec<u32> = (self.bodies.iter())
            .filter(|b| b.anchored && changed.contains(&b.id))
            .map(|b| b.cluster)
            .collect();
        anchored.sort_unstable();
        anchored.dedup();
        for cluster in anchored {
            let members = self.members(cluster);
            let pause = members.len() as f32 / PARTS_PER_SECOND;
            self.check_pause = self.check_pause.max(pause);
            let found = self.weakest_joint(&members, &[], None, false);
            self.planned.extend(found);
        }
    }

    /// Whether everything that a break goes through still has the shape it had when that was planned.
    fn is_current(&self, failure: &Break) -> bool {
        let same = |&(id, version): &(u32, u32)| {
            let body = self.bodies.iter().find(|b| b.id == id);
            body.is_some_and(|b| b.version == version && b.anchored)
        };
        failure.versions.iter().all(same)
    }

    fn members(&self, cluster: u32) -> Vec<usize> {
        let bodies = self.bodies.iter().enumerate();
        bodies
            .filter(|(_, b)| b.cluster == cluster && !b.is_scoop())
            .map(|(i, _)| i)
            .collect()
    }

    /// Finds what can't bear the impulses at the contacts, one for each. `before` are the movers as
    /// they were without those. Also returns which movers break under a blow.
    pub fn find_breaks(
        &mut self,
        movers: &[Mover],
        mover_of: &[usize],
        before: &[(Vec3, Vec3)],
        contacts: &[Contact],
        impulses: &[Vec3],
        dt: f32,
    ) -> (Vec<Break>, Vec<usize>) {
        let (mut breaks, mut stopped) = (Vec::new(), Vec::new());
        // Everything that pushes against each mover, together.
        let mut pushed = vec![0.0; movers.len()];
        for (contact, impulse) in contacts.iter().zip(impulses) {
            for i in [Some(contact.a), contact.b].into_iter().flatten() {
                pushed[mover_of[i]] += impulse.length();
            }
        }
        let weight = -GRAVITY.y * dt;
        // By how much blows on something loose are softened, and the load that is left.
        let soften = |m: usize| {
            let load = pushed[m] * movers[m].inv_mass / weight;
            let soft = load.min(1.0 + (load - 1.0) * dt / BLOW);
            (soft / load.max(1e-6), soft)
        };
        let is_loose = |m: usize| movers[m].inv_mass > 0.0;

        // The hardest hit first, as there may not be time for all.
        let mut order: Vec<usize> = (0..movers.len()).filter(|&m| pushed[m] > 0.0).collect();
        order.sort_by(|&a, &b| pushed[b].total_cmp(&pushed[a]));
        for m in order {
            if breaks.len() >= MAX_BREAKS || self.crack_cost > 0.0 || self.too_much_rubble() {
                break;
            }
            let mover = &movers[m];
            let members = &mover.members;
            let of_it = |i: usize| mover_of[i] == m;
            let first = &self.bodies[members[0]];
            let borne = members
                .iter()
                .map(|&i| self.bodies[i].borne)
                .fold(f32::INFINITY, f32::min);
            let mass: f32 = members.iter().map(|&i| self.bodies[i].piece.mass).sum();
            let least = first.piece.least_volume() * first.piece.density;
            if first.is_scoop()
                || first.is_stone()
                || first.is_prop()
                || first.unbreakable
                || first.is_laid()
                || mass < 2.0 * LEAST_PART * least
            {
                continue;
            }
            let bears = if is_loose(m) {
                let load = soften(m).1;
                let paused = members.iter().any(|&i| self.bodies[i].crack_pause > 0.0);
                if load < LEAST_LOAD || paused {
                    continue;
                }
                load
            } else if first.anchored {
                // In terms of the mass that would weigh as much.
                let pushes = contacts.iter().zip(impulses).map(|(c, impulse)| {
                    let other = match c.b {
                        Some(b) if of_it(c.a) => mover_of[b],
                        Some(b) if of_it(b) => mover_of[c.a],
                        _ => return 0.0,
                    };
                    impulse.length() / weight
                        * if is_loose(other) {
                            soften(other).0
                        } else {
                            0.0
                        }
                });
                let load = pushes.sum::<f32>();
                if load < LEAST_PART * least || self.check_pause > 0.0 {
                    continue;
                }
                load
            } else {
                continue;
            };
            if bears <= borne * MORE {
                continue;
            }

            let mut loads = Vec::new();
            for (contact, impulse) in contacts.iter().zip(impulses) {
                let sides = [(Some(contact.a), 1.0), (contact.b, -1.0)];
                for (body, sign) in sides {
                    let Some(body) = body.filter(|&i| of_it(i)) else {
                        continue;
                    };
                    let softer = if is_loose(m) {
                        soften(m).0
                    } else {
                        let other = if sign > 0.0 {
                            contact.b
                        } else {
                            Some(contact.a)
                        };
                        let other = other.map(|i| mover_of[i]).filter(|&o| is_loose(o));
                        other.map_or(0.0, |o| soften(o).0)
                    };
                    let load = Load {
                        body,
                        point: contact.point,
                        force: *impulse * sign * softer / weight,
                    };
                    loads.push((load, contact.b.is_none()));
                }
            }
            let settled = |i: usize| self.bodies[i].is_settled() || self.bodies[i].anchored;
            let touches_it = |c: &&Contact| of_it(c.a) || c.b.is_some_and(of_it);
            let tipping = contacts
                .iter()
                .filter(touches_it)
                .any(|c| !settled(c.a) || c.b.is_some_and(|b| !settled(b)));
            let found = if is_loose(m) {
                let (velocity, spin) = before[m];
                let share = soften(m).0 / weight;
                let sped_up = (mover.velocity - velocity) * share;
                let spun_up = (mover.spin - spin) * share;
                let push = Push {
                    centre: mover.position,
                    sped_up,
                    spun_up,
                };
                self.weakest_joint(members, &loads, Some(push), tipping)
            } else {
                self.weakest_joint(members, &loads, None, tipping)
            };
            if !is_loose(m) {
                self.check_pause = PAUSE;
            }
            for &i in members {
                self.bodies[i].borne = bears;
            }
            if let Some(found) = found {
                breaks.push(found);
                if is_loose(m) && bears > HARD {
                    stopped.push(m);
                }
            }
        }
        (breaks, stopped)
    }

    /// The most overloaded section of some bodies that are joined, if there is one. Either the
    /// ground holds them up, or there is a `push`. For `tipping`, see
    /// [`Lattice`].
    fn weakest_joint(
        &self,
        members: &[usize],
        loads: &[(Load, bool)],
        push: Option<Push>,
        tipping: bool,
    ) -> Option<Break> {
        let mut lattice = self.lattice(members, push.is_none());
        if lattice.links.is_empty() {
            return None;
        }
        for lump in &mut lattice.lumps {
            let force = match &push {
                // Whatever makes a lump move faster has to come from what it is joined to.
                Some(push) => -push.at(lump.centre) * lump.mass,
                None => {
                    let body = &self.bodies[lump.body];
                    lump.mass *= 1.0 + body.water_load / body.piece.mass;
                    Vec3::NEG_Y * lump.mass
                }
            };
            lump.add(force, lump.centre);
        }
        let mut on_ground = Vec::new();
        for (load, from_ground) in loads {
            if *from_ground && push.is_some() {
                on_ground.push(load);
            } else {
                self.apply(&mut lattice, load);
            }
        }
        self.apply_ground(&mut lattice, &on_ground);

        let biggest = members
            .iter()
            .map(|&i| &self.bodies[i])
            .max_by(|a, b| a.piece.mass.total_cmp(&b.piece.mass))?;
        let least = biggest.piece.least_volume() * biggest.piece.density * LEAST_PART;
        lattice.prepare(biggest.piece.density, tipping);
        let axes = Mat3::from_quat(biggest.rotation);
        let spacing = lattice.spacing(self, axes);
        let mut worst: Option<Section> = None;
        for axis in 0..3 {
            for sign in [1.0, -1.0] {
                let along = axes.col(axis) * sign;
                let levels = lattice.levels_along(along, spacing[axis]);
                lattice.sweep(&levels, 1.0, least, &mut worst);
            }
        }
        let levels = lattice.levels_from_ground();
        lattice.sweep(&levels, 1.0, least, &mut worst);
        Some(self.plan(&lattice, &worst?))
    }

    /// Divides everything into blocks that isn't yet.
    pub fn measure_blocks(&self) {
        for body in &self.bodies {
            body.measured();
        }
    }

    /// Divides bodies into lumps, and finds everything that links those. Leaves aren't in it: they weigh next to
    /// nothing and hold nothing up, but a tree can have thousands, with many more points where they touch.
    fn lattice(&self, members: &[usize], stands: bool) -> Lattice {
        let mut lattice = Lattice::default();
        let firm = members.iter().copied();
        let members: Vec<usize> = firm.filter(|&i| self.bodies[i].foliage.is_none()).collect();
        for &i in &members {
            let body = &self.bodies[i];
            let blocks = body.measured();
            let turn = Mat3::from_quat(body.rotation);
            let half = turn.abs() * (blocks.size * 0.5);
            let first = lattice.lumps.len();
            lattice.first.insert(i, first);
            for block in &blocks.blocks {
                let middle = body.position + turn * block.middle;
                lattice.lumps.push(Lump {
                    body: i,
                    centre: body.position + turn * block.centre,
                    middle,
                    half,
                    mass: block.mass,
                    rooted: stands && body.founded && self.rests(middle, half),
                    force: Vec3::ZERO,
                    torque: Vec3::ZERO,
                });
            }
            let (strength, toughness) = (body.strength(), body.piece.substance.toughness());
            for joint in &blocks.joints {
                let patch = &joint.patch;
                let mut reach = patch.half + body.piece.cell;
                reach[joint.axis] = blocks.size[joint.axis] * 0.5;
                let bounds = (patch.centre - reach, patch.centre + reach);
                lattice.links.push(Link {
                    lumps: joint.blocks.map(|block| first + block),
                    place: Place::Inside(i, bounds, joint.axis),
                    normal: turn.col(joint.axis),
                    ..Link::new(body, &turn, patch, strength, toughness, Some(joint.axis))
                });
            }
        }
        // A tree can have thousands of leaves, too many to search through for every weld.
        let places: HashMap<u32, usize> = members.iter().map(|&i| (self.bodies[i].id, i)).collect();
        for (n, weld) in self.welds.iter().enumerate() {
            let find = |id: u32| places.get(&id).copied();
            let (Some(a), Some(b)) = (find(weld.ids[0]), find(weld.ids[1])) else {
                continue;
            };
            let (one, two) = (&self.bodies[a], &self.bodies[b]);
            let (in_one, in_two) = (one.measured(), two.measured());
            let (first_a, first_b) = (lattice.first[&a], lattice.first[&b]);
            let mut groups: Vec<([usize; 2], Vec3)> = weld
                .points
                .iter()
                .filter_map(|[p, q]| {
                    let lump_a = in_one.block_at(&one.piece, *p)? + first_a;
                    let lump_b = in_two.block_at(&two.piece, *q)? + first_b;
                    Some(([lump_a, lump_b], *p))
                })
                .collect();
            groups.sort_unstable_by_key(|(lumps, _)| *lumps);
            let strength = one.strength().min(two.strength());
            let toughness = (one.piece.substance.toughness()).min(two.piece.substance.toughness());
            let turn = Mat3::from_quat(one.rotation);
            let axis = (weld.normal != Vec3::ZERO).then(|| weld.normal.abs().max_position());
            for group in groups.chunk_by(|a, b| a.0 == b.0) {
                let patch = patch_of(group.iter().map(|(_, p)| *p), weld.share, axis);
                lattice.links.push(Link {
                    lumps: group[0].0,
                    place: Place::Between(n, [a, b]),
                    normal: turn * weld.normal,
                    ..Link::new(one, &turn, &patch, strength, toughness, axis)
                });
            }
        }
        lattice
    }

    /// Whether the ground or something indestructible is right below a box around `middle`.
    fn rests(&self, middle: Vec3, half: Vec3) -> bool {
        (self.ground && middle.y - half.y < NEAR)
            || self.solids.iter().any(|solid| {
                let (distance, normal) = solid.surface(middle);
                (distance - half.dot(normal.abs()) < NEAR && normal.y > 0.7) || distance < -PLANTED
            })
    }

    fn apply(&self, lattice: &mut Lattice, load: &Load) {
        let body = &self.bodies[load.body];
        let Some(blocks) = body.blocks.get() else {
            return;
        };
        let Some(block) = blocks.block_at(&body.piece, body.to_local(load.point)) else {
            return;
        };
        let Some(first) = lattice.first.get(&load.body) else {
            return;
        };
        let lump = first + block;
        lattice.lumps[lump].add(load.force, load.point);
    }

    /// Spreads what comes from the ground over everything that touches it. The solver only has a few
    /// contacts around the outside, and a slab that lies flat doesn't bend.
    fn apply_ground(&self, lattice: &mut Lattice, loads: &[&Load]) {
        if loads.is_empty() {
            return;
        }
        let touching: Vec<usize> = (0..lattice.lumps.len())
            .filter(|&i| {
                let lump = &lattice.lumps[i];
                self.rests(lump.middle, lump.half)
            })
            .collect();
        let force: Vec3 = loads.iter().map(|load| load.force).sum();
        let torque: Vec3 = loads.iter().map(|load| load.point.cross(load.force)).sum();
        let places = touching.iter().map(|&i| lattice.lumps[i].middle);
        let spread = Traction::new(
            places.map(|middle| (middle, 1.0, Mat3::IDENTITY)),
            force,
            torque,
        );
        let Some(spread) = spread.filter(|_| touching.len() > 3) else {
            for load in loads {
                self.apply(lattice, load);
            }
            return;
        };
        for i in touching {
            let lump = &mut lattice.lumps[i];
            lump.add(spread.at(lump.middle), lump.middle);
            // What a lump resists by itself.
            lump.torque += spread.turn;
        }
    }

    /// Works out where exactly to break what a section goes through.
    fn plan(&self, lattice: &Lattice, section: &Section) -> Break {
        let links = || section.links.iter().map(|&i| &lattice.links[i]);
        let area: f32 = links().map(|link| link.area).sum();
        let point = links().map(|link| link.centre * link.area).sum::<Vec3>() / area;
        // The front may run in steps, or all the way around something.
        let towards = section.towards_part;
        let facing: Vec3 = links()
            .map(|link| link.normal * link.area * link.normal.dot(towards).signum())
            .sum();
        let flat = facing.length() > 0.6 * area;
        let normal = facing.normalize_or(towards);

        let mut cuts: Vec<(u32, Vec<Cut>)> = Vec::new();
        let mut loosened = Vec::new();
        for link in links() {
            match link.place {
                Place::Inside(i, bounds, axis) => {
                    let body = &self.bodies[i];
                    let back = body.rotation.inverse();
                    let cut = if flat {
                        (body.to_local(point), back * normal, bounds)
                    } else {
                        let mut across = Vec3::ZERO;
                        across[axis] = 1.0;
                        (body.to_local(link.centre), across, bounds)
                    };
                    match cuts.iter_mut().find(|(id, _)| *id == body.id) {
                        Some((_, planes)) if flat => {
                            let (lo, hi) = planes[0].2;
                            planes[0].2 = (lo.min(bounds.0), hi.max(bounds.1));
                        }
                        Some((_, planes)) => planes.push(cut),
                        None => cuts.push((body.id, vec![cut])),
                    }
                }
                Place::Between(weld, [a, b]) => {
                    let weld = &self.welds[weld];
                    let (one, two) = (&self.bodies[a], &self.bodies[b]);
                    let lumps = link.lumps;
                    let in_group = |[p, q]: &&[Vec3; 2]| {
                        let block = |body: &Body, i: usize, p: Vec3| {
                            let found = body.blocks.get()?.block_at(&body.piece, p)?;
                            Some(found + lattice.first[&i])
                        };
                        block(one, a, *p) == Some(lumps[0]) && block(two, b, *q) == Some(lumps[1])
                    };
                    let points = weld.points.iter().filter(in_group);
                    loosened.extend(points.map(|[p, _]| (weld.ids, *p)));
                }
            }
        }
        // It crumbles as whatever breaks does, and welds as the weaker of the two sides.
        let first = &lattice.lumps[lattice.links[section.links[0]].lumps[0]];
        let first = &self.bodies[first.body];
        let sides = links().flat_map(|link| link.lumps);
        let mut sides: Vec<usize> = sides.map(|i| lattice.lumps[i].body).collect();
        sides.sort_unstable();
        sides.dedup();
        let version = |&i: &usize| (self.bodies[i].id, self.bodies[i].version);
        Break {
            cuts,
            versions: sides.iter().map(version).collect(),
            loosened,
            tower: first.tower,
            point,
            towards_part: towards,
            width: area.sqrt(),
            crumble: first.crumble(),
        }
    }

    /// Breaks something where [`Self::find_breaks`] said it would.
    pub fn break_apart(&mut self, failure: Break) {
        let _time = timing::span("breaking: splitting pieces");
        self.effects.push(Effect::Crack {
            tower: failure.tower,
            point: failure.point,
            normal: failure.towards_part,
            reach: failure.width * 0.5,
            chunks: chunks::count_for(2.0 * failure.width * failure.width),
        });
        for weld in &mut self.welds {
            let gone = |p: Vec3| {
                let same = |(ids, q): &&([u32; 2], Vec3)| *ids == weld.ids && *q == p;
                failure.loosened.iter().find(same).is_some()
            };
            weld.points.retain(|[p, _]| !gone(*p));
        }
        self.welds.retain(|weld| !weld.points.is_empty());
        let loosened = failure.loosened.iter().flat_map(|(ids, _)| *ids);
        self.disturbed.extend(loosened);

        let mut pieces = Vec::new();
        for (id, planes) in failure.cuts {
            let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            self.crack_cost += self.bodies[i].piece.grid.len() as f32;
            self.bodies[i].crack_pause = CRACK_PAUSE;
            let area = self.bodies[i].bounds();
            pieces.push(id);
            self.carve(i, area, &mut pieces, |body| {
                let mut removed = false;
                for (point, normal, bounds) in planes {
                    removed |= body.piece.carve_crack(point, normal, bounds);
                }
                removed
            });
        }
        let (point, towards) = (failure.point, failure.towards_part);
        self.crumble(&pieces, point, towards, failure.width, failure.crumble);
    }

    /// Breaks up what is right beside a fresh break, on the side that `towards` points to. `pieces`
    /// are the bodies that it left, `width` is how wide it was, and `crumble` is 0 to 1.
    pub fn crumble(
        &mut self,
        pieces: &[u32],
        point: Vec3,
        towards: Vec3,
        width: f32,
        crumble: f32,
    ) {
        let room = self.room_for_rubble();
        let cracks = ((crumble * MOST_CRACKS).round() as usize).min(room);
        if cracks == 0 {
            return;
        }
        let probe = point + towards * width * 0.5;
        let distance = |b: &Body| b.piece.distance(b.to_local(probe));
        let beside = self
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| pieces.contains(&b.id) && !b.is_scoop())
            .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)));
        let Some((i, body)) = beside.filter(|(_, b)| distance(b) < width) else {
            return;
        };
        let least = 2.0 * body.piece.least_volume() * body.piece.density;
        // The bits are about as big as the break is wide, and too small to keep if that is narrow.
        let bit = maths::powi(width, 3) * body.piece.density;
        if body.piece.mass < 2.0 * least || bit < least {
            return;
        }
        let old = self.bodies.swap_remove(i);
        let (probe, away) = (old.to_local(probe), old.rotation.inverse() * towards);
        let mut chunks = vec![(old.piece.clone(), Vec3::ZERO)];
        let mut cost = 0;
        for n in 0..cracks {
            let random = |k: u32| random(old.id, n as u32 * 4 + k);
            // Always the one closest to the break, so that the bits get bigger further away.
            let near = |(piece, com): &(Piece, Vec3)| piece.distance(probe - *com);
            let next = (0..chunks.len())
                .filter(|&i| chunks[i].0.mass > 2.0 * least)
                .min_by(|&a, &b| near(&chunks[a]).total_cmp(&near(&chunks[b])));
            let Some(next) = next else {
                break;
            };
            let (piece, com) = chunks.swap_remove(next);
            cost += piece.grid.len();
            let tilt = Vec3::new(random(0), random(1), random(2)) - 0.5;
            let size = piece.size();
            // First off the long rest, and then across whatever is longest.
            let (at, normal) = if n == 0 && size.max_element() > 3.0 * width {
                (probe - com + away * width * (0.6 + 0.8 * random(3)), away)
            } else {
                let long = size.max_position();
                let mut normal = Vec3::ZERO;
                normal[long] = 1.0;
                let off = (random(3) - 0.5) * 0.3 * size[long];
                (piece.box_centre() + normal * off, normal)
            };
            let halves = piece.crack(at, (normal + tilt * 0.8).normalize());
            chunks.extend(halves.into_iter().map(|(half, shift)| (half, com + shift)));
            if cost > CRUMBLE_BUDGET {
                break;
            }
        }
        self.crack_cost += cost as f32;
        self.replace(old, chunks, &mut Vec::new());
    }
}

/// A number from 0 to 1 that is different every time, but the same whenever a collapse is repeated.
fn random(id: u32, n: u32) -> f32 {
    let mut h = id.wrapping_mul(0x9E37_79B1) ^ n.wrapping_mul(0x85EB_CA77) ^ 0x5bd1_e995;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// How a push at the contacts makes a loose thing move faster, in units of gravity.
struct Push {
    centre: Vec3,
    sped_up: Vec3,
    spun_up: Vec3,
}

impl Push {
    fn at(&self, p: Vec3) -> Vec3 {
        self.sped_up + self.spun_up.cross(p - self.centre)
    }
}

impl Lump {
    fn add(&mut self, force: Vec3, at: Vec3) {
        self.force += force;
        self.torque += at.cross(force);
    }
}

impl Link {
    fn new(
        body: &Body,
        turn: &Mat3,
        patch: &Patch,
        strength: f32,
        toughness: f32,
        axis: Option<usize>,
    ) -> Self {
        let [u, v] = match axis {
            Some(axis) => [(axis + 1) % 3, (axis + 2) % 3],
            None => [0, 2],
        };
        Self {
            lumps: [0; 2],
            place: Place::Between(0, [0; 2]),
            centre: body.position + *turn * patch.centre,
            normal: Vec3::ZERO,
            edges: [u, v].map(|i| turn.col(i) * patch.half[i]),
            area: patch.area,
            capacity: patch.area * strength,
            spread: patch.spread,
            turn: *turn,
            toughness,
        }
    }

    /// How it resists being turned about its own middle, for a capacity of 1.
    fn own_inertia(&self) -> Mat3 {
        let s = self.spread;
        let own = Mat3::from_diagonal(Vec3::new(s.y + s.z, s.x + s.z, s.x + s.y));
        self.turn * own * self.turn.transpose()
    }

    /// How much of what it can carry it does carry, at the worst of its corners. `side` is 1 if the
    /// part that is being carried is that of the second lump, and -1 otherwise.
    fn overload(&self, traction: &Traction, side: f32) -> f32 {
        let mut worst = 0.0f32;
        for (u, v) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            let t = traction.at(self.centre + self.edges[0] * u + self.edges[1] * v);
            let pull = t.dot(self.normal) * side;
            let shear = (t - self.normal * t.dot(self.normal)).length() / SHEAR;
            let direct = if pull > 0.0 {
                pull / self.toughness
            } else {
                -pull
            };
            worst = worst.max(direct).max(shear);
        }
        worst
    }
}

/// How a force and a moment are spread over a section that stays flat. It gives the force per unit of
/// capacity at each point of it.
struct Traction {
    centre: Vec3,
    direct: Vec3,
    turn: Vec3,
}

impl Traction {
    /// The section consists of patches, each with its middle, what it can carry, and its inertia
    /// about its own middle for each unit of that. The moment is about the origin.
    fn new(
        patches: impl Iterator<Item = (Vec3, f32, Mat3)> + Clone,
        force: Vec3,
        torque: Vec3,
    ) -> Option<Self> {
        let (mut total, mut sum) = (0.0, Vec3::ZERO);
        for (p, capacity, _) in patches.clone() {
            total += capacity;
            sum += p * capacity;
        }
        if total <= 0.0 {
            return None;
        }
        let centre = sum / total;
        let mut inertia = Mat3::ZERO;
        for (p, capacity, own) in patches {
            let r = p - centre;
            let outer = Mat3::from_cols(r * r.x, r * r.y, r * r.z);
            inertia +=
                (Mat3::from_diagonal(Vec3::splat(r.length_squared())) - outer + own) * capacity;
        }
        let turn = inertia.inverse() * (torque - centre.cross(force));
        turn.is_finite().then_some(Self {
            centre,
            direct: force / total,
            turn,
        })
    }

    fn at(&self, p: Vec3) -> Vec3 {
        self.direct + self.turn.cross(p - self.centre)
    }
}

/// The patch that some points of a weld stand for, each with an area of `share`.
fn patch_of(points: impl Iterator<Item = Vec3>, share: f32, axis: Option<usize>) -> Patch {
    let (mut count, mut sum, mut squares) = (0.0, Vec3::ZERO, Vec3::ZERO);
    for p in points {
        count += 1.0;
        sum += p;
        squares += p * p;
    }
    let centre = sum / count;
    let mut across = Vec3::ONE;
    if let Some(axis) = axis {
        across[axis] = 0.0;
    }
    // Each point stands for a small square around it.
    let spread = (squares / count - centre * centre + share / 12.0).max(Vec3::ZERO) * across;
    Patch {
        area: count * share,
        centre,
        spread,
        half: (spread * 3.0).map(f32::sqrt),
    }
}

/// Numbers sorted into a row of buckets, all in one list.
struct Buckets {
    starts: Vec<u32>,
    all: Vec<u32>,
}

impl Buckets {
    /// Each entry has its bucket and a number. They keep their order.
    fn new<I: Iterator<Item = (usize, u32)>>(count: usize, entries: impl Fn() -> I) -> Self {
        let mut starts = vec![0; count + 1];
        for (bucket, _) in entries() {
            starts[bucket + 1] += 1;
        }
        for i in 1..starts.len() {
            starts[i] += starts[i - 1];
        }
        let mut next = starts.clone();
        let mut all = vec![0; starts[count] as usize];
        for (bucket, number) in entries() {
            all[next[bucket] as usize] = number;
            next[bucket] += 1;
        }
        Self { starts, all }
    }

    fn get(&self, bucket: usize) -> &[u32] {
        &self.all[self.starts[bucket] as usize..self.starts[bucket + 1] as usize]
    }
}

/// What the part of a lattice that is ahead of the front adds up to.
#[derive(Clone, Copy)]
struct Ahead {
    force: Vec3,
    torque: Vec3,
    mass: f32,
    rooted: bool,
}

impl Lattice {
    /// Has to come before sweeps, once all links are there.
    fn prepare(&mut self, density: f32, tipping: bool) {
        (self.density, self.tipping) = (density, tipping);
        let toughness = self.links.iter().map(|link| link.toughness);
        self.toughness = toughness.fold(1.0, f32::min);
        let ends = |link: &Link| link.lumps.map(|i| i as u32);
        self.ends = self.links.iter().map(ends).collect();
    }

    /// The smallest distance between lumps along each axis, for sweeps that don't step over any.
    fn spacing(&self, world: &World, axes: Mat3) -> Vec3 {
        let mut spacing = Vec3::splat(f32::INFINITY);
        for &i in self.first.keys() {
            let body = &world.bodies[i];
            let Some(blocks) = body.blocks.get() else {
                continue;
            };
            // Joined bodies are usually square to each other, but which axis is which can differ.
            let turn = (axes.transpose() * Mat3::from_quat(body.rotation)).abs();
            for own in 0..3 {
                let joined = blocks.size[own] < body.piece.size()[own] * 0.9;
                if joined {
                    let axis = turn.col(own).max_position();
                    spacing[axis] = spacing[axis].min(blocks.size[own]);
                }
            }
        }
        spacing.map(|s| if s.is_finite() { s * 0.999 } else { 4.0 })
    }

    fn levels_along(&self, along: Vec3, spacing: f32) -> Vec<u32> {
        let place = |lump: &Lump| lump.middle.dot(along);
        let start = self.lumps.iter().map(place).fold(f32::INFINITY, f32::min);
        let level = |lump: &Lump| ((place(lump) - start) / spacing + 0.01) as u32;
        self.lumps.iter().map(level).collect()
    }

    /// The number of links between each lump and the ground, or for something loose, the lump that is
    /// pushed the hardest.
    fn levels_from_ground(&self) -> Vec<u32> {
        let mut levels = vec![u32::MAX; self.lumps.len()];
        let mut reached: Vec<usize> = (0..self.lumps.len())
            .filter(|&i| self.lumps[i].rooted)
            .collect();
        if reached.is_empty() {
            let pushed = |i: &usize| self.lumps[*i].force.length_squared();
            reached.extend((0..self.lumps.len()).max_by(|a, b| pushed(a).total_cmp(&pushed(b))));
        }
        let beside = Buckets::new(self.lumps.len(), || {
            let both = |&[a, b]: &[u32; 2]| [(a as usize, b), (b as usize, a)];
            self.ends.iter().flat_map(both)
        });
        for &i in &reached {
            levels[i] = 0;
        }
        let mut done = 0;
        while let Some(&i) = reached.get(done) {
            done += 1;
            for &j in beside.get(i) {
                let j = j as usize;
                if levels[j] == u32::MAX {
                    levels[j] = levels[i] + 1;
                    reached.push(j);
                }
            }
        }
        // Can't be reached, so there is nothing to look at.
        levels
            .iter()
            .map(|&l| if l == u32::MAX { 0 } else { l })
            .collect()
    }

    /// Moves a front down from the highest level to the lowest, and keeps the most overloaded section
    /// that it finds in `worst`, if it is over `limit`. Parts have to have a mass of at least `least` to count.
    fn sweep(&self, levels: &[u32], limit: f32, least: f32, worst: &mut Option<Section>) {
        let top = levels.iter().copied().max().unwrap_or(0) as usize;
        // The links that the front cuts through at each level, and those with both ends ahead of it from
        // there on.
        let span = |ends: &[u32; 2]| {
            let [a, b] = ends.map(|i| levels[i as usize] as usize);
            (a.min(b), a.max(b))
        };
        let spans = || self.ends.iter().map(span).enumerate();
        let within = Buckets::new(top + 1, || spans().map(|(n, (low, _))| (low, n as u32)));
        let crossing = Buckets::new(top + 1, || {
            spans()
                .flat_map(|(n, (low, high))| (low + 1..=high).map(move |level| (level, n as u32)))
        });

        // Which lumps are joined ahead of the front, as a forest whose roots hold the sums.
        let mut parent: Vec<u32> = (0..self.lumps.len() as u32).collect();
        let mut parts: Vec<Ahead> = self.lumps.iter().map(Ahead::of).collect();
        let total: f32 = self.lumps.iter().map(|lump| lump.mass).sum();
        let loose = !self.lumps.iter().any(|lump| lump.rooted);
        let mut cut: Vec<(u32, u32)> = Vec::new();
        for level in (1..=top).rev() {
            for &n in within.get(level) {
                let [a, b] = self.ends[n as usize].map(|i| i as usize);
                let (a, b) = (root(&mut parent, a), root(&mut parent, b));
                if a != b {
                    parent[b] = a as u32;
                    parts[a] = parts[a].with(&parts[b]);
                }
            }
            cut.clear();
            for &n in crossing.get(level) {
                let [a, b] = self.ends[n as usize].map(|i| i as usize);
                let ahead = if levels[a] as usize >= level { a } else { b };
                let part = root(&mut parent, ahead);
                if !parts[part].rooted {
                    cut.push((part as u32, n));
                }
            }
            cut.sort_unstable();
            for links in cut.chunk_by(|x, y| x.0 == y.0) {
                let part = &parts[links[0].0 as usize];
                let smaller = if loose {
                    part.mass.min(total - part.mass)
                } else {
                    part.mass
                };
                let area: f32 = links
                    .iter()
                    .map(|&(_, n)| self.links[n as usize].area)
                    .sum();
                let volume = smaller / self.density;
                if smaller < least || volume < NARROW * maths::powf(area, 1.5) {
                    continue;
                }
                let patches = links.iter().map(|&(_, n)| {
                    let link = &self.links[n as usize];
                    (link.centre, link.capacity, link.own_inertia())
                });
                let Some(traction) = Traction::new(patches, part.force, part.torque) else {
                    continue;
                };
                let limit = worst.as_ref().map_or(limit, |worst| worst.overload);
                // Nearly all of them are far from breaking, which is quick to see.
                let reach = links.iter().map(|&(_, n)| {
                    let link = &self.links[n as usize];
                    link.centre.distance(traction.centre)
                        + link.edges[0].length()
                        + link.edges[1].length()
                });
                let reach = reach.fold(0.0, f32::max);
                let most = traction.direct.length() + traction.turn.length() * reach;
                if most <= limit * SHEAR.min(self.toughness) {
                    continue;
                }
                let side = |link: &Link| {
                    if levels[link.lumps[1]] as usize >= level {
                        1.0
                    } else {
                        -1.0
                    }
                };
                if self.tipping {
                    let push = -part.force.dot(self.away(links, side));
                    if push > part.force.length() * PRESSED {
                        continue;
                    }
                }
                let overload = links
                    .iter()
                    .map(|&(_, n)| &self.links[n as usize])
                    .map(|link| link.overload(&traction, side(link)))
                    .fold(0.0, f32::max);
                if overload <= limit {
                    continue;
                }
                let ahead = self.away(links, side);
                let is_smaller = !loose || part.mass * 2.0 <= total;
                *worst = Some(Section {
                    overload,
                    links: links.iter().map(|&(_, n)| n as usize).collect(),
                    towards_part: if is_smaller { ahead } else { -ahead },
                });
            }
        }
    }

    /// The way across a section, to the part ahead of the front.
    fn away(&self, links: &[(u32, u32)], side: impl Fn(&Link) -> f32) -> Vec3 {
        let across = |&(_, n): &(u32, u32)| {
            let link = &self.links[n as usize];
            let [near, far] = link.lumps.map(|i| self.lumps[i].middle);
            let way = if link.normal == Vec3::ZERO {
                (far - near).normalize_or_zero()
            } else {
                link.normal
            };
            way * side(link) * link.area
        };
        links.iter().map(across).sum::<Vec3>().normalize_or(Vec3::Y)
    }
}

impl Ahead {
    fn of(lump: &Lump) -> Self {
        Self {
            force: lump.force,
            torque: lump.torque,
            mass: lump.mass,
            rooted: lump.rooted,
        }
    }

    fn with(&self, other: &Self) -> Self {
        Self {
            force: self.force + other.force,
            torque: self.torque + other.torque,
            mass: self.mass + other.mass,
            rooted: self.rooted || other.rooted,
        }
    }
}

fn root(parent: &mut [u32], mut i: usize) -> usize {
    while parent[i] as usize != i {
        parent[i] = parent[parent[i] as usize];
        i = parent[i] as usize;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        level::BoxShape,
        structure::{
            Block as Shape,
            tests::{from_glb, run},
        },
        substance::Substance,
        surface_style::SurfaceStyles,
    };
    use glam::Quat;

    fn shape(centre: Vec3, size: Vec3) -> Shape {
        Shape {
            shape: BoxShape {
                centre,
                size,
                rotation: Quat::IDENTITY,
                round: false,
            },
            mesh: None,
            keep_skin: false,
            opaque: true,
            substance: Substance::Concrete,
            density: None,
            style: SurfaceStyles::default(),
            hinge: None,
            unbreakable: false,
            flammable: 0.0,
            is_leafy: false,
            attached_to: None,
            elastic: None,
            cell: 0.5,
            strength: None,
            crumble: Some(0.0),
            friction: None,
            surface_friction: None,
            imprint: None,
            bonds: Default::default(),
            inset: false,
        }
    }

    /// A column with a heavy box beside it, on an arm that is 6 m long and this high and wide.
    fn with_arm(thickness: f32) -> World {
        let mut world = World::default();
        let arm = Vec3::new(6.0, thickness, thickness);
        world.build(
            &[
                shape(Vec3::new(0.0, 30.0, 0.0), Vec3::new(16.0, 60.0, 16.0)),
                shape(Vec3::new(11.0, 40.0, 0.0), arm),
                shape(Vec3::new(24.0, 40.0, 0.0), Vec3::splat(20.0)),
            ],
            &[],
        );
        world
    }

    fn standing(world: &World) -> usize {
        world.bodies.iter().filter(|b| b.anchored).count()
    }

    /// How much a standing building carries, as a share of what it can. Looks only at the cluster of
    /// this body.
    fn overload(world: &World, body: usize) -> f32 {
        let members = world.members(world.bodies[body].cluster);
        let mut lattice = world.lattice(&members, true);
        for lump in &mut lattice.lumps {
            lump.add(Vec3::NEG_Y * lump.mass, lump.centre);
        }
        lattice.prepare(1.0, false);
        let mut worst = None;
        for along in [Vec3::X, Vec3::Y, Vec3::Z] {
            for along in [along, -along] {
                let levels = lattice.levels_along(along, 1.99);
                lattice.sweep(&levels, 0.0, 0.0, &mut worst);
            }
        }
        lattice.sweep(&lattice.levels_from_ground(), 0.0, 0.0, &mut worst);
        worst.map_or(0.0, |section: Section| section.overload)
    }

    /// Checked against beam theory: a load of 8000 at 13 m from a neck of 4 x 4 m, plus the arm.
    #[test]
    fn leverage_is_worked_out_as_for_a_beam() {
        let world = with_arm(4.0);
        let moment = 8000.0 * 16.0 + 96.0 * 3.0;
        let expected = moment * 6.0 / maths::powi(4.0f32, 3) / (14_000.0 * 0.4);
        let found = overload(&world, 0);
        assert!((found / expected - 1.0).abs() < 0.15, "{found} {expected}");
    }

    #[test]
    fn a_side_arm_breaks_once_its_neck_is_too_thin() {
        let mut world = with_arm(10.0);
        assert_eq!(standing(&world), 3);
        run(&mut world, 1.0);
        assert_eq!(standing(&world), 3);
        // Off the top of the arm and off the bottom.
        for y in [36.0, 44.0] {
            run(&mut world, 0.5);
            assert_eq!(standing(&world), 3);
            let mut shot = world.launch(Vec3::new(11.0, y, 30.0), Vec3::NEG_Z, 3.0, 60.0);
            while !shot.finished() {
                world.advance_shot(&mut shot, 5.0);
            }
        }
        run(&mut world, 0.5);
        let column = |b: &&Body| b.anchored && b.tower == 0;
        assert_eq!(world.bodies.iter().filter(column).count(), 1);
        assert!(world.bodies.iter().all(|b| b.tower != 2 || !b.anchored));
        run(&mut world, 5.0);
        let fell = world.bodies.iter().filter(|b| b.tower == 2);
        assert!(fell.map(|b| b.position.y).all(|y| y < 20.0));
    }

    /// Lays a slab of 40 x 8 m across two posts, with notches in it of this depth from both sides.
    fn on_posts(crumble: f32, notch: f32) -> World {
        let mut world = World::default();
        for x in [-17.0, 17.0] {
            world.add_tower(x, 0.0, Vec3::new(4.0, 6.0, 8.0), 0.0);
        }
        let mut slab = Piece::cuboid(Vec3::new(40.0, 4.0, 8.0));
        for z in [-4.0, 4.0] {
            let half = Vec3::new(1.0, 4.0, notch);
            slab.carve_box(Vec3::new(3.0, 0.0, z), Quat::IDENTITY, half);
        }
        slab.recentre();
        let i = world.place(slab, Vec3::new(0.0, 8.05, 0.0), Quat::IDENTITY, false);
        world.bodies[i].crumble = Some(crumble);
        world.bodies[i].strength = Some(700.0);
        world
    }

    #[test]
    fn a_fallen_slab_breaks_at_its_neck_and_nowhere_else() {
        let slabs = |world: &World| world.bodies.iter().filter(|b| b.tower == 2).count();
        let mut whole = on_posts(0.0, 0.0);
        run(&mut whole, 3.0);
        assert_eq!(slabs(&whole), 1);
        let mut notched = on_posts(0.0, 3.0);
        run(&mut notched, 1.0);
        assert_eq!(slabs(&notched), 2);
        let sizes = notched.bodies.iter().filter(|b| b.tower == 2);
        let mut sizes: Vec<f32> = sizes.map(|b| b.piece.size().x).collect();
        sizes.sort_by(f32::total_cmp);
        assert!((14.0..19.0).contains(&sizes[0]), "{sizes:?}");
        // The same break, but in more pieces.
        let mut crumbly = on_posts(1.0, 3.0);
        run(&mut crumbly, 1.0);
        assert!(slabs(&crumbly) > 4, "{}", slabs(&crumbly));
        let mass = |world: &World| world.bodies.iter().map(|b| b.piece.mass).sum::<f32>();
        assert!(mass(&crumbly) > 0.9 * mass(&notched));
    }

    #[test]
    fn a_thin_slab_can_lie_flat_and_fall_freely() {
        let mut world = World::default();
        let slab = Piece::cuboid(Vec3::new(60.0, 1.0, 60.0));
        world.place(slab, Vec3::new(0.0, 1.0, 0.0), Quat::IDENTITY, false);
        let slab = Piece::cuboid(Vec3::new(60.0, 1.0, 60.0));
        world.place(slab, Vec3::new(200.0, 300.0, 0.0), Quat::IDENTITY, false);
        run(&mut world, 3.0);
        assert_eq!(world.bodies.len(), 2);
    }

    #[test]
    fn a_leaning_beam_breaks_at_its_neck_whatever_its_angle() {
        for (notch, angle) in [(0.0, 0.6f32), (3.0, 0.6), (3.0, 0.9)] {
            let mut world = World::default();
            // It leans on the top edge of this.
            let height = 34.0 * maths::sin(angle);
            let x = 34.0 * maths::cos(angle);
            world.add_tower(x + 3.0, 0.0, Vec3::new(6.0, height, 16.0), 0.0);
            let mut beam = Piece::cuboid(Vec3::new(40.0, 4.0, 8.0));
            for z in [-4.0, 4.0] {
                let half = Vec3::new(1.0, 4.0, notch);
                beam.carve_box(Vec3::new(-2.0, 0.0, z), Quat::IDENTITY, half);
            }
            beam.recentre();
            let turn = Quat::from_rotation_z(angle);
            let middle = turn * Vec3::new(20.0, 2.0, 0.0) + Vec3::Y * 0.1;
            let i = world.place(beam, middle, turn, false);
            world.bodies[i].strength = Some(700.0);
            world.bodies[i].crumble = Some(0.0);
            run(&mut world, 1.0);
            let beams = world.bodies.iter().filter(|b| b.tower == 1).count();
            assert_eq!(beams, if notch > 0.0 { 2 } else { 1 }, "{notch} {angle}");
        }
    }

    #[test]
    fn what_nobody_shot_at_is_far_from_breaking() {
        let scenes: [&[u8]; 3] = [
            include_bytes!("../tests/data/skyscraper.glb"),
            include_bytes!("../tests/data/roof-tanks.glb"),
            include_bytes!("../tests/data/small-tanks.glb"),
        ];
        for (n, scene) in scenes.into_iter().enumerate() {
            let world = from_glb(scene).0;
            for (i, body) in world.bodies.iter().enumerate() {
                if body.cluster == body.id && body.anchored {
                    let bears = overload(&world, i);
                    println!("scene {n}, building {i}: {bears:.2}");
                    assert!(bears < 0.7, "{bears} in scene {n}");
                }
            }
        }
    }
}
