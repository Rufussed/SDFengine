//! Bones inside something elastic. Where a bone runs through it, the material goes exactly where that goes, and
//! everything else hangs on that and wobbles. Who moves the bones, and what they belong to, is not known here.
//!
//! - A bone is a line with a thickness. Points all along it and around it are pulled to where the bone has them.
//! - Bones that should bend where they meet have to stop short of the joint. The soft material between them does the
//!   bending.
//! - `flex` is measured from where the nearest two bones would have something if it were rigid, and not from the
//!   shape of the whole thing, or a raised arm would count as badly bent.
//! - What is cut off from the first bone goes limp, as nothing moves its bones any more.

use super::{Elastic, NONE, Node, lattice::weights, skin::Anchor};
use crate::{maths, physics::World, piece::Bounds};
use glam::{Quat, Vec3};
use std::{array, f32::consts::TAU};

/// Points along a bone are this far apart at most, as a share of a cell of the lattice.
const APART: f32 = 0.5;
/// How many points there are around a bone at each of those places, besides the one in its middle.
const AROUND: usize = 4;
/// Bones thinner than this are only a line, in metres.
const THIN: f32 = 0.01;
/// Whatever goes further than this in one step was put there, in metres.
const JUMPS: f32 = 1.0;
/// So is what turns further than this in one step, in radians.
const SPINS: f32 = 1.0;
/// The fastest wobble against the bones, in metres a second for each metre that it may bend, and how much of what is
/// faster goes in one step.
const WOBBLES: f32 = 12.0;
const QUELLS: f32 = 0.5;
/// Bones that move less than this in a step are still, in metres and as a share of a whole turn.
const STILL: f32 = 1e-5;

/// A straight bone, in the world.
#[derive(Clone, Copy, Debug)]
pub struct Bone {
    pub ends: [Vec3; 2],
    /// Everything this close to the line between its ends is as rigid as the bone, in metres.
    pub radius: f32,
}

/// A way to move and turn something: `turn` goes first.
#[derive(Clone, Copy, Debug)]
pub struct Shift {
    pub by: Vec3,
    pub turn: Quat,
}

impl Shift {
    /// What takes something that is turned like `from` and has its origin there to another place and turn.
    pub fn between(from: (Vec3, Quat), to: (Vec3, Quat)) -> Self {
        let turn = to.1 * from.1.inverse();
        Self {
            by: to.0 - turn * from.0,
            turn,
        }
    }

    pub fn of(&self, p: Vec3) -> Vec3 {
        self.turn * p + self.by
    }
}

/// A point of a bone, which its material is pulled to.
#[derive(Clone, Copy)]
struct Point {
    bone: usize,
    /// In the shape at rest.
    rest: Vec3,
    /// The material there.
    anchor: Anchor,
}

/// The bones of something elastic.
pub(super) struct Skeleton {
    /// In the shape at rest.
    bones: Vec<Bone>,
    /// Where each takes the shape at rest, a step ago and now.
    was: Vec<Shift>,
    now: Vec<Shift>,
    /// Takes the shape at rest to where it was when it got its bones.
    start: Shift,
    points: Vec<Point>,
    /// How many points each bone had at first.
    whole: Vec<usize>,
    /// For each corner of the lattice, the two bones that count for it, and how much the second does.
    nearest: Vec<([usize; 2], f32)>,
}

/// The distance from a point to a bone, without its thickness.
fn distance(bone: &Bone, p: Vec3) -> f32 {
    let [a, b] = bone.ends;
    let way = b - a;
    let share = (p - a).dot(way) / way.length_squared().max(1e-9);
    p.distance(a + way * share.clamp(0.0, 1.0))
}

impl Skeleton {
    /// Where the bones would have a corner of the lattice, `share` of the way through the step.
    fn goal(&self, node: usize, rest: Vec3, share: f32) -> Vec3 {
        let ([one, two], second) = self.nearest[node];
        let at = |bone: usize| self.was[bone].of(rest).lerp(self.now[bone].of(rest), share);
        at(one).lerp(at(two), second)
    }

    fn is_still(&self) -> bool {
        self.was.iter().zip(&self.now).all(|(was, now)| {
            was.by.distance_squared(now.by) < STILL * STILL
                && was.turn.dot(now.turn).abs() > 1.0 - STILL
        })
    }

    /// Looks for the nearest two bones of every corner.
    fn assign(&mut self, nodes: &[Node]) {
        let near = |rest: Vec3| {
            let mut found = [(f32::INFINITY, 0); 2];
            for (n, bone) in self.bones.iter().enumerate() {
                let far = distance(bone, rest);
                if far < found[0].0 {
                    found = [(far, n), found[0]];
                } else if far < found[1].0 {
                    found[1] = (far, n);
                }
            }
            let [(one, a), (two, b)] = found;
            let (one, two) = (maths::powi(one.max(1e-3), 4), maths::powi(two.max(1e-3), 4));
            // The closer one counts for much more, and for just half in the middle between both.
            let second = if two.is_finite() {
                one / (one + two)
            } else {
                0.0
            };
            ([a, b], second)
        };
        self.nearest = nodes.iter().map(|node| near(node.rest)).collect();
    }
}

impl Elastic {
    /// Puts bones into it, where it is now. It must not have been moved or bent since it was made.
    pub fn add_bones(&mut self, bones: &[Bone]) {
        let turn = self.turn;
        let start = Shift {
            by: self.origin + self.nodes[0].at - turn * self.nodes[0].rest,
            turn,
        };
        let back = |p: Vec3| turn.inverse() * (p - start.by);
        let bones: Vec<Bone> = (bones.iter())
            .map(|bone| Bone {
                ends: bone.ends.map(back),
                ..*bone
            })
            .collect();
        let mut points = Vec::new();
        for (n, bone) in bones.iter().enumerate() {
            let [a, b] = bone.ends;
            let steps = (a.distance(b) / (APART * self.length())).ceil().max(1.0);
            let (u, v) = (b - a).normalize_or(Vec3::Y).any_orthonormal_pair();
            let around = if bone.radius < THIN { 0 } else { AROUND };
            for step in 0..=steps as usize {
                let middle = a.lerp(b, step as f32 / steps);
                let rim = (0..around).map(|k| {
                    let (sin, cos) = maths::sin_cos(TAU * k as f32 / AROUND as f32);
                    middle + (u * cos + v * sin) * bone.radius
                });
                points.extend(rim.chain([middle]).map(|rest| (n, rest)));
            }
        }
        let points = points.into_iter().filter_map(|(bone, rest)| {
            let anchor = self.anchor_at(rest)?;
            Some(Point { bone, rest, anchor })
        });
        let points: Vec<Point> = points.collect();
        let count = |n| points.iter().filter(|p| p.bone == n).count();
        let mut skeleton = Skeleton {
            whole: (0..bones.len()).map(count).collect(),
            was: vec![start; bones.len()],
            now: vec![start; bones.len()],
            bones,
            start,
            points,
            nearest: Vec::new(),
        };
        skeleton.assign(&self.nodes);
        self.skeleton = Some(Box::new(skeleton));
        // From now on it goes where its bones go. Somebody whose soles were a little inside the floor would leave them there.
        for node in &mut self.nodes {
            node.pinned = false;
        }
        self.weigh();
        self.wake();
    }

    /// Whether bones hold it.
    pub fn has_bones(&self) -> bool {
        self.skeleton.is_some()
    }

    /// Lets go of its bones, so that all of it is limp.
    pub fn drop_bones(&mut self) {
        self.skeleton = None;
        self.wake();
    }

    /// How much of a bone still has material around it that hangs together with the first one, from 0 to 1.
    pub fn bone_left(&self, bone: usize) -> f32 {
        self.skeleton.as_ref().map_or(0.0, |skeleton| {
            let left = skeleton.points.iter().filter(|p| p.bone == bone).count();
            left as f32 / skeleton.whole[bone].max(1) as f32
        })
    }

    /// Says where the bones are at the end of the next step, each as how far it was moved and turned from where it was when
    /// it was added.
    pub fn move_bones(&mut self, shifts: &[Shift]) {
        let Some(skeleton) = &mut self.skeleton else {
            return;
        };
        let start = skeleton.start;
        std::mem::swap(&mut skeleton.was, &mut skeleton.now);
        for (now, shift) in skeleton.now.iter_mut().zip(shifts) {
            *now = Shift {
                by: shift.of(start.by),
                turn: shift.turn * start.turn,
            };
        }
        let jumped = (skeleton.bones.iter().enumerate()).any(|(n, bone)| {
            let (was, now) = (&skeleton.was[n], &skeleton.now[n]);
            let far = |p: Vec3| was.of(p).distance(now.of(p));
            bone.ends.into_iter().any(|p| far(p) > JUMPS)
                || was.turn.angle_between(now.turn) > SPINS
        });
        if jumped {
            skeleton.was.clone_from(&skeleton.now);
            for (n, node) in self.nodes.iter_mut().enumerate() {
                node.at = skeleton.goal(n, node.rest, 1.0) - self.origin;
                (node.before, node.was, node.velocity) = (node.at, node.at, Vec3::ZERO);
            }
        }
        if jumped || !skeleton.is_still() {
            self.wake();
        }
    }

    /// The material at a place in the shape at rest, if there is any.
    fn anchor_at(&self, rest: Vec3) -> Option<Anchor> {
        let s = ((rest - self.corner) / self.cell).floor();
        if s.cmplt(Vec3::ZERO).any() || s.cmpge(self.dims.as_vec3()).any() {
            return None;
        }
        let element = self.element_of[self.index(s.as_uvec3())];
        (element != NONE).then(|| {
            let share = self.share_in(&self.elements[element as usize], rest);
            Anchor {
                element,
                weights: weights(share),
            }
        })
    }

    /// Takes the bones of what this is a part of, as far as they are in it. Returns them if the first isn't.
    pub(super) fn take_bones(&mut self, mut skeleton: Box<Skeleton>) -> Option<Box<Skeleton>> {
        let found = skeleton.points.iter().filter_map(|point| {
            let anchor = self.anchor_at(point.rest)?;
            Some(Point { anchor, ..*point })
        });
        let found: Vec<Point> = found.collect();
        if !found.iter().any(|point| point.bone == 0) {
            return Some(skeleton);
        }
        skeleton.points = found;
        skeleton.assign(&self.nodes);
        self.skeleton = Some(skeleton);
        None
    }

    /// Pulls the material to the bones in it, `share` of the way through the step.
    pub(super) fn pull_to_bones(&mut self, share: f32) {
        let Some(skeleton) = self.skeleton.take() else {
            return;
        };
        for point in &skeleton.points {
            let [was, now] = [&skeleton.was, &skeleton.now].map(|s| s[point.bone].of(point.rest));
            let off = was.lerp(now, share) - self.place(&point.anchor);
            let gives = self.give(&point.anchor);
            if gives > 0.0 {
                self.shove(&point.anchor, off / gives);
            }
        }
        // The first half of the way that it may bend is free, and the closer it gets to the end the harder it gets.
        let free = self.reach() * 0.5;
        for (n, node) in self.nodes.iter_mut().enumerate() {
            let goal = skeleton.goal(n, node.rest, share) - self.origin;
            let off = node.at - goal;
            let far = off.length();
            if far > free && node.inv_mass > 0.0 {
                let beyond = far - free;
                let allowed = free + free * beyond / (free + beyond).max(1e-9);
                node.at = goal + off * (allowed / far);
            }
        }
        self.skeleton = Some(skeleton);
    }

    /// Takes the speed out of a wobble against the bones that is too fast.
    pub(super) fn quell_on_bones(&mut self, dt: f32) {
        let limit = WOBBLES * self.reach();
        let Some(skeleton) = &self.skeleton else {
            return;
        };
        for (n, node) in self.nodes.iter_mut().enumerate() {
            let moved = skeleton.goal(n, node.rest, 1.0) - skeleton.goal(n, node.rest, 0.0);
            let off = node.velocity - moved / dt;
            let speed = off.length();
            if speed > limit {
                node.velocity -= off * ((1.0 - limit / speed) * QUELLS);
            }
        }
    }

    /// Where something is that sits at `rest` in the shape at rest, and how it is turned, `share` of the way through
    /// the last step. `None` if there is no material any more.
    pub fn carried(&self, rest: Vec3, share: f32) -> Option<(Vec3, Quat)> {
        let anchor = self.anchor_at(rest)?;
        let element = &self.elements[anchor.element as usize];
        let places: [Vec3; 8] = array::from_fn(|k| {
            let node = &self.nodes[element.corners[k] as usize];
            node.was.lerp(node.at, share)
        });
        let at: Vec3 = places.iter().zip(anchor.weights).map(|(p, w)| *p * w).sum();
        Some((self.origin + at, element.turn))
    }

    /// The place in the shape at rest that is here, if it was neither moved nor bent since it was made.
    pub fn at_rest(&self, place: Vec3) -> Vec3 {
        let node = &self.nodes[0];
        node.rest + self.turn.inverse() * (place - self.origin - node.at)
    }

    /// The first place where there is material in the shape at rest, looking from `rest` along `way` for up to `reach` metres.
    pub fn surface_along(&self, rest: Vec3, way: Vec3, reach: f32) -> Option<Vec3> {
        let step = self.cell * 0.25;
        let count = (reach / step) as usize;
        let mut places = (0..count).map(|n| rest + way * (n as f32 * step));
        places.find(|p| self.anchor_at(*p).is_some())
    }

    /// A box around its surface as it is now. The one around its lattice is a little bigger.
    pub fn skin_bounds(&self) -> Bounds {
        let places = self.skin.anchors.iter().map(|anchor| self.place(anchor));
        let none = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        places.fold(none, |(lo, hi), p| (lo.min(p), hi.max(p)))
    }
}

impl World {
    /// The elastic thing with this id.
    pub fn elastic(&self, id: u32) -> Option<&Elastic> {
        self.elastics.iter().find(|e| e.id == id)
    }

    pub fn elastic_mut(&mut self, id: u32) -> Option<&mut Elastic> {
        self.elastics.iter_mut().find(|e| e.id == id)
    }
}
