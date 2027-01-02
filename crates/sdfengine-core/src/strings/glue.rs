//! Sticky threads hold on to what touches them: bodies, whoever walks, the ground and everything else that is solid.
//!
//! Each of the places that are tested along a section can have one [`Bond`]. That pulls the thread back to where it touched,
//! but never harder than the `stickiness` of its silk says. Pulled harder, it stretches like glue, and then lets go. So a
//! thread peels off bit by bit, and what hangs from a few metres of it can be heavier than what hangs from one.

use super::{
    Holder, LETS_GO, Section, Strings,
    motion::{CONCRETE, Ghosts, SAMPLES, SUBSTEPS, samples},
};
use crate::{
    collections::HashMap,
    elastic::{
        Pusher,
        contact::{Fixed, Holding},
    },
    physics::{Body, World},
};
use glam::Vec3;

/// Glue pulls as hard as it can once it is stretched this far, and lets go at the other length, in metres. Much less for
/// the second, and only the edge of what sticks would hold at any time, so that all of it peels off easily.
const FULL_AT: f32 = 0.01;
const STRETCHES: f32 = 0.1;

/// A place on something that a thread sticks to.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bond {
    pub by: Holder,
    /// Where the middle of the thread is then: in the world for what can't move, as the body sees it, or from the first
    /// end of a pusher.
    pub place: Vec3,
}

/// How sticky threads pull and push at somebody who walks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pull {
    pub force: Vec3,
    /// Points to the side of them that the threads stick to, longer for those that hold on harder.
    pub side: Vec3,
}

impl Pull {
    pub fn plus(&self, other: &Self) -> Self {
        Self {
            force: self.force + other.force,
            side: self.side + other.side,
        }
    }
}

impl Section {
    /// Where one of its samples sticks to this, if it does.
    pub(super) fn place_on(&self, sample: usize, holder: Holder) -> Option<Vec3> {
        let bond = self.stuck[sample].filter(|bond| bond.by == holder)?;
        Some(bond.place)
    }
}

impl Strings {
    pub(super) fn bonds(&self) -> impl Iterator<Item = &Bond> {
        self.sections.iter().flat_map(|s| s.stuck.iter().flatten())
    }

    pub(super) fn is_stuck_to(&self, holder: Holder) -> bool {
        self.bonds().any(|bond| bond.by == holder)
    }

    /// Adds the sections that stick to something to those that are near it, as it may have moved off quickly.
    pub(super) fn add_stuck(&self, holder: Holder, near: &mut Vec<u32>) {
        let sticks = |s: &Section| s.stuck.iter().flatten().any(|bond| bond.by == holder);
        let stuck = self.sections.iter().enumerate().filter(|(_, s)| sticks(s));
        near.extend(stuck.map(|(n, _)| n as u32));
        near.sort_unstable();
        near.dedup();
    }

    /// Something touches a sample of a section, and sticks to it if it can.
    pub(super) fn stick(&mut self, section: u32, sample: usize, by: Holder, place: Vec3) {
        let section = &mut self.sections[section as usize];
        let bond = &mut section.stuck[sample];
        if bond.is_none() && self.silks[section.silk].stickiness > 0.0 {
            *bond = Some(Bond { by, place });
        }
    }

    /// How hard one bond of a section holds, as a mass times an acceleration.
    fn hold_of(&self, section: &Section) -> f32 {
        self.silks[section.silk].stickiness * section.rest / SAMPLES as f32 / CONCRETE
    }

    /// Pulls a sample of a section and what it sticks to together.
    pub(super) fn hold_on(
        &mut self,
        section: &Section,
        share: f32,
        to: Vec3,
        other: &mut impl Holding,
        dt: f32,
    ) {
        self.pull_back(section, share, (to, 1.0), other, dt);
    }

    /// The same for somebody who walks. Takes note of how hard that pulls at them.
    pub(super) fn pull_at(
        &mut self,
        pusher: &Pusher,
        section: &Section,
        share: f32,
        to: Vec3,
        dt: f32,
    ) {
        let push = self.pull_back(section, share, (to, pusher.sticks), &mut Fixed, dt);
        // Seen from the middle of them, as they stand upright more or less.
        let side = (to - pusher.ends[0]).with_y(0.0) * push.length() / (dt * dt * SUBSTEPS as f32);
        self.note_pull(pusher.id, push, side, dt);
    }

    /// Somebody who walks pushed a thread in this small step, which pushes them the other way. For `side` see [`Pull`].
    pub(super) fn note_pull(&mut self, pusher: u32, push: Vec3, side: Vec3, dt: f32) {
        let force = -push / (dt * dt * SUBSTEPS as f32);
        let pull = Pull { force, side };
        match self.pulls.iter_mut().find(|(id, _)| *id == pusher) {
            Some((_, sum)) => *sum = sum.plus(&pull),
            None => self.pulls.push((pusher, pull)),
        }
    }

    pub(super) fn is_sticky(&self, section: &Section) -> bool {
        self.silks[section.silk].stickiness > 0.0
    }

    /// Returns what the thread was pushed by, as a mass times a distance. `to` is where it belongs, and which share of
    /// its hold it has there.
    fn pull_back(
        &mut self,
        section: &Section,
        share: f32,
        (to, holds): (Vec3, f32),
        other: &mut impl Holding,
        dt: f32,
    ) -> Vec3 {
        let [a, b] = self.places(section);
        let p = a.lerp(b, share);
        let off = to - p;
        let (gives, _) = self.motion_at(section, share);
        let gives = gives + other.gives(p, off.normalize_or_zero());
        if gives <= 0.0 {
            return Vec3::ZERO;
        }
        let most = self.hold_of(section) * holds * dt * dt;
        // Up to there it is a spring, as threads would tremble if it were rigid.
        let push = (off / (gives + FULL_AT / most)).clamp_length_max(most);
        self.shove(section, share, push);
        other.pushed(p, -push);
        push
    }

    /// Lets go of what was pulled off in this step.
    pub(super) fn come_off(&mut self, world: &World, index: &HashMap<u32, usize>, ghosts: &Ghosts) {
        let now = |bond: &Bond| match bond.by {
            Holder::Solid(_) | Holder::Ground => Some(bond.place),
            Holder::Body(id) => {
                let number = *index.get(&id)?;
                let (middle, turn) = ghosts.pose(&world.bodies[number], number);
                Some(middle + turn * bond.place)
            }
            Holder::Pusher(id) => {
                let pusher = world.pushers.iter().find(|p| p.id == id)?;
                Some(pusher.ends[0] + bond.place)
            }
        };
        for n in 0..self.sections.len() {
            let places = self.places(&self.sections[n]);
            for (bond, (p, _)) in self.sections[n].stuck.iter_mut().zip(samples(places)) {
                let holds = |bond: &Bond| now(bond).is_some_and(|to| to.distance(p) < STRETCHES);
                *bond = bond.filter(holds);
            }
        }
    }

    /// Forgets bonds with bodies that are gone. Returns whether there were any.
    pub(super) fn forget_bonds(&mut self, bodies: &[Body]) -> bool {
        let mut any = false;
        for bond in self.sections.iter_mut().flat_map(|s| &mut s.stuck) {
            if let Some(Bond { by, .. }) = bond
                && let Holder::Body(id) = *by
                && !bodies.iter().any(|b| b.id == id)
            {
                *bond = None;
                any = true;
            }
        }
        any
    }

    /// Gives the bonds with a body that broke to the chunks that they are on, as `World::pass_on_strings` does with what
    /// holds the net. Returns whether there were any.
    pub(super) fn pass_on_bonds(
        &mut self,
        bodies: &[Body],
        old: u32,
        chunks: &[(u32, Vec3)],
    ) -> bool {
        let mut any = false;
        for section in &mut self.sections {
            let reach = section.radius + LETS_GO;
            for slot in &mut section.stuck {
                let Some(bond) = slot.filter(|bond| bond.by == Holder::Body(old)) else {
                    continue;
                };
                any = true;
                let gaps = chunks.iter().filter_map(|&(id, shift)| {
                    let chunk = bodies.iter().find(|b| b.id == id)?;
                    let place = bond.place - shift;
                    Some((chunk.piece.distance(place), id, place))
                });
                let nearest = gaps.min_by(|a, b| a.0.total_cmp(&b.0));
                let nearest = nearest.filter(|(gap, ..)| *gap < reach);
                *slot = nearest.map(|(_, id, place)| Bond {
                    by: Holder::Body(id),
                    place,
                });
            }
        }
        any
    }
}

impl World {
    /// How hard sticky threads pulled and pushed at a [`Pusher`] with this id in the last step, in the unit of its force.
    pub fn pull_of_strings(&self, pusher: u32) -> Pull {
        let pulls = self.strings.iter().flat_map(|net| &net.pulls);
        let own = pulls.filter(|(id, _)| *id == pusher);
        own.fold(Pull::default(), |sum, (_, pull)| sum.plus(pull))
    }
}
