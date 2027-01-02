//! How well her feet hold on. Whatever hits her, lies on her or washes over her pulls at them, and so does her own weight.
//! Each foot bears a share of that, and lets go if it is too much. The rest have more to bear then, so one after
//! another may follow. With too few of them left she comes loose, see `loose.rs`.
//!
//! On a floor they are only torn off by what lifts them. What pushes her along it has them slide, and they brake that.
//! She comes loose if she slides too fast, like the one who walks does, see `footing.rs`.

use super::{
    gait::Footing,
    motion::{Motion, inertia_at},
};
use glam::{Mat3, Vec3};
use sdfengine_core::{
    collections::HashMap,
    maths,
    physics::{Body, GRAVITY},
};

/// Her legs give, so a foot feels a hit spread out over about this long, in seconds.
const GIVES: f32 = 0.1;
/// After one foot let go, the others hold on for at least this long, in seconds.
const ONE_BY_ONE: f32 = 0.03;
/// A foot that is pressed on something slides only if it is pushed aside harder than this share of that.
const FRICTION: f32 = 0.8;
/// Her own weight never tears a foot off, however few of them hold her. Something else has to add at least this much to
/// it, as a share of what the foot holds.
const SHOVES: f32 = 0.3;

/// What faces up by at least this much is a floor, as the cosine of an angle.
pub(super) const FLOOR: f32 = 0.7;
/// Slower than this she has stopped sliding, in metres a second.
const STILL: f32 = 0.01;

/// What her muscles had a body do in the last step.
struct Meant {
    at: Vec3,
    velocity: Vec3,
    spin: Vec3,
    mass: f32,
}

#[derive(Default)]
pub(super) struct Grip {
    meant: HashMap<u32, Meant>,
    /// What pulls at her besides her weight, as a force and as a moment about her centre of mass.
    force: Vec3,
    moment: Vec3,
    /// What pushed and turned her in the last step alone. Her bodies still move like that, as her muscles have done
    /// nothing about it yet.
    last: (Vec3, Vec3),
    /// How long ago the last foot let go, in seconds.
    since: f32,
    /// How fast she slides along the floor.
    pub slides: Vec3,
}

impl Grip {
    #[cfg(test)]
    pub fn pulled_by(force: Vec3) -> Self {
        Self {
            force,
            since: 1.0,
            ..Self::default()
        }
    }

    /// Notes what her bodies would do next if nothing touched her.
    pub fn expect<'a>(&mut self, bodies: impl Iterator<Item = &'a Body>, dt: f32) {
        self.meant.clear();
        for body in bodies {
            let velocity = body.velocity + GRAVITY * dt;
            let meant = Meant {
                at: body.position + velocity * dt,
                velocity,
                spin: body.spin,
                mass: body.piece.mass,
            };
            self.meant.insert(body.id, meant);
        }
    }

    /// Feels what has pushed her since then. Her parts push and pull at each other too, but that adds up to nothing.
    pub fn feel<'a>(&mut self, bodies: impl Iterator<Item = &'a Body>, motion: &Motion, dt: f32) {
        let (mut push, mut turn) = (Vec3::ZERO, Vec3::ZERO);
        for body in bodies {
            let Some(meant) = self.meant.get(&body.id) else {
                continue;
            };
            // A part that lost a piece has its centre elsewhere, which moves differently by itself.
            let moved = if meant.mass == body.piece.mass {
                Vec3::ZERO
            } else {
                body.position - meant.at
            };
            let push_here =
                (body.velocity - meant.velocity - meant.spin.cross(moved)) * body.piece.mass;
            let axes = Mat3::from_quat(body.rotation);
            let inertia = axes * body.piece.inv_inertia.inverse() * axes.transpose();
            push += push_here;
            turn += (body.position - motion.centre).cross(push_here)
                + inertia * (body.spin - meant.spin);
        }
        self.last = (push, turn);
        let share = (dt / GIVES).min(1.0);
        self.force += (push / dt - self.force) * share;
        self.moment += (turn / dt - self.moment) * share;
        self.since += dt;
    }

    /// Which of these feet has to let go now, if one foot can hold `holds` times her weight.
    pub fn gives_way(
        &mut self,
        feet: &[(usize, Footing)],
        motion: &Motion,
        holds: f32,
    ) -> Option<usize> {
        let on_floor = floor(feet).is_some();
        let of = |(n, load): (usize, Load)| ((n, load.sticks), load.tears(on_floor));
        let loads = loads(feet, motion, self.force, self.moment)
            .into_iter()
            .map(of);
        let usual = loads_of_weight(feet, motion).into_iter().map(of);
        if self.since < ONE_BY_ONE {
            return None;
        }
        let torn = (loads.zip(usual))
            .filter(|(load, usual)| {
                let holds = holds * load.0.1;
                load.1 > holds && load.1 - usual.1 > SHOVES * holds
            })
            .max_by(|(a, _), (b, _)| a.1.total_cmp(&b.1))?;
        self.since = 0.0;
        Some(torn.0.0.0)
    }

    /// Slides on by one step, if she stands on a floor: what pushes her along it makes her faster, and her feet brake her.
    /// Each holds `holds` times her weight, and what friction adds to that. Returns how fast she slides.
    pub fn slide(
        &mut self,
        feet: &[(usize, Footing)],
        motion: &Motion,
        holds: f32,
        dt: f32,
    ) -> Vec3 {
        let Some(up) = floor(feet) else {
            self.slides = Vec3::ZERO;
            return Vec3::ZERO;
        };
        let brakes: f32 = (loads(feet, motion, self.force, self.moment).iter())
            .map(|(_, load)| ((holds + FRICTION * load.press) * load.sticks - load.off).max(0.0))
            .sum();
        let faster = self.slides + self.last.0 / motion.mass;
        let faster = faster.reject_from_normalized(up);
        let left = faster.length() - brakes * GRAVITY.length() * dt;
        self.slides = if left > STILL {
            faster.normalize() * left
        } else {
            Vec3::ZERO
        };
        self.slides
    }

    /// How hard each of these feet pulls at what it is on.
    pub fn pulls(&self, feet: &[(usize, Footing)], motion: &Motion) -> Vec<(usize, Vec3)> {
        pulls(feet, motion, self.force, self.moment)
    }

    /// How hard something pushes her up, as a force.
    pub fn holds_up(&self) -> f32 {
        self.force.y
    }

    /// What hit her and wasn't passed on to what she held on to yet, as a push and its moment. It is what throws her
    /// once she comes loose. Forgets about it.
    pub fn take(&mut self) -> (Vec3, Vec3) {
        let (push, turn) = self.last;
        // What had her slide is in her speed already.
        let share = if self.slides == Vec3::ZERO { 1.0 } else { 0.0 };
        let taken = (
            (self.force * GIVES - push) * share,
            self.moment * GIVES - turn,
        );
        (self.force, self.moment, self.slides) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        taken
    }
}

/// Which way is up for feet that stand on a floor. Those that hold on to a thread can't slide.
fn floor(feet: &[(usize, Footing)]) -> Option<Vec3> {
    if feet.iter().any(|(_, foot)| foot.thread().is_some()) {
        return None;
    }
    let up = feet.iter().map(|(_, foot)| foot.normal).sum::<Vec3>();
    up.try_normalize().filter(|up| up.y > FLOOR)
}

/// What a foot has to bear, as shares of her weight: what pushes it aside, what pulls it off what it is on, and what
/// presses it on that.
#[derive(Clone, Copy)]
struct Load {
    aside: f32,
    off: f32,
    press: f32,
    /// How well it holds on to that, see [`Footing::sticks`].
    sticks: f32,
}

impl Load {
    /// How much of it tears the foot off. On a floor it slides before anything to the side does that.
    fn tears(self, on_floor: bool) -> f32 {
        let aside = (self.aside - FRICTION * self.sticks * self.press).max(0.0);
        if on_floor {
            self.off
        } else {
            maths::hypot(aside, self.off)
        }
    }
}

/// What each foot has to bear of her weight and of this, as a force.
fn pulls(
    feet: &[(usize, Footing)],
    motion: &Motion,
    force: Vec3,
    moment: Vec3,
) -> Vec<(usize, Vec3)> {
    if feet.is_empty() {
        return Vec::new();
    }
    let weight = motion.mass * GRAVITY;
    let force = force + weight;
    let share = 1.0 / feet.len() as f32;
    let middle = feet.iter().map(|(_, foot)| foot.at * share).sum::<Vec3>();
    let moment = moment + (motion.centre - middle).cross(force);
    // As if her feet were joined by something stiff. With all of them in a line, hardly anything keeps her from
    // turning about that.
    let spread = (feet.iter())
        .map(|(_, foot)| inertia_at(foot.at - middle))
        .fold(Mat3::from_diagonal(Vec3::splat(0.1)), |sum, foot| {
            sum + foot
        });
    let twist = spread.inverse() * moment;
    (feet.iter())
        .map(|&(n, foot)| (n, force * share + twist.cross(foot.at - middle)))
        .collect()
}

/// The same as shares of her weight, for how hard that tears at the foot.
fn loads(
    feet: &[(usize, Footing)],
    motion: &Motion,
    force: Vec3,
    moment: Vec3,
) -> Vec<(usize, Load)> {
    let weight = (motion.mass * GRAVITY).length();
    (pulls(feet, motion, force, moment).into_iter().zip(feet))
        .map(|((n, pull), (_, foot))| {
            let off = pull.dot(foot.normal) / weight;
            let load = Load {
                aside: pull.reject_from_normalized(foot.normal).length() / weight,
                off: off.max(0.0),
                press: (-off).max(0.0),
                sticks: foot.sticks,
            };
            (n, load)
        })
        .collect()
}

/// The same for nothing but her weight.
fn loads_of_weight(feet: &[(usize, Footing)], motion: &Motion) -> Vec<(usize, Load)> {
    loads(feet, motion, Vec3::ZERO, Vec3::ZERO)
}
