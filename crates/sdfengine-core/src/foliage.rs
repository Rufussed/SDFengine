//! Leaves that are carvable. There can be thousands, so one burns as a whole instead of cell by cell as wood does:
//! it goes through the stages of `fire.rs` once, and then it is gone. Nothing has to be carved, and all of them can
//! still be drawn as the few meshes that they were modelled as.
//!
//! Leaves that are ordinary meshes do the same, see `attached.rs`.

use crate::{
    collections::HashSet,
    fire::{self, Ember, Heat},
    physics::{Body, Effect, World},
    piece::Piece,
    random::Random,
};
use glam::Vec3;

/// A leaf is at most this many grid nodes thick, with the empty ones around it. Anything thicker with the same
/// material, such as the crown of a tree in one piece, burns cell by cell.
const THIN: u32 = 4;
/// A leaf gives off heat, and feels water, at points about this far apart, in metres, but not at more than so many.
const APART: f32 = 0.6;
const MOST_POINTS: usize = 11;
/// How far from those points it sets fire to other things, in metres.
const REACHES: f32 = 0.45;
/// How far a leaf is from what sets fire to it at most, on top of what that reaches itself.
const CATCHES: f32 = 0.05;
/// The share of a leaf's sides that has flames on it, as particles.
const FLAMING: f32 = 0.35;

/// The fire on a leaf.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Foliage {
    /// As in `fire.rs`. 0 if it isn't on fire.
    pub stage: f32,
    /// Whether it ever was. It stays black.
    pub is_black: bool,
}

impl Foliage {
    /// For a piece whose material is that of leaves.
    pub fn of(piece: &Piece) -> Option<Self> {
        (piece.dims.min_element() <= THIN).then(Self::default)
    }

    fn light(&mut self) {
        (self.stage, self.is_black) = (fire::BLACK, true);
    }
}

impl Body {
    /// Whether it is a leaf on fire.
    pub(crate) fn is_burning_leaf(&self) -> bool {
        self.foliage.is_some_and(|leaf| leaf.stage > 0.0)
    }

    /// The area of one side of a leaf's box, in square metres.
    fn side(&self) -> f32 {
        let size = self.piece.size();
        size.element_product() / size.min_element().max(f32::EPSILON)
    }

    /// The area on fire if it is a leaf, in square metres.
    pub(crate) fn burning_leaf_area(&self) -> f32 {
        if self.is_burning_leaf() {
            self.side() * FLAMING
        } else {
            0.0
        }
    }

    /// Points spread over a leaf, in the world.
    fn leaf_points(&self) -> impl Iterator<Item = Vec3> + use<'_> {
        let length = self.piece.size().max_element();
        // One side comes after the other in the shell. With an odd number, the points on the second are between those
        // on the first.
        let count = ((length / APART).ceil() as usize).min(MOST_POINTS) | 1;
        let shell = &self.piece.shell;
        let step = (shell.len() / count).max(1);
        let places = shell.iter().skip(step / 2).step_by(step);
        places.map(|&p| self.to_world(p))
    }

    /// Sets fire to a leaf if any of these reach it.
    pub(crate) fn catch_fire_as_leaf(&mut self, heats: &[Heat]) {
        let is_near = |heat: &Heat| {
            let p = self.to_local(heat.at);
            let min = self.piece.min;
            let inside = p.clamp(min, min + self.piece.size());
            let reach = heat.radius + CATCHES - p.distance(inside);
            reach > 0.0 && self.piece.distance(inside) < reach
        };
        let is_out = self.foliage.is_some_and(|leaf| leaf.stage == 0.0);
        if is_out
            && heats.iter().any(is_near)
            && let Some(leaf) = &mut self.foliage
        {
            leaf.light();
        }
    }

    /// Lets a leaf burn for one step of the fire. Adds what others can catch fire from to `lit`. Returns whether
    /// anything is left of it.
    pub(crate) fn burn_as_leaf(&mut self, speed: f32, lit: &mut Vec<Heat>) -> bool {
        // No two go at the same pace.
        let luck = 0.7 + 0.6 * fire::chance(Vec3::new(self.id as f32, 0.0, 0.0));
        let pace = fire::leaf_pace(self.flammable) * luck * speed;
        let Some(leaf) = self.foliage.as_mut().filter(|leaf| leaf.stage > 0.0) else {
            return true;
        };
        let before = leaf.stage;
        leaf.stage = (before + pace * fire::TICK).min(fire::GONE);
        let stage = leaf.stage;
        let is_hot = (fire::BURNS..fire::DIES_DOWN).contains(&stage);
        if is_hot && stage.floor() > before.floor() {
            lit.extend(self.leaf_points().map(|at| Heat {
                at,
                radius: REACHES,
            }));
        }
        stage < fire::GONE
    }

    /// A random bit of a burning leaf.
    pub(crate) fn leaf_ember(&self, random: &mut Random) -> Option<Ember> {
        let stage = self.foliage?.stage;
        let i = random.range(0.0, self.piece.shell.len() as f32) as usize;
        Some(Ember {
            at: self.to_world(*self.piece.shell.get(i)?),
            out: Vec3::Y,
            stage,
            size: fire::LEAF_CELL,
        })
    }

    /// Puts a leaf out if `is_wet` finds water on it, as for [`World::douse`]. Returns where.
    pub(crate) fn douse_leaf(
        &mut self,
        mut is_wet: impl FnMut(Vec3, Vec3, f32) -> bool,
    ) -> Option<Vec3> {
        if !self.is_burning_leaf() {
            return None;
        }
        let cell = self.piece.cell;
        let wet = self.leaf_points().find(|&at| is_wet(at, Vec3::Y, cell))?;
        self.foliage.as_mut()?.stage = 0.0;
        Some(wet)
    }
}

impl World {
    /// Takes away leaves that have burnt up. That lays nothing open, and what is left has less to carry than before,
    /// so all there is to find out is what hung on them.
    pub(crate) fn drop_leaves(&mut self, ids: &HashSet<u32>) {
        let mut holds: Vec<u32> = Vec::new();
        self.welds.retain(|weld| {
            let mut gone = weld.ids.iter().filter(|id| ids.contains(*id));
            let Some(&leaf) = gone.next() else {
                return true;
            };
            holds.push(leaf);
            false
        });
        holds.sort_unstable();
        // Most are only held themselves, by one thing.
        let several = holds.chunk_by(|a, b| a == b).filter(|same| same.len() > 1);
        self.disturbed.extend(several.map(|same| same[0]));
        let gone: Vec<_> = (self.bodies.iter())
            .filter(|b| ids.contains(&b.id))
            .map(|b| (b.bounds(), b.asleep && b.anchored))
            .collect();
        self.bodies.retain(|b| !ids.contains(&b.id));
        for ((lo, hi), is_fixed) in gone {
            self.changed.push((lo, hi));
            if !is_fixed {
                self.wake_near(lo, hi);
            }
        }
    }

    /// Puts out all leaves that `is_wet` finds water on, and adds where to `steam`.
    pub(crate) fn douse_leaves(
        &mut self,
        mut is_wet: impl FnMut(Vec3, Vec3, f32) -> bool,
        steam: &mut Vec<(Vec3, Vec3)>,
    ) {
        for body in &mut self.bodies {
            steam.extend(body.douse_leaf(&mut is_wet).map(|at| (at, Vec3::Y)));
        }
    }

    /// Puffs for what water has put out. A few stand for all.
    pub(crate) fn let_off_steam(&mut self, steam: Vec<(Vec3, Vec3)>) {
        let few = steam.len().div_ceil(4).max(1);
        let puffs = steam.into_iter().step_by(few);
        self.effects
            .extend(puffs.map(|(point, out)| Effect::Steam { point, out }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{structure::Weld, structure::tests::run};
    use glam::Quat;

    /// Upright leaves in a row, each touching the next, welded into a chain that starts at a fixed block.
    fn row(count: usize) -> World {
        let mut world = World::default();
        let block = Piece::with_cell(Vec3::splat(1.0), 0.25);
        world.place(block, Vec3::new(-0.75, 5.5, 0.0), Quat::IDENTITY, true);
        for n in 0..count {
            let piece = Piece::with_cell(Vec3::new(0.5, 1.0, 0.1), 0.05);
            let at = Vec3::new(0.5 * n as f32, 5.5, 0.0);
            let i = world.place(piece, at, Quat::IDENTITY, true);
            let body = &mut world.bodies[i];
            body.flammable = 0.5;
            body.foliage = Foliage::of(&body.piece);
            assert!(body.foliage.is_some());
        }
        for body in &mut world.bodies {
            body.part = Some(crate::structure::Part::Slab);
            body.anchored = true;
        }
        world.bodies[0].part = Some(crate::structure::Part::Column);
        world.bodies[0].founded = true;
        for n in 0..count {
            let ids = [world.bodies[n].id, world.bodies[n + 1].id];
            let half = if n == 0 { 0.5 } else { 0.25 };
            let point = [Vec3::X * half, Vec3::X * -0.25];
            world.welds.push(Weld::new(ids, vec![point]));
        }
        world
    }

    #[test]
    fn a_leaf_burns_without_being_carved_and_is_gone_then() {
        let mut world = row(1);
        let grid = world.bodies[1].piece.grid.clone();
        world.ignite(Vec3::new(0.2, 5.5, 0.0), 0.1);
        world.fires.speed = 4.0;
        let mut stages = Vec::new();
        for _ in 0..60 * 14 {
            run(&mut world, 1.0 / 60.0);
            let Some(leaf) = world.bodies.iter().find(|b| b.foliage.is_some()) else {
                break;
            };
            assert!(std::sync::Arc::ptr_eq(&grid, &leaf.piece.grid) && leaf.version == 0);
            stages.push(leaf.foliage.unwrap().stage);
        }
        assert!(stages.is_sorted() && stages.iter().any(|s| (4.0..5.0).contains(s)));
        assert_eq!((world.bodies.len(), world.welds.len()), (1, 0));
        assert!(!world.is_on_fire());
    }

    #[test]
    fn it_spreads_from_leaf_to_leaf_and_what_hung_on_one_falls() {
        let mut world = row(6);
        world.ignite(Vec3::new(0.0, 5.5, 0.0), 0.1);
        world.fires.speed = 2.0;
        run(&mut world, 3.0);
        let burning = |world: &World| world.bodies.iter().filter(|b| b.is_burning()).count();
        assert_eq!(burning(&world), 1);
        run(&mut world, 9.0);
        assert!((2..6).contains(&burning(&world)), "{}", burning(&world));
        run(&mut world, 9.0);
        let loose = world.bodies.iter().filter(|b| !b.anchored);
        assert!(loose.count() > 0 && world.bodies.len() < 7);
    }

    #[test]
    fn water_puts_a_leaf_out() {
        let mut world = row(1);
        world.ignite(Vec3::new(0.0, 5.5, 0.0), 0.1);
        run(&mut world, 1.0);
        assert!(world.is_on_fire());
        world.douse(|at, _, _| at.y > 5.6);
        let leaf = world.bodies[1].foliage.unwrap();
        assert!(!world.is_on_fire() && leaf.is_black && leaf.stage == 0.0);
        let is_steam = |e: &Effect| matches!(e, Effect::Steam { .. });
        assert!(world.effects.iter().any(is_steam));
    }
}
