//! How a handful of bodies moves as a whole: where its centre of mass is, how fast that goes, and how it spins. That is
//! what stays the same whatever her muscles do, as long as nothing else touches her.

use glam::{Mat3, Vec3};
use sdfengine_core::physics::Body;

#[derive(Clone, Copy, Debug)]
pub(super) struct Motion {
    /// Mass of all of it. 1 is a cubic metre of concrete.
    pub mass: f32,
    /// The centre of mass, and its velocity.
    pub centre: Vec3,
    pub velocity: Vec3,
    /// In radians a second, as an axis times that.
    pub spin: Vec3,
    /// What a push that turns it does to the spin.
    pub inv_inertia: Mat3,
}

/// How hard something is to turn about a point that is this far from it, for a mass of 1.
pub(super) fn inertia_at(arm: Vec3) -> Mat3 {
    let outer = Mat3::from_cols(arm * arm.x, arm * arm.y, arm * arm.z);
    Mat3::from_diagonal(Vec3::splat(arm.length_squared())) - outer
}

impl Motion {
    pub fn of<'a>(bodies: impl Iterator<Item = &'a Body> + Clone) -> Self {
        let mass: f32 = bodies.clone().map(|b| b.piece.mass).sum();
        let sum =
            |of: fn(&Body) -> Vec3| bodies.clone().map(|b| of(b) * b.piece.mass).sum::<Vec3>();
        let (centre, velocity) = (sum(|b| b.position) / mass, sum(|b| b.velocity) / mass);
        let (mut inertia, mut turns) = (Mat3::ZERO, Vec3::ZERO);
        for body in bodies {
            let turn = Mat3::from_quat(body.rotation);
            let own = turn * body.piece.inv_inertia.inverse() * turn.transpose();
            let arm = body.position - centre;
            inertia += own + inertia_at(arm) * body.piece.mass;
            turns += own * body.spin + arm.cross(body.velocity - velocity) * body.piece.mass;
        }
        let inv_inertia = inertia.inverse();
        Self {
            mass,
            centre,
            velocity,
            spin: inv_inertia * turns,
            inv_inertia,
        }
    }

    /// How fast a point that moves along with it goes.
    pub fn at(&self, point: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(point - self.centre)
    }
}
