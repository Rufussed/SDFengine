//! The cubes of the patchGun, which fill holes.
//!
//! A cube flies straight until it touches something, stays there, and grows along the three axes of the
//! world. If it goes right through a hole, it stops halfway instead. It grows only through *gaps*: places
//! that lie between two solid things, such as the sides of a hole. So it ends level with a wall, and not
//! somewhere in the sky. See [`Space::is_enclosed`] and [`Space::is_gap`].
//!
//! While it waits, it works that out for a box that nobody sees. Then it becomes a body: that
//! box, less everything solid that it reached into, so it fits a ragged hole exactly. It goes on past the
//! face of the wall by [`BULGE`], so that repairs show. How big it gets is limited to a cylinder that points
//! through the wall, see [`PatchLimits`]. In a dry-stacked wall it becomes one of the blocks, and anything
//! else it is fused to. Drawing and firing the cubes is up to the game.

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
/// What is this much deeper than a patch still counts as a hole in a wall, in metres, and not as a room.
const LEEWAY: f32 = 1.0;
/// How far it sticks out of an open side in the end, as a share of its size that way.
const BULGE: f32 = 0.1;
/// Two things have a gap between them if they are no further apart than this, in metres. In scenes with
/// bigger patches, it is as much as those can fill.
const WIDEST_GAP: f32 = 10.0;
/// For scenes that don't have [their own](World::patch_limits). Bigger holes take several patches.
pub const USUAL_LIMITS: PatchLimits = PatchLimits {
    radius: 3.0,
    // The bulge counts, so a wall of 2 m gets its 10% on each side.
    depth: 2.2,
};
/// A cube doesn't stop in a hole that is deeper than this, in metres. That is a street, or a room.
const LONGEST: f32 = 16.0;
/// Something solid on any other side of a gap counts up to this distance, in metres.
const BESIDE: f32 = 5.0;
/// This many of the six sides of a gap have to be solid...
const SIDES: usize = 3;
/// ...or this many if only a floor and a ceiling are opposite each other. Otherwise a cube that fills a
/// window would go on into the room behind it, which has the wall as its third side.
const SIDES_IN_ROOM: usize = 4;

/// How fast a cube flies, unless something else is asked for, in metres per second.
pub const SPEED: f32 = 100.0;
/// The search for the edges of a hole takes about this long, in seconds, while the cube waits.
const SEARCH_TIME: f32 = 0.25;
/// How far a cube flies if it hits nothing, in metres.
const RANGE: f32 = 1000.0;

/// Each side moves outwards by this much at a time, in metres.
const LAYER: f32 = 0.1;
/// How closely a cube looks for holes on its way, in metres. Less than the thickness of any glass.
const STRIDE: f32 = 0.2;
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
/// A shot this close to an axis goes along it, as far as a wall that runs at a slant is concerned.
const STRAIGHT: f32 = 0.95;
/// The most cells there are along a side of a patch, not counting the empty ones around it.
const MOST_CELLS: f32 = 250.0;

/// The tower numbers of finished cubes, which decide their colour. Each has its own, from here down.
const FIRST_TOWER: u32 = trebuchet::TOWER - 1;
pub(crate) const LAST_TOWER: u32 = FIRST_TOWER - 1_000_000;

/// The most that a patch fills: a cylinder that points through the wall, with this radius and this depth, in
/// metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatchLimits {
    pub radius: f32,
    pub depth: f32,
}

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

fn widest_gap(world: &World) -> f32 {
    WIDEST_GAP.max(world.patch_limits.radius * 2.0)
}

/// Whether a tower number is that of a finished cube.
pub fn is_patch(tower: u32) -> bool {
    (LAST_TOWER..=FIRST_TOWER).contains(&tower)
}

/// A cube that hasn't become a body yet.
pub struct Cube {
    pub position: Vec3,
    dir: Vec3,
    speed: f32,
    stage: Stage,
}

enum Stage {
    Flying {
        travelled: f32,
        /// Where it stops, in the middle of the hole that it is flying through.
        stops_at: Option<f32>,
        /// Up to where there are no holes, or only one that doesn't count.
        looked_until: f32,
    },
    /// It has stopped, and looks for the edges of the hole.
    Searching(Search),
    /// With the id of the body that it became, if it filled anything.
    Finished(Option<u32>),
}

/// How deep a hole is along the way of a cube.
struct Depth {
    length: f32,
    end: End,
}

/// What is at the far end of a hole.
enum End {
    Open,
    Solid,
    /// It is deeper than [`LONGEST`].
    TooFar,
}

/// The box that a cube is going to fill, as far as that is known.
#[derive(Clone, Copy)]
struct Search {
    /// Where the cube is going to stop.
    from: Vec3,
    /// The way the hole goes through the wall. This is one of the axes, unless the wall runs at a slant.
    through: Vec3,
    lo: Vec3,
    hi: Vec3,
    /// Whether it touches something, instead of being halfway through a hole.
    is_contact: bool,
    /// How far it has come down to find something to stand on.
    lowered: f32,
    done: bool,
}

impl Search {
    fn new(from: Vec3, through: Vec3) -> Self {
        Self {
            from,
            through,
            lo: from - COLLIDER * 0.5,
            hi: from + COLLIDER * 0.5,
            is_contact: false,
            lowered: 0.0,
            done: false,
        }
    }

    /// Whether the hole goes through the wall along one of the axes, so that the box is lined up with it.
    fn is_straight(&self) -> bool {
        self.through.abs().max_element() > 0.999
    }

    /// How far a place is from where it started, along the hole.
    fn along(&self, p: Vec3) -> f32 {
        (p - self.from).dot(self.through)
    }

    /// The part of a vector that runs across the hole.
    fn across(&self, v: Vec3) -> Vec3 {
        v.reject_from_normalized(self.through)
    }

    /// A place on the axis of the cylinder that it may fill. That is the middle of the box, but not so far
    /// from what the cube touched that a corner cuts it off.
    fn axis(&self, middle: Vec3, limits: PatchLimits) -> Vec3 {
        if !self.is_contact {
            return middle;
        }
        let from = self.across(self.from - middle);
        middle + from - from.clamp_length_max((limits.radius - OVERLAP * 2.0).max(0.0))
    }

    /// The size of the box around the biggest cylinder that it may fill.
    fn most(&self, limits: PatchLimits) -> Vec3 {
        let along = self.through.abs();
        let across = (Vec3::ONE - along * along).max(Vec3::ZERO);
        along * limits.depth + across.map(f32::sqrt) * limits.radius * 2.0
    }
}

impl Cube {
    /// One with the usual speed.
    pub fn new(position: Vec3, dir: Vec3) -> Self {
        Self::launch(position, dir, SPEED)
    }

    pub fn launch(position: Vec3, dir: Vec3, speed: f32) -> Self {
        Self {
            position,
            dir,
            speed,
            stage: Stage::Flying {
                travelled: 0.0,
                stops_at: None,
                looked_until: 0.0,
            },
        }
    }

    pub fn velocity(&self) -> Vec3 {
        match self.stage {
            Stage::Flying { .. } => self.dir * self.speed,
            _ => Vec3::ZERO,
        }
    }

    /// Whether it has become a body, or is gone.
    pub fn finished(&self) -> bool {
        matches!(self.stage, Stage::Finished(_))
    }

    /// The id of the body that it became, if any.
    pub fn patch(&self) -> Option<u32> {
        match self.stage {
            Stage::Finished(id) => id,
            _ => None,
        }
    }
}

/// Everything solid near a cube.
struct Space<'a> {
    world: &'a World,
    near: Vec<&'a Body>,
    /// See [`WIDEST_GAP`].
    widest: f32,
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
            widest: widest_gap(world),
        }
    }

    /// Everything that matters for whether places in a box are in a gap.
    fn around(world: &'a World, lo: Vec3, hi: Vec3) -> Self {
        let reach = widest_gap(world);
        Self::new(world, lo - reach, hi + reach)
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

    /// Whether there is something solid on two opposite sides of a place.
    fn is_enclosed(&self, p: Vec3) -> bool {
        AXES.into_iter().any(|axis| {
            let Some(there) = self.look(p, axis, self.widest) else {
                return false;
            };
            self.look(p, -axis, self.widest - there).is_some()
        })
    }

    /// Whether a free place lies between two solid things that are opposite each other, with more on its
    /// other sides. `through` is the way through the wall, as far as it is known.
    fn is_gap(&self, p: Vec3, through: Vec3) -> bool {
        let mut sides = 0;
        let mut needed = usize::MAX;
        // The sides of a hole, not what is in front of it or behind it.
        let mut beside_hole = 0;
        for (n, axis) in AXES.into_iter().enumerate() {
            let found = [axis, -axis].map(|dir| self.look(p, dir, self.widest));
            let count = if matches!(found, [Some(a), Some(b)] if a + b <= self.widest) {
                let is_upright = axis == Vec3::Y;
                needed = needed.min(if is_upright { SIDES_IN_ROOM } else { SIDES });
                2
            } else {
                found.iter().flatten().filter(|&&d| d <= BESIDE).count()
            };
            sides += count;
            if through[n].abs() < 1.0 - STRAIGHT {
                beside_hole += count;
            }
        }
        // The wall is next to a room as well, but not on the side of a hole in it.
        let is_in_wall = needed == SIDES_IN_ROOM && beside_hole >= SIDES;
        sides >= needed || is_in_wall
    }

    /// What is right outside one side of the box of a search.
    fn beyond(&self, search: &Search, axis: usize, upwards: bool) -> Beyond {
        let (lo, hi) = (search.lo, search.hi);
        let deepest = self.world.patch_limits.depth * 0.5;
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let across = |side: usize| ((hi - lo)[side] / SPACING).ceil().clamp(1.0, MOST_ACROSS);
        let (columns, rows) = (across(u), across(v));
        let mut free = Vec::new();
        let mut looked_at = 0;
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
                // In a wall that runs at a slant, the corners of the box are in the open.
                if !search.is_straight() && search.along(p).abs() > deepest {
                    continue;
                }
                looked_at += 1;
                if self.distance(p) > 0.0 {
                    free.push(p);
                }
            }
        }
        if looked_at == 0 || (free.len() as f32) < FREE * looked_at as f32 {
            return Beyond::Solid;
        }
        // Stops looking as soon as the outcome is clear.
        let enough = (free.len() as f32 * ENCLOSED).ceil() as usize;
        let mut missing = enough;
        for (n, &p) in free.iter().enumerate() {
            // A cube that touches something fills whatever it is in, but one that flies through the open has
            // to be sure that it is in a hole.
            let is_inside = if search.is_contact {
                self.is_enclosed(p)
            } else {
                self.is_gap(p, search.through)
            };
            if is_inside {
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
    /// Moves a cube on, or looks further for the edges of the hole once it has stopped.
    pub fn advance_cube(&mut self, cube: &mut Cube, dt: f32) {
        match cube.stage {
            Stage::Flying { .. } => self.fly(cube, cube.speed * dt),
            Stage::Searching(mut search) => {
                // A few layers at a time, as looking at them all at once would make phones stutter.
                let layers = (self.patch_limits.radius / LAYER * dt / SEARCH_TIME).ceil() as u32;
                for _ in 0..layers {
                    search.done = search.done || !self.widen(&mut search);
                }
                cube.stage = if search.done {
                    Stage::Finished(self.finish(&search, cube.dir))
                } else {
                    Stage::Searching(search)
                };
            }
            Stage::Finished(_) => {}
        }
    }

    /// Moves a flying cube on, until it hits something or is halfway through a hole.
    fn fly(&self, cube: &mut Cube, step: f32) {
        let Stage::Flying {
            travelled,
            mut stops_at,
            mut looked_until,
        } = cube.stage
        else {
            return;
        };
        let from = cube.position;
        // Its collider is so small that a line will do.
        let ahead = step + COLLIDER;
        let to = from + cube.dir * ahead;
        let space = Space::around(self, from.min(to), from.max(to));
        let hit = space.look(from, cube.dir, ahead);
        // Clear of a surface that it hit at a slant as well.
        let step = hit.map_or(step, |distance| (distance - COLLIDER).max(0.0));

        if stops_at.is_none() && !space.near.is_empty() {
            // As much of its way as a patch is deep.
            let span = self.patch_limits.depth / cube.dir.abs().max_element();
            let mut at = looked_until.max(travelled);
            while at < travelled + step {
                let mouth = from + cube.dir * (at - travelled);
                if space.is_gap(mouth, cube.dir) {
                    let depth = self.depth_of_hole(mouth, cube.dir);
                    let filled = depth.length.min(span);
                    // Behind the hole there may be a small room, which has walls all around as well. So a deep
                    // one is only filled at the front, or at the far end if the player is in there.
                    let is_inside = at == 0.0;
                    let counts = match depth.end {
                        End::Open => !is_inside || depth.length > filled + LEEWAY,
                        End::Solid => !is_inside && depth.length > span,
                        End::TooFar => false,
                    };
                    if counts {
                        let middle = filled * 0.5;
                        stops_at = Some(if is_inside {
                            depth.length - middle
                        } else {
                            at + middle
                        });
                        break;
                    }
                    at += depth.length;
                }
                at += STRIDE;
            }
            looked_until = at;
        }
        if let Some(stop) = stops_at.filter(|&stop| stop <= travelled + step) {
            cube.position += cube.dir * (stop - travelled);
            cube.stage = Stage::Searching(self.start_search(cube.position, cube.dir, false));
            return;
        }

        cube.position += cube.dir * step;
        let travelled = travelled + step;
        cube.stage = if hit.is_some() {
            // It grows from right where it is, or pops if there is nothing around it to fill.
            let mut search = self.start_search(cube.position, cube.dir, true);
            search.done |= !space.is_enclosed(cube.position);
            Stage::Searching(search)
        } else if travelled < RANGE {
            Stage::Flying {
                travelled,
                stops_at,
                looked_until,
            }
        } else {
            Stage::Finished(None)
        };
    }

    /// Follows a line through a hole, from where it goes in.
    fn depth_of_hole(&self, from: Vec3, dir: Vec3) -> Depth {
        let to = from + dir * LONGEST;
        let space = Space::around(self, from.min(to), from.max(to));
        let hit = space.look(from, dir, LONGEST);
        let most = hit.unwrap_or(LONGEST);
        let mut length = 0.0;
        while length + STRIDE < most {
            // Its edge can be ragged, so one place that isn't in a gap doesn't end it.
            let goes_on = |n: f32| space.is_gap(from + dir * (length + STRIDE * n), dir);
            if !goes_on(1.0) && !goes_on(2.0) {
                return Depth {
                    length,
                    end: End::Open,
                };
            }
            length += STRIDE;
        }
        Depth {
            length: most,
            end: hit.map_or(End::TooFar, |_| End::Solid),
        }
    }

    /// Finds out which way the hole goes through the wall: the axis on which there is the least to come up
    /// against. In a wall that runs at a slant, like that of a round tower, two are the same. Then it is the
    /// way that the cube was fired. If it hit something that isn't in a hole, like the floor of a room, it is
    /// the axis nearest to the shot.
    fn start_search(&self, from: Vec3, dir: Vec3, is_contact: bool) -> Search {
        let search = |from: Vec3, through: Vec3| Search {
            is_contact,
            ..Search::new(from, through)
        };
        let space = Space::around(self, from, from);
        let ends = AXES.map(|axis| {
            let ways = [axis, -axis].into_iter();
            ways.filter(|&way| space.look(from, way, space.widest).is_some())
                .count()
        });
        let least = ends.into_iter().min();
        let through = (0..3)
            .filter(|&axis| Some(ends[axis]) == least)
            .max_by(|&a, &b| dir[a].abs().total_cmp(&dir[b].abs()))
            .unwrap_or(0);
        let level = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
        let is_slanting = through != 1 && ends[0] == ends[2];
        let is_straight =
            !is_slanting || level == Vec3::ZERO || level.abs().max_element() > STRAIGHT;
        let way = if is_straight { AXES[through] } else { level };
        if is_contact {
            let mut ends = [way, -way].into_iter();
            let is_hole =
                space.is_gap(from, way) && ends.any(|way| self.nearby_end(from, way).is_some());
            if !is_hole {
                return search(from, AXES[dir.abs().max_position()]);
            }
        }
        if is_straight {
            return search(from, way);
        }

        // The box doesn't tell where such a wall begins and ends, so it starts right in the middle of it.
        let [ahead, behind] = [level, -level].map(|way| self.nearby_end(from, way));
        let filled = |other: Option<f32>, this: f32| {
            let most = self.patch_limits.depth;
            other.map_or(most, |other| most.min(this + other))
        };
        let shift = match (ahead, behind) {
            (_, Some(behind)) => filled(ahead, behind) * 0.5 - behind,
            (Some(ahead), None) => ahead - filled(None, ahead) * 0.5,
            // This is the inside of a tower.
            (None, None) => {
                return Search {
                    done: true,
                    ..search(from, level)
                };
            }
        };
        search(from + level * shift, level)
    }

    /// How far it is to where a hole ends in the open, if that is near enough for it to be a hole in a wall
    /// and not a room.
    fn nearby_end(&self, from: Vec3, dir: Vec3) -> Option<f32> {
        let depth = self.depth_of_hole(from, dir);
        let is_near = depth.length <= self.patch_limits.depth + LEEWAY;
        (matches!(depth.end, End::Open) && is_near).then_some(depth.length)
    }

    /// Moves every side of a box outwards that has a gap beyond it. Once it is as big as it may be, it comes
    /// down until it stands on something, as it would fall out of a wall without mortar otherwise. But it
    /// doesn't leave the place that it hit. Returns whether it did anything.
    fn widen(&self, search: &mut Search) -> bool {
        let before = *search;
        let space = Space::around(self, before.lo - LAYER, before.hi + LAYER);
        let most = search.most(self.patch_limits);
        let mut grew = false;
        for axis in 0..3 {
            for upwards in [false, true] {
                // Where one side came up against something, the other may go further. So a cube that hits
                // one end of a missing block still fills all of it.
                let size = search.hi[axis] - search.lo[axis];
                let has_room = size + LAYER <= most[axis] + 1e-3;
                if has_room && space.beyond(&before, axis, upwards) == Beyond::Gap {
                    grew = true;
                    if upwards {
                        search.hi[axis] += LAYER;
                    } else {
                        search.lo[axis] -= LAYER;
                    }
                }
            }
        }
        if grew {
            return true;
        }
        let may_come_down = if search.is_contact {
            // Anything else holds it by itself.
            let is_in_masonry = space.near.iter().any(|b| b.is_laid());
            let middle = (search.lo + search.hi) * 0.5;
            let axis = search.axis(middle, self.patch_limits) - Vec3::Y * LAYER;
            let is_covered = search.hi.y - LAYER > search.from.y + COLLIDER * 0.5
                && search.across(search.from - axis).length() < self.patch_limits.radius - LAYER;
            is_in_masonry && is_covered
        } else {
            search.lowered < self.patch_limits.radius * 2.0
        };
        let may_come_down = may_come_down && search.through.y == 0.0;
        if may_come_down && space.beyond(&before, 1, false) == Beyond::Gap {
            search.lo.y -= LAYER;
            search.hi.y -= LAYER;
            if !search.is_contact {
                search.from.y -= LAYER;
            }
            search.lowered += LAYER;
            return true;
        }
        false
    }

    /// Fills the box that a search came up with, if that is anything at all. Returns the id of the body.
    fn finish(&mut self, search: &Search, dir: Vec3) -> Option<u32> {
        let body = ((search.hi - search.lo).min_element() >= LEAST_SIZE)
            .then(|| self.cast(search))
            .flatten();
        let tower = self.unused_tower();
        let Some((piece, position)) = body else {
            // It pops.
            self.effects.push(Effect::Chip {
                tower: Some(tower),
                point: search.from,
                out: -dir,
                glass: false,
                chunks: 0,
            });
            return None;
        };
        let i = self.place(piece, position, Quat::IDENTITY, false);
        self.bodies[i].tower = tower;
        // It never shows up as an undamaged floor, which is drawn as a plain box.
        self.bodies[i].has_opening = true;
        self.changed.push(self.bodies[i].bounds());
        self.fix(i);
        Some(self.bodies[i].id)
    }

    fn unused_tower(&self) -> u32 {
        let used = self.bodies.iter().map(|b| b.tower).filter(|&t| is_patch(t));
        used.min().map_or(FIRST_TOWER, |t| (t - 1).max(LAST_TOWER))
    }

    /// The shape of a finished cube, and where it is: its box, less everything solid in there.
    fn cast(&self, search: &Search) -> Option<(Piece, Vec3)> {
        let (mut lo, mut hi) = (search.lo, search.hi);
        let space = Space::around(self, lo - LAYER, hi + LAYER);
        let mut bulge = (hi - lo) * BULGE;
        let left = (search.most(self.patch_limits) - (hi - lo)).max(Vec3::ZERO);
        for axis in (0..3).filter(|&axis| search.through[axis] != 0.0) {
            bulge[axis] = bulge[axis].min(left[axis] * 0.5);
        }
        // Where the hole itself ends at the open sides, or rather a bit further in.
        let mut mouth = (Vec3::NEG_INFINITY, Vec3::INFINITY);
        // The search has seen to that already if the wall runs at a slant.
        let mut is_hole = search.is_contact
            || !search.is_straight()
            || [search.through, -search.through]
                .into_iter()
                .any(|way| self.nearby_end((lo + hi) * 0.5, way).is_some());
        for axis in 0..3 {
            let [below, above] = [false, true].map(|upwards| space.beyond(search, axis, upwards));
            let is_through = search.through[axis].abs() > STRAIGHT;
            is_hole |= is_through && (below == Beyond::Open || above == Beyond::Open);
            let inset = MOUTH.min((hi - lo)[axis] * 0.25);
            if below == Beyond::Open {
                mouth.0[axis] = lo[axis] + inset;
            }
            if above == Beyond::Open {
                mouth.1[axis] = hi[axis] - inset;
            }
            let further = |beyond| match beyond {
                Beyond::Open => bulge[axis],
                Beyond::Solid => OVERLAP,
                // The hole goes on, but this is as far as one patch reaches.
                Beyond::Gap => 0.0,
            };
            lo[axis] -= further(below);
            hi[axis] += further(above);
        }

        // It would fill a part of a room otherwise.
        if !is_hole {
            return None;
        }

        let (middle, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
        // Fine enough for its thinnest side.
        let cell = match (hi - lo).min_element() {
            thin if thin < 1.5 => 0.125,
            thin if thin < 5.0 => 0.25,
            _ => 0.5,
        };
        // Browsers can't draw grids with more than 256 nodes along a side.
        let cell = if (hi - lo).max_element() / cell > MOST_CELLS {
            cell * 2.0
        } else {
            cell
        };
        let cells = (half * 2.0 / cell).ceil() + 2.0;
        let mut piece = Piece::with_cell(cells * cell, cell);
        piece.substance = Substance::Concrete;
        let space = Space::new(self, lo - cell, hi + cell);
        let PatchLimits { radius, depth } = self.patch_limits;
        let through = search.through;
        let axis = search.axis(middle, self.patch_limits);
        // The distance to everything that isn't part of it.
        piece.carve_everywhere(|p| {
            let to_side = (half - p.abs()).min_element();
            // No wider than it may be, which rounds off the corners of the biggest ones.
            let to_side = to_side.min(radius - search.across(middle + p - axis).length());
            // The box already sees to the depth if it is lined up with the hole.
            let along = search.along(middle + p);
            let to_side = if search.is_straight() {
                to_side
            } else {
                to_side.min(depth * 0.5 - along.abs())
            };
            if to_side < -cell {
                return to_side;
            }
            // What sticks out has the outline of the hole. It would be a thin rim on the wall otherwise.
            let p = middle + p;
            let in_mouth = if search.is_straight() {
                p.clamp(mouth.0, mouth.1)
            } else {
                p + through * (along.clamp(-depth * 0.25, depth * 0.25) - along)
            };
            let mut free = space.distance(p);
            if in_mouth != p {
                free = free.min(space.distance(in_mouth));
            }
            to_side.min(free)
        });
        // Something thin may have cut it in two. The part that it grew from is the one to keep, or else the
        // biggest.
        let least = piece.least_volume();
        let start = search.from - middle;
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

    /// The castle wall. Its front wall is between z = 18 and 20.
    fn castle() -> World {
        let bytes = include_bytes!("../tests/data/castle-wall.glb");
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
            // It bulges a little, but not into its neighbours.
            let patch = get(&world, id);
            let solid = |x: f32, y: f32, z: f32| {
                patch.piece.distance(patch.to_local(Vec3::new(x, y, z))) < 0.0
            };
            let middle = (block.0.x + block.1.x) * 0.5;
            assert!(solid(middle, y, 19.95) && !solid(middle, y, 20.2));
            assert!(solid(middle, y, 18.05) && !solid(middle, y, 17.8));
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
    fn it_grows_from_where_it_hits() {
        // Fires a cube until it is done, and gives where that was and the patch, if any.
        let hit = |world: &mut World, from: Vec3, dir: Vec3| {
            let mut cube = Cube::new(from, dir.normalize());
            while !cube.finished() {
                world.advance_cube(&mut cube, DT);
            }
            (cube.position, cube.patch())
        };
        // The wall of a tower, across the street from another one. Beyond 10 m that doesn't count.
        for width in [4.0, 8.0, 12.0] {
            let mut world = World::default();
            let size = Vec3::new(10.0, 40.0, 10.0);
            world.add_tower(-5.0 - width * 0.5, 0.0, size, 0.0);
            world.add_tower(5.0 + width * 0.5, 0.0, size, 0.0);
            let from = Vec3::new(0.0, 22.0, 30.0);
            let wall = Vec3::new(width * 0.5, 20.0, 0.0);
            let (stop, id) = hit(&mut world, from, wall - from);
            // It doesn't back off.
            assert!(stop.distance(wall) < 0.15, "{stop}");
            assert_eq!(id.is_some(), width < 10.0);
            let Some(id) = id else { continue };
            assert!(
                get(&world, id)
                    .piece
                    .distance(get(&world, id).to_local(stop))
                    < 0.2
            );
            let before = get(&world, id).position;
            run(&mut world, 3.0);
            assert!(get(&world, id).position.distance(before) < 0.1);
        }

        // In rooms: the wall and the floor of a round tower, and the floor of an office.
        let load = |bytes: &[u8]| World::from_level(&mut Level::from_glb(bytes).unwrap());
        let tower = load(include_bytes!("../../../assets/scenes/scene04-castle.glb"));
        let office = load(include_bytes!(
            "../../../assets/scenes/scene02-skyscraper.glb"
        ));
        let (in_tower, in_office) = (Vec3::new(17.4, 6.0, 17.4), Vec3::new(18.0, 32.0, 18.0));
        let shots = [
            (tower, in_tower, Vec3::new(1.0, 0.3, 0.8)),
            (office, in_office, Vec3::new(0.2, -1.0, 0.1)),
        ];
        for (mut world, from, dir) in shots {
            let (stop, id) = hit(&mut world, from, dir);
            let patch = get(&world, id.unwrap());
            assert!(patch.piece.distance(patch.to_local(stop)) < 0.2);
            // As thin as any other patch.
            let (lo, hi) = patch.bounds();
            assert!((hi - lo).min_element() < 2.7 && (hi - lo).max_element() < 6.6);
        }
    }

    #[test]
    fn it_stops_halfway_through_a_hole() {
        let mut world = castle();
        let block = knock_out(&mut world, Vec3::new(1.0, 9.0, 19.0));
        // Straight through the middle.
        let middle = (block.0 + block.1) * 0.5;
        let from = middle + Vec3::new(2.0, 1.0, 30.0);
        let mut cube = Cube::new(from, (middle - from).normalize());
        while !cube.finished() {
            world.advance_cube(&mut cube, DT);
            // It never flies on.
            assert!(cube.position.z > 18.5, "{}", cube.position);
        }
        assert!((cube.position.z - 19.0).abs() < 0.3, "{}", cube.position);
        let id = cube.patch().unwrap();
        assert_fits(get(&world, id).bounds(), block);

        // Through both sides and off into the distance. The one in front comes first.
        let mut world = castle();
        shoot(&mut world, Vec3::new(1.0, 11.0, 60.0), Vec3::NEG_Z);
        let ahead = Vec3::new(1.0, 11.0, 0.0);
        let id = fire(&mut world, ahead + Vec3::Z * 60.0, ahead).unwrap();
        // It goes no further than it may, and stays where it is.
        let (lo, hi) = get(&world, id).bounds();
        assert!((hi - lo).max_element() < 6.6, "{lo} to {hi}");
        let before = get(&world, id).position;
        assert!((before - Vec3::new(1.0, 11.0, 19.0)).length() < 1.0);
        run(&mut world, 10.0);
        assert!((get(&world, id).position - before).length() < 0.1);
    }

    #[test]
    fn a_scene_can_have_bigger_patches() {
        let filled = |(radius, depth): (f32, f32)| {
            let mut world = World::default();
            world.patch_limits = PatchLimits { radius, depth };
            world.add_tower(0.0, 0.0, Vec3::new(14.0, 60.0, 14.0), 0.0);
            shoot(&mut world, Vec3::new(0.0, 30.0, 60.0), Vec3::NEG_Z);
            let from = Vec3::new(0.0, 30.5, 40.0);
            let id = fire(&mut world, from, Vec3::new(0.0, 30.0, 0.0)).unwrap();
            let (lo, hi) = get(&world, id).bounds();
            hi - lo
        };
        let [small, usual, big] = [(1.0, 1.0), (3.0, 2.2), (8.0, 17.0)].map(filled);
        assert!(small.max_element() < 2.6 && small.z < 1.6);
        assert!(usual.max_element() < 6.6 && usual.z < 2.7);
        assert!(big.z > 14.0 && big.x > 6.0);
    }

    #[test]
    fn it_fills_a_ragged_hole_in_a_tower_and_stays_with_it() {
        let mut world = World::default();
        // Enough for all of the hole.
        world.patch_limits = PatchLimits {
            radius: 8.0,
            depth: 17.0,
        };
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
    fn the_inside_of_a_round_tower_stays_empty() {
        let bytes = include_bytes!("../tests/data/castle.glb");
        let castle = World::from_level(&mut Level::from_glb(bytes).unwrap());
        // The middle of a corner tower.
        let hi = castle
            .bodies
            .iter()
            .filter(|b| b.is_laid())
            .map(|b| b.bounds().1)
            .fold(Vec3::NEG_INFINITY, Vec3::max);
        let middle = Vec3::new(hi.x - 5.0, 8.0, hi.z - 5.0);
        let slant = Vec3::new(-1.0, 0.0, -1.0).normalize();
        // The biggest is that of the singularityLauncher, which brings down some of the tower.
        for dir in [Vec3::NEG_Z, Vec3::NEG_X, slant] {
            for radius in [1.2, 2.0, 3.0] {
                let mut world = World::from_level(&mut Level::from_glb(bytes).unwrap());
                let mut bullet = world.launch(middle - dir * 30.0, dir, radius, 29.0);
                while !bullet.finished() {
                    world.advance_shot(&mut bullet, 2.0);
                }
                run(&mut world, 1.0);
                let id = fire(&mut world, middle - dir * 30.0, middle);
                // Rubble can be in the way of that one.
                assert!(id.is_some() || radius == 3.0);
                let Some(id) = id else { continue };
                let patch = get(&world, id);
                // Nothing within reach of the middle, and it is in the wall.
                assert!(patch.piece.distance(patch.to_local(middle)) > 1.0);
                assert!((patch.position - middle).dot(-dir) > 2.5);
                assert!(patch.is_laid());
                run(&mut world, 3.0);
                // Around the biggest hole, the wall itself may still come down and take it along.
                assert!(get(&world, id).is_laid() || radius == 3.0);
            }
        }
    }

    #[test]
    fn a_broken_window_is_filled_but_not_the_room_behind_it() {
        let bytes = include_bytes!("../tests/data/skyscraper.glb");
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
        assert!(patch.anchored && size.z < 3.0, "{size}");
    }
}
