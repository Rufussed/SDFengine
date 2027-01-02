//! Nets of stretchy threads, such as a spider's web: they sag, swing, catch things, and snap thread by thread.
//!
//! A thread is a single row of points, with a section between each two that is a round bar of any thickness. It only
//! pulls, and only when it is longer than at rest. Threads that cross share the point there, so a pull on one goes
//! through all of them. Unlike what is in `elastic.rs`, a thread can't be carved halfway through, and for that it costs
//! next to nothing.
//!
//! Points that touch something solid when the net is made are held by that, and pull at it. If it moves they go
//! along, and if it is shot away there, they come loose. See [`Hold`].
//!
//! - `strings/motion.rs` moves the points, and is what happens where threads touch other things.
//! - `strings/climbers.rs` is for whoever walks on them.
//! - `strings/glue.rs` lets sticky threads hold on to what touches them.
//! - `strings/cuts.rs` is what weapons do to them, and snapping.
//! - `strings/skin.rs` makes the mesh to draw.

mod climbers;
mod cuts;
mod glue;
mod motion;
mod skin;
#[cfg(test)]
mod tests;

use crate::{
    collections::HashMap,
    physics::{Body, World},
    piece::Bounds,
    timing,
};
use glam::{IVec3, Vec3};

pub use climbers::{Grasp, Load, Threads};
use glue::Bond;
pub use glue::Pull;
pub use skin::StringMesh;

/// A net has no more sections than this at first. Those of bigger ones are longer.
const MOST_SECTIONS: f32 = 1500.0;
/// Corners of edges that are closer than this are the same one, in metres.
const SAME: f32 = 0.002;
/// Points within this distance of something solid stick to it when the net is made, in metres.
const HOLDS_WITHIN: f32 = 0.05;
/// A point is let go once the material there is this much further away than it was, in metres.
const LETS_GO: f32 = 0.1;
/// What falls off the level is gone below this height.
const ABYSS: f32 = -300.0;

/// What threads are like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Silk {
    /// How hard it is to stretch, as Young's modulus in kilopascals.
    pub stiffness: f32,
    /// It snaps where it is stretched to this many times its length.
    pub tears_at: f32,
    /// Mass of a cubic metre, where concrete has 1.
    pub density: f32,
    /// In metres.
    pub thickness: f32,
    /// How much longer than the way between its ends a thread is at rest, as a share of that. Below 0 it is taut, and its
    /// halves spring apart when it is cut.
    pub slack: f32,
    /// Threads are divided into sections of about this length, in metres.
    pub section: f32,
    /// How hard something has to be pulled to come off a metre of thread, in newtons. At 0 nothing sticks to it.
    pub stickiness: f32,
}

impl Default for Silk {
    /// Strong enough that a net catches a crate of half a tonne.
    fn default() -> Self {
        Self {
            stiffness: 4000.0,
            tears_at: 3.0,
            density: crate::elastic::DENSITY,
            thickness: 0.03,
            slack: -0.06,
            section: 0.25,
            stickiness: 0.0,
        }
    }
}

/// Where the threads of a net go.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    points: Vec<Vec3>,
    /// The points by where they are, in cells of [`SAME`].
    known: HashMap<IVec3, u32>,
    /// The two points at the ends of each thread, and the number of its silk.
    threads: Vec<([u32; 2], usize)>,
    silks: Vec<Silk>,
}

impl Plan {
    /// A thread for each of these pairs of ends. Those that end in the same place are bound together there.
    pub fn new(ends: &[[Vec3; 2]], silk: Silk) -> Self {
        let mut plan = Self {
            silks: vec![silk],
            ..Default::default()
        };
        for &ends in ends {
            plan.add_thread(ends, 0);
        }
        plan
    }

    /// The number of the point that is at a place.
    fn find(&self, p: Vec3) -> Option<u32> {
        let cell = (p / SAME).floor().as_ivec3();
        // It may have been rounded into a cell next to this one.
        (0..27).find_map(|n| {
            let near = cell + IVec3::new(n % 3, n / 3 % 3, n / 9) - 1;
            let found = *self.known.get(&near)?;
            (self.points[found as usize].distance(p) < SAME).then_some(found)
        })
    }

    fn add_thread(&mut self, ends: [Vec3; 2], silk: usize) {
        let ends = ends.map(|p| {
            self.find(p).unwrap_or_else(|| {
                let number = self.points.len() as u32;
                self.points.push(p);
                self.known.insert((p / SAME).floor().as_ivec3(), number);
                number
            })
        });
        let is_known =
            |(other, _): &([u32; 2], usize)| *other == ends || *other == [ends[1], ends[0]];
        if ends[0] != ends[1] && !self.threads.iter().any(is_known) {
            self.threads.push((ends, silk));
        }
    }

    /// Whether it has a point where the other one has one too.
    pub fn meets(&self, other: &Self) -> bool {
        self.points.iter().any(|&p| other.find(p).is_some())
    }

    /// Makes one net of both. They are bound together where they meet, and each thread keeps its own silk.
    pub fn bind(&mut self, other: &Self) {
        let first = self.silks.len();
        self.silks.extend(&other.silks);
        for (ends, silk) in &other.threads {
            self.add_thread(ends.map(|n| other.points[n as usize]), first + silk);
        }
    }
}

/// What a point of a net is held by.
#[derive(Clone, Copy, Debug)]
struct Hold {
    by: Holder,
    /// Where: in the world for what can't move, or as the body sees it.
    place: Vec3,
    /// How far that was from the material when it was made.
    gap: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Holder {
    /// By its number.
    Solid(u32),
    /// By its id.
    Body(u32),
    Ground,
    /// Somebody who walks, by the id of their [`Pusher`](crate::elastic::Pusher).
    Pusher(u32),
}

/// A point of a thread.
#[derive(Clone, Copy, Debug, Default)]
struct Node {
    at: Vec3,
    /// Where it was at the start of this small step.
    before: Vec3,
    /// How far it came since. High up, `at` is too coarse to tell that from, as the small steps are tiny.
    moved: Vec3,
    velocity: Vec3,
    /// 0 for one that is held.
    inv_mass: f32,
    /// What pulls at it besides its weight, as a force.
    pulled: Vec3,
    held: Option<Hold>,
}

impl Node {
    fn shift(&mut self, by: Vec3) {
        self.moved += by;
        self.at = self.before + self.moved;
    }
}

/// A piece of thread between two points.
#[derive(Clone, Copy, Debug)]
struct Section {
    ends: [u32; 2],
    /// Its length when nothing pulls at it, in metres.
    rest: f32,
    radius: f32,
    /// The length that it got used to. See `SWALLOWS`.
    used_to: f32,
    /// The number of its silk.
    silk: usize,
    /// What sticks to it, at each of its [`samples`](motion::samples).
    stuck: [Option<Bond>; motion::SAMPLES],
}

/// A net of threads, with all that came off it.
pub struct Strings {
    pub id: u32,
    /// The number of the net in the level that it is.
    pub number: u32,
    pub asleep: bool,
    /// Goes up whenever a thread is cut or snaps.
    pub version: u32,
    silks: Vec<Silk>,
    nodes: Vec<Node>,
    sections: Vec<Section>,
    still_for: f32,
    /// The sections that somebody who walks is near.
    reached: Vec<u32>,
    /// What hangs on it, and the ids of the bodies that hold on to it.
    loads: Vec<Load>,
    climbers: Vec<u32>,
    /// How hard it pulled at those who walk in the last step, by the ids of their pushers. See
    /// [`World::pull_of_strings`].
    pulls: Vec<(u32, Pull)>,
}

impl Strings {
    /// Where its nodes are.
    pub(crate) fn node_places(&self) -> impl Iterator<Item = Vec3> {
        self.nodes.iter().map(|node| node.at)
    }

    fn new(plan: &Plan) -> Self {
        let of = |n: u32| plan.points[n as usize];
        let length = |[a, b]: [u32; 2]| of(a).distance(of(b));
        let total: f32 = plan.threads.iter().map(|(ends, _)| length(*ends)).sum();
        let node = |at: Vec3| Node {
            at,
            before: at,
            ..Default::default()
        };
        let mut nodes: Vec<Node> = plan.points.iter().copied().map(node).collect();
        let mut sections = Vec::new();
        for &(ends, number) in &plan.threads {
            let [a, b] = ends;
            let silk = &plan.silks[number];
            let most = silk.section.max(total / MOST_SECTIONS);
            let count = (length(ends) / most).ceil().max(1.0) as u32;
            let mut last = a;
            for n in 1..=count {
                let next = if n == count {
                    b
                } else {
                    nodes.push(node(of(a).lerp(of(b), n as f32 / count as f32)));
                    nodes.len() as u32 - 1
                };
                sections.push(Section {
                    ends: [last, next],
                    rest: length(ends) / count as f32 * (1.0 + silk.slack),
                    radius: silk.thickness * 0.5,
                    used_to: length(ends) / count as f32,
                    silk: number,
                    stuck: Default::default(),
                });
                last = next;
            }
        }
        let mut net = Self {
            id: 0,
            number: 0,
            asleep: false,
            version: 0,
            silks: plan.silks.clone(),
            nodes,
            sections,
            still_for: 0.0,
            reached: Vec::new(),
            loads: Vec::new(),
            climbers: Vec::new(),
            pulls: Vec::new(),
        };
        net.weigh();
        net
    }

    /// Shares out the mass of the threads, and of what hangs on them, over their points.
    fn weigh(&mut self) {
        let mut masses = vec![0.0; self.nodes.len()];
        for section in &self.sections {
            let area = std::f32::consts::PI * section.radius * section.radius;
            for n in section.ends {
                masses[n as usize] += 0.5 * section.rest * area * self.silks[section.silk].density;
            }
        }
        self.add_loads(&mut masses);
        for (node, mass) in self.nodes.iter_mut().zip(masses) {
            node.inv_mass = if node.held.is_some() || mass <= 0.0 {
                0.0
            } else {
                1.0 / mass
            };
        }
    }

    fn places(&self, section: &Section) -> [Vec3; 2] {
        section.ends.map(|n| self.nodes[n as usize].at)
    }

    /// A box around it.
    pub fn bounds(&self) -> Bounds {
        let first = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let nodes = self.nodes.iter();
        nodes.fold(first, |(lo, hi), node| (lo.min(node.at), hi.max(node.at)))
    }

    /// How many points and sections it has.
    pub fn count(&self) -> (usize, usize) {
        (self.nodes.len(), self.sections.len())
    }

    /// How many of its points are held by something.
    pub fn count_held(&self) -> usize {
        self.nodes.iter().filter(|n| n.held.is_some()).count()
    }

    pub fn wake(&mut self) {
        self.asleep = false;
        self.still_for = 0.0;
    }

    /// The nearest place on any thread to a point, if that is closer than `reach`, and how far it is from the surface.
    pub fn nearest(&self, p: Vec3, reach: f32) -> Option<(f32, Vec3)> {
        let near = self.sections.iter().filter_map(|section| {
            let [a, b] = self.places(section);
            let share = (p - a).dot(b - a) / (b - a).length_squared().max(1e-12);
            let at = a.lerp(b, share.clamp(0.0, 1.0));
            let far = at.distance(p) - section.radius;
            (far < reach).then_some((far, at))
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Whether a body lies on it, or hangs from it.
    fn carries(&self, body: &Body) -> bool {
        const REACH: f32 = 0.03;
        let holder = Holder::Body(body.id);
        if (self.nodes.iter()).any(|n| n.held.is_some_and(|hold| hold.by == holder))
            || self.bonds().any(|bond| bond.by == holder)
        {
            return true;
        }
        let (lo, hi) = body.bounds();
        self.sections.iter().any(|section| {
            motion::samples(self.places(section)).any(|(p, _)| {
                let reach = section.radius + REACH;
                p.cmpgt(lo - reach).all()
                    && p.cmplt(hi + reach).all()
                    && motion::surface_of(body, body.to_local(p), reach).is_some()
            })
        })
    }

    /// Whether somebody who walks is near it.
    pub(crate) fn is_reached(&self) -> bool {
        !self.reached.is_empty()
    }
}

impl World {
    /// Hangs up a net. It is held wherever it touches something that is there already.
    pub fn add_strings(&mut self, plan: &Plan, number: u32) -> u32 {
        let mut net = Strings::new(plan);
        for node in &mut net.nodes {
            node.held = self.hold_at(node.at, HOLDS_WITHIN);
        }
        net.weigh();
        (net.id, net.number) = (self.next_id(), number);
        self.strings.push(net);
        self.next_id - 1
    }

    /// What is there to hold on to within reach of a place. What can't move comes first.
    fn hold_at(&self, at: Vec3, reach: f32) -> Option<Hold> {
        for (n, solid) in self.solids.iter().enumerate() {
            let gap = solid.surface(at).0;
            if gap < reach {
                return Some(Hold {
                    by: Holder::Solid(n as u32),
                    place: at,
                    gap,
                });
            }
        }
        let near = self.bodies.iter().filter_map(|body| {
            let (lo, hi) = body.bounds();
            if (lo - reach).cmpgt(at).any() || (hi + reach).cmplt(at).any() {
                return None;
            }
            let place = body.to_local(at);
            let gap = body.piece.distance(place);
            (gap < reach).then_some(Hold {
                by: Holder::Body(body.id),
                place,
                gap,
            })
        });
        near.min_by(|a, b| a.gap.total_cmp(&b.gap))
    }

    /// Gives the points that were held by a body that broke to the chunks that they are on. Each chunk comes with its
    /// position relative to the old centre of mass.
    pub(crate) fn pass_on_strings(&mut self, old: u32, chunks: &[(u32, Vec3)]) {
        let bodies = &self.bodies;
        for net in &mut self.strings {
            let mut changed = false;
            for node in &mut net.nodes {
                let Some(hold) = node.held.filter(|hold| hold.by == Holder::Body(old)) else {
                    continue;
                };
                changed = true;
                let gaps = chunks.iter().filter_map(|&(id, shift)| {
                    let chunk = bodies.iter().find(|b| b.id == id)?;
                    Some((chunk.piece.distance(hold.place - shift), id, shift))
                });
                let nearest = gaps.min_by(|a, b| a.0.total_cmp(&b.0));
                let nearest = nearest.filter(|(gap, ..)| *gap < hold.gap.max(0.0) + LETS_GO);
                node.held = nearest.map(|(_, id, shift)| Hold {
                    by: Holder::Body(id),
                    place: hold.place - shift,
                    gap: hold.gap,
                });
            }
            changed |= net.pass_on_bonds(bodies, old, chunks);
            if changed {
                net.weigh();
                net.wake();
            }
        }
    }

    /// Whether a thread is within reach of a ball.
    pub(crate) fn touches_string(&self, p: Vec3, reach: f32) -> bool {
        self.strings.iter().any(|net| {
            let (lo, hi) = net.bounds();
            (lo - reach).cmple(p).all()
                && (hi + reach).cmpge(p).all()
                && net.nearest(p, reach).is_some()
        })
    }

    /// Whether a body lies on a net, or hangs from one.
    pub(crate) fn leans_on_strings(&self, body: &Body) -> bool {
        self.strings.iter().any(|net| net.carries(body))
    }

    /// Moves all nets by one step, and pushes what they touch. Comes before the bodies move.
    pub(crate) fn step_strings(&mut self, dt: f32) {
        let _time = timing::span("webs");
        if self.strings.is_empty() {
            return;
        }
        let mut nets = std::mem::take(&mut self.strings);
        for net in &mut nets {
            if net.let_go(&self.bodies) | net.snap() {
                self.wake_on(net);
            }
        }
        nets.retain(|net| !net.sections.is_empty());
        self.move_strings(&mut nets, dt);
        self.strings = nets;
    }

    /// Wakes everything that a net carries, as it may not carry it any longer.
    fn wake_on(&mut self, net: &Strings) {
        let carried = (self.bodies.iter()).filter(|b| b.asleep && !b.anchored && net.carries(b));
        let clusters: Vec<u32> = carried.map(|b| b.cluster).collect();
        for cluster in clusters {
            self.wake_cluster(cluster);
        }
    }
}
