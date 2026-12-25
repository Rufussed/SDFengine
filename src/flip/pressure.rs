//! The pressure that keeps as much water flowing out of every cell as into it.

use super::{Cell, Flip};
use bevy::math::Vec3;

/// Rounds of evening out the pressure per step. It starts from the last step's, which is close.
pub const ROUNDS: usize = 40;
/// Goes past each cell's own answer by this factor, because its neighbours will follow.
const OVERSHOOT: f32 = 1.85;
/// How hard cells with too many particles push them out, and those with too few draw some in, as a
/// share of the difference per step. Without this, water would slowly lose or gain volume.
pub const SPREAD_OUT: f32 = 0.1;
/// Differences from a full cell up to this share are left alone, or water would never come to rest.
pub const EVEN: f32 = 0.1;

/// What there is to know about a wet cell.
struct Wet {
    cell: usize,
    /// How open its faces are: low x, high x, low z, high z, low y, high y.
    open: [f32; 6],
    /// Water that flows out in all, if nothing is done, in cells per step.
    outflow: f32,
    /// One over the sum of `open`.
    share: f32,
}

impl Flip {
    /// Works out the pressure and lets it change the speeds on the grid. Pressure is kept in units
    /// that make its difference between two cells the change in speed.
    pub(super) fn press(&mut self) {
        let row = self.dims.x as usize;
        let layer = row * self.dims.z as usize;
        let steps = self.steps();
        self.stop_at_walls(steps);

        let mut wet: [Vec<Wet>; 2] = [Vec::new(), Vec::new()];
        for i in self.busy.iter().flatten() {
            if self.cells[i] != Cell::Water {
                self.pressure[i] = 0.0;
                continue;
            }
            let mut open = [0.0; 6];
            let mut outflow = 0.0;
            for (axis, step) in steps.into_iter().enumerate() {
                // In the same order as the neighbours below.
                let slot = [0, 4, 2][axis];
                let (low, high) = (
                    self.walls.opening(axis, i),
                    self.walls.opening(axis, i + step),
                );
                (open[slot], open[slot + 1]) = (low, high);
                // Walls that move in from the side push water out as well.
                let across = |face: usize, open: f32| {
                    let wall = self.walls.push(axis, face, face - step);
                    open * self.faces[axis][face].speed + (1.0 - open) * wall
                };
                outflow += across(i + step, high) - across(i, low);
            }
            let sum: f32 = open.iter().sum();
            if sum < 0.01 {
                continue;
            }
            // Only under the surface can cells with too few draw some in.
            let submerged = [1, row, layer]
                .iter()
                .all(|step| self.cells[i - step] != Cell::Air && self.cells[i + step] != Cell::Air);
            let excess = match self.density[i] - 1.0 {
                more if more > EVEN => (more - EVEN).min(1.0),
                less if less < -EVEN && submerged => less + EVEN,
                _ => 0.0,
            };
            outflow -= SPREAD_OUT * excess * super::RATE;
            let (x, z, y) = (i % row, i / row % self.dims.z as usize, i / layer);
            wet[(x + y + z) % 2].push(Wet {
                cell: i,
                open,
                outflow,
                share: 1.0 / sum,
            });
        }

        // Like the squares of a chessboard: the neighbours of each are all of the other colour.
        for _ in 0..ROUNDS {
            for colour in &wet {
                for w in colour {
                    let i = w.cell;
                    let p = &self.pressure;
                    let around = w.open[0] * p[i - 1]
                        + w.open[1] * p[i + 1]
                        + w.open[2] * p[i - row]
                        + w.open[3] * p[i + row]
                        + w.open[4] * p[i - layer]
                        + w.open[5] * p[i + layer];
                    let wanted = (around - w.outflow) * w.share;
                    let new = p[i] + OVERSHOOT * (wanted - p[i]);
                    // Water can push but not pull, so that it comes off walls and ceilings.
                    self.pressure[i] = new.max(0.0);
                }
            }
        }

        self.press_on_walls();
        for (axis, step) in steps.into_iter().enumerate() {
            for w in wet.iter().flatten() {
                for i in [w.cell, w.cell + step] {
                    let other = i - step;
                    // A face between two wet cells comes up twice.
                    let twice = i == w.cell && self.cells[other] == Cell::Water;
                    if !twice && self.walls.opening(axis, i) > 0.0 {
                        self.faces[axis][i].speed += self.pressure[other] - self.pressure[i];
                    }
                }
            }
        }
    }

    /// Adds up how the pressure pushes on each body: against every face that it closes, for as long as
    /// a step takes.
    pub(super) fn press_on_walls(&mut self) {
        self.pushes.clear();
        // The pressure is a change in speed, in cells per second, of the water in one cell.
        let unit = super::DENSITY * self.cell.powi(4);
        for i in self.busy.iter().flatten() {
            // A few drops that hit a wall don't weigh as much as a full cell.
            let pressure = self.pressure[i] * self.density[i].min(1.0) * unit;
            if pressure == 0.0 || !self.walls.is_near(i) {
                continue;
            }
            for (axis, step) in self.steps().into_iter().enumerate() {
                for (face, way) in [(i, -1.0), (i + step, 1.0)] {
                    let open = self.walls.opening(axis, face);
                    if open == 1.0 {
                        continue;
                    }
                    let Some((body, middle)) = self.walls.owner(axis, face) else {
                        continue;
                    };
                    let mut impulse = Vec3::ZERO;
                    impulse[axis] = way * pressure * (1.0 - open);
                    let at = self.origin + middle * self.cell;
                    let push = self.pushes.entry(body).or_default();
                    push.0 += impulse;
                    push.1 += at.cross(impulse);
                }
            }
        }
    }

    /// How far apart neighbours along x, y and z are in the lists of cells.
    fn steps(&self) -> [usize; 3] {
        let row = self.dims.x as usize;
        [1, row * self.dims.z as usize, row]
    }

    /// Nothing flows through walls. Water next to one that moves goes along.
    fn stop_at_walls(&mut self, steps: [usize; 3]) {
        for (axis, faces) in self.faces.iter_mut().enumerate() {
            for i in self.busy.iter().flatten() {
                if self.walls.opening(axis, i) == 0.0 {
                    faces[i].speed = self.walls.push(axis, i, i.saturating_sub(steps[axis]));
                }
            }
        }
    }
}
