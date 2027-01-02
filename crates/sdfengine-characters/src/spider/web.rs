//! Her on a web. Her feet hold on to single threads, which `gait.rs` finds like any other footing, and here each of those
//! gets its share of her weight. So the web sags and swings under her, and as her feet stay on the threads, she goes along.

use super::{gait::Footing, grip::Grip, motion::Motion};
use glam::Vec3;
use sdfengine_core::{
    physics::GRAVITY,
    strings::{Grasp, Load},
};

/// A foot that has just found a thread puts its weight on it in about this time, in seconds, or the web would jerk.
const LEANS_ON: f32 = 0.2;
/// Her body is above the web, so on an upright one the upper feet pull at it and the lower ones push. Her legs give, and only
/// this share of that gets through to the threads. With all of it she would rock the web until she falls off.
const TUGS: f32 = 0.5;
/// However hard something hits her, a foot doesn't pull at a thread any harder than this, as a share of her weight.
const MOST: f32 = 1.0;

/// What all of them together hang on the webs of a level.
#[derive(Default)]
pub(super) struct Hangs {
    pub loads: Vec<Load>,
    /// The ids of their bodies, each after that of the net that it is on.
    pub climbers: Vec<(u32, u32)>,
}

#[derive(Default)]
pub(super) struct Web {
    /// How much hangs on each leg by now, as a mass and a force.
    loads: [(f32, Vec3); 8],
}

impl Web {
    /// Hangs her on the threads that these feet hold on to. `ids` are those of all her bodies.
    pub fn hang(
        &mut self,
        feet: &[(usize, Footing)],
        grip: &Grip,
        motion: &Motion,
        ids: impl Iterator<Item = u32> + Clone,
        hangs: &mut Hangs,
        dt: f32,
    ) {
        let mass = motion.mass / feet.len().max(1) as f32;
        let most = MOST * motion.mass * GRAVITY.length();
        let mut loads = [(0.0, Vec3::ZERO); 8];
        let mut nets: Vec<u32> = Vec::new();
        let share = (dt / LEANS_ON).min(1.0);
        let on_thread = |(n, footing): &(usize, Footing)| -> Option<(usize, Grasp)> {
            Some((*n, footing.thread()?))
        };
        for (foot, (_, pull)) in feet.iter().zip(grip.pulls(feet, motion)) {
            let Some((n, grasp)) = on_thread(foot) else {
                continue;
            };
            // The weight of its share pulls at the thread anyway.
            let force = ((pull - mass * GRAVITY) * TUGS).clamp_length_max(most);
            let was = self.loads[n];
            loads[n] = (
                was.0 + (mass - was.0) * share,
                was.1 + (force - was.1) * share,
            );
            hangs.loads.push(Load {
                grasp,
                mass: loads[n].0,
                force: loads[n].1,
            });
            if !nets.contains(&grasp.net) {
                nets.push(grasp.net);
            }
        }
        self.loads = loads;
        for net in nets {
            hangs.climbers.extend(ids.clone().map(|id| (net, id)));
        }
    }
}
