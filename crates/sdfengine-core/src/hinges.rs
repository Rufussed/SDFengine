//! Doors: bodies that hang on another one, or on something that never moves, by the side that their
//! `hinge` property names. That side stays where it is, and the rest swings.
//!
//! A door is closed as it was modelled. It only opens towards its own back, up to [`WIDEST`]. It hangs by two
//! pins, near the ends of its side. If it breaks, each pin goes with the bit that it is in, and a bit that
//! has only one of them dangles from it. A blow that is too hard tears it off, unless it is one of those that
//! can't be broken.

use crate::{
    movers::Mover,
    physics::{Body, GRAVITY, World},
    piece::Piece,
};
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::PI;

/// How far a door opens, in radians.
pub(crate) const WIDEST: f32 = 110.0 / 180.0 * PI;
/// A pin has to be this close to what it holds on to, in metres.
const NEAR: f32 = 0.5;
/// The force that tears off a pin, in the weight of cubic metres of concrete.
pub(crate) const HOLDS: f32 = 150.0;
/// How much of its place a pin gets back in each step.
const PULL_BACK: f32 = 0.2;
/// The friction of a hinge that doesn't say. See [`Hanging::friction`].
const RUBS: f32 = 0.02;

/// The side of an object, as Blender's front view shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn named(name: &str) -> Option<Self> {
        match name.to_lowercase().as_str() {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    /// Where it is along the object's own x axis.
    fn x(self) -> f32 {
        match self {
            Self::Left => -1.0,
            Self::Right => 1.0,
        }
    }
}

/// How an object hangs, as its custom properties say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hanging {
    pub side: Side,
    /// `hinge_friction`: what it takes to turn the door, pushing 1 m from its axis, as a multiple of its
    /// weight.
    pub friction: f32,
}

impl Hanging {
    pub fn by(side: Side) -> Self {
        Self {
            side,
            friction: RUBS,
        }
    }
}

pub struct Hinge {
    pub(crate) door: u32,
    /// What it hangs on. `None` never moves.
    pub(crate) holder: Option<u32>,
    pub(crate) pins: Vec<Pin>,
    /// The axis that it turns around as it opens, as the door sees it.
    pub(crate) axis: Vec3,
    /// How the door is turned when it is closed, as the holder sees it.
    pub(crate) closed: Quat,
    /// See [`Hanging::friction`].
    pub(crate) friction: f32,
}

impl Hinge {
    /// Whether a body is the door, or what it hangs on.
    pub(crate) fn involves(&self, id: u32) -> bool {
        self.door == id || self.holder == Some(id)
    }
}

/// A point of the door that stays at a point of the holder, both relative to their centres of mass. If the
/// holder never moves, that is a place in the world.
#[derive(Clone, Copy)]
pub(crate) struct Pin {
    pub(crate) on_door: Vec3,
    pub(crate) on_holder: Vec3,
}

/// A pin or a limit of a hinge in the solver, which works with movers and not with bodies.
pub struct HingeRow {
    hinge: usize,
    movers: [Option<usize>; 2],
    kind: Kind,
}

enum Kind {
    Pin {
        pin: usize,
        arms: [Vec3; 2],
        /// The speed that brings it back to its place.
        wanted: Vec3,
        /// Turns a difference in speed into the impulse that undoes it.
        mass: Mat3,
        impulse: Vec3,
    },
    /// Keeps the speed at which the door opens between two limits, or slows it down if both are the same.
    Turn {
        axis: Vec3,
        mass: f32,
        least: f32,
        most: f32,
        /// The strongest impulse. Endless for a limit.
        strongest: f32,
        impulse: f32,
    },
}

impl World {
    /// Hangs up a door by one of its sides. Returns whether there is anything beside it to hang it on.
    pub fn hang_door(&mut self, door: u32, hanging: Hanging) -> bool {
        let side = hanging.side;
        let Some(body) = self.bodies.iter().find(|b| b.id == door) else {
            return false;
        };
        let Some(places) = pin_places(&body.piece, side) else {
            return false;
        };
        let pins = places.map(|p| body.to_world(p));
        let is_door = |id: u32| id == door || self.hinges.iter().any(|h| h.door == id);
        let gap = |b: &Body| {
            let gaps = pins.map(|p| b.piece.distance(b.to_local(p)));
            gaps[0].max(gaps[1])
        };
        let holder = (self.bodies.iter())
            .filter(|b| !is_door(b.id) && gap(b) < NEAR)
            .min_by(|a, b| gap(a).total_cmp(&gap(b)));
        let is_fixed = |p: &Vec3| self.solids.iter().any(|s| s.surface(*p).0 < NEAR);
        if holder.is_none() && !pins.iter().all(is_fixed) {
            return false;
        }
        let turn = holder.map_or(Quat::IDENTITY, |b| b.rotation);
        self.hinges.push(Hinge {
            door,
            holder: holder.map(|b| b.id),
            pins: (places.into_iter().zip(pins))
                .map(|(on_door, p)| Pin {
                    on_door,
                    on_holder: holder.map_or(p, |b| b.to_local(p)),
                })
                .collect(),
            axis: Vec3::Y * -side.x(),
            closed: turn.inverse() * body.rotation,
            friction: hanging.friction,
        });
        true
    }

    /// Whether a body hangs on hinges.
    pub(crate) fn is_door(&self, id: u32) -> bool {
        self.hinges.iter().any(|hinge| hinge.door == id)
    }

    /// Whether two bodies are a door and what it hangs on. Those never touch, as the pins keep them apart.
    pub(crate) fn are_hinged(&self, a: u32, b: u32) -> bool {
        let both = |h: &Hinge| [h.door, h.holder.unwrap_or(u32::MAX)];
        let pair = |h: &Hinge| both(h) == [a, b] || both(h) == [b, a];
        self.hinges.iter().any(pair)
    }

    /// Pushes a door or a prop at a point. Anything else is too heavy to notice.
    pub(crate) fn nudge(&mut self, id: u32, point: Vec3, impulse: Vec3, dt: f32) {
        let is_prop = |b: &Body| b.id == id && b.is_prop();
        if self.is_door(id) || self.bodies.iter().any(is_prop) {
            if let Some(body) = self.bodies.iter_mut().find(|b| b.id == id) {
                body.wake();
            }
            self.push([(id, impulse, point.cross(impulse))].into_iter(), dt);
        }
    }

    /// Gives the pins in a body that broke up to the chunks that they are in. Each chunk comes with its
    /// position relative to the old centre of mass.
    pub(crate) fn pass_on_hinges(&mut self, old: u32, chunks: &[(u32, Vec3)]) {
        let mut kept = Vec::with_capacity(self.hinges.len());
        for hinge in std::mem::take(&mut self.hinges) {
            let is_door = hinge.door == old;
            if !is_door && hinge.holder != Some(old) {
                kept.push(hinge);
                continue;
            }
            for &(id, shift) in chunks {
                let Some(chunk) = self.bodies.iter().find(|b| b.id == id) else {
                    continue;
                };
                let moved = |pin: &Pin| {
                    let mut pin = *pin;
                    let (at, near) = if is_door {
                        (&mut pin.on_door, 1.5 * chunk.piece.cell)
                    } else {
                        (&mut pin.on_holder, NEAR)
                    };
                    *at -= shift;
                    (chunk.piece.distance(*at) < near).then_some(pin)
                };
                let pins: Vec<Pin> = hinge.pins.iter().filter_map(moved).collect();
                if !pins.is_empty() {
                    kept.push(Hinge {
                        door: if is_door { id } else { hinge.door },
                        holder: if is_door { hinge.holder } else { Some(id) },
                        pins,
                        ..hinge
                    });
                }
            }
        }
        self.hinges = kept;
    }

    /// Forgets the hinges of what is gone, and wakes up doors whose holder is on the move.
    pub(crate) fn tend_hinges(&mut self) {
        if self.hinges.is_empty() {
            return;
        }
        let bodies = &self.bodies;
        let find = |id: u32| bodies.iter().find(|b| b.id == id);
        let there =
            |h: &Hinge| find(h.door).is_some() && h.holder.is_none_or(|id| find(id).is_some());
        self.hinges.retain(there);
        let moves = |h: &&Hinge| h.holder.and_then(find).is_some_and(|b| !b.asleep);
        let wake: Vec<u32> = self.hinges.iter().filter(moves).map(|h| h.door).collect();
        for body in self.bodies.iter_mut().filter(|b| wake.contains(&b.id)) {
            body.wake();
        }
    }

    /// What the solver has to do for all hinges.
    pub(crate) fn hinge_rows(
        &self,
        movers: &[Mover],
        mover_of: &[usize],
        dt: f32,
    ) -> Vec<HingeRow> {
        let mut rows = Vec::new();
        for (n, hinge) in self.hinges.iter().enumerate() {
            let index = |id: u32| self.bodies.iter().position(|b| b.id == id);
            let Some(door) = index(hinge.door) else {
                continue;
            };
            let holder = hinge.holder.and_then(index);
            let sides = [Some(mover_of[door]), holder.map(|i| mover_of[i])];
            let moves = |m: &Option<usize>| m.is_some_and(|m| movers[m].inv_mass > 0.0);
            if !sides.iter().any(moves) {
                continue;
            }
            let door = &self.bodies[door];
            let holder = holder.map(|i| &self.bodies[i]);
            // Limits go first, so that the pins have the last word.
            if hinge.pins.len() > 1 {
                let axis = door.rotation * hinge.axis;
                let give =
                    |m: &Option<usize>| m.map_or(0.0, |m| axis.dot(movers[m].inv_inertia * axis));
                let mass = 1.0 / sides.iter().map(give).sum::<f32>();
                let turn = holder.map_or(Quat::IDENTITY, |b| b.rotation);
                let open = opened(hinge, turn.inverse() * door.rotation);
                let limits = Kind::Turn {
                    axis,
                    mass,
                    least: -open / dt * if open < 0.0 { PULL_BACK } else { 1.0 },
                    most: (WIDEST - open) / dt * if open > WIDEST { PULL_BACK } else { 1.0 },
                    strongest: f32::INFINITY,
                    impulse: 0.0,
                };
                let rubbing = Kind::Turn {
                    axis,
                    mass,
                    least: 0.0,
                    most: 0.0,
                    strongest: door.piece.mass * -GRAVITY.y * hinge.friction * dt,
                    impulse: 0.0,
                };
                for kind in [rubbing, limits] {
                    rows.push(HingeRow {
                        hinge: n,
                        movers: sides,
                        kind,
                    });
                }
            }
            for (number, pin) in hinge.pins.iter().enumerate() {
                let places = [
                    door.to_world(pin.on_door),
                    holder.map_or(pin.on_holder, |b| b.to_world(pin.on_holder)),
                ];
                let arm = |side: usize| {
                    sides[side].map_or(Vec3::ZERO, |m| places[side] - movers[m].position)
                };
                let arms = [arm(0), arm(1)];
                let give = |side: usize| {
                    sides[side].map_or(Mat3::ZERO, |m| {
                        let across = cross_matrix(arms[side]);
                        Mat3::from_diagonal(Vec3::splat(movers[m].inv_mass))
                            - across * movers[m].inv_inertia * across
                    })
                };
                rows.push(HingeRow {
                    hinge: n,
                    movers: sides,
                    kind: Kind::Pin {
                        pin: number,
                        arms,
                        wanted: (places[1] - places[0]) * (PULL_BACK / dt),
                        mass: (give(0) + give(1)).inverse(),
                        impulse: Vec3::ZERO,
                    },
                });
            }
        }
        rows
    }

    /// Takes a door off its hinges, unless it can't be broken.
    #[cfg(feature = "rapier")]
    pub(crate) fn tear_off(&mut self, door: u32) {
        let lasts = self.bodies.iter().any(|b| b.id == door && b.unbreakable);
        self.hinges.retain(|h| h.door != door || lasts);
    }

    /// Takes out the pins that had to hold more than they can.
    pub(crate) fn tear_hinges(&mut self, rows: &[HingeRow], dt: f32) {
        let mut torn: Vec<(usize, usize)> = Vec::new();
        for row in rows {
            let door = self.hinges[row.hinge].door;
            let lasts = || self.bodies.iter().any(|b| b.id == door && b.unbreakable);
            if let Kind::Pin { pin, impulse, .. } = &row.kind
                && impulse.length() > HOLDS * -GRAVITY.y * dt
                && !lasts()
            {
                torn.push((row.hinge, *pin));
            }
        }
        for (hinge, pin) in torn.into_iter().rev() {
            self.hinges[hinge].pins.remove(pin);
        }
        self.hinges.retain(|h| !h.pins.is_empty());
    }
}

impl HingeRow {
    /// Corrects the speeds of the door and of what it hangs on.
    pub fn solve(&mut self, movers: &mut [Mover]) {
        let sides = self.movers;
        match &mut self.kind {
            Kind::Pin {
                arms,
                wanted,
                mass,
                impulse,
                ..
            } => {
                let speed = |side: usize| {
                    sides[side].map_or(Vec3::ZERO, |m| movers[m].velocity_at(arms[side]))
                };
                let push = *mass * (*wanted - (speed(0) - speed(1)));
                *impulse += push;
                for (side, push) in [(0, push), (1, -push)] {
                    if let Some(m) = sides[side] {
                        movers[m].push(arms[side], push);
                    }
                }
            }
            Kind::Turn {
                axis,
                mass,
                least,
                most,
                strongest,
                impulse,
            } => {
                let spin = |side: usize| sides[side].map_or(0.0, |m| movers[m].spin.dot(*axis));
                // Without what this row did before, so that a limit lets go again.
                let speed = spin(0) - spin(1) - *impulse / *mass;
                let old = *impulse;
                *impulse =
                    ((speed.clamp(*least, *most) - speed) * *mass).clamp(-*strongest, *strongest);
                let push = *axis * (*impulse - old);
                for (side, push) in [(0, push), (1, -push)] {
                    if let Some(m) = sides[side] {
                        movers[m].spin += movers[m].inv_inertia * push;
                    }
                }
            }
        }
    }
}

/// How far a door is open, in radians, if it is turned like this as its holder sees it.
fn opened(hinge: &Hinge, turn: Quat) -> f32 {
    let turned = hinge.closed.inverse() * turn;
    let half = Vec3::new(turned.x, turned.y, turned.z)
        .dot(hinge.axis)
        .atan2(turned.w);
    // The same turn can be written in two ways.
    (2.0 * half + PI).rem_euclid(2.0 * PI) - PI
}

/// Where a door gets its pins: at its back, so that it can open all the way, near both ends of its side.
fn pin_places(piece: &Piece, side: Side) -> Option<[Vec3; 2]> {
    const STEPS: usize = 64;
    let (lo, size) = (piece.min, piece.size());
    let x = piece.box_centre().x + side.x() * size.x * 0.5;
    let at = |n: usize| {
        let y = lo.y + size.y * (n as f32 + 0.5) / STEPS as f32;
        Vec3::new(x, y, lo.z)
    };
    let inwards = Vec3::new(-side.x(), 0.0, 1.0) * piece.cell;
    let solid = |n: &usize| piece.distance(at(*n) + inwards) < 0.0;
    let (first, last) = ((0..STEPS).find(solid)?, (0..STEPS).rfind(solid)?);
    let inset = (last - first) / 7;
    (last > first).then(|| [at(first + inset), at(last - inset)])
}

/// Multiplying by this is the same as the cross product with the vector.
fn cross_matrix(v: Vec3) -> Mat3 {
    Mat3::from_cols(
        Vec3::new(0.0, v.z, -v.y),
        Vec3::new(-v.z, 0.0, v.x),
        Vec3::new(v.y, -v.x, 0.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// A post that is anchored, and a door that hangs on it by its left side, 0.1 m above the ground.
    fn gate() -> World {
        let mut world = World::default();
        let mut add = |size: Vec3, at: Vec3| {
            let i = world.place(Piece::with_cell(size, 0.1), at, Quat::IDENTITY, false);
            world.bodies[i].id
        };
        let post = add(Vec3::new(1.0, 6.0, 1.0), Vec3::new(-0.5, 3.0, 0.0));
        let door = add(Vec3::new(2.4, 5.0, 0.4), Vec3::new(1.3, 2.6, 0.0));
        world.bodies[0].anchored = true;
        world.bodies[0].asleep = true;
        assert!(world.hang_door(door, Hanging::by(Side::Left)));
        assert_eq!(world.hinges[0].holder, Some(post));
        world
    }

    fn run(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            world.step(DT);
        }
    }

    fn open(world: &World) -> f32 {
        opened(
            &world.hinges[0],
            world.bodies[0].rotation.inverse() * world.bodies[1].rotation,
        )
    }

    /// Pushes it near its far side.
    fn shove(world: &mut World, dir: f32) {
        let door = world.bodies[1].id;
        let impulse = Vec3::Z * dir * 2.0 * world.bodies[1].piece.mass;
        world.nudge(door, Vec3::new(2.3, 2.6, 0.0), impulse, DT);
    }

    #[test]
    fn a_door_hangs_still_until_it_is_pushed() {
        let mut world = gate();
        run(&mut world, 5.0);
        assert!(open(&world).abs() < 0.01, "{}", open(&world));
        assert!((world.bodies[1].position.y - 2.6).abs() < 0.02);
        assert!(world.bodies[1].asleep);
    }

    #[test]
    fn it_opens_backwards_only_and_not_too_far() {
        let mut world = gate();
        run(&mut world, 2.0);
        shove(&mut world, 1.0);
        run(&mut world, 2.0);
        assert!(open(&world).abs() < 0.02, "{}", open(&world));
        // Its back is at -z, as Blender's +y is.
        shove(&mut world, -1.0);
        run(&mut world, 0.3);
        assert!(open(&world) > 0.2, "{}", open(&world));
        for _ in 0..4 {
            shove(&mut world, -1.0);
            run(&mut world, 2.0);
        }
        let open = open(&world);
        assert!((0.8 * WIDEST..WIDEST + 0.05).contains(&open), "{open}");
        // Its side is still where it was.
        let door = &world.bodies[1];
        let pin = &world.hinges[0].pins[0];
        let held = world.bodies[0].to_world(pin.on_holder);
        assert!(door.to_world(pin.on_door).distance(held) < 0.03);
    }

    #[test]
    fn a_door_falls_if_nothing_holds_it_any_more() {
        let mut world = gate();
        run(&mut world, 1.0);
        world.bodies.remove(0);
        world.bodies[0].wake();
        run(&mut world, 0.2);
        assert!(world.hinges.is_empty());
        run(&mut world, 3.0);
        assert!(world.bodies[0].position.y < 2.55);
    }

    #[test]
    fn what_is_cut_off_the_far_side_falls_and_the_rest_still_hangs() {
        let mut world = gate();
        run(&mut world, 1.0);
        // Straight down through the door.
        let mut shot = world.launch(Vec3::new(1.6, 30.0, 0.0), Vec3::NEG_Y, 0.3, 100.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 1.0);
        }
        run(&mut world, 3.0);
        assert_eq!(world.hinges.len(), 1);
        let hanging = world.hinges[0].door;
        let doors: Vec<&Body> = world.bodies.iter().skip(1).collect();
        assert!(doors.len() > 1);
        let door = doors.iter().find(|b| b.id == hanging).unwrap();
        let bottom = door.bounds().0.y;
        assert!((bottom - 0.1).abs() < 0.06, "{bottom}");
    }
}
