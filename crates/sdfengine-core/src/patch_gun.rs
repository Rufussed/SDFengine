//! The cubes of the patchGun, which fill holes.
//!
//! A cube flies straight until it touches something, backs off a little, and grows from there along the
//! three axes of the world. If it flew through a hole and hit nothing in there, it goes back to that. It grows only through *gaps*: places that lie between two solid things, such as
//! the sides of a hole. So it ends level with a wall, and not somewhere in the sky. See [`Space::is_gap`].
//!
//! While it grows, it is only a box. Then it becomes a body: that box, less everything solid that it reached
//! into, so it fits a ragged hole exactly. It goes on past the face of the wall by [`BULGE`], so that repairs
//! show. In a dry-stacked wall it becomes one of the blocks, and anything else it is fused to. Drawing and
//! firing the cubes is up to the game.

use crate::{
    physics::{Body, Effect, World},
    piece::Piece,
    structure::{Part, weld_inset},
    substance::Substance,
    trebuchet,
};
use glam::{Quat, Vec3};

/// How wide a cube is for what it hits, in metres. It is drawn bigger.
pub const COLLIDER: f32 = 0.1;
/// How far it backs off from what it hit, in metres.
const RETREAT: f32 = 1.0;
/// Once it is this far past a hole that it flew through, it turns back to fill that, in metres.
const TURNS_AFTER: f32 = 30.0;
/// How far it sticks out of an open side in the end, as a share of its size that way.
const BULGE: f32 = 0.1;
/// Two things have a gap between them if they are no further apart than this, in metres.
const WIDEST_GAP: f32 = 10.0;
/// No cube gets bigger than this, in metres.
const LONGEST: f32 = 16.0;
/// Something solid on any other side of a gap counts up to this distance, in metres.
const BESIDE: f32 = 5.0;
/// This many of the six sides of a gap have to be solid...
const SIDES: usize = 3;
/// ...or this many if only a floor and a ceiling are opposite each other. Otherwise a cube that fills a
/// window would go on into the room behind it, which has the wall as its third side.
const SIDES_IN_ROOM: usize = 4;

/// In metres per second.
const SPEED: f32 = 100.0;
const RETREAT_SPEED: f32 = 6.0;
/// It goes faster if that would take longer than this, in seconds.
const RETREAT_TIME: f32 = 0.4;
/// How fast each side moves outwards.
const GROWTH: f32 = 6.0;
/// How far a cube flies if it hits nothing, in metres.
const RANGE: f32 = 1000.0;

/// Each side moves outwards by this much at a time, in metres.
const LAYER: f32 = 0.1;
/// How far apart the points are at which a layer is looked at, and how many there are at most across it.
const SPACING: f32 = 0.3;
const MOST_ACROSS: f32 = 8.0;
/// A side has come up against something once less than this share of the next layer is free. So lumps don't
/// stop it, but end up inside.
const FREE: f32 = 0.1;
/// A side that ends in the open does so where less than this share of what is free is in a gap.
const ENCLOSED: f32 = 0.5;
/// Sides that came up against something reach this far into it, so that no slit is left.
const OVERLAP: f32 = 0.15;
/// The outline of a hole is taken this far in from an open side, where the edges are less worn, in metres.
const MOUTH: f32 = 0.25;
/// Anything thinner than this isn't worth keeping, in metres.
const LEAST_SIZE: f32 = 0.2;

/// The tower numbers of finished cubes, which decide their colour. Each has its own, from here down.
const FIRST_TOWER: u32 = trebuchet::TOWER - 1;
const LAST_TOWER: u32 = FIRST_TOWER - 1_000_000;

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

/// Whether a tower number is that of a finished cube.
pub fn is_patch(tower: u32) -> bool {
    (LAST_TOWER..=FIRST_TOWER).contains(&tower)
}

/// A cube that hasn't become a body yet.
pub struct Cube {
    /// Its lowest and highest corner.
    pub lo: Vec3,
    pub hi: Vec3,
    dir: Vec3,
    stage: Stage,
}

enum Stage {
    Flying {
        travelled: f32,
        hole: Option<Passed>,
    },
    Retreating {
        left: f32,
        speed: f32,
    },
    Growing,
    Finished,
}

/// A hole that a cube flew through, by how far it had travelled at both ends.
#[derive(Clone, Copy)]
struct Passed {
    from: f32,
    to: f32,
}

impl Cube {
    pub fn new(position: Vec3, dir: Vec3) -> Self {
        Self {
            lo: position - COLLIDER * 0.5,
            hi: position + COLLIDER * 0.5,
            dir,
            stage: Stage::Flying {
                travelled: 0.0,
                hole: None,
            },
        }
    }

    pub fn centre(&self) -> Vec3 {
        (self.lo + self.hi) * 0.5
    }

    /// How fast it moves as a whole.
    pub fn velocity(&self) -> Vec3 {
        match self.stage {
            Stage::Flying { .. } => self.dir * SPEED,
            Stage::Retreating { speed, .. } => self.dir * -speed,
            _ => Vec3::ZERO,
        }
    }

    /// Whether it has become a body, or is gone.
    pub fn finished(&self) -> bool {
        matches!(self.stage, Stage::Finished)
    }

    fn shift(&mut self, by: Vec3) {
        self.lo += by;
        self.hi += by;
    }
}

/// Everything solid near a cube.
struct Space<'a> {
    world: &'a World,
    near: Vec<&'a Body>,
}

impl<'a> Space<'a> {
    fn new(world: &'a World, lo: Vec3, hi: Vec3) -> Self {
        let near = |b: &&Body| {
            let (other_lo, other_hi) = b.bounds();
            lo.cmple(other_hi).all() && other_lo.cmple(hi).all()
        };
        Self {
            world,
            near: world.bodies.iter().filter(near).collect(),
        }
    }

    /// The distance to the nearest solid thing, negative inside it.
    fn distance(&self, p: Vec3) -> f32 {
        let ground = if self.world.ground { p.y } else { f32::MAX };
        let solids = self.world.solids.iter().map(|s| s.surface(p).0);
        let bodies = self.near.iter().map(|b| b.piece.distance(b.to_local(p)));
        solids.chain(bodies).fold(ground, f32::min)
    }

    /// How far it is to the first solid thing on a line, if that is within `reach`.
    fn look(&self, from: Vec3, dir: Vec3, reach: f32) -> Option<f32> {
        let ground = (self.world.ground && dir.y < 0.0).then(|| (from.y / -dir.y).max(0.0));
        let solid = self.world.first_solid(from, dir, 0.0, reach);
        // Each only has to be nearer than what was found before.
        let start = [ground, solid.map(|(distance, _)| distance)];
        let start = start.into_iter().flatten().fold(reach, f32::min);
        let nearest = self.near.iter().fold(start, |nearest, b| {
            b.first_material(from, dir, nearest).unwrap_or(nearest)
        });
        (nearest < reach).then_some(nearest)
    }

    /// Whether a free place lies between two solid things that are opposite each other, with more on its
    /// other sides.
    fn is_gap(&self, p: Vec3) -> bool {
        let mut sides = 0;
        let mut needed = usize::MAX;
        for axis in AXES {
            let found = [axis, -axis].map(|dir| self.look(p, dir, WIDEST_GAP));
            if matches!(found, [Some(a), Some(b)] if a + b <= WIDEST_GAP) {
                sides += 2;
                let is_upright = axis == Vec3::Y;
                needed = needed.min(if is_upright { SIDES_IN_ROOM } else { SIDES });
            } else {
                let beside = found.iter().flatten().filter(|&&d| d <= BESIDE);
                sides += beside.count();
            }
        }
        sides >= needed
    }

    /// What is right outside one side of a box.
    fn beyond(&self, (lo, hi): (Vec3, Vec3), axis: usize, upwards: bool) -> Beyond {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let across = |side: usize| ((hi - lo)[side] / SPACING).ceil().clamp(1.0, MOST_ACROSS);
        let (columns, rows) = (across(u), across(v));
        let mut free = Vec::new();
        for i in 0..columns as u32 {
            for j in 0..rows as u32 {
                let mut p = lo;
                p[u] += (hi - lo)[u] * (i as f32 + 0.5) / columns;
                p[v] += (hi - lo)[v] * (j as f32 + 0.5) / rows;
                p[axis] = if upwards {
                    hi[axis] + LAYER * 0.5
                } else {
                    lo[axis] - LAYER * 0.5
                };
                if self.distance(p) > 0.0 {
                    free.push(p);
                }
            }
        }
        if (free.len() as f32) < FREE * columns * rows {
            return Beyond::Solid;
        }
        // Stops looking as soon as the outcome is clear.
        let enough = (free.len() as f32 * ENCLOSED).ceil() as usize;
        let mut missing = enough;
        for (n, &p) in free.iter().enumerate() {
            if self.is_gap(p) {
                missing -= 1;
                if missing == 0 {
                    return Beyond::Gap;
                }
            }
            if free.len() - n - 1 < missing {
                break;
            }
        }
        Beyond::Open
    }
}

/// What a side of a cube would grow into.
#[derive(Clone, Copy, PartialEq)]
enum Beyond {
    Gap,
    Solid,
    Open,
}

impl World {
    /// Moves a cube on, or lets it grow.
    pub fn advance_cube(&mut self, cube: &mut Cube, dt: f32) {
        match cube.stage {
            Stage::Flying { travelled, hole } => self.fly(cube, travelled, hole, SPEED * dt),
            Stage::Retreating { left, speed } => {
                let step = (speed * dt).min(left);
                cube.shift(cube.dir * -step);
                cube.stage = if step < left {
                    Stage::Retreating {
                        left: left - step,
                        speed,
                    }
                } else {
                    Stage::Growing
                };
            }
            Stage::Growing => {
                let layers = (GROWTH * dt / LAYER).round().max(1.0) as u32;
                if !(0..layers).all(|_| self.grow(cube)) {
                    self.finish(cube);
                    cube.stage = Stage::Finished;
                }
            }
            Stage::Finished => {}
        }
    }

    /// Moves a flying cube on, until it hits something. If it was aimed right through a hole, it may never
    /// do that nearby, so it also remembers the last hole that it flew through.
    fn fly(&self, cube: &mut Cube, travelled: f32, hole: Option<Passed>, step: f32) {
        let from = cube.centre();
        // Its collider is so small that a line will do.
        let ahead = step + COLLIDER;
        let to = from + cube.dir * ahead;
        let reach = WIDEST_GAP;
        let space = Space::new(self, from.min(to) - reach, from.max(to) + reach);
        let hit = space.look(from, cube.dir, ahead);
        // Clear of a surface that it hit at a slant as well.
        let step = hit.map_or(step, |distance| (distance - COLLIDER).max(0.0));
        let hole = self.pass_holes(&space, cube, travelled, hole, step);
        cube.shift(cube.dir * step);
        let travelled = travelled + step;

        // As far back as it goes, without coming out of a shallow hole again.
        const STEPS: u32 = 10;
        let usual = RETREAT.min(travelled);
        let near = || {
            let backs = (0..=STEPS).rev().map(|n| usual * n as f32 / STEPS as f32);
            hit.and_then(|_| {
                let mut backs = backs;
                backs.find(|&back| space.is_gap(cube.centre() - cube.dir * back))
            })
        };
        let hole = hole.filter(|hole| hole.to - hole.from < LONGEST);
        let far = || hole.map(|hole| travelled - (hole.from + hole.to) * 0.5);
        let is_past = hole.is_some_and(|hole| travelled - hole.to > TURNS_AFTER);
        let left = if is_past {
            far()
        } else if hit.is_some() {
            near().or_else(far).or(Some(usual))
        } else {
            None
        };
        cube.stage = match left {
            Some(left) => Stage::Retreating {
                left,
                speed: RETREAT_SPEED.max(left / RETREAT_TIME),
            },
            None if travelled < RANGE => Stage::Flying { travelled, hole },
            None => Stage::Finished,
        };
    }

    /// Looks for holes on the next `step` metres of a cube's way. `hole` is the last one so far.
    fn pass_holes(
        &self,
        space: &Space,
        cube: &Cube,
        travelled: f32,
        mut hole: Option<Passed>,
        step: f32,
    ) -> Option<Passed> {
        /// Less than the thickness of any glass, in metres.
        const STRIDE: f32 = 0.2;
        if space.near.is_empty() {
            return hole;
        }
        let strides = (step / STRIDE).ceil() as u32;
        for n in 0..strides {
            let on = step * n as f32 / strides as f32;
            if !space.is_gap(cube.centre() + cube.dir * on) {
                continue;
            }
            let at = travelled + on;
            hole = match hole {
                Some(known) if at - known.to < 2.0 * STRIDE => Some(Passed { to: at, ..known }),
                _ => Some(Passed { from: at, to: at }),
            };
        }
        hole
    }

    /// Moves every side of a cube outwards that has a gap beyond it. Returns whether there were any.
    fn grow(&self, cube: &mut Cube) -> bool {
        let (lo, hi) = (cube.lo, cube.hi);
        let space = Space::new(self, lo - WIDEST_GAP - LAYER, hi + WIDEST_GAP + LAYER);
        let mut grew = false;
        for axis in 0..3 {
            for upwards in [false, true] {
                let has_room = cube.hi[axis] - cube.lo[axis] + LAYER <= LONGEST;
                if has_room && space.beyond((lo, hi), axis, upwards) == Beyond::Gap {
                    grew = true;
                    if upwards {
                        cube.hi[axis] += LAYER;
                    } else {
                        cube.lo[axis] -= LAYER;
                    }
                }
            }
        }
        grew
    }

    /// Turns a cube that has stopped growing into a body, if it filled anything.
    fn finish(&mut self, cube: &Cube) {
        let middle = cube.centre();
        let body = ((cube.hi - cube.lo).min_element() >= LEAST_SIZE)
            .then(|| self.cast(cube))
            .flatten();
        let tower = self.unused_tower();
        let Some((piece, position)) = body else {
            // It pops.
            self.effects.push(Effect::Chip {
                tower: Some(tower),
                point: middle,
                out: -cube.dir,
                glass: false,
            });
            return;
        };
        let i = self.place(piece, position, Quat::IDENTITY, false);
        self.bodies[i].tower = tower;
        // It never shows up as an undamaged floor, which is drawn as a plain box.
        self.bodies[i].has_opening = true;
        self.changed.push(self.bodies[i].bounds());
        self.fix(i);
    }

    fn unused_tower(&self) -> u32 {
        let used = self.bodies.iter().map(|b| b.tower).filter(|&t| is_patch(t));
        used.min().map_or(FIRST_TOWER, |t| (t - 1).max(LAST_TOWER))
    }

    /// The shape of a finished cube, and where it is: its box, less everything solid in there.
    fn cast(&self, cube: &Cube) -> Option<(Piece, Vec3)> {
        let (mut lo, mut hi) = (cube.lo, cube.hi);
        let space = Space::new(self, lo - WIDEST_GAP, hi + WIDEST_GAP);
        let bulge = (hi - lo) * BULGE;
        // Where the hole itself ends at the open sides, or rather a bit further in.
        let mut mouth = (Vec3::NEG_INFINITY, Vec3::INFINITY);
        for axis in 0..3 {
            let is_open = [false, true]
                .map(|upwards| space.beyond((cube.lo, cube.hi), axis, upwards) == Beyond::Open);
            let inset = MOUTH.min((hi - lo)[axis] * 0.25);
            if is_open[0] {
                mouth.0[axis] = lo[axis] + inset;
            }
            if is_open[1] {
                mouth.1[axis] = hi[axis] - inset;
            }
            let [below, above] = is_open.map(|open| if open { bulge[axis] } else { OVERLAP });
            lo[axis] -= below;
            hi[axis] += above;
        }

        let (middle, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
        // Fine enough for its thinnest side.
        let cell = match (hi - lo).min_element() {
            thin if thin < 1.5 => 0.125,
            thin if thin < 5.0 => 0.25,
            _ => 0.5,
        };
        let cells = (half * 2.0 / cell).ceil() + 2.0;
        let mut piece = Piece::with_cell(cells * cell, cell);
        piece.substance = Substance::Concrete;
        let space = Space::new(self, lo - cell, hi + cell);
        // The distance to everything that isn't part of it.
        piece.carve_everywhere(|p| {
            let to_side = (half - p.abs()).min_element();
            if to_side < -cell {
                return to_side;
            }
            // What sticks out has the outline of the hole. It would be a thin rim on the wall otherwise.
            let p = middle + p;
            let in_mouth = p.clamp(mouth.0, mouth.1);
            let mut free = space.distance(p);
            if in_mouth != p {
                free = free.min(space.distance(in_mouth));
            }
            to_side.min(free)
        });
        // Something thin may have cut it in two. The part that it grew from is the one to keep, or else the
        // biggest.
        let least = piece.least_volume();
        let start = cube.centre() - middle;
        let chunks = piece.split(least).chunks.into_iter();
        let (mut piece, shift) = chunks.min_by(|(a, a_at), (b, b_at)| {
            let away = |piece: &Piece, at: Vec3| piece.distance(start - at).max(0.0);
            let nearest = away(a, *a_at).total_cmp(&away(b, *b_at));
            nearest.then(b.mass.total_cmp(&a.mass))
        })?;
        // Then walls look at all of its surface for places where it touches them.
        piece.keep_skin();
        Some((piece, middle + shift))
    }

    /// Joins a finished cube to what is around it.
    fn fix(&mut self, index: usize) {
        let patch = &self.bodies[index];
        let (lo, hi) = patch.bounds();
        let holds = |b: &&Body| b.id != patch.id && !b.is_scoop() && !b.is_stone();
        let space = Space::new(self, lo, hi);
        let touched = space.near.iter().copied().filter(holds);
        let welds = touched.filter_map(|b| Some((b, weld_inset(patch, b)?)));
        let welds: Vec<_> = welds.collect();

        // In a wall without mortar, it is one more block.
        let laid = welds.iter().filter(|(b, _)| b.is_laid());
        let friction = laid.filter_map(|(b, _)| b.friction).reduce(f32::min);
        if friction.is_some() {
            let (id, position) = (patch.id, patch.position);
            let patch = &mut self.bodies[index];
            patch.friction = friction;
            patch.anchored = true;
            patch.asleep = true;
            self.masonry.note_change(id, position);
            return;
        }

        // Otherwise it goes with a building that stands, or else with one that fell, or else with a single
        // thing that is bigger than itself. Rubble in the hole and doors stay loose.
        let mass = patch.piece.mass;
        let rank = |b: &Body| match b.part {
            _ if b.friction.is_some() || self.is_door(b.id) => None,
            Some(_) if b.anchored => Some(0),
            Some(_) => Some(1),
            None if b.piece.mass > mass => Some(2),
            None => None,
        };
        let Some(best) = welds.iter().filter_map(|(b, _)| rank(b)).min() else {
            return;
        };
        let chosen = welds.into_iter().filter(|(b, _)| rank(b) == Some(best));
        let (holders, welds): (Vec<&Body>, Vec<_>) = chosen.unzip();
        // It helps to carry the building if it is in a part that does.
        let parts = holders.iter().map(|b| b.part.unwrap_or(Part::Column));
        let part = parts.min().map_or(Part::Slab, |part| part.min(Part::Slab));
        let velocity = holders[0].velocity_at(patch.position);
        let spin = holders[0].spin;
        let founded = best == 0 && part == Part::Column && self.is_grounded(patch);
        let single: Vec<u32> = holders.iter().map(|b| b.id).filter(|_| best == 2).collect();
        let id = patch.id;

        let patch = &mut self.bodies[index];
        patch.part = Some(part);
        patch.founded = founded;
        patch.velocity = velocity;
        patch.spin = spin;
        patch.unmoved = true;
        for body in self.bodies.iter_mut().filter(|b| single.contains(&b.id)) {
            // Only parts of buildings can be fused. This one still isn't tied to the ground, but it isn't the
            // top of a falling building either.
            body.part = Some(Part::Column);
            body.unmoved = true;
        }
        self.welds.extend(welds);
        self.disturbed.push(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        level::Level,
        structure::tests::{run, shoot},
    };

    const DT: f32 = 1.0 / 60.0;

    /// Fires a cube, waits until it is done, and gives the id of the body that it became, if any.
    fn fire(world: &mut World, from: Vec3, at: Vec3) -> Option<u32> {
        let before = world.bodies.iter().map(|b| b.id).max();
        let mut cube = Cube::new(from, (at - from).normalize());
        while !cube.finished() {
            world.advance_cube(&mut cube, DT);
        }
        let new = world
            .bodies
            .iter()
            .find(|b| is_patch(b.tower) && Some(b.id) > before);
        new.map(|b| b.id)
    }

    fn get(world: &World, id: u32) -> &Body {
        world.bodies.iter().find(|b| b.id == id).unwrap()
    }

    fn count_loose(world: &World) -> usize {
        world.bodies.iter().filter(|b| !b.anchored).count()
    }

    /// The castle of the seventh scene. Its front wall is between z = 18 and 20.
    fn castle() -> World {
        let bytes = include_bytes!("../../../assets/scenes/scene7.glb");
        World::from_level(&mut Level::from_glb(bytes).unwrap())
    }

    /// Takes the block at a point out of the castle, and gives its bounds.
    fn knock_out(world: &mut World, at: Vec3) -> (Vec3, Vec3) {
        let here = |b: &&Body| b.piece.distance(b.to_local(at)) < 0.0;
        let block = world.bodies.iter().find(here).unwrap();
        let (id, bounds) = (block.id, block.bounds());
        world.remove(id);
        world.masonry.note_change(id, at);
        bounds
    }

    /// Whether some bounds are those of a block, but this much further out at the front and the back.
    fn assert_fits((lo, hi): (Vec3, Vec3), block: (Vec3, Vec3)) {
        // The grid leaves some space around it.
        let near = Vec3::new(0.4, 0.5, 0.45);
        assert!(
            (lo - block.0).abs().cmple(near).all(),
            "{lo} for {}",
            block.0
        );
        assert!(
            (hi - block.1).abs().cmple(near).all(),
            "{hi} for {}",
            block.1
        );
    }

    #[test]
    fn it_takes_the_place_of_a_missing_block() {
        // Halfway up, in the top row and at the bottom.
        for y in [9.0, 19.0, 1.0] {
            let mut world = castle();
            let block = knock_out(&mut world, Vec3::new(1.0, y, 19.0));
            let target = Vec3::new(block.0.x, y - 0.4, 19.0);
            let id = fire(&mut world, target + Vec3::new(8.0, 3.0, 30.0), target).unwrap();
            assert_fits(get(&world, id).bounds(), block);
            // It bulges, by 10% of the 2 m on each side, but not into its neighbours.
            let patch = get(&world, id);
            let solid = |x: f32, y: f32, z: f32| {
                patch.piece.distance(patch.to_local(Vec3::new(x, y, z))) < 0.0
            };
            let middle = (block.0.x + block.1.x) * 0.5;
            assert!(solid(middle, y, 20.1) && !solid(middle, y, 20.35));
            assert!(solid(middle, y, 17.9) && !solid(middle, y, 17.65));
            assert!(!solid(block.0.x - 0.05, y, 19.0));
            run(&mut world, 3.0);
            assert!(get(&world, id).is_laid());
            assert_eq!(count_loose(&world), 0);
        }
    }

    #[test]
    fn a_patch_holds_up_what_is_above_it() {
        let mut world = castle();
        knock_out(&mut world, Vec3::new(1.0, 9.0, 19.0));
        let id = fire(
            &mut world,
            Vec3::new(8.0, 11.0, 50.0),
            Vec3::new(0.0, 8.6, 19.0),
        );
        assert!(id.is_some());
        // Both its neighbours, which the blocks above need otherwise.
        knock_out(&mut world, Vec3::new(-1.0, 9.0, 19.0));
        knock_out(&mut world, Vec3::new(5.0, 9.0, 19.0));
        run(&mut world, 3.0);
        assert!(get(&world, id.unwrap()).is_laid());
        assert!(count_loose(&world) <= 1, "{}", count_loose(&world));
    }

    #[test]
    fn walls_and_the_ground_get_no_patch() {
        let mut world = castle();
        let from = Vec3::new(5.0, 12.0, 50.0);
        let count = world.bodies.len();
        for at in [Vec3::new(1.0, 9.0, 20.0), Vec3::new(3.0, 0.0, 35.0)] {
            assert_eq!(fire(&mut world, from, at), None);
        }
        // Nor does the sky.
        assert_eq!(fire(&mut world, from, from + Vec3::Y), None);
        assert_eq!(world.bodies.len(), count);
    }

    #[test]
    fn it_goes_back_to_a_hole_that_it_flew_through() {
        let mut world = castle();
        let block = knock_out(&mut world, Vec3::new(1.0, 9.0, 19.0));
        // Straight through the middle, to the far side of the castle.
        let middle = (block.0 + block.1) * 0.5;
        let id = fire(&mut world, middle + Vec3::new(2.0, 1.0, 30.0), middle).unwrap();
        assert_fits(get(&world, id).bounds(), block);

        // Through both sides and off into the distance. The one in front comes first.
        let mut world = castle();
        shoot(&mut world, Vec3::new(1.0, 11.0, 60.0), Vec3::NEG_Z);
        let ahead = Vec3::new(1.0, 11.0, 0.0);
        let id = fire(&mut world, ahead + Vec3::Z * 60.0, ahead).unwrap();
        assert!((get(&world, id).position - Vec3::new(1.0, 11.0, 19.0)).length() < 1.5);
    }

    #[test]
    fn it_fills_a_ragged_hole_in_a_tower_and_stays_with_it() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(14.0, 60.0, 14.0), 0.0);
        let whole = world.bodies[0].piece.mass;
        shoot(&mut world, Vec3::new(0.0, 30.0, 60.0), Vec3::NEG_Z);
        let left = world.bodies[0].piece.mass;
        let id = fire(
            &mut world,
            Vec3::new(0.0, 31.0, 40.0),
            Vec3::new(0.0, 27.2, 3.0),
        )
        .unwrap();
        // All of the hole is full, and a bit more because of the bulge.
        let filled = get(&world, id).piece.mass / (whole - left);
        assert!((1.0..1.3).contains(&filled), "{filled}");
        run(&mut world, 5.0);
        assert_eq!(world.bodies.len(), 2);
        assert_eq!(world.bodies[0].cluster, world.bodies[1].cluster);
        assert!(world.bodies.iter().all(|b| b.asleep));
        assert!((get(&world, id).position.y - 30.0).abs() < 0.5);
        // Together they fall once they are cut off.
        for x in [-6.0, -1.5, 2.5] {
            shoot(&mut world, Vec3::new(x, 12.0, 80.0), Vec3::NEG_Z);
        }
        run(&mut world, 8.0);
        let patch = world.bodies.iter().filter(|b| is_patch(b.tower));
        assert!(patch.map(|b| b.position.y).fold(0.0, f32::max) < 25.0);
    }

    #[test]
    fn a_broken_window_is_filled_but_not_the_room_behind_it() {
        let bytes = include_bytes!("../../../assets/scenes/scene3.glb");
        let mut world = World::from_level(&mut Level::from_glb(bytes).unwrap());
        // The glass is between z = 25 and 25.5.
        let mut shot = world.launch(Vec3::new(20.0, 30.0, 60.0), Vec3::NEG_Z, 3.0, 36.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
        let hole = Vec3::new(19.0, 32.0, 25.25);
        let id = fire(&mut world, hole + Vec3::new(6.0, 5.0, 25.0), hole).unwrap();
        run(&mut world, 3.0);
        let patch = get(&world, id);
        let size = patch.piece.size();
        println!("{:?}", patch.bounds());
        assert!(patch.anchored && size.z < 3.0, "{size}");
    }
}
