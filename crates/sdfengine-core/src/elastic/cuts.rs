//! What weapons do to elastic things, and how they tear. All of it happens in the fine grid, which has the shape at rest: each of its
//! nodes is carried to where it is now, and goes if that is in the way of the cut.

use super::{Elastic, lattice::weights, motion::stretch};
use crate::{
    physics::{Effect, World},
    piece::Bounds,
};
use glam::{Mat3, Vec3};

/// Bits that are cut off and are smaller than this vanish, in cubic metres: about a tennis ball.
const CRUMB: f32 = 0.0002;
/// There are never more elastic things than this. The smallest go first.
const MOST: usize = 40;
/// At most so many cells tear at once, so that a tear runs instead of being everywhere at once.
const TEARS_AT_ONCE: usize = 12;
/// Steps between two tears of the same thing, as the whole lattice is built anew after each.
const TEAR_PAUSE: u32 = 4;

impl Elastic {
    /// The distance between the nodes of its fine grid.
    pub fn cell(&self) -> f32 {
        self.cell
    }

    /// Takes away what is in the way of a cut. `cut` gives the distance to that from any place, negative inside, and
    /// all of it has to lie in `area`. Returns whether there was anything.
    pub fn carve(&mut self, area: Bounds, cut: impl Fn(Vec3) -> f32) -> bool {
        let reaches = |(lo, hi): Bounds| lo.cmple(area.1).all() && area.0.cmple(hi).all();
        if !reaches(self.bounds()) {
            return false;
        }
        let mut any = false;
        for n in 0..self.elements.len() {
            if !reaches(self.bounds_of(&self.elements[n])) {
                continue;
            }
            let places =
                (self.elements[n].corners).map(|n| self.origin + self.nodes[n as usize].at);
            any |= self.change(n, |share, distance| {
                let weights = weights(share);
                let at: Vec3 = places.iter().zip(weights).map(|(p, w)| *p * w).sum();
                distance.max(-cut(at))
            });
        }
        self.is_cut |= any;
        any
    }

    /// Changes the distances of the nodes in an element, given where each is in there and what it had. Returns whether
    /// any of them is outside now.
    fn change(&mut self, element: usize, to: impl Fn(Vec3, f32) -> f32) -> bool {
        let lo = self.elements[element].cell * self.per;
        let hi = (lo + self.per).min(self.dims);
        let mut any = false;
        for z in lo.z..hi.z {
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    let s = glam::UVec3::new(x, y, z);
                    let i = self.index(s);
                    if self.element_of[i] != element as u32 {
                        continue;
                    }
                    let share = ((s - lo).as_vec3() + 0.5) / self.per as f32;
                    let distance = to(share, self.distances[i]);
                    self.distances[i] = distance;
                    if distance >= 0.0 {
                        self.gone[i] = true;
                        any = true;
                    }
                }
            }
        }
        any
    }

    /// Tears the cells that are stretched too far. Returns whether there were any.
    fn tear(&mut self) -> bool {
        if self.tear_pause > 0 {
            self.tear_pause -= 1;
            return false;
        }
        let limit = self.elasticity.tears_at;
        let mut torn: Vec<(f32, usize, Vec3)> = Vec::new();
        for (n, element) in self.elements.iter().enumerate() {
            let places = element.corners.map(|n| self.nodes[n as usize].at);
            let axes = stretch(&places, self.length());
            let square = axes.transpose() * axes;
            // No direction is stretched further than all of them together.
            if square.x_axis.x + square.y_axis.y + square.z_axis.z < limit * limit {
                continue;
            }
            let (most, way) = widest(square);
            if most > limit {
                torn.push((most, n, way));
            }
        }
        torn.sort_by(|a, b| b.0.total_cmp(&a.0));
        torn.truncate(TEARS_AT_ONCE);
        for &(_, n, way) in &torn {
            // Along the grid, so that the gap has no holes in it, right through the middle of what is there.
            let axis = way.abs().max_position();
            let middle = self.middle_layer(n, axis) as f32 + 0.5;
            let per = self.per as f32;
            let cell = self.cell;
            self.change(n, |share, distance| {
                let off = (share[axis] * per - middle).abs();
                distance.max((0.6 - off) * cell)
            });
        }
        self.is_cut |= !torn.is_empty();
        self.tear_pause = if torn.is_empty() { 0 } else { TEAR_PAUSE };
        !torn.is_empty()
    }

    /// The layer of nodes across this axis that has as much of an element on one side as on the other.
    fn middle_layer(&self, element: usize, axis: usize) -> u32 {
        let lo = self.elements[element].cell * self.per;
        let hi = (lo + self.per).min(self.dims);
        let (mut sum, mut count) = (0, 0);
        for z in lo.z..hi.z {
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    let s = glam::UVec3::new(x, y, z);
                    if self.element_of[self.index(s)] == element as u32 {
                        sum += (s - lo)[axis];
                        count += 1;
                    }
                }
            }
        }
        (sum + count / 2) / count.max(1)
    }

    /// Pushes what is near a place, by a speed that is highest there.
    pub fn shake(&mut self, at: Vec3, reach: f32, speed: Vec3) {
        for node in self.nodes.iter_mut().filter(|n| n.inv_mass > 0.0) {
            let share = (1.0 - (self.origin + node.at).distance(at) / reach).max(0.0);
            node.velocity += speed * share;
        }
        self.wake();
    }

    /// How far along a line its material starts, if that is within `reach`.
    pub fn first_material(&self, origin: Vec3, dir: Vec3, reach: f32) -> Option<f32> {
        let crosses = |(lo, hi): Bounds| {
            let (a, b) = ((lo - origin) / dir, (hi - origin) / dir);
            let near = a.min(b).max_element().max(0.0);
            let far = a.max(b).min_element().min(reach);
            (near <= far).then_some((near, far))
        };
        crosses(self.bounds())?;
        let mut first: Option<f32> = None;
        for (n, element) in self.elements.iter().enumerate() {
            let Some((near, far)) = crosses(self.bounds_of(element)) else {
                continue;
            };
            let mut along = near;
            let mut share = Vec3::splat(0.5);
            while along <= far && first.is_none_or(|first| along < first) {
                if let Some(found) = self.locate(n as u32, origin + dir * along, share) {
                    share = found;
                    let is_in = share.cmpge(Vec3::ZERO).all() && share.cmplt(Vec3::ONE).all();
                    let within = (share * self.per as f32).as_uvec3();
                    let s = element.cell * self.per + within;
                    if is_in
                        && s.cmplt(self.dims).all()
                        && self.element_of[self.index(s)] == n as u32
                    {
                        first = Some(along);
                        break;
                    }
                }
                along += self.cell * 0.5;
            }
        }
        first
    }
}

/// The direction in which something is stretched the most, given the square of how it is stretched, and how much.
fn widest(square: Mat3) -> (f32, Vec3) {
    let mut way = Vec3::new(0.61, 0.53, 0.59);
    for _ in 0..12 {
        way = (square * way).normalize_or(Vec3::X);
    }
    ((square * way).length().sqrt(), way)
}

impl World {
    /// Cuts everything elastic. See [`Elastic::carve`]. `cut` also gets the size of the cells of the fine grid, as a slot
    /// has to be wider than that. Returns whether there was anything to cut, and calls `then` for that.
    pub(crate) fn carve_elastics(
        &mut self,
        area: Bounds,
        cut: impl Fn(Vec3, f32) -> f32,
        mut then: impl FnMut(&mut Elastic),
    ) -> bool {
        let mut any = false;
        for elastic in self.elastics.iter_mut().filter(|e| !e.is_spared) {
            let cell = elastic.cell;
            if elastic.carve(area, |p| cut(p, cell)) {
                elastic.wake();
                then(elastic);
                any = true;
            }
        }
        if any {
            self.wake_near(area.0, area.1);
        }
        any
    }

    /// Does something that goes past the elastic thing with this id, and neither cuts nor finds it. For somebody who holds
    /// a blade, and mustn't cut their own body, or who aims past that.
    pub fn sparing<T>(&mut self, id: Option<u32>, act: impl FnOnce(&mut Self) -> T) -> T {
        let set = |world: &mut Self, spared: bool| {
            if let Some(elastic) = id.and_then(|id| world.elastic_mut(id)) {
                elastic.is_spared = spared;
            }
        };
        set(self, true);
        let done = act(self);
        set(self, false);
        done
    }

    pub(super) fn tear_elastics(&mut self) {
        for elastic in self.elastics.iter_mut().filter(|e| !e.asleep) {
            elastic.tear();
        }
    }

    /// Builds the lattices of whatever was cut anew, and splits up what fell apart.
    pub(super) fn mend_elastics(&mut self) {
        if !self.elastics.iter().any(|e| e.is_cut) {
            return;
        }
        for mut elastic in std::mem::take(&mut self.elastics) {
            if !elastic.is_cut {
                self.elastics.push(elastic);
                continue;
            }
            elastic.is_cut = false;
            elastic.build_lattice();
            let id = elastic.id;
            let mut skeleton = elastic.skeleton.take();
            let mut parts = elastic.split();
            // The part with the first bone is still the same thing, however small it is.
            for n in 0..parts.len() {
                skeleton = skeleton.and_then(|bones| parts[n].take_bones(bones));
                if parts[n].has_bones() {
                    parts.swap(0, n);
                    break;
                }
            }
            for (n, mut part) in parts.into_iter().enumerate() {
                if part.volume() < CRUMB || part.elements.is_empty() {
                    if part.volume() > 0.0 {
                        self.effects.push(Effect::Chip {
                            tower: Some(part.tower),
                            point: part.centre(),
                            out: Vec3::Y,
                            glass: false,
                            chunks: 0,
                        });
                    }
                    continue;
                }
                part.id = if n == 0 { id } else { self.next_id() };
                part.build_skin();
                part.wake();
                self.elastics.push(part);
            }
        }
        if self.elastics.len() > MOST {
            self.elastics
                .sort_by(|a, b| b.volume().total_cmp(&a.volume()));
            self.elastics.truncate(MOST);
        }
    }

    /// The nearest elastic thing along a line, if it is within `reach`: how far off, and its number.
    pub(crate) fn first_elastic(&self, origin: Vec3, dir: Vec3, reach: f32) -> Option<(f32, u32)> {
        let hits = self.elastics.iter().filter(|e| !e.is_spared);
        let hits = hits.filter_map(|e| Some((e.first_material(origin, dir, reach)?, e.tower)));
        hits.min_by(|a, b| a.0.total_cmp(&b.0))
    }
}
