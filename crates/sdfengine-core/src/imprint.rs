//! Prints in solid things that are soft enough on the surface for that, such as a block of snow or of sand. Feet that come
//! down on them leave their print, and whatever hits them leaves a dent of its own shape.
//!
//! How well something takes prints is its `imprint`: nothing shows at 0, and at 1 prints are as deep and crisp as in snow.
//! In between, they are shallower and have rounder edges. Sand has 0.3. Layers that everything sinks into have the
//! same number, and there prints round out as time goes by, see `snow/slump.rs`.

use crate::{
    level::{Carvable, Level},
    maths,
    physics::{Body, Contact, World},
    piece::{BAND, Piece},
    snow::{Boot, Foot},
    timing,
};
use glam::Vec3;
use std::sync::Arc;

/// Something that takes prints less well than this takes none.
pub(crate) const LEAST: f32 = 0.02;
/// How deep a foot goes in, in metres, for the usual size. At less than 1, [`depth_share`] says how much of that it is.
const PRINT: f32 = 0.05;
/// How round the edges get at an imprint of 0, in metres. At 1 they are sharp.
const ROUND: f32 = 0.05;
/// Prints that would be shallower than this, in metres, are left out.
const SHALLOW: f32 = 0.004;
/// How close to the surface a sole has to be, in metres.
const LANDED: f32 = 0.05;
/// What is as high as this around a foot, in metres from its middle, says how deep that is in already.
const AROUND: f32 = 0.24;
/// Something has to hit it at this speed to leave a dent, in metres per second...
const DENT_SPEED: f32 = 1.5;
/// ...which then is so many metres deep for each metre per second, up to this...
const DENT: f32 = 0.015;
const DEEPEST_DENT: f32 = 0.12;
/// ...if it weighs at least this much, in tonnes times 2.4. What is lighter leaves less.
const HEAVY: f32 = 0.1;
/// At most so many dents are made in a step.
const MOST_DENTS: usize = 4;
/// Prints need cells of about this size, in metres, and there can't be more nodes than this in a piece: all of them are
/// gone through for each print.
const FINE_CELL: f32 = 0.035;
const MOST_NODES: f32 = 60_000.0;

/// How much of the depth of a print there is. Sand gets nearly all of it.
pub(crate) fn depth_share(imprint: f32) -> f32 {
    (imprint * 3.0).min(1.0)
}

/// The size of cells that something of this volume gets so that prints show, if it asked for bigger ones.
pub(crate) fn finer_cell(cell: f32, volume: f32) -> f32 {
    cell.min(FINE_CELL.max(maths::cbrt(volume / MOST_NODES)))
}

/// Into how many cells along each axis those of something with this volume have to be cut up for that.
fn parts_for(cell: f32, volume: f32) -> u32 {
    (cell / finer_cell(cell, volume) + 0.01) as u32
}

impl Level {
    /// Gives all that takes prints cells that are fine enough to show them, as far as it is small enough for that.
    pub(crate) fn refine_imprintable(&mut self) {
        let takes_prints = |c: &&mut Carvable| {
            c.elastic.is_none() && !c.unbreakable && c.imprint() >= LEAST && c.hinge.is_none()
        };
        for carvable in self.carvables.iter_mut().filter(takes_prints) {
            let cell = finer_cell(carvable.cell, carvable.shape.size.element_product());
            match &mut carvable.mesh {
                None => carvable.cell = cell,
                Some(mesh) => {
                    let parts = parts_for(mesh.cell, carvable.shape.size.element_product());
                    if parts > 1 {
                        let fine = mesh.refined(parts);
                        carvable.cell = fine.cell;
                        *mesh = Arc::new(fine);
                    }
                }
            }
        }
    }
}

/// The higher of two distances, with a round edge where both are the same. It starts this far from there.
fn round_max(a: f32, b: f32, round: f32) -> f32 {
    let share = (round - (a - b).abs()).max(0.0);
    a.max(b)
        + if round > 0.0 {
            share * share / (4.0 * round)
        } else {
            0.0
        }
}

impl Piece {
    /// Presses a shape into it, given by the distance to it from a point relative to the centre of mass. Returns whether that
    /// changed anything.
    fn press(&mut self, shape: impl Fn(Vec3) -> f32, imprint: f32) -> bool {
        let round = (1.0 - imprint) * ROUND;
        let mut changes = Vec::new();
        let mut is_pressed = false;
        let near = self.cell + round;
        for (i, p) in self.node_positions().enumerate() {
            let hole = -shape(p);
            let old = self.grid[i];
            if hole <= old && hole < -round {
                continue;
            }
            // The sides of its box aren't in the grid.
            let whole = old.max(self.to_faces(p));
            let new = if (whole - hole).abs() < round {
                round_max(whole, hole, round)
            } else {
                hole
            };
            if new > old {
                is_pressed |= new > whole + 1e-3 && new > -near && whole < near;
                changes.push((i, new.min(BAND)));
            }
        }
        if is_pressed {
            let grid = Arc::make_mut(&mut self.grid);
            changes.into_iter().for_each(|(i, d)| grid[i] = d);
            self.rebuild_shell();
        }
        is_pressed
    }
}

impl Body {
    /// Gives it finer cells if it takes prints now and didn't before. It keeps its shape.
    pub(crate) fn refine_for_prints(&mut self) {
        if self.imprint() < LEAST {
            return;
        }
        let volume = self.piece.size().element_product();
        let parts = parts_for(self.piece.cell, volume);
        if parts > 1 {
            self.piece = self.piece.refined(parts);
            self.piece.rebuild_shell();
            self.version += 1;
            self.prints += 1;
        }
    }
}

/// A dent that something is about to make.
pub(crate) struct Dent {
    /// The ids of what gets it, and of what makes it.
    soft: u32,
    by: u32,
    /// From the first to the second, and how far it goes in.
    out: Vec3,
    depth: f32,
}

impl World {
    /// Tells where a boot is now, of somebody who isn't made of bodies. This has to be called again and again while they walk.
    /// It leaves a print each time the boot comes down on something that takes them, and returns whether it did so now.
    pub fn tread(&mut self, foot: Foot, boot: Boot) -> bool {
        let bodies = &self.bodies;
        let Some(print) = (self.snow).follow(foot, boot, |b| under(bodies, b).is_some()) else {
            return false;
        };
        self.snow.print(&print);
        self.print_into_body(&print);
        true
    }

    /// Leaves the print of a boot in the body that it stands on.
    fn print_into_body(&mut self, boot: &Boot) {
        let Some(index) = under(&self.bodies, boot) else {
            return;
        };
        let body = &self.bodies[index];
        let imprint = body.imprint();
        let depth = PRINT * boot.size * depth_share(imprint) - sunk(body, boot);
        if depth < SHALLOW {
            return;
        }
        let pressed = Boot {
            ankle: boot.ankle - Vec3::Y * depth,
            ..*boot
        };
        let corners = pressed.corners();
        let lo = corners.iter().copied().fold(Vec3::MAX, Vec3::min);
        let hi = corners.iter().copied().fold(Vec3::MIN, Vec3::max);
        self.press_body(index, (lo, hi), |p| pressed.distance(p));
    }

    /// Presses a shape into a body, given by the distance to it from a point in the world. All of it lies in `area`. Nothing can
    /// come apart because of that, so this is much simpler than [`World::carve`].
    fn press_body(&mut self, index: usize, area: (Vec3, Vec3), shape: impl Fn(Vec3) -> f32) {
        let body = &mut self.bodies[index];
        let (at, turn, imprint) = (body.position, body.rotation, body.imprint());
        if body.unbreakable
            || body.is_fading()
            || !body.piece.press(|p| shape(at + turn * p), imprint)
        {
            return;
        }
        body.version += 1;
        body.prints += 1;
        self.changed.push(area);
        // What lies there has to follow.
        self.wake_near(area.0, area.1);
    }

    /// What hits something that takes prints hard enough to leave a dent.
    pub(crate) fn find_dents(&self, contacts: &[Contact], dt: f32) -> Vec<Dent> {
        let _time = timing::span("prints in snow and sand");
        let mut dents: Vec<Dent> = Vec::new();
        for c in contacts {
            let Some(b) = c.b else { continue };
            for (soft, by, out) in [(c.a, b, -c.normal), (b, c.a, c.normal)] {
                let (soft, by) = (&self.bodies[soft], &self.bodies[by]);
                let speed = self.closing_speed(c);
                // Contacts are known a little before the two touch, which would count several times.
                let touches = -c.depth < speed * dt;
                // Of two that are just as soft, both keep their shape.
                let gives_way = soft.imprint() >= LEAST && soft.imprint() > by.imprint();
                if !gives_way || !touches || speed < DENT_SPEED || by.is_stone() {
                    continue;
                }
                let weight = (by.piece.mass / HEAVY).sqrt().min(1.0);
                let depth = (DENT * speed).min(DEEPEST_DENT) * weight * depth_share(soft.imprint());
                let known = dents
                    .iter_mut()
                    .find(|d| (d.soft, d.by) == (soft.id, by.id));
                if let Some(dent) = known {
                    if depth > dent.depth {
                        (dent.out, dent.depth) = (out, depth);
                    }
                } else if dents.len() < MOST_DENTS && depth > SHALLOW {
                    dents.push(Dent {
                        soft: soft.id,
                        by: by.id,
                        out,
                        depth,
                    });
                }
            }
        }
        dents
    }

    /// Makes those of them for which both are still there.
    pub(crate) fn make_dents(&mut self, dents: Vec<Dent>) {
        let _time = timing::span("prints in snow and sand");
        for dent in dents {
            let place = |id: u32| self.bodies.iter().position(|b| b.id == id);
            let (Some(soft), Some(by)) = (place(dent.soft), place(dent.by)) else {
                continue;
            };
            let by = &self.bodies[by];
            let (piece, at, turn) = (by.piece.clone(), by.position, by.rotation);
            // As if it had gone in that much further.
            let at = at - dent.out * dent.depth;
            let area = by.bounds();
            let back = turn.inverse();
            self.press_body(soft, area, |p| piece.distance(back * (p - at)));
        }
    }
}

/// The body that takes prints and that a boot stands on, by its place in the list.
fn under(bodies: &[Body], boot: &Boot) -> Option<usize> {
    let lowest = boot.lowest();
    let reach = LANDED * boot.size;
    bodies.iter().position(|body| {
        if body.imprint() < LEAST || body.unbreakable {
            return false;
        }
        let (lo, hi) = body.bounds();
        let is_near = lowest.cmpge(lo - reach).all() && lowest.cmple(hi + reach).all();
        is_near && body.piece.distance(body.to_local(lowest)) < reach
    })
}

/// How far a boot is in the ground around it already, in metres.
fn sunk(body: &Body, boot: &Boot) -> f32 {
    let lowest = boot.lowest();
    let middle = boot.corners().iter().sum::<Vec3>() / 8.0;
    let sides = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z];
    let depths = sides.map(|side| {
        let p = (middle + side * AROUND * boot.size).with_y(lowest.y);
        (-body.piece.distance(body.to_local(p))).max(0.0)
    });
    // Right beside a wall, one of them is far inside.
    let mut depths = depths;
    depths.sort_by(f32::total_cmp);
    (depths[1] + depths[2]) * 0.5
}

#[cfg(test)]
mod tests;
