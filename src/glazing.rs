//! Glass that has been cut out of a building.
//!
//! A sheet of glass touches a floor every few metres, so a piece cut out of it nearly always still
//! touches one. That contact holds up the sheet, but it must not hold up a cut-out: once the cut
//! goes all the way round, the piece drops away from the building.

use crate::{
    physics::{Body, Effect, World},
    piece::Piece,
    structure::Part,
};
use bevy::math::Vec3;

/// Smallest piece of glass that falls as a body of its own, in cubic metres. Walls are 1 m thick, so
/// the usual limit would lose pieces that are nearly 3 m wide.
const MIN_GLASS: f32 = 1.0;
/// A smaller bit than that bursts into shards, unless it is less than this. Then it is only dust.
const MIN_SHARDS: f32 = 0.2;
/// Glass bigger than this keeps its hold on the floors when it is cut off, in cubic metres. That is
/// a sheet about 40 m square. Cutting a wall in half should not bring down either half.
const MAX_CUT_OUT: f32 = 1500.0;
/// Loose things up to this mass are too light to grind glass down when they touch it.
const LIGHT: f32 = 2.0 * MAX_CUT_OUT;
/// Speed at which a cut-out leaves the wall, or it would come to rest in its own hole...
const PEEL_SPEED: f32 = 4.0;
/// ...and how fast its top tips outwards, in radians per second.
const PEEL_SPIN: f32 = 0.25;

/// Whether glass survives being touched by loose things, the heaviest of which has this mass.
pub fn withstands(heaviest: f32) -> bool {
    heaviest <= LIGHT
}

impl World {
    /// Breaks a body that was just carved into its connected chunks. Bits of glass that are too
    /// small to be bodies burst into shards.
    pub fn split_up(&mut self, body: &Body) -> Vec<(Piece, Vec3)> {
        if body.part != Some(Part::Cladding) {
            return body.piece.clone().split(body.piece.least_volume()).chunks;
        }
        let split = body
            .piece
            .clone()
            .split(MIN_GLASS.min(body.piece.least_volume()));
        for (centre, volume) in split.crumbs {
            if volume >= MIN_SHARDS {
                self.effects.push(Effect::Glass {
                    tower: body.tower,
                    point: body.to_world(centre),
                    out: self.away_from_building(body, centre).unwrap_or(Vec3::Y),
                    radius: volume.sqrt() * 0.5,
                    speed: PEEL_SPEED,
                });
            }
        }
        split.chunks
    }

    /// The way out of the building through a sheet of glass, at a point relative to its centre of
    /// mass. `None` if the glass doesn't touch any concrete.
    pub fn away_from_building(&self, glass: &Body, point: Vec3) -> Option<Vec3> {
        let floors = self.welds.iter().filter_map(|weld| {
            let side = weld.ids.iter().position(|&id| id == glass.id)?;
            let other = weld.ids[1 - side];
            self.bodies
                .iter()
                .find(|b| b.id == other && b.is_concrete())
        });
        // Any floor will do, as they all lie on the same side.
        let floor = floors.into_iter().next()?;
        let mut across = Vec3::ZERO;
        across[glass.piece.size().min_position()] = 1.0;
        let across = glass.rotation * across;
        Some(
            across
                * (glass.to_world(point) - floor.position)
                    .dot(across)
                    .signum(),
        )
    }

    /// Lets go of glass that was cut out of a wall. It keeps its hold on glass next to it, so a cut
    /// that runs over the edge between two sheets has to go round the parts in both. `out` is the
    /// way out of the building.
    pub fn cut_free(&mut self, id: u32, out: Vec3) {
        let Some(glass) = self.bodies.iter().find(|b| b.id == id) else {
            return;
        };
        if glass.piece.mass > MAX_CUT_OUT {
            return;
        }
        let bodies = &self.bodies;
        let is_glass = |id| {
            let body = bodies.iter().find(|b| b.id == id);
            // Scoops of ice cream just come along.
            body.is_some_and(|b| b.part >= Some(Part::Cladding))
        };
        self.welds
            .retain(|weld| !weld.ids.contains(&id) || weld.ids.iter().all(|&id| is_glass(id)));

        // Parts in the sheets next to it, cut out earlier, may have been waiting for this one.
        let mut group = vec![id];
        let mut next = 0;
        while let Some(&id) = group.get(next) {
            for weld in self.welds.iter().filter(|weld| weld.ids.contains(&id)) {
                for other in weld.ids {
                    if !is_glass(other) {
                        return; // The building still holds them all.
                    }
                    if !group.contains(&other) {
                        group.push(other);
                    }
                }
            }
            next += 1;
        }
        for glass in self.bodies.iter_mut().filter(|b| group.contains(&b.id)) {
            glass.velocity = out * PEEL_SPEED;
            glass.spin = Vec3::Y.cross(out) * PEEL_SPIN;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        physics::Shot,
        structure::tests::{run, skyscraper},
    };
    use bevy::math::Vec2;

    /// Cuts the outline of a square out of the front wall, with balls that go no further. Returns
    /// the ids of the bodies that came off.
    fn cut_out(world: &mut World, centre: Vec2, half: f32, radius: f32) -> Vec<u32> {
        let before: Vec<u32> = world.bodies.iter().map(|b| b.id).collect();
        let steps = (half * 2.0 / radius).ceil() as u32;
        for i in 0..=steps {
            let t = half * (2.0 * i as f32 / steps as f32 - 1.0);
            for hole in [(t, -half), (t, half), (-half, t), (half, t)] {
                let from = (centre + Vec2::from(hole)).extend(60.0);
                let mut shot: Shot = world.launch(from, Vec3::NEG_Z, radius, 10.2);
                while !shot.finished() {
                    world.advance_shot(&mut shot, 5.0);
                }
            }
        }
        let new = world.bodies.iter().map(|b| b.id);
        new.filter(|id| !before.contains(id)).collect()
    }

    fn standing_mass(world: &World) -> f32 {
        let standing = world.bodies.iter().filter(|b| b.anchored);
        standing.map(|b| b.piece.mass).sum()
    }

    #[test]
    fn glass_that_is_cut_out_falls_whatever_its_size() {
        // The balls of both weapons, at a floor and between two floors.
        for (half, radius) in [(14.0, 3.0), (6.0, 3.0), (4.0, 0.35), (1.0, 0.35)] {
            for y in [90.5, 93.0] {
                let mut world = skyscraper();
                let ids = cut_out(&mut world, Vec2::new(20.0, y), half, radius);
                assert_eq!(ids.len(), 1, "cut-out of {half} m at {y} m");
                let place = |world: &World| {
                    let glass = world.bodies.iter().find(|b| b.id == ids[0]);
                    glass.map(|b| (b.position, b.piece.mass)).unwrap()
                };
                let (from, mass) = place(&world);
                let standing = standing_mass(&world);
                run(&mut world, 2.0);
                let (to, mass_after) = place(&world);
                // It drops almost freely and clears the wall, whole.
                assert!(to.y < from.y - 15.0, "{half} m at {y} m fell to {to}");
                assert!(to.z > from.z + 4.0);
                assert_eq!(mass, mass_after);
                // The rest of the building doesn't notice.
                assert_eq!(standing, standing_mass(&world));
            }
        }
    }

    #[test]
    fn a_cut_across_two_sheets_frees_the_parts_in_both_together() {
        // The sheets meet at a height of 117 m.
        let mut world = skyscraper();
        let ids = cut_out(&mut world, Vec2::new(20.0, 117.0), 5.0, 0.35);
        assert_eq!(ids.len(), 2);
        run(&mut world, 1.0);
        let parts = || world.bodies.iter().filter(|b| ids.contains(&b.id));
        assert!(parts().all(|b| !b.anchored && b.velocity.y < -8.0));
        assert_eq!(
            parts().next().unwrap().cluster,
            parts().last().unwrap().cluster
        );
    }

    #[test]
    fn a_wall_with_a_gash_in_it_stays_up() {
        // Cut on three sides only.
        let mut world = skyscraper();
        for x in -8..=8 {
            for y in [85.0, 95.0] {
                world.advance_shot(
                    &mut Shot::new(Vec3::new(x as f32, y, 60.0), Vec3::NEG_Z, 1.0, 10.2),
                    20.0,
                );
            }
        }
        assert!(world.bodies.iter().all(|b| b.anchored));
    }

    #[test]
    fn glass_that_lands_hard_breaks_but_stays() {
        let mut world = skyscraper();
        let before: Vec<u32> = world.bodies.iter().map(|b| b.id).collect();
        cut_out(&mut world, Vec2::new(20.0, 90.5), 9.0, 0.35);
        let pieces = |world: &World| -> Vec<f32> {
            let new = world.bodies.iter().filter(|b| !before.contains(&b.id));
            new.map(|b| b.piece.mass).collect()
        };
        let whole: f32 = pieces(&world).iter().sum();
        run(&mut world, 9.0);
        let left = pieces(&world);
        println!("{whole} m3 became {left:.0?}");
        assert!(left.len() > 3);
        assert!(left.iter().sum::<f32>() > 0.85 * whole);
    }

    #[test]
    fn many_cut_outs_can_fall_at_once() {
        let mut world = skyscraper();
        for x in -6..6 {
            for y in [40.5, 80.5] {
                cut_out(&mut world, Vec2::new(x as f32 * 7.0, y), 2.5, 0.35);
            }
        }
        let loose = world.count_loose();
        assert_eq!(loose, 24);
        let started = std::time::Instant::now();
        run(&mut world, 5.0);
        let step = started.elapsed().as_secs_f32() * 1000.0 / 300.0;
        println!(
            "{loose} loose, then {}, steps {step:.2} ms",
            world.count_loose()
        );
    }
}
