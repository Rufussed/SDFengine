//! Finds the surfaces that were cut open in ragdolls, and lets them bleed.
//!
//! A wound is a connected patch of such a surface. A blade takes a few steps to go through a limb, and changes the
//! patch in each of them, so a patch takes over what an earlier one close by has bled already. When a limb comes
//! apart, there is a wound on both sides, and each has its own share.

use super::{BloodRule, DROP, Drop, Random};
use glam::{IVec3, Vec3};
use sdfengine_core::{
    collections::{HashMap, HashSet},
    physics::{Body, World},
};

/// Smaller surfaces bleed less, in proportion. In square metres. The thinnest limb has 0.0095 across.
const WHOLE: f32 = 0.004;
/// A patch is the same wound as before if its middle moved less than this while it bled, in metres, or less than
/// that after it stopped.
const SAME: f32 = 0.15;
const SAME_DRY: f32 = 0.03;
/// How far from the surface drops start, in metres, and how fast, in metres a second.
const START: f32 = 0.006;
const SPEED: f32 = 0.35;
const SPEED_VARIES: f32 = 0.3;

#[derive(Clone)]
pub(super) struct Wound {
    body: u32,
    /// Points on it and the way out, as the body sees them.
    spots: Vec<(Vec3, Vec3)>,
    /// Its middle in the limb as it was at first.
    middle: Vec3,
    /// How much of what a whole wound gives off comes out of it, from 0 to 1.
    size: f32,
    /// The share of that which came out already.
    done: f32,
    /// Blood that is due but less than a drop, in cubic metres.
    due: f32,
}

#[derive(Default)]
pub(super) struct Wounds {
    pub(super) all: Vec<Wound>,
    /// The version of every cut limb when its wounds were looked for.
    known: HashMap<u32, u32>,
}

impl Wounds {
    /// Looks for wounds on every limb that was cut since the last time.
    pub fn look_at(&mut self, world: &mut World) {
        for (old, new) in std::mem::take(&mut world.severed) {
            let passed_on = self.all.iter().filter(|wound| wound.body == old);
            let passed_on = passed_on.cloned().map(|wound| Wound { body: new, ..wound });
            let passed_on: Vec<Wound> = passed_on.collect();
            self.all.extend(passed_on);
        }
        // What fades shrinks, and has bled enough.
        let cut = |b: &&Body| b.version > 0 && b.is_limb() && !b.is_fading();
        let mut living = HashSet::default();
        for body in world.bodies.iter().filter(cut) {
            living.insert(body.id);
            if self.known.insert(body.id, body.version) != Some(body.version) {
                self.look_for(body);
            }
        }
        self.known.retain(|id, _| living.contains(id));
        self.all.retain(|wound| living.contains(&wound.body));
    }

    fn look_for(&mut self, body: &Body) {
        let (old, others) = std::mem::take(&mut self.all)
            .into_iter()
            .partition::<Vec<_>, _>(|wound| wound.body == body.id);
        self.all = others;
        let cell = body.piece.cell;
        for spots in patches(body.piece.fresh_points().collect(), cell) {
            let count = spots.len() as f32;
            let middle = spots.iter().map(|(p, _)| *p).sum::<Vec3>() / count;
            let middle = body.piece.to_pattern(middle);
            let same = old.iter().filter_map(|wound| {
                let moved = wound.middle.distance(middle);
                let most = if wound.done < 1.0 { SAME } else { SAME_DRY };
                (moved < most).then_some((moved, wound))
            });
            let same = same.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, w)| w);
            self.all.push(Wound {
                body: body.id,
                spots,
                middle,
                size: (count * cell * cell / WHOLE).min(1.0),
                done: same.map_or(0.0, |wound| wound.done),
                due: same.map_or(0.0, |wound| wound.due),
            });
        }
    }

    /// Adds the drops that come out during a step.
    pub fn bleed(
        &mut self,
        world: &World,
        rule: &BloodRule,
        dt: f32,
        random: &mut Random,
        drops: &mut Vec<Drop>,
    ) {
        for wound in self.all.iter_mut().filter(|wound| wound.done < 1.0) {
            let Some(body) = world.bodies.iter().find(|b| b.id == wound.body) else {
                continue;
            };
            let share = (dt / rule.seconds.max(dt)).min(1.0 - wound.done);
            wound.done += share;
            // Or rounding would leave a rest.
            if wound.done > 1.0 - 1e-5 {
                wound.done = 1.0;
            }
            wound.due += share * rule.litres * 1e-3 * wound.size;
            while wound.due >= DROP {
                wound.due -= DROP;
                let spot = (random.next() * wound.spots.len() as f32) as usize;
                let (point, out) = wound.spots[spot.min(wound.spots.len() - 1)];
                let out = body.rotation * out;
                let at = body.to_world(point) + out * START;
                let speed = SPEED * random.next();
                let velocity = out * speed + random.in_box() * SPEED_VARIES * speed;
                drops.push(Drop {
                    doll: world.members.get(&wound.body).map(|part| part.whole),
                    at,
                    velocity: velocity + body.velocity_at(at),
                    volume: DROP,
                    footing: None,
                    depth: 0.0,
                    waited: 0.0,
                    asleep: false,
                });
            }
        }
    }
}

/// Sorts points on a surface into groups of those that hang together.
fn patches(points: Vec<(Vec3, Vec3)>, cell: f32) -> Vec<Vec<(Vec3, Vec3)>> {
    // Neighbours are about a cell apart, so they are always in boxes that touch.
    let key = |p: Vec3| (p / (1.5 * cell)).floor().as_ivec3();
    let mut left: HashMap<IVec3, Vec<(Vec3, Vec3)>> = HashMap::default();
    let order: Vec<IVec3> = points.iter().map(|(p, _)| key(*p)).collect();
    for point in points {
        left.entry(key(point.0)).or_default().push(point);
    }
    let mut patches = Vec::new();
    for start in order {
        let mut patch = Vec::new();
        let mut open = vec![start];
        while let Some(key) = open.pop() {
            if let Some(found) = left.swap_remove(&key) {
                patch.extend(found);
                open.extend(super::around(key));
            }
        }
        if !patch.is_empty() {
            patches.push(patch);
        }
    }
    patches
}
