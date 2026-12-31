//! How she holds her neck and head. The head stays upright wherever her body is: sideways on a wall, the neck sticks
//! out and then bends up, and under a ceiling it makes a U. The head slides from side to side like that of an
//! Indian dancer, and turns to keep an eye on everything around her.

use super::{Place, rig::Rig};
use glam::{Quat, Vec3};
use std::f32::consts::{PI, TAU};

/// How the head slides from side to side: how far the neck leans for that in radians, and how long it takes to
/// come back, in seconds.
const SWAY: f32 = 0.42;
const SWAYS_IN: f32 = 3.6;
/// How far she turns her head to either side to look around, in radians, and how long all of that takes.
const LOOKS: f32 = 1.25;
const LOOKS_IN: f32 = 11.0;
/// She waits at both ends. More makes that longer.
const DWELLS: f32 = 1.5;
/// The fastest that her head turns, in radians a second, and how eagerly it goes where she looks.
const FASTEST: f32 = 2.2;
const EAGER: f32 = 3.0;
/// She never turns her neck further than this, in radians, or it would wind up.
const FURTHEST: f32 = 1.15 * PI;
/// Upside down, the neck bends forward and not over her back. From this angle on, in radians, and by how much.
const FORWARD_FROM: [f32; 2] = [1.6, 2.9];
const FORWARD: f32 = 1.6;

#[derive(Clone, Debug)]
pub(super) struct Neck {
    /// How far the head is turned from where the neck alone would have it face, in radians.
    twist: f32,
    /// Where that was in the last step, as an angle about y from +z.
    faced: Option<f32>,
    time: f32,
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn yaw_of(way: Vec3) -> f32 {
    way.x.atan2(way.z)
}

/// To between -PI and PI.
fn wrapped(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

fn between(from: Vec3, to: Vec3, share: f32) -> Vec3 {
    let turn = Quat::from_rotation_arc(from, to);
    Quat::IDENTITY.slerp(turn, share.clamp(0.0, 1.0)) * from
}

impl Neck {
    pub fn new(seed: f32) -> Self {
        Self {
            twist: 0.0,
            faced: None,
            time: seed,
        }
    }

    /// Goes on by one step. Puts the segments of the neck and the head into `places`, for a body that is `at`.
    pub fn hold(&mut self, rig: &Rig, at: Place, places: &mut [Place], dt: f32) {
        self.time += dt;
        let Some(head) = rig.head else {
            return;
        };
        let turn = at.rotation;
        let (up, front) = (turn * Vec3::Y, turn * Vec3::Z);
        let over = up.angle_between(Vec3::Y);
        let share = (over - FORWARD_FROM[0]) / (FORWARD_FROM[1] - FORWARD_FROM[0]);
        let forward = front * (FORWARD * smooth(share));
        // The neck goes through this on its way from the body to upright.
        let through = |from: Vec3, to: Vec3| (from + to + forward).normalize_or(front);
        let middle = through(up, Vec3::Y);
        let upright =
            Quat::from_rotation_arc(middle, Vec3::Y) * Quat::from_rotation_arc(up, middle) * turn;

        // Where the head faces if the neck only bends.
        let faces = yaw_of(upright * Vec3::Z);
        // On the ground she looks around ahead of her, and on a wall, away from it.
        let ahead = (front + up).with_y(0.0);
        let ahead = if ahead.length() > 0.2 {
            yaw_of(ahead)
        } else {
            faces
        };
        let looks = (DWELLS * (self.time * TAU / LOOKS_IN).sin()).clamp(-1.0, 1.0);
        let looks = LOOKS * (looks * PI / 2.0).sin();
        // Her head stays as it is while her body turns below it.
        if let Some(faced) = self.faced {
            self.twist -= wrapped(faces - faced);
        }
        self.faced = Some(faces);
        let goal = wrapped(ahead + looks - faces);
        // The shorter way, unless that would wind up her neck.
        let goal = [goal - TAU, goal, goal + TAU]
            .into_iter()
            .filter(|goal| goal.abs() <= FURTHEST)
            .min_by(|a, b| (a - self.twist).abs().total_cmp(&(b - self.twist).abs()))
            .unwrap_or(goal);
        let speed = ((goal - self.twist) * EAGER).clamp(-FASTEST, FASTEST);
        self.twist += speed * dt;

        let level = Quat::from_rotation_y(faces);
        let look = Quat::from_rotation_y(faces + self.twist);
        let sways = SWAY * (self.time * TAU / SWAYS_IN).sin();
        let joint = |n: usize| rig.rest[rig.neck.get(n).copied().unwrap_or(head)].translation;
        let count = rig.neck.len();
        let mut frame = turn;
        let mut end = at * joint(0);
        for (n, &segment) in rig.neck.iter().enumerate() {
            let rest = joint(n + 1) - joint(n);
            let long = rest.length();
            let rest = rest.normalize_or(Vec3::Y);
            let along = (n as f32 + 0.5) / count as f32;
            let (from, to) = (turn * rest, level * rest);
            let middle = through(from, to);
            let bent = 2.0 * smooth(0.35 * smooth(along) + 0.65 * along);
            let way = if bent < 1.0 {
                between(from, middle, bent)
            } else {
                between(middle, to, bent - 1.0)
            };
            // Both ends of the neck stay as they are, so the head only slides.
            let aside = Quat::from_axis_angle(look * Vec3::Z, sways * (along * PI).sin());
            let way = aside * way;
            frame = Quat::from_rotation_arc(frame * rest, way) * frame;
            let share = self.twist / (count + 1) as f32;
            frame = (Quat::from_axis_angle(way, share) * frame).normalize();
            places[segment] = Place::from_parts(end, frame * rig.rest[segment].rotation);
            end += way * long;
        }
        places[head] = Place::from_parts(end, look * rig.rest[head].rotation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> Rig {
        let mut rest = vec![Place::IDENTITY];
        for n in 0..=10 {
            let at = Vec3::new(0.0, 0.18 + 0.11 * n as f32, 0.35);
            rest.push(Place::from_translation(at));
        }
        Rig {
            holders: (0..rest.len()).map(|n: usize| n.checked_sub(1)).collect(),
            rest,
            legs: Vec::new(),
            neck: (1..=10).collect(),
            head: Some(11),
            waist: None,
            abdomen: None,
            height: 1.36,
        }
    }

    #[test]
    fn her_head_stays_upright_wherever_she_is() {
        let rig = rig();
        let mut neck = Neck::new(0.0);
        let mut places = rig.rest.clone();
        // From the floor up a wall and onto the ceiling, and back down sideways.
        for step in 0..2400 {
            let share = step as f32 / 1200.0;
            let turn = if share < 1.0 {
                Quat::from_rotation_x(-PI * share)
            } else {
                Quat::from_rotation_x(-PI) * Quat::from_rotation_z(PI * (share - 1.0))
            };
            let was = places.clone();
            places[0] = Place::from_rotation(turn);
            neck.hold(&rig, Place::from_rotation(turn), &mut places, 1.0 / 60.0);
            assert!((places[11].rotation * Vec3::Y).y > 0.999);
            for n in 1..=11 {
                let bend = places[n].rotation.angle_between(places[n - 1].rotation);
                assert!(bend < 0.95, "{bend} at {n} in step {step}");
                let moved = places[n].translation.distance(was[n].translation);
                assert!(
                    step == 0 || moved < 0.06,
                    "{n} moved {moved} in step {step}"
                );
            }
            if step == 1199 {
                // A U in front of her: down, forward, and up again.
                let lowest = places[1..=11].iter().map(|p| p.translation.y);
                let lowest = lowest.fold(0.0, f32::min);
                let (first, last) = (places[1].translation, places[11].translation);
                assert!(
                    lowest < first.y - 0.2 && lowest < last.y - 0.2,
                    "{places:?}"
                );
            }
        }
    }
}
