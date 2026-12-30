//! What a lightsaber cuts: everything that its blade moves through. The game says where the blade is in each step,
//! and [`World::slash`] cuts what lies between there and where it was before.

use crate::physics::{Body, Effect, World};
use glam::Vec3;

/// From the hilt to the tip, and across, in metres.
pub const LENGTH: f32 = 2.0;
pub const THICKNESS: f32 = 0.1;
/// In a grid that is coarser than the blade, the slot gets as wide as a cell, and this much more to make up
/// for rounding. Of any two neighbouring nodes on either side, one is always in the slot then, so it shows, and
/// what it goes right through is in two parts.
const SPARE: f32 = 1.02;
/// The same for a stab, which leaves a round hole. No point is further than 0.71 cells from a line of nodes.
const STAB_SPARE: f32 = 1.42;
/// How hard it pushes a ragdoll or a crate for each metre that the blade moves, as a share of what a bullet does.
const PUSH: f32 = 1.0;
/// A cut raises dust if the blade moves at least this far in one step, in metres. Slower ones only give sparks.
const DUSTY: f32 = 0.2;
/// At most so many places give off sparks at once.
const MOST_SPARKS: usize = 2;
/// How close to the sides of its slot the blade has to be for that, in metres.
const CLOSE: f32 = 0.03;

/// Where a blade is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blade {
    pub hilt: Vec3,
    /// 1 long.
    pub dir: Vec3,
}

impl Blade {
    pub fn tip(&self) -> Vec3 {
        self.hilt + self.dir * LENGTH
    }

    /// The first place along the blade that is closer than `reach` to something, and the point on the surface of
    /// that. `surface` gives the distance to it, and the way out.
    fn first_touch(
        &self,
        reach: f32,
        surface: impl Fn(Vec3) -> (f32, Vec3),
    ) -> Option<(f32, Vec3)> {
        const STEP: f32 = 0.03;
        let mut far = 0.0;
        while far <= LENGTH {
            let p = self.hilt + self.dir * far;
            let (distance, out) = surface(p);
            if distance < reach {
                return Some((far, p - out * distance));
            }
            far += (distance - reach).max(STEP);
        }
        None
    }

    /// How far the end that moves the most is from where it was.
    pub fn moved(&self, before: &Self) -> f32 {
        let hilt = self.hilt.distance(before.hilt);
        hilt.max(self.tip().distance(before.tip()))
    }
}

/// The way of the blade from one place to another, as two triangles.
#[derive(Clone, Copy, Debug)]
pub struct Slash {
    pub from: Blade,
    pub to: Blade,
}

impl Slash {
    /// The distance to where the middle of the blade goes.
    fn distance(&self, p: Vec3) -> f32 {
        let (a, b) = (self.from.hilt, self.from.tip());
        let (c, d) = (self.to.tip(), self.to.hilt);
        to_triangle(p, [a, b, c]).min(to_triangle(p, [a, c, d]))
    }

    /// Whether the blade moves along itself more than to the side.
    fn is_stab(&self) -> bool {
        let sideways = |from: Vec3, to: Vec3| (to - from).reject_from(self.to.dir).length();
        let hilt = sideways(self.from.hilt, self.to.hilt);
        let side = hilt.max(sideways(self.from.tip(), self.to.tip()));
        side < 0.5 * self.to.moved(&self.from)
    }

    /// How wide the slot is in a body.
    fn width(&self, body: &Body) -> f32 {
        let spare = if self.is_stab() { STAB_SPARE } else { SPARE };
        THICKNESS.max(body.piece.cell * spare)
    }

    /// A box around everything it can reach, with a slot of this width.
    fn bounds(&self, width: f32) -> (Vec3, Vec3) {
        let ends = [self.from.tip(), self.to.hilt, self.to.tip()];
        let first = self.from.hilt;
        let (lo, hi) = (ends.iter()).fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        (lo - width * 0.5, hi + width * 0.5)
    }
}

fn to_triangle(p: Vec3, corners: [Vec3; 3]) -> f32 {
    let [a, b, c] = corners;
    let edges = [(a, b), (b, c), (c, a)];
    let across = (b - a).cross(c - a);
    // One without any width is only edges.
    let inside = |(from, to): (Vec3, Vec3)| (to - from).cross(p - from).dot(across) > 0.0;
    if across.length_squared() > 1e-10 && edges.into_iter().all(inside) {
        return (p - a).dot(across.normalize()).abs();
    }
    let to_edge = |(from, to): (Vec3, Vec3)| {
        let way = to - from;
        let share = (p - from).dot(way) / way.length_squared().max(1e-12);
        p.distance(from + way * share.clamp(0.0, 1.0))
    };
    edges.into_iter().map(to_edge).fold(f32::INFINITY, f32::min)
}

impl World {
    /// Cuts everything that can be cut out of the way of the blade. Returns whether there was anything.
    pub fn slash(&mut self, slash: &Slash) -> bool {
        let near = |b: &&Body| {
            let ((lo, hi), (other_lo, other_hi)) = (slash.bounds(slash.width(b)), b.bounds());
            lo.cmple(other_hi).all() && other_lo.cmple(hi).all()
        };
        let near: Vec<u32> = self.bodies.iter().filter(near).map(|b| b.id).collect();
        let (from, to) = (slash.from.tip(), slash.to.tip());
        let (way, moved) = (
            (to - from).normalize_or(Vec3::Y),
            slash.to.moved(&slash.from),
        );
        let mut cut_any = false;
        for id in near {
            // Breaking one body moves the others about in the list.
            let Some(index) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            let body = &self.bodies[index];
            let (half, tower, wound) = (slash.width(body) * 0.5, body.tower, body.wound());
            let reach = slash.bounds(half * 2.0);
            let mut ids = vec![id];
            let cut = self.carve(index, reach, &mut ids, |body| {
                let (position, rotation) = (body.position, body.rotation);
                let area = around(body, reach);
                let removed = (body.piece)
                    .carve_shape(area, |p| slash.distance(position + rotation * p) - half);
                body.version += u32::from(removed);
                removed
            });
            if !cut {
                continue;
            }
            cut_any = true;
            if moved > DUSTY {
                self.effects.push(Effect::Chip {
                    tower: Some(tower),
                    point: slash.to.hilt + slash.to.dir * LENGTH * 0.5,
                    out: way,
                    glass: false,
                    // Rufus wants none from blades and beams.
                    chunks: 0,
                });
            }
            let Some(wound) = wound else { continue };
            for id in ids {
                if let Some(at) = self.bodies.iter().find(|b| b.id == id).map(|b| b.position) {
                    let push = way * wound.push * PUSH * moved.min(1.0);
                    self.nudge(id, at, push, 1.0 / 60.0);
                }
            }
        }
        if cut_any {
            self.masonry.note_blade();
        }
        cut_any
    }

    /// Gives off sparks where the blade touches something, whether that can be cut or not. The sides of the slot
    /// that it is in count too, which can be a little away from the blade in a coarse grid.
    pub fn spark(&mut self, blade: &Blade) {
        let still = Slash {
            from: *blade,
            to: *blade,
        };
        let mut hits: Vec<(f32, Vec3, Option<u32>)> = Vec::new();
        for body in &self.bodies {
            let reach = THICKNESS.max(body.piece.cell * SPARE) * 0.5 + CLOSE;
            let ((lo, hi), (other_lo, other_hi)) = (still.bounds(reach * 2.0), body.bounds());
            if !(lo.cmple(other_hi).all() && other_lo.cmple(hi).all()) {
                continue;
            }
            let hit = blade.first_touch(reach, |p| {
                let (distance, out) = body.piece.clearance(body.to_local(p));
                (distance, body.rotation * out)
            });
            hits.extend(hit.map(|(far, point)| (far, point, Some(body.tower))));
        }
        let reach = THICKNESS * 0.5;
        for solid in &self.solids {
            let hit = blade.first_touch(reach, |p| solid.surface(p));
            hits.extend(hit.map(|(far, point)| (far, point, None)));
        }
        if self.ground {
            let hit = blade.first_touch(reach, |p| (p.y, Vec3::Y));
            hits.extend(hit.map(|(far, point)| (far, point, None)));
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, point, tower) in hits.into_iter().take(MOST_SPARKS) {
            self.effects.push(Effect::Spark {
                tower,
                point,
                out: -blade.dir,
            });
        }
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

    /// Half a turn from the left to the right, at this height, in as many steps as in the game.
    fn swing(world: &mut World, at: Vec3, tilt: f32) {
        let turn = Quat::from_rotation_z(tilt);
        let blade = |n: usize| {
            let angle = (n as f32 * 10.0 - 90.0).to_radians();
            let dir = turn * Vec3::new(angle.sin(), 0.0, -angle.cos());
            let hilt = at + dir * 0.6;
            Blade { hilt, dir }
        };
        for n in 0..18 {
            let (from, to) = (blade(n), blade(n + 1));
            world.slash(&Slash { from, to });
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

    /// Walking up to a wall with the blade straight ahead leaves a hole that starts at its front, in any grid.
    #[test]
    fn it_cuts_as_it_moves_slowly_into_a_wall() {
        for n in 0..20 {
            let mut world = World::default();
            let wall = Piece::cuboid(Vec3::new(8.0, 8.0, 3.0));
            // Its front is at 0.
            world.place(wall, Vec3::new(0.0, 4.0, -1.5), Quat::IDENTITY, true);
            let at = Vec3::new(0.037 * n as f32, 3.0 + 0.061 * n as f32, 0.0);
            let blade = |step: usize| Blade {
                hilt: at + Vec3::Z * (2.2 - 0.05 * step as f32),
                dir: Vec3::NEG_Z,
            };
            for step in 0..24 {
                let (from, to) = (blade(step), blade(step + 1));
                world.slash(&Slash { from, to });
            }
            let solid = |z: f32| world.bodies[0].first_material(at + Vec3::Z * z, Vec3::NEG_Z, 3.0);
            // The tip got 1 m deep.
            let first = solid(1.0).map(|far| 1.0 - far);
            assert!(
                first.is_some_and(|z| (-1.5..-0.6).contains(&z)),
                "{n}: {first:?}"
            );
        }
    }

    #[test]
    fn it_sparks_where_it_goes_into_something() {
        let mut world = World::default();
        world.place(
            Piece::cuboid(Vec3::splat(2.0)),
            Vec3::new(0.0, 1.0, -2.0),
            Quat::IDENTITY,
            true,
        );
        let mut sparks = |dir: Vec3| {
            world.effects.clear();
            world.spark(&Blade { hilt: Vec3::Y, dir });
            let points = world.effects.iter().map(|e| match e {
                Effect::Spark { point, .. } => *point,
                _ => panic!(),
            });
            points.collect::<Vec<_>>()
        };
        let ahead = sparks(Vec3::NEG_Z);
        assert!(ahead.len() == 1 && ahead[0].distance(Vec3::new(0.0, 1.0, -1.0)) < 0.05);
        assert_eq!(sparks(Vec3::NEG_Y).len(), 1, "the ground");
        assert!(sparks(Vec3::X).is_empty());
    }
}
