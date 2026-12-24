//! What the physics solver pushes around: a single loose body, or a group of joined bodies that move
//! as one. They are worked out afresh each step from the bodies, which remain the only record.

use crate::physics::Body;
use bevy::{
    math::{Mat3, Quat, Vec3},
    platform::collections::HashMap,
};

pub struct Mover {
    /// Indices of the bodies that move together.
    pub members: Vec<usize>,
    /// Centre of mass.
    pub position: Vec3,
    pub velocity: Vec3,
    pub spin: Vec3,
    /// Both are zero for something that can't be moved at the moment.
    pub inv_mass: f32,
    pub inv_inertia: Mat3,
}

impl Mover {
    fn new(bodies: &[Body], members: Vec<usize>) -> Self {
        let parts = || members.iter().map(|&i| &bodies[i]);
        let mass: f32 = parts().map(|b| b.piece.mass).sum();
        let average =
            |of: fn(&Body) -> Vec3| parts().map(|b| of(b) * b.piece.mass).sum::<Vec3>() / mass;
        let position = average(|b| b.position);
        let mut mover = Self {
            position,
            velocity: average(|b| b.velocity),
            spin: average(|b| b.spin),
            inv_mass: 0.0,
            inv_inertia: Mat3::ZERO,
            members: Vec::new(),
        };
        // Sleeping bodies act as immovable until something wakes them.
        if parts().all(|b| !b.asleep) {
            mover.inv_mass = 1.0 / mass;
            mover.inv_inertia = match members[..] {
                [only] => turned(bodies[only].piece.inv_inertia, bodies[only].rotation),
                _ => parts()
                    .map(|b| {
                        let own = turned(b.piece.inv_inertia.inverse(), b.rotation);
                        own + point_inertia(b.position - position) * b.piece.mass
                    })
                    .fold(Mat3::ZERO, |sum, part| sum + part)
                    .inverse(),
            };
        }
        mover.members = members;
        mover
    }

    pub fn velocity_at(&self, arm: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(arm)
    }

    /// Applies an impulse at a point relative to the centre of mass.
    pub fn push(&mut self, arm: Vec3, impulse: Vec3) {
        self.velocity += impulse * self.inv_mass;
        self.spin += self.inv_inertia * arm.cross(impulse);
    }

    /// Moves the members along for one step, keeping them in place relative to each other.
    pub fn carry(&self, bodies: &mut [Body], dt: f32) {
        let turn = Quat::from_scaled_axis(self.spin * dt);
        for &i in &self.members {
            let body = &mut bodies[i];
            let arm = body.position - self.position;
            body.velocity = self.velocity_at(arm);
            body.spin = self.spin;
            body.position = self.position + self.velocity * dt + turn * arm;
            body.rotation = (turn * body.rotation).normalize();
        }
    }
}

/// Sorts the bodies into movers. Also returns which mover each body belongs to.
pub fn gather(bodies: &[Body]) -> (Vec<Mover>, Vec<usize>) {
    let mut seen: HashMap<u32, usize> = HashMap::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut mover_of = Vec::with_capacity(bodies.len());
    for (i, body) in bodies.iter().enumerate() {
        let group = *seen.entry(body.cluster).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[group].push(i);
        mover_of.push(group);
    }
    let movers = groups
        .into_iter()
        .map(|members| Mover::new(bodies, members))
        .collect();
    (movers, mover_of)
}

fn turned(local: Mat3, rotation: Quat) -> Mat3 {
    let turn = Mat3::from_quat(rotation);
    turn * local * turn.transpose()
}

/// Inertia of a mass of 1 at this distance from the centre.
fn point_inertia(arm: Vec3) -> Mat3 {
    let outer = Mat3::from_cols(arm * arm.x, arm * arm.y, arm * arm.z);
    Mat3::from_diagonal(Vec3::splat(arm.length_squared())) - outer
}
