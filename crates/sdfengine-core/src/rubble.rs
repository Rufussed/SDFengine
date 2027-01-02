//! Rubble from the ends of columns that are crushed under a falling building.
//!
//! What is ground away breaks into lumps. The biggest few land beside the column, where they are no
//! longer in the way of what comes down, and the rest is dust.

use crate::{
    physics::{Body, CRACK_PAUSE, World},
    piece::Piece,
    structure::Part,
};
use glam::Vec3;

/// The biggest lumps, in cubic metres. Nothing crushes concrete of this size any further, and bigger
/// rubble under a building is broken up into it.
pub const LUMP: f32 = 16.0;
/// Smaller bits turn to dust.
const LEAST_LUMP: f32 = 4.0;
/// How many lumps one crushed end leaves at most. That is most of a pillar, but not of the core of a
/// skyscraper. With more of them, or bigger ones, the cut-off top of a building gets stuck on them more
/// often, instead of toppling.
const MAX_LUMPS: usize = 3;
/// Beyond this many small lumps in the whole scene, or this many that still move, there is only dust.
/// The usual limit for loose things is long reached when a building comes down.
const MOST_AT_ONCE: usize = 100;
const MOST_MOVING: usize = 24;
/// An end is broken into no more than this many pieces to get lumps from.
const MAX_PIECES: usize = 40;
/// A lump that would have to move further than this to get out of the way is dust as well, in metres.
const MAX_SHIFT: f32 = 8.0;
/// Speed at which lumps leave the column, at least and at most.
const SPILL_SPEED: (f32, f32) = (1.5, 4.0);

/// Whether something is concrete rubble that is too small to be crushed any further.
pub fn is_lump(body: &Body) -> bool {
    body.is_concrete() && !body.anchored && body.piece.mass <= LUMP * body.piece.density
}

impl World {
    /// Crushes the parts of a concrete body that lie in any of these boxes, given by their centres and
    /// half sizes in its own space. Returns whether there was anything in them.
    pub fn crumble_away(&mut self, id: u32, boxes: &[(Vec3, Vec3)]) -> bool {
        let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
            return false;
        };
        let whole = self.bodies[i].clone();
        let removed = self.carve(i, whole.bounds(), &mut Vec::new(), |body| {
            // All of them have to be cut, so this can't stop at the first.
            boxes.iter().fold(false, |removed, &(centre, half)| {
                removed | body.piece.carve_box(centre, glam::Quat::IDENTITY, half)
            })
        });
        let lumps = || self.bodies.iter().filter(|b| is_lump(b));
        let moving = lumps().filter(|b| !b.asleep).count();
        let has_room = moving < MOST_MOVING && lumps().count() < MOST_AT_ONCE;
        // Floors are wide and flat, so their lumps would stay in the way.
        if !removed || whole.part != Some(Part::Column) || !has_room {
            return removed;
        }

        let mut crushed = whole.clone();
        // Slightly smaller, so that what lies right on the edge doesn't end up in both.
        let boxes: Vec<_> = boxes.iter().map(|&(at, half)| (at, half - 0.01)).collect();
        crushed.piece.keep_boxes(&boxes);
        crushed.anchored = false;
        crushed.founded = false;
        crushed.asleep = false;
        crushed.unmoved = false;
        crushed.crack_pause = CRACK_PAUSE;
        let mut lumps = self.split_up(&crushed);
        break_into_lumps(&mut lumps);
        for lump in lumps {
            let id = self.next_id();
            let Some((shift, out)) = self.way_aside(&whole, &lump, id) else {
                continue;
            };
            let mut body = crushed.clone();
            (body.id, body.cluster) = (id, id);
            body.position += shift;
            let (least, most) = SPILL_SPEED;
            body.velocity += out * (least + (most - least) * vary(id));
            self.replace(body, vec![lump], &mut Vec::new());
        }
        true
    }

    /// How far a lump has to move to lie beside the column it broke out of, and which way that is.
    /// `None` if there is no room for it.
    fn way_aside(
        &self,
        column: &Body,
        (lump, at): &(Piece, Vec3),
        id: u32,
    ) -> Option<(Vec3, Vec3)> {
        let middle = *at + lump.box_centre();
        let from_axis = middle - column.piece.box_centre();
        let room = (column.piece.size() + lump.size()) * 0.5;
        // The nearest side first. Lumps from right in the middle go all ways.
        let mut ways = [Vec3::X, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z]
            .map(|out| (out, room.dot(out.abs()) - from_axis.dot(out)));
        ways.rotate_left(id as usize % 4);
        ways.sort_by(|(_, a), (_, b)| a.total_cmp(b));
        ways.into_iter().find_map(|(out, distance)| {
            let out_there = column.rotation * out;
            let place = column.to_world(middle + out * distance);
            let is_free =
                distance <= MAX_SHIFT && out_there.y > -0.3 && self.surface_at(place).is_none();
            is_free.then_some((out_there * distance, out_there))
        })
    }
}

/// Breaks the biggest piece in two, again and again, until they are all small enough, and keeps the
/// biggest few of those. Each comes with its position, as for [`Piece::crack`].
fn break_into_lumps(lumps: &mut Vec<(Piece, Vec3)>) {
    // Not until there are that many, because a crack near the edge of an odd shape can leave it as it is,
    // and it would be cracked there again forever.
    for _ in lumps.len()..MAX_PIECES {
        let sizes = lumps.iter().map(|(lump, _)| lump.mass / lump.density);
        let Some((i, _)) = (sizes.enumerate())
            .filter(|&(_, volume)| volume > LUMP && lumps.len() < MAX_PIECES)
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
        else {
            break;
        };
        let (lump, at) = lumps.swap_remove(i);
        let size = lump.size();
        let axis = size.max_position();
        let mut normal = Vec3::splat(vary(lumps.len() as u32) * 0.4 - 0.2);
        normal[axis] = 1.0;
        // Never straight nor quite in the middle.
        let mut middle = lump.box_centre();
        middle[axis] += (vary(lump.mass as u32) - 0.5) * 0.3 * size[axis];
        let parts = lump.crack(middle, normal.normalize()).into_iter();
        lumps.extend(parts.map(|(part, shift)| (part, at + shift)));
    }
    let sizes = LEAST_LUMP..=LUMP;
    lumps.retain(|(lump, _)| sizes.contains(&(lump.mass / lump.density)));
    lumps.sort_by(|(a, _), (b, _)| b.mass.total_cmp(&a.mass));
    lumps.truncate(MAX_LUMPS);
}

/// A number from 0 to 1 that is different for each lump.
fn vary(n: u32) -> f32 {
    (n as f32 * 0.618).fract()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bonds::Bonds,
        level::BoxShape,
        structure::{Block, tests::run},
        substance::Substance,
        surface_style::SurfaceStyles,
    };
    use glam::Quat;

    /// A pillar of 3 x 20 x 3 m that stands on the ground, held up by nothing.
    fn pillar() -> World {
        let block = Block {
            shape: BoxShape {
                centre: Vec3::Y * 10.0,
                size: Vec3::new(3.0, 20.0, 3.0),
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
            attached_to: None,
            elastic: None,
            cell: 0.5,
            strength: None,
            crumble: None,
            flammable: 0.0,
            is_leafy: false,
            friction: None,
            surface_friction: None,
            imprint: None,
            bonds: Bonds::default(),
            inset: false,
        };
        let mut world = World::default();
        world.build(&[block], &[]);
        world.bodies[0].part = Some(Part::Column);
        world
    }

    fn crush_foot(world: &mut World) {
        let foot = world.bodies[0].to_local(Vec3::ZERO);
        let id = world.bodies[0].id;
        assert!(world.crumble_away(id, &[(foot, Vec3::new(10.0, 6.0, 10.0))]));
    }

    #[test]
    fn a_crushed_end_leaves_a_few_lumps_beside_the_column() {
        let mut world = pillar();
        let before = world.bodies[0].piece.mass;
        crush_foot(&mut world);
        let lumps: Vec<&Body> = world.bodies.iter().filter(|b| is_lump(b)).collect();
        assert_eq!(lumps.len(), MAX_LUMPS);
        for lump in &lumps {
            assert!(lump.piece.mass >= LEAST_LUMP);
            let (lo, hi) = lump.bounds();
            let clear = (lo.max(-hi) + 0.6).cmpge(Vec3::splat(1.5));
            assert!(clear.x || clear.z, "one is under the column: {lo} {hi}");
        }
        let left: f32 = world.bodies.iter().map(|b| b.piece.mass).sum();
        assert!(left > 0.8 * before, "{left} of {before}");
        // They fall and come to rest, whole.
        let count = lumps.len();
        run(&mut world, 12.0);
        let lumps = || world.bodies.iter().filter(|b| is_lump(b));
        assert_eq!(lumps().count(), count);
        assert!(lumps().all(|b| b.asleep && b.bounds().1.y < 8.0));
    }

    #[test]
    fn a_shape_that_does_not_crack_is_not_cracked_forever() {
        // Found by trying random shapes.
        let mut piece = Piece::cuboid(Vec3::new(4.537877, 4.283119, 3.6062238));
        for (centre, half) in [
            (
                [0.8773112, -2.0253036, -1.8268794],
                [1.2010593, 0.7950783, 1.6719551],
            ),
            (
                [-0.5894687, 1.0418682, 2.196392],
                [1.4705857, 0.533654, 1.2835367],
            ),
            (
                [2.3666382, -0.1781466, 1.6648145],
                [1.9042046, 1.5295229, 1.383852],
            ),
        ] {
            piece.carve_box(centre.into(), Quat::IDENTITY, half.into());
        }
        let mut lumps = piece.split(0.5).chunks;
        break_into_lumps(&mut lumps);
        assert!(!lumps.is_empty());
    }

    #[test]
    fn there_is_only_dust_once_there_are_too_many_lumps() {
        let mut world = pillar();
        for n in 0..MOST_MOVING {
            let at = Vec3::new(20.0 + 5.0 * n as f32, 2.0, 0.0);
            world.add_cuboid(at, Quat::IDENTITY, Vec3::splat(2.0));
        }
        for body in &mut world.bodies {
            body.piece.substance = crate::substance::Substance::Concrete;
        }
        let before = world.bodies.len();
        crush_foot(&mut world);
        assert_eq!(world.bodies.len(), before);
    }
}
