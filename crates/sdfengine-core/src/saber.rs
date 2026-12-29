//! What a lightsaber cuts: the flat slot that its blade sweeps through. A swing is cut in a few parts, one
//! after the other. Where the blade is and how it is swung is up to the game.

use crate::physics::{Body, Effect, World};
use glam::Vec3;

/// From the hilt to the tip, and across, in metres.
pub const LENGTH: f32 = 2.0;
pub const THICKNESS: f32 = 0.1;
/// In a grid that is coarser than the blade, the slot gets as wide as a cell, and this much more to make up
/// for rounding. Of any two neighbouring nodes on either side, one is always in the slot then, so it shows, and
/// what it goes right through is in two parts.
const SPARE: f32 = 1.02;
/// How hard it pushes a ragdoll or a crate, as a share of what a bullet does.
const PUSH: f32 = 0.5;

/// Part of a swing: the blade turns about a point, from one direction to another. Both are 1 long, and less
/// than half a turn apart.
#[derive(Clone, Copy, Debug)]
pub struct Slash {
    pub pivot: Vec3,
    pub from: Vec3,
    pub to: Vec3,
    /// How far the hilt is from the pivot. The tip is [`LENGTH`] further.
    pub hilt: f32,
}

impl Slash {
    /// A safe underestimate of the distance to the slot, for a slot of this width. Negative inside.
    fn distance(&self, p: Vec3, width: f32) -> f32 {
        let across = self.from.cross(self.to).normalize_or(Vec3::Y);
        let (p, half) = (p - self.pivot, width * 0.5);
        let flat = p.dot(across).abs() - half;
        let along = (p - across * p.dot(across)).length();
        let ends = (self.hilt - along).max(along - self.hilt - LENGTH);
        // The blade is as wide this way too, so that the parts of a swing overlap.
        let before = -p.dot(across.cross(self.from)) - half;
        let after = p.dot(across.cross(self.to)) - half;
        flat.max(ends).max(before).max(after)
    }

    /// A box around everything it can reach.
    fn bounds(&self) -> (Vec3, Vec3) {
        let reach = Vec3::splat(self.hilt + LENGTH);
        (self.pivot - reach, self.pivot + reach)
    }
}

/// How wide the slot is in a body.
fn width(body: &Body) -> f32 {
    THICKNESS.max(body.piece.cell * SPARE)
}

impl World {
    /// Cuts everything that can be cut out of the way of the blade. Returns whether there was anything.
    pub fn slash(&mut self, slash: &Slash) -> bool {
        let (lo, hi) = slash.bounds();
        let near = |b: &&Body| {
            let (other_lo, other_hi) = b.bounds();
            lo.cmple(other_hi).all() && other_lo.cmple(hi).all()
        };
        let near: Vec<u32> = self.bodies.iter().filter(near).map(|b| b.id).collect();
        let middle = (slash.from + slash.to).normalize_or(slash.from);
        let way = (slash.to - slash.from).normalize_or(Vec3::Y);
        let mut cut_any = false;
        for id in near {
            // Breaking one body moves the others about in the list.
            let Some(index) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            let body = &self.bodies[index];
            let (width, tower, wound) = (width(body), body.tower, body.wound());
            let mut ids = vec![id];
            let cut = self.carve(index, (lo, hi), &mut ids, |body| {
                let (position, rotation) = (body.position, body.rotation);
                let area = around(body, (lo, hi));
                let removed = (body.piece)
                    .carve_shape(area, |p| slash.distance(position + rotation * p, width));
                body.version += u32::from(removed);
                removed
            });
            if !cut {
                continue;
            }
            cut_any = true;
            self.effects.push(Effect::Chip {
                tower: Some(tower),
                point: slash.pivot + middle * (slash.hilt + LENGTH * 0.5),
                out: way,
                glass: false,
            });
            let Some(wound) = wound else { continue };
            for id in ids {
                if let Some(at) = self.bodies.iter().find(|b| b.id == id).map(|b| b.position) {
                    self.nudge(id, at, way * wound.push * PUSH, 1.0 / 60.0);
                }
            }
        }
        cut_any
    }
}

/// The box around a box in the world, as a body sees it.
fn around(body: &Body, (lo, hi): (Vec3, Vec3)) -> (Vec3, Vec3) {
    let middle = body.to_local((lo + hi) * 0.5);
    let half = glam::Mat3::from_quat(body.rotation.inverse()).abs() * ((hi - lo) * 0.5);
    (middle - half, middle + half)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{piece::Piece, props::DOLL};
    use glam::Quat;

    /// Half a turn from the left to the right, at this height, in as many parts as in the game.
    fn swing(world: &mut World, at: Vec3, tilt: f32) {
        let turn = Quat::from_rotation_z(tilt);
        let dir = |n: usize| {
            let angle = (n as f32 * 30.0 - 90.0).to_radians();
            turn * Vec3::new(angle.sin(), 0.0, -angle.cos())
        };
        for n in 0..6 {
            world.slash(&Slash {
                pivot: at,
                from: dir(n),
                to: dir(n + 1),
                hilt: 0.6,
            });
        }
    }

    /// A post of 2 x 10 x 1.5 m in the usual coarse grid is cut in two, wherever and however the blade goes.
    #[test]
    fn it_always_cuts_right_through_a_coarse_grid() {
        for n in 0..24 {
            let mut world = World::default();
            let post = Piece::cuboid(Vec3::new(2.0, 10.0, 1.5));
            let turn = Quat::from_rotation_y(n as f32 * 0.02);
            world.place(post, Vec3::new(0.0, 5.0, -1.4), turn, false);
            let at = Vec3::new(0.0, 4.5 + 0.043 * n as f32, 0.0);
            swing(&mut world, at, 0.03 * (n % 8) as f32);
            let volumes: Vec<f32> = world.bodies.iter().map(|b| b.piece.mass).collect();
            assert_eq!(volumes.len(), 2, "cut {n}: {volumes:?}");
            let lost = 30.0 - volumes.iter().sum::<f32>();
            assert!((0.5..5.0).contains(&lost), "cut {n} lost {lost}");
        }
    }

    #[test]
    fn it_cuts_a_ragdoll_with_a_slot_as_thin_as_the_blade_and_no_iron_door() {
        let mut world = World::default();
        world.add_doll(Vec3::new(0.0, 0.0, -1.5), Quat::IDENTITY, DOLL, Vec3::ZERO);
        let door = Piece::cuboid(Vec3::new(1.0, 2.0, 0.5));
        world.place(door, Vec3::new(1.8, 1.0, -0.8), Quat::IDENTITY, false);
        world.bodies[11].unbreakable = true;
        let mass = |world: &World| world.bodies.iter().map(|b| b.piece.mass).sum::<f32>();
        let before = mass(&world);
        // Through both thighs.
        swing(&mut world, Vec3::Y * 0.76, 0.0);
        assert_eq!(world.bodies.len(), 14);
        let lost = (before - mass(&world)) / 0.45;
        let expected = 2.0 * std::f32::consts::PI * 0.085 * 0.085 * THICKNESS;
        assert!((lost / expected - 1.0).abs() < 0.3, "{lost} of {expected}");
        assert_eq!(world.links.len(), 10);
    }
}
