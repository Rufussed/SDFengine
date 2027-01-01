//! What keeps something elastic from crumpling when it is hit hard. Springs alone can't do that: in one blow their
//! corners go further than a cell is wide, and once cells are inside out the whole lattice folds in on itself.
//!
//! - No cell can be squeezed flat or turned inside out, however hard something pushes.
//! - No corner gets further than a share of the whole thing's size from where it would be if that were rigid. That
//!   share is [`Elasticity::flex`](super::Elasticity::flex). So a blow moves all of it, and not only the side that was hit.
//! - Wobbling has a top speed. Anything beyond dies down at once, while the thing flies and tumbles on as it did.

use super::{
    Elastic,
    lattice::{Element, corner},
    motion::{follow, stretch},
};
use glam::{Mat3, Vec3};

/// A cell can't get thinner than this share of its length in any direction.
const THINNEST: f32 = 0.4;
/// How far its corners can be from where they would be if its sides were straight, as a share of its length.
const SKEWED: f32 = 0.25;
/// Cells that are bent less than this, as the sum of squares, need no closer look.
const SLIGHTLY: f32 = 0.16;
/// The fastest wobble, in metres a second for each metre that it may bend.
const WOBBLES: f32 = 6.0;
/// How much of what is faster than that goes in one step.
const QUELLS: f32 = 0.5;

/// Takes a symmetric matrix apart into how much it stretches, and the directions in which it does.
fn take_apart(mut matrix: Mat3) -> (Vec3, Mat3) {
    let mut ways = Mat3::IDENTITY;
    for _ in 0..4 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let off = matrix.col(q)[p];
            if off.abs() < 1e-6 {
                continue;
            }
            let half = (matrix.col(q)[q] - matrix.col(p)[p]) / (2.0 * off);
            let tan = half.signum() / (half.abs() + (half * half + 1.0).sqrt());
            let cos = 1.0 / (tan * tan + 1.0).sqrt();
            let sin = tan * cos;
            let mut turn = Mat3::IDENTITY;
            (turn.col_mut(p)[p], turn.col_mut(q)[q]) = (cos, cos);
            (turn.col_mut(q)[p], turn.col_mut(p)[q]) = (sin, -sin);
            matrix = turn.transpose() * matrix * turn;
            ways *= turn;
        }
    }
    let stretched = Vec3::new(matrix.x_axis.x, matrix.y_axis.y, matrix.z_axis.z);
    (stretched, ways)
}

/// Keeps a cell from being flattened, turned inside out, or stretched to more than `most` times its length.
pub(super) fn keep_open(
    element: &Element,
    places: &mut [Vec3; 8],
    inverse: &[f32; 8],
    length: f32,
    most: f32,
) {
    let axes = stretch(places, length);
    let turn = Mat3::from_quat(element.turn);
    let bent = turn.transpose() * axes;
    let bent = (bent + bent.transpose()) * 0.5;
    let off = bent - Mat3::IDENTITY;
    let is_bent =
        off.x_axis.length_squared() + off.y_axis.length_squared() + off.z_axis.length_squared()
            > SLIGHTLY;
    let middle = places.iter().sum::<Vec3>() / 8.0;
    let rest: [Vec3; 8] = std::array::from_fn(|k| (corner(k).as_vec3() - 0.5) * length);
    let skew: [Vec3; 8] = std::array::from_fn(|k| places[k] - middle - axes * rest[k]);
    let limit = SKEWED * length;
    let skewed = skew
        .iter()
        .map(|s| s.length_squared())
        .fold(0.0, f32::max)
        .sqrt();
    if !is_bent && skewed <= limit {
        return;
    }
    let mut better = axes;
    if is_bent {
        let (stretched, ways) = take_apart(bent);
        let kept = stretched.clamp(Vec3::splat(THINNEST), Vec3::splat(most));
        if kept != stretched {
            better = turn * ways * Mat3::from_diagonal(kept) * ways.transpose();
        }
    }
    let straight = (limit / skewed.max(1e-9)).min(1.0);
    let lightest = inverse.iter().copied().fold(0.0, f32::max).max(1e-9);
    for k in 0..8 {
        // All of these add up to nothing, so the cell doesn't push itself along.
        let to = (better - axes) * rest[k] + skew[k] * (straight - 1.0);
        places[k] += to * (inverse[k] / lightest);
    }
}

/// How something moves as a whole.
struct Whole {
    middle: Vec3,
    drift: Vec3,
    spin: Vec3,
}

impl Elastic {
    /// How far a corner may be from where it would be if this were rigid, in metres.
    pub(super) fn reach(&self) -> f32 {
        self.elasticity.flex * self.dims.max_element() as f32 * self.cell
    }

    /// What is held somewhere, such as a hanging strip, or has bones, has no shape as a whole that it should go back to.
    fn is_free(&self) -> bool {
        !self.has_bones() && self.nodes.iter().all(|n| n.inv_mass > 0.0)
    }

    /// Brings every corner that is too far off back to where the whole thing lets it be.
    pub(super) fn hold_shape(&mut self) {
        if !self.is_free() {
            return;
        }
        let total: f32 = self.nodes.iter().map(|n| n.mass).sum();
        let mean = |of: fn(&super::Node) -> Vec3| -> Vec3 {
            self.nodes.iter().map(|n| of(n) * n.mass).sum::<Vec3>() / total
        };
        let (middle, rest_middle) = (mean(|n| n.at), mean(|n| n.rest));
        let mut axes = Mat3::ZERO;
        for node in &self.nodes {
            let (rest, now) = (node.rest - rest_middle, (node.at - middle) * node.mass);
            axes += Mat3::from_cols(now * rest.x, now * rest.y, now * rest.z);
        }
        follow(&mut self.turn, &axes);
        // The first half of the way is free, and the closer it gets to the end the harder it gets to go on.
        let free = self.reach() * 0.5;
        let mut carried = Vec3::ZERO;
        for node in &mut self.nodes {
            let at = middle + self.turn * (node.rest - rest_middle);
            let off = node.at - at;
            let far = off.length();
            if far > free {
                let beyond = far - free;
                let allowed = free + free * beyond / (free + beyond).max(1e-9);
                let to = off * (allowed / far - 1.0);
                node.at += to;
                carried += to * node.mass;
            }
        }
        // All of it stays where it was on the whole, or it would push itself along.
        let back = carried / total;
        if back != Vec3::ZERO {
            for node in &mut self.nodes {
                node.at -= back;
            }
        }
    }

    fn as_a_whole(&self) -> Whole {
        let total: f32 = self.nodes.iter().map(|n| n.mass).sum();
        let middle = self.nodes.iter().map(|n| n.at * n.mass).sum::<Vec3>() / total;
        let drift = self.nodes.iter().map(|n| n.velocity * n.mass).sum::<Vec3>() / total;
        let (mut moment, mut inertia) = (Vec3::ZERO, Mat3::ZERO);
        for node in &self.nodes {
            let arm = node.at - middle;
            moment += arm.cross(node.velocity) * node.mass;
            let outer = Mat3::from_cols(arm * arm.x, arm * arm.y, arm * arm.z);
            inertia += (Mat3::from_diagonal(Vec3::splat(arm.length_squared())) - outer) * node.mass;
        }
        let spin = inertia.inverse() * moment;
        let spin = if spin.is_finite() { spin } else { Vec3::ZERO };
        Whole {
            middle,
            drift,
            spin,
        }
    }

    /// Takes the speed out of a wobble that is too fast.
    pub(super) fn quell(&mut self) {
        if !self.is_free() {
            return;
        }
        let whole = self.as_a_whole();
        let rigid = |at: Vec3| whole.drift + whole.spin.cross(at - whole.middle);
        let (mut sum, mut total) = (0.0, 0.0);
        for node in &self.nodes {
            sum += (node.velocity - rigid(node.at)).length_squared() * node.mass;
            total += node.mass;
        }
        let (speed, limit) = ((sum / total).sqrt(), WOBBLES * self.reach());
        if speed <= limit {
            return;
        }
        // The same share for all, so that it neither speeds up nor turns by this.
        let gone = (1.0 - limit / speed) * QUELLS;
        for node in &mut self.nodes {
            node.velocity += (rigid(node.at) - node.velocity) * gone;
        }
    }
}
