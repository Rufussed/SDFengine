//! A number that says what state a world is in, down to the last bit. Two worlds that went through the same have the same
//! one. Comparing them step by step tells whether two computers still agree, and where they parted.

use crate::{
    elastic::Elastic,
    flip::Flip,
    physics::{Body, World},
    water_simple::Water,
};
use glam::{Quat, Vec3};
use std::fmt;

/// Takes in numbers one after the other. The order counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Print(u64);

impl Default for Print {
    fn default() -> Self {
        Self(0xCBF2_9CE4_8422_2325)
    }
}

impl Print {
    pub fn whole(&mut self, n: u32) {
        self.0 = (self.0 ^ u64::from(n)).wrapping_mul(0x0000_0100_0000_01B3);
        // Or the upper bits would never have a say in the lower ones.
        self.0 ^= self.0 >> 32;
    }

    pub fn number(&mut self, n: f32) {
        // Processors differ in which of the many kinds of "not a number" they come up with.
        self.whole(if n.is_nan() { u32::MAX } else { n.to_bits() });
    }

    pub fn vector(&mut self, v: Vec3) {
        v.to_array().into_iter().for_each(|n| self.number(n));
    }

    pub fn turn(&mut self, turn: Quat) {
        turn.to_array().into_iter().for_each(|n| self.number(n));
    }

    /// Short enough to compare by eye.
    pub fn short(self) -> u32 {
        (self.0 ^ (self.0 >> 32)) as u32
    }
}

/// One number for each kind of thing, so that it shows which of them went another way first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fingerprint {
    /// Where all bodies are and how they move.
    pub bodies: Print,
    /// Their grids. This one takes time, so it isn't for every step.
    pub shapes: Print,
    pub elastics: Print,
    pub strings: Print,
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [bodies, shapes, elastics, strings] =
            [self.bodies, self.shapes, self.elastics, self.strings].map(Print::short);
        write!(
            f,
            "bodies {bodies:08x} shapes {shapes:08x} soft {elastics:08x} strings {strings:08x}"
        )
    }
}

impl World {
    /// The state of everything but the grids, which is quick enough for every step.
    pub fn motion_print(&self) -> Fingerprint {
        let mut print = Fingerprint::default();
        for body in &self.bodies {
            take_body(&mut print.bodies, body);
        }
        for elastic in &self.elastics {
            take_elastic(&mut print.elastics, elastic);
        }
        for strings in &self.strings {
            let print = &mut print.strings;
            print.whole(strings.version);
            strings.node_places().for_each(|at| print.vector(at));
        }
        print
    }

    /// The same with the grids.
    pub fn fingerprint(&self) -> Fingerprint {
        let mut print = self.motion_print();
        for body in &self.bodies {
            let piece = &body.piece;
            let dims = piece.dims.to_array();
            dims.into_iter().for_each(|n| print.shapes.whole(n));
            piece.grid.iter().for_each(|&n| print.shapes.number(n));
        }
        print
    }
}

fn take_body(print: &mut Print, body: &Body) {
    for n in [body.id, body.version, body.cluster, body.asleep.into()] {
        print.whole(n);
    }
    for v in [body.position, body.velocity, body.spin] {
        print.vector(v);
    }
    print.turn(body.rotation);
    print.number(body.scale);
    print.number(body.piece.mass);
}

fn take_elastic(print: &mut Print, elastic: &Elastic) {
    print.whole(elastic.id);
    print.whole(elastic.version);
    elastic.node_places().for_each(|at| print.vector(at));
}

impl Water {
    /// See [`Fingerprint`].
    pub fn print(&self) -> Print {
        let mut print = Print::default();
        self.amounts().for_each(|n| print.number(n));
        self.drops
            .iter()
            .for_each(|drop| print.vector(drop.position));
        print
    }
}

impl Flip {
    /// See [`Fingerprint`]. Only makes sense while the processor does the work.
    pub fn print(&self) -> Print {
        let mut print = Print::default();
        self.positions.iter().for_each(|&at| print.vector(at));
        print
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tells_the_smallest_difference_and_nothing_else() {
        let world = |x: f32| {
            let mut world = World::default();
            world.add_tower(x, 0.0, Vec3::new(4.0, 8.0, 4.0), 0.3);
            world.fingerprint()
        };
        assert_eq!(world(1.0), world(1.0));
        let nudged = world(1.0_f32.next_up());
        assert_ne!(world(1.0).bodies, nudged.bodies);
        assert_eq!(world(1.0).shapes, nudged.shapes);
    }
}
