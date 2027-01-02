//! Somebody who hangs in a web with nothing under their feet can't walk. What they can do is to throw their body about: fold
//! forward like a V, or arch back. Each of those gives them a small push. The web is springy, so in the right rhythm
//! the pushes add up, as on a swing. The glue wears off where it is pulled back and forth, the more so the faster they
//! swing, until they slip out of it. Sooner if the threads snap.

use crate::{
    boot,
    strides::{Footing, SHIN, THIGH},
};
use glam::{Quat, Vec3};
use sdfengine_core::maths;

/// How long it takes to get from hanging straight to all the way forward or back, in seconds.
const TAKES: f32 = 0.18;
/// A web that pulls at them only now and then still has hold of them for this long, in seconds.
const HOLDS_FOR: f32 = 0.25;
/// How quickly they stop swinging, as a share of their speed in each second: limp, and while they work at it.
const LIMP: f32 = 3.0;
const PUMPING: f32 = 0.4;
/// For so long after the last stroke it counts as working at it, in seconds.
const WORKS_FOR: f32 = 0.8;
/// How much of the glue wears off in each second of swinging at 1 m/s, as a share of all of it. Twice as fast is four times as
/// much. And how much of it holds again in a second, while they hang and after they got out.
const WEARS: f32 = 0.06;
const HOLDS_AGAIN: [f32; 2] = [0.05, 0.3];
/// Once all of it wore off, this much more has to come back before any of it holds them, so that they get away.
const FREE: f32 = 0.3;
/// A jolt of the web isn't enough to tear them loose. They have to strain against it for this long, in seconds.
const STRAINS_FOR: f32 = 0.1;
/// Somebody who jumps can steer for this long, as in the air, in seconds.
const JUMPS_FOR: f32 = 0.5;

/// How they hold themselves all the way forward and all the way back.
struct Shape {
    /// How far the chest leans forward, and the head on top of that, in radians.
    chest: f32,
    head: f32,
    /// How far the arms and the thighs reach forward from hanging straight down, and how far the knees bend.
    arms: f32,
    thighs: f32,
    knees: f32,
}

const FOLDED: Shape = Shape {
    chest: 0.75,
    head: 0.35,
    arms: 1.2,
    thighs: 0.95,
    knees: 0.3,
};
const ARCHED: Shape = Shape {
    chest: -0.35,
    head: -0.45,
    arms: -0.9,
    thighs: -0.3,
    knees: 0.95,
};

fn shape(bend: f32) -> &'static Shape {
    if bend > 0.0 { &FOLDED } else { &ARCHED }
}

/// What somebody does who hangs.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hanging {
    /// From 1 for folded forward to -1 for arched back.
    pub bend: f32,
    /// For how much longer the web has hold of them, and for how much longer they work at it, in seconds.
    held: f32,
    works: f32,
    /// How much of the glue has worn off. At 1 nothing holds them.
    worn: f32,
    /// For how long they have strained against it, in seconds.
    strains: f32,
    /// For how much longer they can steer after a jump, in seconds.
    steers: f32,
}

impl Hanging {
    /// Notes whether a web pulls at them while their feet are on nothing.
    pub fn feel(&mut self, is_pulled: bool, is_on_feet: bool, dt: f32) {
        self.held = match (is_on_feet, is_pulled) {
            (true, _) => 0.0,
            (_, true) => HOLDS_FOR,
            _ => self.held - dt,
        };
        self.works -= dt;
        self.steers -= dt;
        let again = HOLDS_AGAIN[usize::from(!self.is_held())];
        self.worn = (self.worn - again * dt).max(0.0);
    }

    /// Swinging this fast wears off the glue.
    pub fn swing(&mut self, speed: f32, dt: f32) {
        if self.is_held() && self.works > 0.0 && self.worn < 1.0 {
            self.worn += WEARS * speed * speed * dt;
            if self.worn >= 1.0 {
                self.worn = 1.0 + FREE;
            }
        }
    }

    /// Notes whether they strain against the web with their feet on something, hard enough to tear loose.
    pub fn strain(&mut self, is_enough: bool, dt: f32) {
        self.strains = if is_enough { self.strains + dt } else { 0.0 };
        if self.strains > STRAINS_FOR {
            self.worn = 1.0 + FREE;
        }
    }

    /// How well threads still stick to them, from 0 to 1.
    pub fn sticks(&self) -> f32 {
        (1.0 - self.worn).max(0.0)
    }

    /// They jump. Returns how high, as a share of what they usually can, if it is `share` while the glue has all of its hold
    /// on them. They can steer for as much shorter.
    pub fn jump(&mut self, share: f32) -> f32 {
        let share = if self.is_held() {
            share + (1.0 - share) * (1.0 - self.sticks())
        } else {
            1.0
        };
        self.steers = JUMPS_FOR * share;
        share
    }

    pub fn jumps(&self) -> bool {
        self.steers > 0.0
    }

    pub fn is_held(&self) -> bool {
        self.held > 0.0
    }

    /// What is left of their speed after this step.
    pub fn slows(&self, dt: f32) -> f32 {
        let rate = if self.works > 0.0 { PUMPING } else { LIMP };
        maths::exp(-rate * dt)
    }

    /// Bends them, as far as they want to go forward, or back below 0. Returns how much faster forward that makes them if a
    /// whole stroke, from straight to either end, is worth `push`. Only throwing themselves that way counts: nothing
    /// comes from staying there, and going back to straight takes nothing away.
    pub fn pump(&mut self, forward: f32, push: f32, dt: f32) -> f32 {
        let to = if self.is_held() {
            forward.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let was = self.bend;
        self.bend += (to - was).clamp(-dt / TAKES, dt / TAKES);
        // From one end to the other, the whole way counts.
        let stroke = self.bend - was;
        if to * stroke <= 0.0 {
            return 0.0;
        }
        self.works = WORKS_FOR;
        stroke * push
    }
}

/// How the chest leans and the head turns, on top of what they do anyway, for somebody who faces `ahead`.
pub fn leans(bend: f32, ahead: Vec3) -> [Quat; 2] {
    let shape = shape(bend);
    let across = Vec3::Y.cross(ahead);
    let chest = Quat::from_scaled_axis(across * shape.chest * bend.abs());
    let head = Quat::from_scaled_axis(across * (shape.chest + shape.head) * bend.abs());
    [chest, head]
}

/// Which way the arms point from the shoulders, for somebody who looks along -z, and how much of that counts.
pub fn arms(bend: f32) -> (Vec3, f32) {
    let angle = shape(bend).arms;
    (
        Vec3::new(0.0, -maths::cos(angle), -maths::sin(angle)),
        bend.abs(),
    )
}

/// Bends a leg of somebody who faces `ahead`.
pub(crate) fn leg(leg: Footing, bend: f32, ahead: Vec3) -> Footing {
    if bend == 0.0 {
        return leg;
    }
    let (shape, share) = (shape(bend), bend.abs());
    let points = |angle: f32| ahead * maths::sin(angle) - Vec3::Y * maths::cos(angle);
    let bone = |from: Vec3, to: Vec3, angle: f32| {
        let way = (to - from).normalize_or(Vec3::NEG_Y);
        way.lerp(points(angle), share).normalize_or(way)
    };
    let shin = shape.thighs - shape.knees;
    let knee = leg.hip + bone(leg.hip, leg.knee, shape.thighs) * THIGH;
    let ankle = knee + bone(leg.knee, leg.ankle, shin) * SHIN;
    // The toes point away from the shin.
    let toes =
        Quat::from_rotation_y(maths::atan2(ahead.x, ahead.z)) * Quat::from_rotation_x(0.5 - shin);
    Footing {
        knee,
        ankle,
        turn: leg.turn.slerp(toes, share),
        ..leg
    }
}

/// Where the sole of a leg is.
pub(crate) fn sole(leg: &Footing) -> Vec3 {
    leg.ankle - leg.turn * Vec3::Y * boot::ANKLE.y
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// How much faster forward they get in so many steps.
    fn push(hanging: &mut Hanging, forward: f32, steps: usize) -> f32 {
        let step = |_| {
            hanging.feel(true, false, DT);
            hanging.pump(forward, 1.0, DT)
        };
        (0..steps).map(step).sum()
    }

    #[test]
    fn only_throwing_themselves_forward_or_back_pushes_them() {
        let mut hanging = Hanging::default();
        assert!((push(&mut hanging, 1.0, 30) - 1.0).abs() < 1e-3);
        assert_eq!(push(&mut hanging, 1.0, 60), 0.0, "holding the key");
        assert_eq!(push(&mut hanging, 0.0, 60), 0.0, "letting go of it");
        assert!((push(&mut hanging, -1.0, 30) + 1.0).abs() < 1e-3);
        assert!((push(&mut hanging, 1.0, 30) - 2.0).abs() < 0.1);
        // With their feet on something they stand up straight.
        for _ in 0..30 {
            hanging.feel(true, true, DT);
            assert_eq!(hanging.pump(1.0, 1.0, DT), 0.0);
        }
        assert_eq!(hanging.bend, 0.0);
    }

    #[test]
    fn a_bent_leg_is_as_long_as_before() {
        let hip = Vec3::new(0.1, 1.0, 0.0);
        let straight = Footing {
            hip,
            knee: hip - Vec3::Y * THIGH,
            ankle: hip - Vec3::Y * (THIGH + SHIN),
            turn: Quat::IDENTITY,
            stands: false,
            landed: false,
        };
        for bend in [-1.0, -0.4, 0.3, 1.0] {
            let bent = leg(straight, bend, Vec3::Z);
            assert!((bent.knee.distance(hip) - THIGH).abs() < 1e-5);
            assert!((bent.ankle.distance(bent.knee) - SHIN).abs() < 1e-5);
            // Forward for a fold, and the shins back for an arch.
            assert!(bent.ankle.z * bend > 0.0, "{bend}: {}", bent.ankle);
        }
    }
}
