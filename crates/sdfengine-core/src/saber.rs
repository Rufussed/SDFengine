//! What a lightsaber cuts: everything that its blade moves through. The game says where the blade is in each step,
//! and [`World::slash`] cuts what lies between there and where it was before. A blade can be of any length, so
//! the beam that is 100 m long is one as well.

use crate::{
    physics::{Body, Effect, World},
    piece::Bounds,
};
use glam::{Quat, Vec3};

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
/// At most so many places give off sparks at once, and so many raise dust in one cut.
const MOST_SPARKS: usize = 2;
const MOST_DUST: usize = 6;
/// A blade that turns further than this at once, in radians, is moved in several steps. The way of its tip is cut
/// short a little in each.
const MOST_TURN: f32 = 0.2;
/// How close to the sides of its slot the blade has to be for that, in metres.
const CLOSE: f32 = 0.03;

/// Where a blade is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blade {
    pub hilt: Vec3,
    /// 1 long.
    pub dir: Vec3,
    /// From the hilt to the tip, and across, in metres.
    pub length: f32,
    pub thickness: f32,
    /// How wide it cuts the limbs of ragdolls, which have a much finer grid than anything else, in metres.
    pub in_limbs: f32,
}

impl Blade {
    fn at(&self, far: f32) -> Vec3 {
        self.hilt + self.dir * far
    }

    pub fn tip(&self) -> Vec3 {
        self.at(self.length)
    }

    /// The first place along this stretch of the blade that is closer than `reach` to something, and the point on the surface of
    /// that. `surface` gives the distance to it, and the way out.
    fn first_touch(
        &self,
        (near, end): (f32, f32),
        reach: f32,
        surface: impl Fn(Vec3) -> (f32, Vec3),
    ) -> Option<(f32, Vec3)> {
        const STEP: f32 = 0.03;
        let mut far = near;
        while far <= end {
            let p = self.at(far);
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
        self.width_in(body, body.piece.cell)
    }

    /// The same if its grid had nodes this far apart.
    fn width_in(&self, body: &Body, cell: f32) -> f32 {
        let spare = if self.is_stab() { STAB_SPARE } else { SPARE };
        let thickness = if body.is_limb() {
            self.to.in_limbs
        } else {
            self.to.thickness
        };
        thickness.max(cell * spare)
    }

    /// Cuts the slot out of a body. Something small gets a finer grid first, or not much would be left of it. Debris that
    /// fades is cut at its full size, and the caller has to shrink what is left again. Returns whether it removed
    /// anything.
    fn cut(&self, body: &mut Body) -> bool {
        let (position, rotation, scale) = (body.position, body.rotation, body.scale);
        let to_blade = |p: Vec3| self.distance(position + rotation * p);
        let parts = body.piece.parts_for_blade();
        if parts == 1 && !body.is_fading() {
            let half = self.width(body) * 0.5;
            let removed = body.piece.carve_near(|p| to_blade(p) - half);
            body.version += u32::from(removed);
            return removed;
        }
        let reach = self.width(body) * 0.5 + body.piece.cell;
        if !(body.piece.solid_balls()).any(|(p, radius)| to_blade(p) < reach + radius) {
            return false;
        }
        let mut piece = body.full_size().into_owned();
        if parts > 1 {
            piece = piece.refined(parts);
        }
        let half = self.width_in(body, piece.cell * scale) * 0.5;
        let removed = piece.carve_near(|p| (to_blade(p * scale) - half) / scale);
        if removed {
            (body.piece, body.scale) = (piece, 1.0);
            body.version += 1;
        }
        removed
    }

    /// How far along the blade a ball can be that it goes through: from here to there, or `None` if it is out
    /// of reach.
    fn stretch(&self, centre: Vec3, radius: f32) -> Option<(f32, f32)> {
        // No point of the way is further than that from the same point of the blade where it starts.
        let reach = radius + self.to.moved(&self.from);
        let far = (centre - self.from.hilt).dot(self.from.dir);
        let (near, far) = ((far - reach).max(0.0), (far + reach).min(self.to.length));
        (near < far && self.distance(centre) < radius).then_some((near, far))
    }

    /// A box around everything that this stretch of the blade can reach, with a slot of this width.
    fn bounds(&self, (near, far): (f32, f32), width: f32) -> Bounds {
        let first = self.from.at(near);
        let ends = [self.from.at(far), self.to.at(near), self.to.at(far)];
        let (lo, hi) = (ends.iter()).fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        (lo - width * 0.5, hi + width * 0.5)
    }

    /// The same way in steps in which the blade doesn't turn far.
    fn parts(&self) -> impl Iterator<Item = Self> + use<> {
        let Self { from, to } = *self;
        let count = (from.dir.angle_between(to.dir) / MOST_TURN).ceil().max(1.0) as usize;
        let turn = Quat::from_rotation_arc(from.dir, to.dir);
        let at = move |n: usize| match n {
            0 => from,
            n if n == count => to,
            n => {
                let share = n as f32 / count as f32;
                Blade {
                    hilt: from.hilt.lerp(to.hilt, share),
                    dir: Quat::IDENTITY.slerp(turn, share) * from.dir,
                    ..to
                }
            }
        };
        (0..count).map(move |n| Self {
            from: at(n),
            to: at(n + 1),
        })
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
        let mut dust = Vec::new();
        let mut cut_any = false;
        for part in slash.parts() {
            cut_any |= self.slash_part(&part, &mut dust);
        }
        // Those at the hilt are the ones that are seen best.
        dust.sort_by(|a, b| a.0.total_cmp(&b.0));
        let dust = dust.into_iter().take(MOST_DUST);
        self.effects.extend(dust.map(|(_, effect)| effect));
        if cut_any {
            self.masonry.note_blade();
        }
        cut_any
    }

    /// `dust` gets what goes up in dust, and how far along the blade that is.
    fn slash_part(&mut self, slash: &Slash, dust: &mut Vec<(f32, Effect)>) -> bool {
        let stretch = |b: &Body| {
            let radius = b.piece.size().length() * 0.5 + slash.width(b) * 0.5;
            slash.stretch(b.to_world(b.piece.box_centre()), radius)
        };
        let near = self.bodies.iter().filter_map(|b| {
            let stretch = stretch(b)?;
            let area = overlap(slash.bounds(stretch, slash.width(b)), b.bounds())?;
            Some((b.id, stretch, area))
        });
        let near: Vec<_> = near.collect();
        let mut cut_any = self.slash_elastics(slash);
        let (from, to) = (slash.from.tip(), slash.to.tip());
        let way = (to - from).normalize_or(Vec3::Y);
        for (id, (start, end), area) in near {
            // Breaking one body moves the others about in the list.
            let Some(index) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            let body = &self.bodies[index];
            let (tower, wound) = (body.tower, body.wound());
            let (scale, middle, velocity) = (body.scale, body.position, body.velocity);
            let mut ids = vec![id];
            if !self.carve(index, area, &mut ids, |body| slash.cut(body)) {
                continue;
            }
            if scale < 1.0 {
                // It was cut at its full size, and goes on fading from where it was.
                for body in self.bodies.iter_mut().filter(|b| ids.contains(&b.id)) {
                    let offset = (body.position - middle) * scale;
                    body.position = middle + offset;
                    body.velocity = velocity + body.spin.cross(offset);
                    body.piece.shrink(scale);
                    body.scale = scale;
                }
            }
            cut_any = true;
            // How far the blade moved in there, and not at its tip.
            let moved = slash.to.at(end).distance(slash.from.at(end));
            if moved > DUSTY {
                let point = slash.to.at((start + end) * 0.5);
                let effect = Effect::Chip {
                    tower: Some(tower),
                    // Not outside of what is cut, as the stretch is a bit longer than that.
                    point: point.clamp(area.0, area.1),
                    out: way,
                    glass: false,
                    // Rufus wants none from blades and beams.
                    chunks: 0,
                };
                dust.push((start, effect));
            }
            let Some(wound) = wound else { continue };
            for id in ids {
                if let Some(at) = self.bodies.iter().find(|b| b.id == id).map(|b| b.position) {
                    let push = way * wound.push * PUSH * moved.min(1.0);
                    self.nudge(id, at, push, 1.0 / 60.0);
                }
            }
        }
        cut_any
    }

    /// Cuts what is elastic out of the way of the blade.
    fn slash_elastics(&mut self, slash: &Slash) -> bool {
        if self.elastics.is_empty() {
            return false;
        }
        let area = slash.bounds((0.0, slash.to.length), slash.to.thickness);
        let slot = |p: Vec3, cell: f32| {
            let width = slash.to.thickness.max(cell * SPARE);
            slash.distance(p) - width * 0.5
        };
        self.carve_elastics(area, slot, |_| {})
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
            let reach = blade.thickness.max(body.piece.cell * SPARE) * 0.5 + CLOSE;
            let radius = body.piece.size().length() * 0.5 + reach;
            let middle = body.to_world(body.piece.box_centre());
            let Some(stretch) = still.stretch(middle, radius) else {
                continue;
            };
            let hit = blade.first_touch(stretch, reach, |p| {
                let (distance, out) = body.piece.clearance(body.to_local(p));
                (distance, body.rotation * out)
            });
            hits.extend(hit.map(|(far, point)| (far, point, Some(body.tower))));
        }
        let reach = blade.thickness * 0.5;
        let all = (0.0, blade.length);
        for solid in &self.solids {
            let hit = blade.first_touch(all, reach, |p| solid.surface(p));
            hits.extend(hit.map(|(far, point)| (far, point, None)));
        }
        if self.ground {
            let hit = blade.first_touch(all, reach, |p| (p.y, Vec3::Y));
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

/// What two boxes have in common.
fn overlap((lo, hi): Bounds, (other_lo, other_hi): Bounds) -> Option<Bounds> {
    let (lo, hi) = (lo.max(other_lo), hi.min(other_hi));
    lo.cmple(hi).all().then_some((lo, hi))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        piece::Piece,
        props::{DOLL, LIMBS},
    };

    const LENGTH: f32 = 2.0;
    const THICKNESS: f32 = 0.1;
    const IN_LIMBS: f32 = 0.05;

    /// As long and thick as the lightsaber of the game.
    fn saber(hilt: Vec3, dir: Vec3) -> Blade {
        Blade {
            hilt,
            dir,
            length: LENGTH,
            thickness: THICKNESS,
            in_limbs: IN_LIMBS,
        }
    }

    /// Half a turn from the left to the right, at this height, in as many steps as in the game.
    fn swing(world: &mut World, at: Vec3, tilt: f32) {
        let turn = Quat::from_rotation_z(tilt);
        let blade = |n: usize| {
            let angle = (n as f32 * 10.0 - 90.0).to_radians();
            let dir = turn * Vec3::new(angle.sin(), 0.0, -angle.cos());
            let hilt = at + dir * 0.6;
            saber(hilt, dir)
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

    /// The leg of a bench is only 3 cells wide, and so are the bits of it.
    #[test]
    fn it_cuts_small_things_in_two_again_and_again() {
        let mut world = World::default();
        let leg = Piece::with_cell(Vec3::new(0.3, 0.5, 0.5), 0.1);
        world.place(leg, Vec3::new(0.0, 0.25, -1.4), Quat::IDENTITY, false);
        swing(&mut world, Vec3::Y * 0.25, 0.0);
        let volumes: Vec<f32> = world.bodies.iter().map(|b| b.piece.mass).collect();
        assert_eq!(volumes.len(), 2);
        assert!(
            volumes.iter().all(|v| (0.025..0.033).contains(v)),
            "{volumes:?}"
        );
        // Now they fade, and go on doing that from where they were once they are cut again.
        for _ in 0..30 {
            world.step(1.0 / 60.0);
        }
        let scale = world.bodies[0].scale;
        assert!(scale < 0.95 && world.bodies[1].scale == scale);
        let middles: Vec<Vec3> = world.bodies.iter().map(|b| b.position).collect();
        let blade = |x: f32| saber(Vec3::new(x, 0.6, -1.4), Vec3::NEG_Y);
        for n in -5..5 {
            let (from, to) = (blade(n as f32 * 0.1), blade((n + 1) as f32 * 0.1));
            world.slash(&Slash { from, to });
        }
        assert_eq!(world.bodies.len(), 4);
        for body in &world.bodies {
            assert_eq!(body.scale, scale);
            assert!((body.piece.cell - 0.025 * scale).abs() < 1e-5);
            assert!(middles.iter().any(|p| p.distance(body.position) < 0.15));
        }
        for _ in 0..360 {
            world.step(1.0 / 60.0);
        }
        assert!(world.bodies.is_empty());
    }

    #[test]
    fn it_cuts_a_ragdoll_with_a_slot_as_thin_as_the_blade_and_no_iron_door() {
        let mut world = World::default();
        world.add_doll(Vec3::new(0.0, 0.0, -1.5), Quat::IDENTITY, DOLL, Vec3::ZERO);
        let door = Piece::cuboid(Vec3::new(1.0, 2.0, 0.5));
        world.place(door, Vec3::new(1.8, 1.0, -0.8), Quat::IDENTITY, false);
        world.bodies[LIMBS.len()].unbreakable = true;
        let mass = |world: &World| world.bodies.iter().map(|b| b.piece.mass).sum::<f32>();
        let before = mass(&world);
        // Through both thighs.
        swing(&mut world, Vec3::Y * 0.76, 0.0);
        assert_eq!(world.bodies.len(), LIMBS.len() + 3);
        let lost = (before - mass(&world)) / 0.45;
        let expected = 2.0 * std::f32::consts::PI * 0.085 * 0.085 * IN_LIMBS;
        assert!((lost / expected - 1.0).abs() < 0.3, "{lost} of {expected}");
        assert_eq!(world.links.len(), 12);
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
            let blade = |step: usize| {
                let hilt = at + Vec3::Z * (2.2 - 0.05 * step as f32);
                saber(hilt, Vec3::NEG_Z)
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

    /// A blade of 100 m goes through everything in its way at once, also if it turns by half a circle in one step.
    #[test]
    fn a_long_one_cuts_a_row_of_posts_and_all_around() {
        let post = || Piece::cuboid(Vec3::new(2.0, 10.0, 2.0));
        let mut world = World::default();
        for n in 1..=9 {
            let at = Vec3::new(0.0, 5.0, -10.0 * n as f32);
            world.place(post(), at, Quat::IDENTITY, false);
        }
        // To one side and behind.
        world.place(post(), Vec3::new(60.0, 5.0, 0.0), Quat::IDENTITY, false);
        world.place(post(), Vec3::new(0.0, 5.0, 40.0), Quat::IDENTITY, false);
        // Too far away, and too high.
        world.place(post(), Vec3::NEG_Z * 104.0, Quat::IDENTITY, false);
        world.place(post(), Vec3::new(5.0, 12.0, -20.0), Quat::IDENTITY, false);
        let blade = |degrees: f32| Blade {
            length: 100.0,
            ..saber(
                Vec3::Y * 5.0,
                Quat::from_rotation_y(-degrees.to_radians()) * Vec3::NEG_Z,
            )
        };
        let sweep = |from: f32, to: f32| Slash {
            from: blade(from),
            to: blade(to),
        };
        world.slash(&sweep(-15.0, 15.0));
        assert_eq!(world.bodies.len(), 13 + 9, "the row");
        assert!(world.effects.len() <= MOST_DUST, "not too much dust");
        world.slash(&sweep(15.0, 190.0));
        assert_eq!(world.bodies.len(), 13 + 11, "all around");
    }

    /// Rufus cut a fir with the beam, and its top stayed up in the air: the welds between its cones reached
    /// across the cut. All of it above a cut has to come down, and the trunk keeps what is below.
    #[test]
    fn a_fir_that_is_cut_through_loses_its_top_and_keeps_the_rest() {
        let file = include_bytes!("../../../assets/scenes/scene09-snow-garden.glb");
        let firs = [
            (Vec3::new(-7.2, 0.0, -7.0), 5.4),
            (Vec3::new(6.9, 0.0, -5.6), 4.4),
            (Vec3::new(-7.4, 0.0, 4.4), 3.8),
        ];
        let mut level = crate::level::Level::from_glb(file).unwrap();
        // Quicker to build without the snow.
        level.snow.clear();
        let mut world = World::from_level(&mut level);
        let bodies = std::mem::take(&mut world.bodies);
        let welds = std::mem::take(&mut world.welds);
        for n in 0..96 {
            let (foot, height) = firs[n % 3];
            // Somewhere from just above the ground to near the tip, and level or steep.
            let share = 0.25 + 0.6 * ((n * 37 % 97) as f32 / 97.0);
            let turn = Quat::from_rotation_z(-0.9 + 1.8 * ((n * 61 % 89) as f32 / 88.0));
            let at = foot + Vec3::Y * height * share;
            let is_near = |b: &&Body| b.position.with_y(0.0).distance(foot) < 1.0;
            world.bodies = bodies.iter().filter(is_near).cloned().collect();
            assert_eq!(world.bodies.len(), 4, "a trunk and three cones");
            let trunk = world.bodies[0].id;
            let ids: Vec<u32> = world.bodies.iter().map(|b| b.id).collect();
            let own = |w: &&crate::structure::Weld| ids.contains(&w.ids[0]);
            world.welds = welds.iter().filter(own).cloned().collect();

            let blade = |step: usize| {
                let angle = (step as f32 * 2.0 - 30.0).to_radians();
                Blade {
                    length: 20.0,
                    ..saber(
                        at + Vec3::Z * 5.0,
                        turn * Vec3::new(angle.sin(), 0.0, -angle.cos()),
                    )
                }
            };
            for step in 0..30 {
                let (from, to) = (blade(step), blade(step + 1));
                world.slash(&Slash { from, to });
            }
            world.regroup();
            let up = turn * Vec3::Y;
            for body in &world.bodies {
                let above = (body.position - at).dot(up);
                if above > 0.0 {
                    let floats = body.anchored;
                    assert!(!floats, "cut {n}: {above} m above it at {}", body.position);
                }
            }
            let stands = |id: u32| world.bodies.iter().any(|b| b.id == id && b.anchored);
            assert!(stands(trunk), "cut {n}: the trunk");
            // The biggest part of the lowest cone, if that is below the cut and still around the trunk.
            let lowest = world.bodies.iter().find(|b| b.id == ids[1]).unwrap();
            if (lowest.position - at).dot(up) < 0.0 {
                assert!(lowest.anchored, "cut {n}: the lowest cone");
            }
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
            world.spark(&saber(Vec3::Y, dir));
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
