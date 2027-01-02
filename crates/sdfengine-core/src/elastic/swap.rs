//! What it takes to turn something rigid that moves into something elastic, and back.

use super::{Elastic, NONE};
use crate::piece::{Piece, interpolate};
use glam::{Quat, UVec3, Vec3};

impl Elastic {
    /// Makes all of it move as a rigid body does.
    pub(crate) fn throw(&mut self, velocity: Vec3, spin: Vec3) {
        // Its nodes are where they are as seen from the middle of the body.
        for node in &mut self.nodes {
            node.velocity = velocity + spin.cross(node.at);
        }
    }

    /// How fast it moves as a whole.
    pub(crate) fn velocity(&self) -> Vec3 {
        let total: f32 = self.nodes.iter().map(|n| n.mass).sum();
        self.nodes.iter().map(|n| n.velocity * n.mass).sum::<Vec3>() / total
    }

    /// How it is turned as a whole.
    pub(crate) fn turn(&self) -> Quat {
        self.turn
    }

    /// The shape that it has at rest, as a rigid piece around its centre of mass, or `None` if there is hardly anything
    /// left of it.
    pub(crate) fn stiffened(&self) -> Option<Piece> {
        // Here the nodes are in the middle of their cells, but those of a piece are at the corners.
        let own = self.distances.iter().zip(&self.element_of);
        let own = own.map(|(distance, element)| match *element {
            NONE => distance.max(0.5 * self.cell),
            _ => *distance,
        });
        let own: Vec<f32> = own.collect();
        let dims = self.dims + 1;
        let half = self.dims.as_vec3() * 0.5;
        let mut grid = Vec::with_capacity(dims.element_product() as usize);
        for z in 0..dims.z {
            for y in 0..dims.y {
                for x in 0..dims.x {
                    let node = UVec3::new(x, y, z).as_vec3();
                    let to_sides = (node - half).abs() - half;
                    let inside = interpolate(&own, self.dims, node - 0.5);
                    grid.push(inside.max(to_sides.max_element() * self.cell));
                }
            }
        }
        if grid.iter().all(|distance| *distance >= 0.0) {
            return None;
        }
        let mut piece = Piece::from_grid(dims, self.cell, grid);
        piece.recentre();
        Some(piece)
    }
}
