//! Pressure between connected waters.
//!
//! Where two bodies of water are connected below the surface, the higher one pushes the other up
//! until both stand equally high, like the two arms of a U-shaped pipe. Working out the pressure in
//! every cell would be slow, and it isn't needed: only the surfaces move. So this follows the water
//! from wherever it is moving to all the cells it is connected to, finds the surfaces on top, and
//! takes water off the high ones to put it on the low ones.

use super::{GRAVITY, RATE, Surroundings, Water, share_of};
use crate::collections::{HashMap, HashSet};

/// Moves of the water between one look at the pressure and the next.
pub const EVERY: u32 = 4;
/// Cells to follow the water through at a time, at most.
const MAX_CELLS: usize = 40_000;
/// Only cells at least this full pass on pressure.
const FULL: f32 = 0.9;
/// A surface that rises or drops by more than this from one cell to the next counts as two, in
/// metres. That happens in a hole through a wall, with higher water on one side.
const SLOPE: f32 = 0.35;
/// A smaller surface than this is only water on its way through a hole, in square metres.
const LEAST_POOL: f32 = 16.0;
/// Surfaces whose heights differ by less than this are level, in metres.
const LEVEL: f32 = 0.03;
/// A surface sinks or rises by this much at a time at most, in metres.
const MAX_RISE: f32 = 0.5;

/// Remembers which cells a search has been to. Starting a new one doesn't need any clearing up.
pub struct Visited {
    marks: Vec<u8>,
    current: u8,
}

impl Visited {
    pub fn new(cells: usize) -> Self {
        Self {
            marks: vec![0; cells],
            current: 0,
        }
    }

    fn start(&mut self) {
        if self.current == u8::MAX {
            self.marks.fill(0);
            self.current = 0;
        }
        self.current += 1;
    }

    /// Whether this is the first time the search gets to a cell.
    fn enter(&mut self, i: usize) -> bool {
        let first = self.marks[i] != self.current;
        self.marks[i] = self.current;
        first
    }
}

/// A stretch of open surface that hangs together. Each stands at one height, near enough.
struct Pool {
    cells: Vec<usize>,
    /// Average height, in cells from the bottom of the grid.
    height: f32,
    /// In square metres.
    area: f32,
}

impl Water {
    /// Moves water between the surfaces of all water that is connected to these cells.
    pub(super) fn equalise(&mut self, moving: &[u32], around: &Surroundings) {
        self.visited.start();
        let mut budget = MAX_CELLS;
        for &i in moving {
            let i = i as usize;
            if budget > 0 && self.presses(i, around) && self.visited.enter(i) {
                let cells = self.connected(i, budget, around);
                budget -= cells.len().min(budget);
                let pools = self.pools(&cells, around);
                if pools.len() > 1 {
                    self.level_out(&pools, around);
                }
            }
        }
    }

    /// How full a cell is, from 0 to 1.
    fn fullness(&mut self, i: usize, around: &Surroundings) -> f32 {
        let capacity = self.capacity(i, around);
        if capacity > 0.0 {
            (self.amount[i] / capacity).min(1.0)
        } else {
            0.0
        }
    }

    /// Whether a cell passes on pressure: it is full, and the water in it isn't falling.
    fn presses(&mut self, i: usize, around: &Surroundings) -> bool {
        if self.amount[i] <= 0.0 || self.fullness(i, around) < FULL {
            return false;
        }
        i.checked_sub(self.layer()).is_some_and(|below| {
            !self.is_joined(i, below, around) || self.fullness(below, around) >= FULL
        })
    }

    /// All the cells that pressure gets to from this one.
    fn connected(&mut self, start: usize, limit: usize, around: &Surroundings) -> Vec<usize> {
        let mut cells = vec![start];
        let mut next = 0;
        while next < cells.len() && cells.len() < limit {
            let i = cells[next];
            next += 1;
            for near in self.ways_out(i, around) {
                if self.visited.marks[near] != self.visited.current && self.presses(near, around) {
                    self.visited.enter(near);
                    cells.push(near);
                }
            }
        }
        cells
    }

    /// The surfaces on top of these cells. Water right under a ceiling has none.
    fn pools(&mut self, cells: &[usize], around: &Surroundings) -> Vec<Pool> {
        let layer = self.layer();
        // The height of the surface in each cell that has some, or `None` once it is in a pool.
        let mut heights: HashMap<usize, Option<f32>> = HashMap::default();
        for &i in cells {
            let Some(above) = self.way_up(i, around) else {
                continue;
            };
            if self.presses(above, around) {
                continue;
            }
            let top = if self.amount[above] > 0.0 { above } else { i };
            let height = (top / layer) as f32 + self.fullness(top, around);
            heights.insert(top, Some(height));
        }

        // In order, because a `HashMap` has none, and the water should always do the same.
        let mut tops: Vec<usize> = heights.keys().copied().collect();
        tops.sort_unstable();
        let mut pools = Vec::new();
        for top in tops {
            let Some(height) = heights.get_mut(&top).and_then(Option::take) else {
                continue;
            };
            let mut pool = Pool {
                cells: vec![top],
                height: 0.0,
                area: 0.0,
            };
            let mut found = vec![height];
            let mut next = 0;
            while next < pool.cells.len() {
                let i = pool.cells[next];
                let area = self.capacity(i, around);
                pool.height += found[next] * area;
                pool.area += area;
                next += 1;
                for side in self.sides(i).into_iter().flatten() {
                    // The surface can be a cell higher or lower there.
                    let is_level = self.is_joined(i, side, around);
                    let is_higher = match (self.above(i), self.above(side)) {
                        (Some(a), Some(b)) => is_level || self.is_joined(a, b, around),
                        _ => false,
                    };
                    let below = side.checked_sub(layer).filter(|_| is_level);
                    let above = self.above(side).filter(|_| is_higher);
                    for near in [Some(side).filter(|_| is_level), below, above] {
                        let Some(near) = near else { continue };
                        let close = |h: &mut f32| (*h - found[next - 1]).abs() < SLOPE;
                        let height = heights.get_mut(&near);
                        if let Some(height) = height.and_then(|h| h.take_if(close)) {
                            pool.cells.push(near);
                            found.push(height);
                        }
                    }
                }
            }
            if pool.area > LEAST_POOL {
                pool.height /= pool.area;
                pools.push(pool);
            }
        }
        pools
    }

    /// Takes water off the pools that stand higher than they would all together, and puts it on the
    /// others.
    fn level_out(&mut self, pools: &[Pool], around: &Surroundings) {
        let area: f32 = pools.iter().map(|pool| pool.area).sum();
        let level = pools.iter().map(|p| p.height * p.area).sum::<f32>() / area;
        let (high, low): (Vec<&Pool>, Vec<&Pool>) = pools.iter().partition(|p| p.height > level);
        let mean = |pools: &[&Pool]| {
            let area: f32 = pools.iter().map(|p| p.area).sum();
            pools.iter().map(|p| p.height * p.area).sum::<f32>() / area.max(1e-3)
        };
        let drop = mean(&high) - mean(&low);
        if drop < LEVEL {
            return;
        }

        // As much as gets through the narrowest part on the way, by Torricelli's law.
        let speed = (2.0 * GRAVITY * drop).sqrt();
        let through = self.narrowest(&high, &low, around) * speed * EVERY as f32 / RATE;
        let change = |pool: &&Pool| (pool.height - level).abs().min(MAX_RISE) * pool.area;
        let (surplus, room): (f32, f32) =
            (high.iter().map(change).sum(), low.iter().map(change).sum());
        let wanted = through.min(surplus).min(room);

        let mut taken = 0.0;
        for pool in &high {
            taken += self.take_off(pool, wanted * change(pool) / surplus);
        }
        let mut left = 0.0;
        for pool in &low {
            left += self.put_on(pool, taken * change(pool) / room, around);
        }
        // What found no room stays where it was.
        if left > 0.0 {
            self.put(high[0].cells[0], left);
        }
    }

    /// The area of the narrowest part of the way from the high pools to the low ones, in square
    /// metres. A search spreads out from the high ones, and this is how wide its front gets at least
    /// before it arrives.
    fn narrowest(&mut self, high: &[&Pool], low: &[&Pool], around: &Surroundings) -> f32 {
        let cells = |pools: &[&Pool]| -> Vec<usize> {
            pools.iter().flat_map(|p| p.cells.iter().copied()).collect()
        };
        let mut front = cells(high);
        let goals: HashSet<usize> = cells(low).into_iter().collect();
        let mut seen: HashSet<usize> = front.iter().copied().collect();
        let mut narrowest = f32::MAX;
        while !front.is_empty() {
            let mut next = Vec::new();
            let mut area = 0.0;
            for &i in &front {
                if goals.contains(&i) {
                    return narrowest;
                }
                area += self.capacity(i, around);
                for near in self.ways_out(i, around) {
                    let goes_on = goals.contains(&near) || self.presses(near, around);
                    if goes_on && seen.insert(near) {
                        next.push(near);
                    }
                }
            }
            narrowest = narrowest.min(area);
            front = next;
        }
        // It never arrived, so something must be in the way by now.
        0.0
    }

    /// Lowers a pool evenly. Returns how much water that gave.
    fn take_off(&mut self, pool: &Pool, volume: f32) -> f32 {
        let layer = self.layer();
        let mut taken = 0.0;
        for &top in &pool.cells {
            let mut wanted = volume * share_of(self.open[top]) / pool.area;
            // The top cell might hold less than that. The rest comes out of the one below.
            for i in [Some(top), top.checked_sub(layer)].into_iter().flatten() {
                let some = wanted.min(self.amount[i]);
                if some > 0.0 {
                    self.amount[i] -= some;
                    self.touch(i);
                    self.wake(i);
                    self.wake_around(i);
                    wanted -= some;
                    taken += some;
                }
            }
        }
        taken
    }

    /// Raises a pool evenly. Returns how much water found no room.
    fn put_on(&mut self, pool: &Pool, volume: f32, around: &Surroundings) -> f32 {
        let mut left = 0.0;
        for &top in &pool.cells {
            let mut amount = volume * self.capacity(top, around) / pool.area;
            for i in [Some(top), self.way_up(top, around)].into_iter().flatten() {
                let room = (self.capacity(i, around) - self.amount[i]).max(0.0);
                let some = amount.min(room);
                if some > 0.0 {
                    self.put(i, some);
                    amount -= some;
                }
            }
            left += amount;
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{flow, wet_in};
    use super::*;
    use crate::structure::tests::{from_glb, shoot};
    use glam::Vec3;

    /// How deep the water stands on average in the two left of the three chambers.
    fn depths(water: &mut Water) -> [f32; 2] {
        [(-22.0, -6.0), (-4.0, 8.0)].map(|(left, right)| {
            let (lo, hi) = (Vec3::new(left, 0.0, -8.0), Vec3::new(right, 18.0, 8.0));
            wet_in(water, lo, hi) / ((right - left) * 16.0)
        })
    }

    #[test]
    fn connected_chambers_level_out_and_then_rest() {
        let (mut world, level) = from_glb(include_bytes!("../../tests/data/water-chambers.glb"));
        let mut water = Water::new(&level.water, &world).unwrap();
        let volume = water.volume();
        assert_eq!(depths(&mut water), [17.0, 0.0]);

        // Through the foot of the first divider, down into the ground of the second chamber.
        let down = Vec3::new(1.0, -1.0, 0.0).normalize();
        shoot(&mut world, Vec3::new(-15.0, 14.0, 0.0), down);
        for second in (0..40).step_by(4) {
            let (average, longest) = flow(&mut world, &mut water, 4.0);
            let hole: Vec<f32> = (0..10)
                .map(|y| {
                    water.amount[{
                        let c = (Vec3::new(-4.5, y as f32 + 0.5, 0.5) - water.origin).as_uvec3();
                        water.index(c)
                    }]
                })
                .collect();
            println!("{hole:.2?} {}", water.drops.len());
            println!(
                "{second:2} s: {:?} m deep, {:.0} m3, {:5} awake, {average:.1} ms, longest {longest:.1} ms",
                depths(&mut water),
                water.volume(),
                water.awake.len(),
            );
        }
        // The top of the hole is at 9 m, or lower. Without pressure, the water would stop there.
        let [left, right] = depths(&mut water);
        assert!((left - right).abs() < 0.2 && right > 9.2, "{left} {right}");
        assert!((water.volume() / volume - 1.0).abs() < 1e-3);
        assert!(water.awake.is_empty(), "{} awake", water.awake.len());
    }
}
