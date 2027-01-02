//! How something elastic moves by itself. This is position based dynamics (XPBD) in many small steps: each point first
//! goes on as it did, then everything that something pulls at is moved a little towards where it should be, and what
//! that comes to is the new speed.

use super::{
    Elastic,
    contact::Touching,
    lattice::{Element, corner},
    limits::keep_open,
};
use crate::maths;
use crate::physics::{GRAVITY, World};
use glam::{Mat3, Quat, Vec3};

/// How many small steps go into one.
pub(super) const SUBSTEPS: usize = 8;
/// How much harder it is to squeeze something to another volume than to bend it.
const FIRMNESS: f32 = 8.0;
/// How quickly wobbling dies down: stretching at a speed of 1 per second pulls back as much as being stretched by this.
const DAMPING: f32 = 0.05;
/// Nothing moves faster than this, in metres a second.
const MAX_SPEED: f32 = 80.0;

/// How a cell is stretched, as the vectors that its axes have become. All are 1 long and square at rest.
pub(super) fn stretch(places: &[Vec3; 8], length: f32) -> Mat3 {
    let mut axes = [Vec3::ZERO; 3];
    for (k, &p) in places.iter().enumerate() {
        for (axis, sum) in axes.iter_mut().enumerate() {
            *sum += if k >> axis & 1 == 1 { p } else { -p };
        }
    }
    let [x, y, z] = axes.map(|sum| sum * (0.25 / length));
    Mat3::from_cols(x, y, z)
}

/// Turns `turn` until it fits a stretched cell best, starting from how it was turned before.
pub(super) fn follow(turn: &mut Quat, axes: &Mat3) {
    for _ in 0..3 {
        let now = Mat3::from_quat(*turn);
        let twist = now.x_axis.cross(axes.x_axis)
            + now.y_axis.cross(axes.y_axis)
            + now.z_axis.cross(axes.z_axis);
        let along =
            now.x_axis.dot(axes.x_axis) + now.y_axis.dot(axes.y_axis) + now.z_axis.dot(axes.z_axis);
        let twist = twist / (along.abs() + 1e-6);
        if twist.length_squared() < 1e-8 {
            break;
        }
        *turn = (Quat::from_scaled_axis(twist) * *turn).normalize();
    }
}

impl Elastic {
    /// Keeps the origin near.
    fn follow_origin(&mut self) {
        let shift = self.nodes[0].at.round();
        if shift != Vec3::ZERO {
            self.origin += shift;
            for node in &mut self.nodes {
                node.at -= shift;
                node.was -= shift;
            }
        }
    }

    /// Lets every point go on by itself.
    pub(super) fn drift(&mut self, dt: f32) {
        for node in &mut self.nodes {
            node.before = node.at;
            if node.inv_mass > 0.0 {
                node.velocity += GRAVITY * dt;
                node.at += node.velocity * dt;
            }
        }
    }

    /// Pulls every cell towards its shape. Always in the same order: going back and forth, each way would come to a
    /// slightly different end, and things at rest would tremble.
    pub(super) fn pull_together(&mut self, dt: f32) {
        let length = self.length();
        let shear = self.elasticity.stiffness * 1000.0 / super::CONCRETE / 3.0;
        // Whatever goes beyond where it tears does so at the end of the step.
        let most = self.elasticity.tears_at * 1.2;
        for element in &mut self.elements {
            let mut places = element.corners.map(|n| self.nodes[n as usize].at);
            let inverse = element.corners.map(|n| self.nodes[n as usize].inv_mass);
            restore_shape(element, &mut places, &inverse, length, dt);
            restore_volume(element, &mut places, &inverse, length, shear * dt * dt);
            keep_open(element, &mut places, &inverse, length, most);
            for (&n, place) in element.corners.iter().zip(places) {
                self.nodes[n as usize].at = place;
            }
        }
    }

    /// Finds out how fast every point has become.
    pub(super) fn take_speeds(&mut self, dt: f32) {
        for node in &mut self.nodes {
            let velocity = (node.at - node.before) / dt;
            node.velocity = if velocity.is_finite() {
                velocity.clamp_length_max(MAX_SPEED)
            } else {
                node.at = node.before;
                Vec3::ZERO
            };
        }
    }

    /// Slows down what bends, but not what moves or turns as a whole.
    fn calm(&mut self, dt: f32) {
        for element in &self.elements {
            let corners = element.corners;
            let mass: f32 = corners.iter().map(|&n| self.nodes[n as usize].mass).sum();
            let places = corners.map(|n| self.nodes[n as usize].at);
            let speeds = corners.map(|n| self.nodes[n as usize].velocity);
            let mean = |all: &[Vec3; 8]| -> Vec3 {
                all.iter().zip(element.share).map(|(p, s)| *p * s).sum()
            };
            let (middle, drift) = (mean(&places), mean(&speeds));
            let (mut spin, mut inertia) = (Vec3::ZERO, Mat3::ZERO);
            for k in 0..8 {
                let arm = places[k] - middle;
                spin += arm.cross(speeds[k]) * element.share[k];
                let outer = Mat3::from_cols(arm * arm.x, arm * arm.y, arm * arm.z);
                let own = Mat3::from_diagonal(Vec3::splat(arm.length_squared())) - outer;
                inertia += own * element.share[k];
            }
            let turning = inertia.inverse() * spin;
            if !turning.is_finite() {
                continue;
            }
            let calmed = 1.0 - maths::exp(-8.0 * element.pull / mass * DAMPING * dt);
            for (k, n) in corners.into_iter().enumerate() {
                let node = &mut self.nodes[n as usize];
                if node.inv_mass > 0.0 {
                    let rigid = drift + turning.cross(places[k] - middle);
                    node.velocity += (rigid - speeds[k]) * calmed;
                }
            }
        }
    }

    pub(super) fn top_speed(&self) -> f32 {
        let squares = self.nodes.iter().map(|n| n.velocity.length_squared());
        squares.fold(0.0, f32::max).sqrt()
    }
}

/// Moves the corners of a cell towards where they are in its shape at rest, turned and moved to fit best.
fn restore_shape(
    element: &mut Element,
    places: &mut [Vec3; 8],
    inverse: &[f32; 8],
    length: f32,
    dt: f32,
) {
    follow(&mut element.turn, &stretch(places, length));
    let turn = Mat3::from_quat(element.turn) * (0.5 * length);
    let middle = places.iter().sum::<Vec3>() / 8.0;
    // The same for all corners, or the cell would push itself along. The lightest one gives way the most.
    let lightest = inverse.iter().copied().fold(0.0, f32::max);
    let pull = element.pull * dt * dt;
    let pull = pull / (1.0 + pull * lightest);
    for k in 0..8 {
        let rest = corner(k).as_vec3() * 2.0 - 1.0;
        places[k] += (middle + turn * rest - places[k]) * (pull * inverse[k]);
    }
}

/// Moves them along until the cell has nearly as much volume as at rest.
fn restore_volume(
    element: &Element,
    places: &mut [Vec3; 8],
    inverse: &[f32; 8],
    length: f32,
    shear: f32,
) {
    let axes = stretch(places, length);
    let sides = [
        axes.y_axis.cross(axes.z_axis),
        axes.z_axis.cross(axes.x_axis),
        axes.x_axis.cross(axes.y_axis),
    ];
    let excess = axes.x_axis.dot(sides[0]) - 1.0;
    let ways: [Vec3; 8] = std::array::from_fn(|k| {
        let signed = |axis: usize| {
            if k >> axis & 1 == 1 {
                sides[axis]
            } else {
                -sides[axis]
            }
        };
        (signed(0) + signed(1) + signed(2)) * (0.25 / length)
    });
    let gives: f32 = (ways.iter().zip(inverse))
        .map(|(way, inverse)| way.length_squared() * inverse)
        .sum();
    let soft = 1.0 / (FIRMNESS * shear * element.volume);
    let push = -excess / (gives + soft);
    for k in 0..8 {
        places[k] += ways[k] * (push * inverse[k]);
    }
}

impl World {
    pub(super) fn move_elastics(&mut self, dt: f32) {
        let mut elastics = std::mem::take(&mut self.elastics);
        let mut touching = Touching::find(self, &elastics, dt);
        touching.rouse(&mut elastics);
        if elastics.iter().all(|e| e.asleep) {
            self.elastics = elastics;
            return;
        }
        for elastic in elastics.iter_mut().filter(|e| !e.asleep) {
            elastic.follow_origin();
            for node in &mut elastic.nodes {
                node.was = node.at;
            }
        }
        let step = dt / SUBSTEPS as f32;
        for n in 1..=SUBSTEPS {
            touching.move_bodies(step);
            for elastic in elastics.iter_mut().filter(|e| !e.asleep) {
                elastic.drift(step);
                elastic.pull_together(step);
                elastic.hold_shape();
                elastic.pull_to_bones(n as f32 / SUBSTEPS as f32);
            }
            touching.push_apart(self, &mut elastics, step);
            for elastic in elastics.iter_mut().filter(|e| !e.asleep) {
                elastic.take_speeds(step);
            }
        }
        for (i, elastic) in elastics.iter_mut().enumerate().filter(|(_, e)| !e.asleep) {
            elastic.calm(dt);
            elastic.quell();
            elastic.quell_on_bones(dt);
            elastic.still_for = if elastic.top_speed() > super::SLEEP_SPEED || touching.is_moved(i)
            {
                0.0
            } else {
                elastic.still_for + dt
            };
            if elastic.still_for > super::SLEEP_DELAY {
                elastic.asleep = true;
                for node in &mut elastic.nodes {
                    (node.velocity, node.was) = (Vec3::ZERO, node.at);
                }
            }
        }
        self.elastics = elastics;
        touching.pass_on(self);
    }
}
