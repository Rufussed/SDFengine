//! What belongs together without being one piece: the parts of a ragdoll, or of a creature that walks.
//!
//! A [`Link`] holds two bodies together at a point, and lets them turn there. Only the physics engine Rapier can solve those,
//! see `rapier/joints.rs`. A link belongs to the bit of a body that it is in, so parts can be shot off.
//!
//! A [`Member`] says which part of what a body is. The engine doesn't know what those are, or what moves them. It only sees to
//! it that whatever breaks off a part is still known as that part.

use crate::{collections::HashMap, physics::World, snow::Sole};
use glam::{Quat, Vec3};

/// Holds a point of one body at a point of another one, and lets them turn only so far.
#[derive(Clone)]
pub struct Link {
    pub ids: [u32; 2],
    /// That point as each body sees it, and how the axes of `limits` are turned there.
    pub places: [(Vec3, Quat); 2],
    /// How far that is from the material of each, in metres.
    pub gaps: [f32; 2],
    /// It belongs to a bit that is as close to it as the whole was, give or take this much, in metres. Whatever cuts more
    /// than that away around it takes the part off.
    pub near: f32,
    pub limits: [[f32; 2]; 3],
}

/// Which part of what a body is. All that is left of a part that was cut is the same one.
#[derive(Clone, Copy, Debug)]
pub struct Member {
    /// What sort of thing it is a part of, and the number of that.
    pub kind: &'static str,
    pub whole: u32,
    /// The number of the part.
    pub part: usize,
    /// Where the body is and how it is turned, as the whole part sees it.
    pub at: Vec3,
    pub turn: Quat,
    /// How many times bigger than usual the whole is.
    pub size: f32,
    /// Whether it fades now, whatever its size.
    pub fades: bool,
    /// Whether sticky threads hold on to it. Spiders know how to avoid that.
    pub sticks: bool,
    /// If it is a foot: its sole, and where the ankle is as the whole part sees it, for the usual size. See
    /// [`World::treading`].
    pub sole: Option<(&'static Sole, Vec3)>,
}

impl World {
    /// Whether a body is linked to another one.
    pub fn is_linked(&self, id: u32) -> bool {
        self.links.iter().any(|link| link.ids.contains(&id))
    }

    /// The bodies that a body is linked to.
    pub fn linked_to(&self, id: u32) -> impl Iterator<Item = u32> {
        self.links.iter().filter_map(move |link| match link.ids {
            [a, b] if a == id => Some(b),
            [a, b] if b == id => Some(a),
            _ => None,
        })
    }

    /// Tells what broke off a part which part that is. Each chunk comes with its position relative to the old centre of mass.
    pub(crate) fn pass_on_members(&mut self, old: u32, chunks: &[(u32, Vec3)]) {
        if let Some(member) = self.members.swap_remove(&old) {
            for &(id, shift) in chunks {
                let at = member.at + member.turn * shift;
                self.members.insert(id, Member { at, ..member });
            }
        }
    }

    /// Gives the links of a body that broke to the chunks that they are in. Each chunk comes with its
    /// position relative to the old centre of mass.
    pub(crate) fn pass_on_links(&mut self, old: u32, chunks: &[(u32, Vec3)]) {
        let bodies = &self.bodies;
        self.links.retain_mut(|link| {
            let Some(side) = link.ids.iter().position(|&id| id == old) else {
                return true;
            };
            let (at, _) = link.places[side];
            let gaps = chunks.iter().filter_map(|&(id, shift)| {
                let chunk = bodies.iter().find(|b| b.id == id)?;
                Some((chunk.piece.distance(at - shift), id, shift))
            });
            let nearest = gaps.min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, id, shift)) =
                nearest.filter(|(gap, ..)| *gap < link.gaps[side] + link.near)
            else {
                return false;
            };
            link.ids[side] = id;
            link.places[side].0 -= shift;
            true
        });
    }

    /// Forgets the links of what is gone, and lets those who hang together only sleep together.
    pub(crate) fn tend_links(&mut self) {
        if self.links.is_empty() && self.members.is_empty() {
            return;
        }
        let index: HashMap<u32, usize> =
            (self.bodies.iter().enumerate().map(|(i, b)| (b.id, i))).collect();
        self.members.retain(|id, _| index.contains_key(id));
        self.links
            .retain(|link| link.ids.iter().all(|id| index.contains_key(id)));
        loop {
            let mut changed = false;
            for link in &self.links {
                let ends = link.ids.map(|id| index[&id]);
                if self.bodies[ends[0]].asleep != self.bodies[ends[1]].asleep {
                    for i in ends {
                        // It doesn't forget how long it has been still, or they would never all be.
                        self.bodies[i].asleep = false;
                    }
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
}
