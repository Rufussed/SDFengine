//! Meshes that are pushed into each other, such as leaves into a twig or a branch into a trunk.
//!
//! Where two objects of a building overlap, only one of them may have the space: once they come apart, they would
//! be stuck in each other, and the physics would throw them out. So the smaller one is cut. But as long as
//! the two are joined, nobody can see what is inside of the other, and they never collide. A mesh that nothing cuts
//! is drawn as it was modelled and shares its grid with its copies, so that cut has to wait: `World::build` takes a
//! note of the overlap, and only when the two let go of each other does the smaller one make room.
//!
//! Shots and blades go through both, so what they take away is gone from either.

use crate::{
    collections::HashMap, physics::World, piece::Piece, structure::Block, substance::Substance,
};
use glam::{Quat, Vec3};

/// Something with more than this share of it inside of the other isn't just joined to that, and is cut at once.
const MOST_HIDDEN: f32 = 0.5;
/// Sides of two objects that are closer together than this and face the same way would flicker where they
/// overlap, as the graphics card can't tell which is in front. A distance in metres, and a cosine.
const SAME_PLANE: f32 = 3e-4;
const SAME_WAY: f32 = 0.999;
/// They may do so at this many grid nodes, or at this share of the nodes at the surface that is inside of the
/// other. More than that is a side, and not just a spot.
const MOST_FLUSH: usize = 3;
const FLUSH_SHARE: f32 = 0.1;

/// Two bodies that take up the same space, by their ids.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Overlap {
    /// The one that has to make room when they come apart.
    pub gives_way: u32,
    pub to: u32,
}

impl Block {
    /// Whether it can share its space with others while they are joined. Only meshes gain anything from that.
    /// One mustn't be able to see the other in it, and it has to be fused to it.
    fn may_overlap(&self) -> bool {
        let is_fused = !self.inset
            && self.friction.is_none()
            && self.hinge.is_none()
            && self.attached_to.is_none();
        self.mesh.is_some() && self.opaque && self.substance != Substance::Glass && is_fused
    }

    /// Whether both can.
    pub(crate) fn may_overlap_with(&self, other: &Self) -> bool {
        self.may_overlap() && other.may_overlap() && self.is_fused_to(other)
    }
}

impl Piece {
    /// The way out of the material at a point on the surface or close to it, also where that is a side of the box.
    fn way_out(&self, p: Vec3) -> Vec3 {
        let step = 0.25 * self.cell;
        let slope = |axis: Vec3| self.distance(p + axis * step) - self.distance(p - axis * step);
        Vec3::from(Vec3::AXES.map(slope)).normalize_or_zero()
    }

    /// Whether another piece, with its origin at `centre`, can stay inside of this one without anyone noticing.
    pub(crate) fn hides(&self, centre: Vec3, rotation: Quat, other: &Piece) -> bool {
        let (mut hidden, mut around, mut flush) = (0, 0, 0);
        let near = 0.5 * self.cell;
        for (p, d, q) in self.nodes_in_box_of(centre, rotation, other, near) {
            // The grid leaves out sides that lie in those of the box.
            let d = d.max(self.to_faces(p));
            // Neither inside nor right beside the surface.
            if d > near {
                continue;
            }
            let to_other = other.distance(q);
            hidden += usize::from(d <= 0.0 && to_other < 0.0);
            if d.abs() > near {
                continue;
            }
            around += usize::from(to_other < 0.0);
            // Next to two sides in the same plane, both distances are the same.
            let is_flush = (to_other - d).abs() < SAME_PLANE && {
                self.way_out(p).dot(rotation * other.way_out(q)) > SAME_WAY
            };
            flush += usize::from(is_flush);
        }
        let all = self.grid.iter().filter(|&&d| d <= 0.0).count();
        let is_flush = flush > MOST_FLUSH && flush as f32 > FLUSH_SHARE * around as f32;
        !is_flush && hidden as f32 <= MOST_HIDDEN * all as f32
    }
}

impl World {
    /// Objects that were modelled inside each other stay as they are after this, if `apart` says so about the two ids.
    pub fn ignore_overlaps(&mut self, apart: impl Fn([u32; 2]) -> bool) {
        self.overlaps
            .retain(|overlap| !apart([overlap.gives_way, overlap.to]));
    }

    /// Cuts what overlaps something that it isn't joined to any more. Returns whether it cut anything.
    pub(crate) fn part_overlaps(&mut self) -> bool {
        if self.overlaps.is_empty() {
            return false;
        }
        let clusters: HashMap<u32, u32> = self.bodies.iter().map(|b| (b.id, b.cluster)).collect();
        let mut apart = Vec::new();
        self.overlaps.retain(|overlap| {
            let ids = [overlap.gives_way, overlap.to];
            let [Some(one), Some(other)] = ids.map(|id| clusters.get(&id)) else {
                return false; // One of them is gone.
            };
            if one != other {
                apart.push(*overlap);
            }
            one == other
        });
        let mut has_cut = false;
        for Overlap { gives_way, to } in apart {
            let find = |id: u32| self.bodies.iter().position(|b| b.id == id);
            let (Some(i), Some(j)) = (find(gives_way), find(to)) else {
                continue;
            };
            let (body, other) = (&self.bodies[i], &self.bodies[j]);
            if body.is_fading() {
                continue;
            }
            let mut piece = body.piece.clone();
            let centre = body.to_local(other.position);
            let rotation = body.rotation.inverse() * other.rotation;
            if !piece.carve_piece(centre, rotation, &other.piece) {
                continue;
            }
            let least = piece.least_volume();
            let old = self.bodies.swap_remove(i);
            self.replace(old, piece.split(least).chunks, &mut Vec::new());
            has_cut = true;
        }
        has_cut
    }

    /// When a body broke up into these, any of them may still overlap what it did.
    pub(crate) fn pass_on_overlaps(&mut self, old: u32, chunks: &[(u32, Vec3)]) {
        let mut added = Vec::new();
        for overlap in &self.overlaps {
            for &(id, _) in chunks.iter().filter(|(id, _)| *id != old) {
                if overlap.gives_way == old {
                    added.push(Overlap {
                        gives_way: id,
                        ..*overlap
                    });
                } else if overlap.to == old {
                    added.push(Overlap { to: id, ..*overlap });
                }
            }
        }
        self.overlaps.extend(added);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{level::Level, physics::Body};
    use std::sync::Arc;

    const DT: f32 = 1.0 / 60.0;

    /// Twigs and leaves that are pushed into each other, on a trunk that stands on the floor of a dungeon.
    fn tree() -> (World, Level) {
        let file = include_bytes!("../tests/data/tree.glb");
        let mut level = Level::from_glb(file).unwrap();
        (World::from_level(&mut level), level)
    }

    /// Only the leaves have a density of their own.
    fn is_leaf(level: &Level, body: &Body) -> bool {
        level.carvables[body.tower as usize].density.is_some()
    }

    fn find(world: &World, id: u32) -> &Body {
        world.bodies.iter().find(|b| b.id == id).unwrap()
    }

    /// How deep the surface of any body is inside of another that it isn't joined to.
    fn deepest(world: &World) -> f32 {
        let mut deepest = 0.0_f32;
        for overlap in &world.overlaps {
            assert_eq!(
                find(world, overlap.gives_way).cluster,
                find(world, overlap.to).cluster
            );
        }
        for contact in world.find_contacts() {
            if contact.b.is_some() {
                deepest = deepest.max(contact.depth);
            }
        }
        deepest
    }

    #[test]
    fn only_what_cannot_be_seen_can_wait() {
        let beam = Piece::with_cell(Vec3::new(4.0, 0.5, 0.5), 0.1);
        let hides = |at: Vec3, turn: f32| {
            let turn = Quat::from_rotation_y(turn);
            assert!(beam.overlaps(at, turn, &beam));
            beam.hides(at, turn, &beam)
        };
        // Across each other, with their tops at the same height or not.
        assert!(!hides(Vec3::ZERO, 1.0));
        assert!(hides(Vec3::Y * 0.2, 1.0));
        // One end in the other, and nearly all of it.
        assert!(hides(Vec3::new(3.7, 0.2, -0.5), 0.3));
        assert!(!hides(Vec3::new(0.3, 0.05, 0.05), 0.0));
    }

    #[test]
    fn leaves_stay_as_modelled_until_they_are_hit() {
        let (mut world, level) = tree();
        let leaves: Vec<u32> = (world.bodies.iter())
            .filter(|b| is_leaf(&level, b))
            .map(|b| b.id)
            .collect();
        assert_eq!(leaves.len(), 448);
        let is_modelled = |world: &World, id: u32| find(world, id).piece.model().is_some();
        assert!(leaves.iter().all(|&id| is_modelled(&world, id)));
        let mut grids: Vec<_> = (leaves.iter())
            .map(|&id| Arc::as_ptr(&find(&world, id).piece.grid))
            .collect();
        grids.sort_unstable();
        grids.dedup();
        assert_eq!(grids.len(), 6);
        assert!(world.bodies.iter().all(|b| b.anchored));

        // A small hole near the tip of one. Whatever else the shot doesn't touch stays as it is.
        let leaf = find(&world, leaves[200]);
        let (at, ahead) = (leaf.position, leaf.rotation * Vec3::Y);
        let mut shot = world.launch(at - ahead * 0.3, ahead, 0.1, 0.6);
        while !shot.finished() {
            world.advance_shot(&mut shot, 1.0);
        }
        let cut = (world.bodies.iter()).filter(|b| b.version > 0).count();
        assert!((1..20).contains(&cut), "{cut}");
        let left = leaves.iter().filter(|&&id| {
            let body = world.bodies.iter().find(|b| b.id == id);
            body.is_some_and(|b| b.piece.model().is_some())
        });
        let left = left.count();
        assert!((428..448).contains(&left), "{left}");
        let hit = world.bodies.iter().find(|b| b.id == leaves[200]);
        assert!(hit.is_none_or(|b| b.version > 0 && b.piece.model().is_none()));
    }

    #[test]
    fn a_crown_that_is_cut_off_falls_as_one_and_is_not_stuck_in_the_rest() {
        let (mut world, level) = tree();
        let wood = |b: &&Body| level.carvables[b.tower as usize].substance() == Substance::Wood;
        let bounds = |world: &World| {
            let all = world.bodies.iter().filter(wood).map(Body::bounds);
            all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap()
        };
        let (lo, hi) = bounds(&world);
        // Everything above half of its height, with a sheet.
        let middle = (lo + hi) * 0.5;
        let mut ids = Vec::new();
        for id in world.bodies.iter().map(|b| b.id).collect::<Vec<_>>() {
            let i = world.bodies.iter().position(|b| b.id == id).unwrap();
            world.carve(i, (lo, hi), &mut ids, |body| {
                let (at, up) = (body.to_local(middle), body.rotation.inverse() * Vec3::Y);
                let half = Vec3::new(1e3, 0.1, 1e3);
                let turn = Quat::from_rotation_arc(Vec3::Y, up);
                let is_cut = body.piece.carve_box(at, turn, half);
                body.version += u32::from(is_cut);
                is_cut
            });
        }
        world.regroup();
        let loose = world.bodies.iter().filter(|b| !b.anchored);
        let modelled = loose.clone().filter(|b| b.piece.model().is_some()).count();
        println!("{} loose, {modelled} as modelled", loose.count());
        assert!(modelled > 100);
        let deepest = deepest(&world);
        assert!(deepest < 0.05, "{deepest}");
        for _ in 0..5 {
            world.step(DT);
        }
        let speeds = world.bodies.iter().map(|b| b.velocity.length());
        let fastest = speeds.fold(0.0, f32::max);
        assert!(fastest < 3.0, "thrown out at {fastest} m/s");
    }
}
