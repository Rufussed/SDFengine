//! The coarse lattice around something elastic: which parts of the material move together.

use super::{Elastic, NONE, Node};
use crate::collections::HashMap;
use crate::maths;
use glam::{Quat, UVec3, Vec3};

/// No corner of the lattice is lighter than this share of a full cell, or it would be flung about.
const LEAST_MASS: f32 = 0.02;

/// One part of the material in a cell of the lattice, with the eight corners that move it.
#[derive(Clone)]
pub(super) struct Element {
    pub corners: [u32; 8],
    /// Which cell of the lattice it is in.
    pub cell: UVec3,
    /// How it is turned, as far as it can be told while it is bent.
    pub turn: Quat,
    /// The share that each corner has of the mass of all eight.
    pub share: [f32; 8],
    /// How much material there is in it, in cubic metres.
    pub volume: f32,
    /// How hard it pulls each corner back to where it should be, for each metre that is off.
    pub pull: f32,
}

/// Corner number k of a cell.
pub(super) fn corner(k: usize) -> UVec3 {
    let k = k as u32;
    UVec3::new(k & 1, k >> 1 & 1, k >> 2 & 1)
}

/// How much each corner of a cell counts for a point in it.
pub(super) fn weights(share: Vec3) -> [f32; 8] {
    let sides = [Vec3::ONE - share, share];
    std::array::from_fn(|k| sides[k & 1].x * sides[k >> 1 & 1].y * sides[k >> 2 & 1].z)
}

/// Things that turn out to be the same.
struct Unions(Vec<u32>);

impl Unions {
    fn new(count: usize) -> Self {
        Self((0..count as u32).collect())
    }

    fn find(&mut self, mut a: u32) -> u32 {
        while self.0[a as usize] != a {
            self.0[a as usize] = self.0[self.0[a as usize] as usize];
            a = self.0[a as usize];
        }
        a
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b) as usize] = a.min(b);
    }

    /// Numbers the groups from 0. Returns the number of each member's group, and how many there are.
    fn number(&mut self) -> (Vec<u32>, usize) {
        let mut numbers = vec![NONE; self.0.len()];
        let mut count = 0;
        for i in 0..self.0.len() {
            let root = self.find(i as u32) as usize;
            if numbers[root] == NONE {
                numbers[root] = count;
                count += 1;
            }
            numbers[i] = numbers[root];
        }
        (numbers, count as usize)
    }
}

impl Elastic {
    /// Works out the elements and their corners from the fine grid. Those there were pass on where they are.
    pub(super) fn build_lattice(&mut self) {
        let old_of = std::mem::take(&mut self.element_of);
        let old_elements = std::mem::take(&mut self.elements);
        let old_nodes = std::mem::take(&mut self.nodes);
        self.gather_elements(&old_of, &old_elements);

        // At first each element has eight corners of its own. Neighbours that are joined share theirs.
        let mut unions = Unions::new(self.elements.len() * 8);
        let mut joined = vec![0u8; self.elements.len()];
        let steps = [1, self.dims.x, self.dims.x * self.dims.y].map(|n| n as usize);
        for axis in 0..3 {
            let mut last = (NONE, NONE);
            for i in 0..self.element_of.len() {
                let a = self.element_of[i];
                let s = self.sample(i)[axis] + 1;
                if a == NONE || s == self.dims[axis] || !s.is_multiple_of(self.per) {
                    continue;
                }
                let b = self.element_of[i + steps[axis]];
                if b == NONE || (a, b) == last {
                    continue;
                }
                last = (a, b);
                joined[a as usize] |= 2 << (2 * axis);
                joined[b as usize] |= 1 << (2 * axis);
                for k in (0..8).filter(|k| k >> axis & 1 == 0) {
                    unions.join(a * 8 + (k | 1 << axis), b * 8 + k);
                }
            }
        }
        let (numbers, count) = unions.number();
        self.nodes = vec![Node::default(); count];
        let length = self.length();
        for (e, element) in self.elements.iter_mut().enumerate() {
            let is_new = element.corners == [NONE; 8];
            for k in 0..8 {
                let number = numbers[e * 8 + k];
                let at = self.corner + (element.cell + corner(k)).as_vec3() * length;
                self.nodes[number as usize] = if is_new {
                    Node {
                        at,
                        before: at,
                        was: at,
                        ..Node::default()
                    }
                } else {
                    old_nodes[element.corners[k] as usize]
                };
                self.nodes[number as usize].rest = at;
                element.corners[k] = number;
            }
        }
        self.weigh();
        self.find_faces(&joined);
    }

    /// Finds what hangs together within each cell of the lattice. The corners are still the old ones, or `NONE`.
    fn gather_elements(&mut self, old_of: &[u32], old: &[Element]) {
        self.element_of = vec![NONE; self.distances.len()];
        let steps = [1, self.dims.x, self.dims.x * self.dims.y].map(|n| n as usize);
        let mut open = Vec::new();
        for i in 0..self.distances.len() {
            if self.distances[i] >= 0.0 || self.element_of[i] != NONE {
                continue;
            }
            let number = self.elements.len() as u32;
            let cell = self.sample(i) / self.per;
            let mut count = 0;
            self.element_of[i] = number;
            open.push(i);
            while let Some(i) = open.pop() {
                count += 1;
                let s = self.sample(i);
                for axis in 0..3 {
                    let within = s[axis] % self.per;
                    let up = within + 1 < self.per && s[axis] + 1 < self.dims[axis];
                    let next = [
                        up.then(|| i + steps[axis]),
                        (within > 0).then(|| i - steps[axis]),
                    ];
                    for j in next.into_iter().flatten() {
                        if self.distances[j] < 0.0 && self.element_of[j] == NONE {
                            self.element_of[j] = number;
                            open.push(j);
                        }
                    }
                }
            }
            let volume = count as f32 * maths::powi(self.cell, 3);
            let known = old_of.get(i).filter(|&&e| e != NONE);
            self.elements.push(match known {
                Some(&e) => Element {
                    volume,
                    ..old[e as usize].clone()
                },
                None => Element {
                    corners: [NONE; 8],
                    cell,
                    turn: Quat::IDENTITY,
                    share: [0.0; 8],
                    volume,
                    pull: 0.0,
                },
            });
        }
    }

    /// Works out the masses of the corners, and what follows from them.
    pub(super) fn weigh(&mut self) {
        let length = self.length();
        for node in &mut self.nodes {
            node.mass = LEAST_MASS * self.density * maths::powi(length, 3);
        }
        for element in &self.elements {
            for &n in &element.corners {
                self.nodes[n as usize].mass += element.volume * self.density / 8.0;
            }
        }
        for node in &mut self.nodes {
            node.inv_mass = if node.pinned { 0.0 } else { 1.0 / node.mass };
        }
        // For a material that hardly changes its volume, a third of Young's modulus.
        let shear = self.elasticity.stiffness * 1000.0 / super::CONCRETE / 3.0;
        for element in &mut self.elements {
            let masses = element.corners.map(|n| self.nodes[n as usize].mass);
            let total: f32 = masses.iter().sum();
            element.share = masses.map(|m| m / total);
            element.pull = shear * element.volume / maths::powi(length, 2);
        }
    }

    /// `joined` has a bit for each side of each element that has a neighbour.
    fn find_faces(&mut self, joined: &[u8]) {
        self.faces.clear();
        for (element, joined) in self.elements.iter().zip(joined) {
            if element.volume < 0.25 * maths::powi(self.length(), 3) {
                continue;
            }
            for side in (0..6).filter(|side| joined >> side & 1 == 0) {
                let (axis, far) = (side / 2, side % 2);
                let (u, v) = (1 << ((axis + 1) % 3), 1 << ((axis + 2) % 3));
                let base = far << axis;
                let around = [base, base | u, base | u | v, base | v];
                let mut face = around.map(|k: usize| element.corners[k]);
                if far == 0 {
                    face.reverse();
                }
                self.faces.push(face);
            }
        }
    }

    /// Splits it into the parts that aren't joined to each other any more, the biggest first.
    pub(super) fn split(self) -> Vec<Self> {
        let mut unions = Unions::new(self.nodes.len());
        for element in &self.elements {
            for &n in &element.corners[1..] {
                unions.join(element.corners[0], n);
            }
        }
        let (part_of, count) = unions.number();
        if count <= 1 {
            return vec![self];
        }
        let mut parts: Vec<Self> = (0..count as u32).map(|n| self.part(n, &part_of)).collect();
        parts.sort_by(|a, b| b.volume().total_cmp(&a.volume()));
        parts
    }

    /// The part with this number, where `part_of` has that of each corner of the lattice.
    fn part(&self, number: u32, part_of: &[u32]) -> Self {
        let is_in = |element: &Element| part_of[element.corners[0] as usize] == number;
        let mut elements = Vec::new();
        let mut new_of = vec![NONE; self.elements.len()];
        let (mut lo, mut hi) = (UVec3::MAX, UVec3::ZERO);
        for (e, element) in self.elements.iter().enumerate().filter(|(_, e)| is_in(e)) {
            new_of[e] = elements.len() as u32;
            (lo, hi) = (lo.min(element.cell), hi.max(element.cell));
            elements.push(element.clone());
        }
        let mut nodes = Vec::new();
        let mut new_node: HashMap<u32, u32> = HashMap::default();
        for element in &mut elements {
            element.cell -= lo;
            element.corners = element.corners.map(|n| {
                *new_node.entry(n).or_insert_with(|| {
                    nodes.push(self.nodes[n as usize]);
                    nodes.len() as u32 - 1
                })
            });
        }
        let faces = (self.faces.iter())
            .filter(|face| part_of[face[0] as usize] == number)
            .map(|face| face.map(|n| new_node[&n]))
            .collect();
        let first = lo * self.per;
        let dims = ((hi + 1) * self.per).min(self.dims) - first;
        let mut part = Self {
            dims,
            corner: self.corner + first.as_vec3() * self.cell,
            distances: Vec::new(),
            element_of: Vec::new(),
            gone: Vec::new(),
            nodes,
            elements,
            faces,
            skin: Default::default(),
            skeleton: None,
            ..*self
        };
        for i in 0..dims.element_product() as usize {
            let old = self.index(first + part.sample(i));
            let element = match self.element_of[old] {
                NONE => NONE,
                e => new_of[e as usize],
            };
            let distance = self.distances[old];
            // What belongs to other parts isn't there.
            part.distances.push(if element == NONE && distance < 0.0 {
                0.5 * self.cell
            } else {
                distance
            });
            part.element_of.push(element);
            part.gone.push(self.gone[old]);
        }
        part
    }
}
