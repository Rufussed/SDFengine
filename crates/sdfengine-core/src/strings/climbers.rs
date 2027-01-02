//! Threads as something to climb on. Whoever can grip a thread finds one to hold on to here, can follow where that goes
//! from then on, and hangs its weight on it, so that the net sags and swings under it.
//!
//! How somebody climbs isn't known here. All that counts is where they hold on, and how much hangs from there.

use super::Strings;
use crate::physics::World;
use glam::Vec3;

/// Once a net was cut, a place on a thread is looked for again no further away than this, in metres.
const SLIPS: f32 = 0.2;
/// Something that hangs from a sleeping net wakes it once it changes by this share of its weight.
const NOTICES: f32 = 0.02;

/// A place on a thread that somebody holds on to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grasp {
    /// The id of the net.
    pub net: u32,
    /// Where that is in the world, and which way the thread runs there.
    pub at: Vec3,
    pub along: Vec3,
    /// The number of the section, how far along that it is, from 0 to 1, and for which version of the net that is right.
    section: u32,
    share: f32,
    version: u32,
}

/// What hangs from a thread.
#[derive(Clone, Copy, Debug)]
pub struct Load {
    pub grasp: Grasp,
    /// 1 is a cubic metre of concrete.
    pub mass: f32,
    /// What pulls at it besides the weight of that.
    pub force: Vec3,
}

/// The threads near somebody who climbs.
#[derive(Default)]
pub struct Threads(Vec<(Grasp, [Vec3; 2])>);

/// Where two straight lines between two points each come closest to each other, as a share of their lengths.
fn closest([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> (f32, f32) {
    let (u, v, w) = (b - a, d - c, a - c);
    let (uu, uv, vv) = (u.length_squared(), u.dot(v), v.length_squared());
    let (uw, vw) = (u.dot(w), v.dot(w));
    let onto = |top: f32, bottom: f32| {
        if bottom > 1e-9 {
            (top / bottom).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let s = onto(uv * vw - vv * uw, uu * vv - uv * uv);
    let t = onto(vw + s * uv, vv);
    (onto(t * uv - uw, uu), t)
}

impl Threads {
    /// All that come this close to a place.
    pub fn near(world: &World, at: Vec3, reach: f32) -> Self {
        let mut found = Vec::new();
        for net in &world.strings {
            let (lo, hi) = net.bounds();
            if at.distance(at.clamp(lo, hi)) > reach {
                continue;
            }
            for (n, section) in net.sections.iter().enumerate() {
                let ends = net.places(section);
                let share = closest([at; 2], ends).1;
                if at.distance(ends[0].lerp(ends[1], share)) < reach {
                    found.push((net.grasp(n as u32, share), ends));
                }
            }
        }
        Self(found)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The places on them that are within `reach` of a straight way, and how far each is from that. The closest comes first.
    pub fn along(&self, way: [Vec3; 2], reach: f32) -> Vec<(f32, Grasp)> {
        let found = self.0.iter().filter_map(|&(grasp, ends)| {
            let (s, t) = closest(way, ends);
            let at = ends[0].lerp(ends[1], t);
            let far = at.distance(way[0].lerp(way[1], s));
            let grasp = Grasp {
                at,
                share: t,
                ..grasp
            };
            (far < reach).then_some((far, grasp))
        });
        let mut found: Vec<(f32, Grasp)> = found.collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    }
}

impl Strings {
    fn grasp(&self, section: u32, share: f32) -> Grasp {
        let [a, b] = self.places(&self.sections[section as usize]);
        Grasp {
            net: self.id,
            at: a.lerp(b, share),
            along: (b - a).normalize_or(Vec3::X),
            section,
            share,
            version: self.version,
        }
    }

    /// Where a place on one of these threads is by now, or nothing if the thread is gone there.
    pub fn follow(&self, grasp: &Grasp) -> Option<Grasp> {
        if grasp.version == self.version {
            return Some(self.grasp(grasp.section, grasp.share));
        }
        let near = self.sections.iter().enumerate().map(|(n, section)| {
            let ends = self.places(section);
            let share = closest([grasp.at; 2], ends).1;
            (
                grasp.at.distance(ends[0].lerp(ends[1], share)),
                n as u32,
                share,
            )
        });
        let (far, section, share) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
        (far < SLIPS).then(|| self.grasp(section, share))
    }

    /// Hangs these on it instead of whatever hung there. Also see [`World::hang_on_strings`].
    fn bear(&mut self, loads: Vec<Load>, climbers: Vec<u32>) {
        self.climbers = climbers;
        if loads.is_empty() && self.loads.is_empty() {
            return;
        }
        let is_same = |(a, b): (&Load, &Load)| {
            a.grasp.section == b.grasp.section
                && (a.grasp.share - b.grasp.share).abs() < NOTICES
                && (a.mass - b.mass).abs() < NOTICES * b.mass
                && a.force.distance(b.force) < 10.0 * NOTICES * b.mass
        };
        let is_same = loads.len() == self.loads.len() && loads.iter().zip(&self.loads).all(is_same);
        if is_same && self.asleep {
            return;
        }
        self.loads = loads;
        self.weigh();
        if !is_same {
            self.wake();
        }
    }

    /// Adds what hangs on it to the masses of its points, and to what pulls at them.
    pub(super) fn add_loads(&mut self, masses: &mut [f32]) {
        for node in &mut self.nodes {
            node.pulled = Vec3::ZERO;
        }
        for load in &self.loads {
            let Some(grasp) = self.follow(&load.grasp) else {
                continue;
            };
            let ends = self.sections[grasp.section as usize].ends;
            for (n, share) in ends.into_iter().zip([1.0 - grasp.share, grasp.share]) {
                masses[n as usize] += load.mass * share;
                self.nodes[n as usize].pulled += load.force * share;
            }
        }
    }
}

impl World {
    /// Hangs all of these on the nets that they are on, instead of what hung there before. `climbers` are the ids of the bodies
    /// that hold on to a net, by the id of that. They pick their way between its threads and don't bump into them.
    pub fn hang_on_strings(&mut self, loads: &[Load], climbers: &[(u32, u32)]) {
        for net in &mut self.strings {
            let loads = loads.iter().filter(|load| load.grasp.net == net.id);
            let bodies = climbers.iter().filter(|(on, _)| *on == net.id);
            net.bear(
                loads.copied().collect(),
                bodies.map(|(_, id)| *id).collect(),
            );
        }
    }
}
