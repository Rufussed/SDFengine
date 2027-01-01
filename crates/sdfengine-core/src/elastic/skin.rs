//! The mesh of something elastic. Its triangles only change after a cut, and its corners go wherever the lattice
//! carries them.
//!
//! As in `nets.rs`, every group of 2 x 2 x 2 nodes that the surface passes through gets a corner of the mesh. But
//! where a cut is so thin that both of its sides are in one group, each side gets a corner of its own, or they
//! would be sewn together.

use super::{
    Elastic, NONE,
    lattice::{Element, corner, weights},
};
use crate::collections::HashMap;
use glam::{IVec3, UVec3, Vec3};

/// Only one in so many corners of the mesh is tested for whether it touches something. They are spread evenly over
/// surfaces that face along any axis.
const PROBES: i32 = 4;

/// A point that moves with an element.
#[derive(Clone, Copy)]
pub(super) struct Anchor {
    pub element: u32,
    pub weights: [f32; 8],
}

#[derive(Default)]
pub(super) struct Skin {
    pub anchors: Vec<Anchor>,
    /// Where they are at rest.
    pub rest: Vec<Vec3>,
    pub indices: Vec<u32>,
    /// The corners that are tested for contacts.
    pub probes: Vec<u32>,
    /// Those of them where something was cut away. What was on the other side of the cut may touch them.
    pub at_cuts: Vec<u32>,
}

/// What there is to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElasticMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Where each corner is in the shape at rest, for patterns that stretch along.
    pub rest: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

/// Those of the 8 nodes in `mask` that hang together with this one.
fn joined(mask: u8, from: usize) -> u8 {
    let mut found = 1u8 << from;
    loop {
        let spread = (found & 0x55) << 1
            | (found & 0xAA) >> 1
            | (found & 0x33) << 2
            | (found & 0xCC) >> 2
            | found << 4
            | found >> 4;
        let next = found | spread & mask;
        if next == found {
            return found;
        }
        found = next;
    }
}

impl Elastic {
    /// Where a point of an element is.
    pub(super) fn blend(&self, element: &Element, weights: &[f32; 8]) -> Vec3 {
        let mut at = self.origin;
        for (&n, &weight) in element.corners.iter().zip(weights) {
            at += self.nodes[n as usize].at * weight;
        }
        at
    }

    pub(super) fn place(&self, anchor: &Anchor) -> Vec3 {
        self.blend(&self.elements[anchor.element as usize], &anchor.weights)
    }

    pub(super) fn velocity_of(&self, anchor: &Anchor) -> Vec3 {
        let element = &self.elements[anchor.element as usize];
        let corners = element.corners.iter().zip(&anchor.weights);
        corners
            .map(|(&n, &weight)| self.nodes[n as usize].velocity * weight)
            .sum()
    }

    /// The distance at a node of the fine grid, or at one just outside of it, next to `inside`.
    fn distance_beside(&self, s: IVec3, inside: f32) -> f32 {
        if s.cmplt(IVec3::ZERO).any() || s.cmpge(self.dims.as_ivec3()).any() {
            return (self.cell + inside).max(0.1 * self.cell);
        }
        self.distances[self.index(s.as_uvec3())]
    }

    fn is_inside(&self, s: IVec3) -> bool {
        s.cmpge(IVec3::ZERO).all()
            && s.cmplt(self.dims.as_ivec3()).all()
            && self.element_of[self.index(s.as_uvec3())] != NONE
    }

    pub(super) fn build_skin(&mut self) {
        self.version += 1;
        let mut skin = Skin::default();
        let mut known: HashMap<(IVec3, u32), u32> = HashMap::default();
        for i in 0..self.element_of.len() {
            if self.element_of[i] == NONE {
                continue;
            }
            let s = self.sample(i).as_ivec3();
            for axis in 0..3 {
                let along = IVec3::AXES[axis];
                let (u, v) = (IVec3::AXES[(axis + 1) % 3], IVec3::AXES[(axis + 2) % 3]);
                for far in [false, true] {
                    if self.is_inside(if far { s + along } else { s - along }) {
                        continue;
                    }
                    // The four groups around the line between the two nodes, by their first nodes.
                    let base = if far { s } else { s - along };
                    let mut around = [base - u - v, base - v, base, base - u];
                    if !far {
                        around.reverse();
                    }
                    let corners = around.map(|group| self.vertex(group, s, &mut known, &mut skin));
                    let [a, b, c, d] = corners;
                    skin.indices.extend([a, b, c, a, c, d]);
                }
            }
        }
        self.skin = skin;
    }

    /// The corner of the mesh in this group of nodes, on the side of the cut where node `s` is.
    fn vertex(
        &self,
        group: IVec3,
        s: IVec3,
        known: &mut HashMap<(IVec3, u32), u32>,
        skin: &mut Skin,
    ) -> u32 {
        let node = |k: usize| group + corner(k).as_ivec3();
        let mask = (0..8).fold(0u8, |mask, k| mask | u8::from(self.is_inside(node(k))) << k);
        let own = (s - group).dot(IVec3::new(1, 2, 4)) as usize;
        let side = joined(mask, own);
        let key = (group, side.trailing_zeros());
        if let Some(&number) = known.get(&key) {
            return number;
        }
        let (mut sum, mut count) = (Vec3::ZERO, 0.0);
        for k in (0..8).filter(|k| side >> k & 1 == 1) {
            let inside = self.distances[self.index(node(k).as_uvec3())];
            for axis in 0..3 {
                let other = k ^ 1 << axis;
                if mask >> other & 1 == 1 {
                    continue;
                }
                let outside = self.distance_beside(node(other), inside).max(0.0);
                let share = inside / (inside - outside).min(-1e-9);
                let (from, to) = (corner(k).as_vec3(), corner(other).as_vec3());
                sum += from.lerp(to, share.clamp(0.05, 0.95));
                count += 1.0;
            }
        }
        let place = sum / count;
        let far = |k: &usize| corner(*k).as_vec3().distance_squared(place);
        let nearest = (0..8).filter(|k| side >> k & 1 == 1);
        let nearest = nearest.min_by(|a, b| far(a).total_cmp(&far(b)));
        let nearest = node(nearest.unwrap_or(own)).as_uvec3();
        let element = self.element_of[self.index(nearest)];
        let rest = self.corner + (group.as_vec3() + place + 0.5) * self.cell;
        let share = self.share_in(&self.elements[element as usize], rest);
        let number = skin.anchors.len() as u32;
        skin.anchors.push(Anchor {
            element,
            weights: weights(share),
        });
        skin.rest.push(rest);
        if (group.dot(IVec3::new(1, 1, 2)) + PROBES) % PROBES == 0 {
            skin.probes.push(number);
            let is_gone = |s: IVec3| {
                s.cmpge(IVec3::ZERO).all()
                    && s.cmplt(self.dims.as_ivec3()).all()
                    && self.gone[self.index(s.as_uvec3())]
            };
            if (0..8).any(|k| is_gone(node(k))) {
                skin.at_cuts.push(number);
            }
        }
        known.insert(key, number);
        number
    }

    /// The mesh as it is now.
    pub fn mesh(&self) -> ElasticMesh {
        self.mesh_between(1.0)
    }

    /// The mesh as it was `share` of the way through the last step, from 0 to 1.
    pub fn mesh_between(&self, share: f32) -> ElasticMesh {
        let nodes: Vec<Vec3> = (self.nodes.iter())
            .map(|node| self.origin + node.was.lerp(node.at, share))
            .collect();
        let place = |anchor: &Anchor| -> Vec3 {
            let corners = self.elements[anchor.element as usize].corners;
            let corners = corners.iter().zip(anchor.weights);
            corners.map(|(&n, weight)| nodes[n as usize] * weight).sum()
        };
        let places: Vec<Vec3> = self.skin.anchors.iter().map(place).collect();
        let mut normals = vec![Vec3::ZERO; places.len()];
        for t in self.skin.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|n| places[n as usize]);
            let normal = (b - a).cross(c - a);
            for &n in t {
                normals[n as usize] += normal;
            }
        }
        ElasticMesh {
            positions: places.iter().map(Vec3::to_array).collect(),
            normals: (normals.iter())
                .map(|n| n.normalize_or(Vec3::Y).to_array())
                .collect(),
            rest: self.skin.rest.iter().map(Vec3::to_array).collect(),
            indices: self.skin.indices.clone(),
        }
    }

    /// The distance to the surface in the shape at rest, negative inside.
    pub(super) fn rest_distance(&self, rest: Vec3) -> f32 {
        let p = (rest - self.corner) / self.cell - 0.5;
        let last = self.dims.as_vec3() - 1.0;
        let on_grid = p.clamp(Vec3::ZERO, last);
        let first = on_grid.floor().min((last - 1.0).max(Vec3::ZERO));
        let share = on_grid - first;
        let first = first.as_uvec3();
        let mut distance = 0.0;
        for (k, weight) in weights(share).into_iter().enumerate() {
            let s = (first + corner(k)).min(self.dims - UVec3::ONE);
            distance += self.distances[self.index(s)] * weight;
        }
        distance + p.distance(on_grid) * self.cell
    }
}
