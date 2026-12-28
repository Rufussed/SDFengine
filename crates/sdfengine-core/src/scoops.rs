//! Scoops of ice cream: balls that are lobbed, sink into the first thing they hit, and stay there.
//!
//! While it flies, a scoop is only a point with a speed. Once enough of it is inside something it
//! becomes a body like any other, a carvable sphere, which is welded to whatever it went into. From
//! then on it moves along with that, and falls when what it hangs on is gone. Scoops hold on to
//! each other too, so they pile up. Drawing and firing them is up to `lobber.rs`.

use crate::collections::HashMap;
use crate::{
    physics::{Body, Contact, Effect, World},
    piece::Piece,
    structure::{Part, Weld},
    substance::Substance,
};
use glam::{Quat, Vec3};
use std::sync::OnceLock;

pub const RADIUS: f32 = 1.0;
/// In kilograms.
const WEIGHT: f32 = 200.0;
/// The unit of mass is a cubic metre of concrete, which weighs this many kilograms.
const CONCRETE: f32 = 2400.0;
/// How far above the camera a scoop gets when it is aimed up at 45 degrees, in metres.
const PEAK: f32 = 50.0;
const GRAVITY: f32 = 9.81;
/// A scoop sticks once this share of its volume is inside other things...
const STICKS_AT: f32 = 0.3;
/// ...or where it is deepest, if it only grazes something but gets at least this far in.
const GRAZES_AT: f32 = 0.08;
/// Flying scoops are checked this often along their way, in metres.
const STRIDE: f32 = 0.15;
/// Distance between the nodes of a scoop's grid. Fine enough for it to look round.
const CELL: f32 = 0.25;
/// Empty space around the sphere in its grid, so that no part of it lies on the box around it.
const MARGIN: f32 = 0.25;
/// When there are more scoops than this, the oldest one disappears, to keep phones fast.
const MAX_SCOOPS: usize = 300;
/// Whatever is at least this heavy squashes a scoop that it falls on, faster than this.
const SQUASHING_MASS: f32 = 2.0;
const SQUASHING_SPEED: f32 = 1.0;
/// Scoops that fell into nothing are gone below this height.
const ABYSS: f32 = -300.0;
/// The tower number of all scoops, which decides their colour.
pub const TOWER: u32 = u32::MAX;

/// A scoop in flight.
pub struct Scoop {
    pub position: Vec3,
    pub velocity: Vec3,
    /// The share of it that was inside something when that was last checked.
    buried: f32,
    finished: bool,
}

impl Scoop {
    pub fn lob(position: Vec3, dir: Vec3) -> Self {
        Self {
            position,
            velocity: dir * lob_speed(),
            buried: 0.0,
            finished: false,
        }
    }

    /// Whether it has stuck to something, or is gone.
    pub fn finished(&self) -> bool {
        self.finished
    }
}

/// How fast scoops are lobbed, in metres per second.
pub fn lob_speed() -> f32 {
    // Upwards at 45 degrees, half of the energy goes into height.
    (4.0 * GRAVITY * PEAK).sqrt()
}

/// Moves something that flies freely.
pub(crate) fn fall(position: &mut Vec3, velocity: &mut Vec3, dt: f32) {
    *position += *velocity * dt + Vec3::NEG_Y * (0.5 * GRAVITY * dt * dt);
    velocity.y -= GRAVITY * dt;
}

/// The body that every scoop turns into. They all share its grid until they are cut.
pub fn template() -> &'static Piece {
    static TEMPLATE: OnceLock<Piece> = OnceLock::new();
    TEMPLATE.get_or_init(|| {
        let density = WEIGHT / CONCRETE / (std::f32::consts::PI * 4.0 / 3.0 * RADIUS.powi(3));
        let mut piece = Piece::ball(RADIUS, MARGIN, CELL, density);
        piece.substance = Substance::IceCream;
        piece
    })
}

/// Points spread evenly through a scoop, relative to its centre.
fn samples() -> &'static [Vec3] {
    static SAMPLES: OnceLock<Vec<Vec3>> = OnceLock::new();
    SAMPLES.get_or_init(|| {
        let steps = (RADIUS / CELL) as i32;
        let line = || (-steps..=steps).map(|n| n as f32 * CELL);
        let points = line().flat_map(|x| line().flat_map(move |y| line().map(move |z| (x, y, z))));
        points
            .map(Vec3::from)
            .filter(|p| p.length() <= RADIUS)
            .collect()
    })
}

impl Body {
    pub fn is_scoop(&self) -> bool {
        self.part == Some(Part::Scoop)
    }
}

impl World {
    /// Moves a scoop through the air. Where it hits something, it goes in and becomes a body.
    pub fn advance_scoop(&mut self, scoop: &mut Scoop, dt: f32) {
        let strides = (scoop.velocity.length() * dt / STRIDE).ceil().max(1.0);
        let dt = dt / strides;
        for _ in 0..strides as u32 {
            if scoop.finished {
                return;
            }
            let before = scoop.position;
            fall(&mut scoop.position, &mut scoop.velocity, dt);
            let buried = self.share_inside(scoop.position);
            if buried >= STICKS_AT {
                self.add_scoop(scoop.position, scoop.velocity);
                scoop.finished = true;
            } else if buried < scoop.buried && scoop.buried >= GRAZES_AT {
                self.add_scoop(before, scoop.velocity);
                scoop.finished = true;
            }
            scoop.buried = buried;
            scoop.finished |= scoop.position.y < ABYSS;
        }
    }

    /// The share of a scoop's volume that would be inside other things.
    fn share_inside(&self, centre: Vec3) -> f32 {
        let near: Vec<&Body> = self
            .bodies
            .iter()
            .filter(|b| b.piece.distance(b.to_local(centre)) < RADIUS)
            .collect();
        if near.is_empty() && !self.touches_fixed(centre, RADIUS) {
            return 0.0;
        }
        let inside = |p: &&Vec3| {
            let p = centre + **p;
            self.touches_fixed(p, 0.0) || near.iter().any(|b| b.piece.distance(b.to_local(p)) < 0.0)
        };
        samples().iter().filter(inside).count() as f32 / samples().len() as f32
    }

    /// Whether the ground or an indestructible thing is closer to a point than this.
    pub(crate) fn touches_fixed(&self, p: Vec3, reach: f32) -> bool {
        (self.ground && p.y < reach) || self.solids.iter().any(|s| s.surface(p).0 < reach)
    }

    /// Whether a scoop, or what is left of it, still holds on to something indestructible.
    pub fn sticks_to_fixed(&self, scoop: &Body) -> bool {
        let points = scoop.piece.shell.iter().map(|&p| scoop.to_world(p));
        points.into_iter().any(|p| self.touches_fixed(p, 0.0))
    }

    /// Turns a scoop into a body, stuck to whatever it is in.
    fn add_scoop(&mut self, position: Vec3, velocity: Vec3) {
        let scoops = self.bodies.iter().filter(|b| b.is_scoop());
        let ids: Vec<u32> = scoops.map(|b| b.id).collect();
        if ids.len() >= MAX_SCOOPS
            && let Some(&oldest) = ids.iter().min()
        {
            self.remove(oldest);
        }

        let i = self.place(template().clone(), position, Quat::IDENTITY, false);
        let body = &mut self.bodies[i];
        body.tower = TOWER;
        body.part = Some(Part::Scoop);
        body.velocity = velocity;
        let id = body.id;
        let founded = self.sticks_to_fixed(&self.bodies[i]);
        self.bodies[i].founded = founded;
        self.changed.push(self.bodies[i].bounds());
        self.grip(i);
        self.disturbed.push(id);
    }

    pub(crate) fn remove(&mut self, id: u32) {
        if let Some(i) = self.bodies.iter().position(|b| b.id == id) {
            let body = self.bodies.swap_remove(i);
            self.changed.push(body.bounds());
            self.pass_on_welds(id, &[]);
        }
    }

    /// Welds a scoop to every body that it overlaps.
    fn grip(&mut self, index: usize) {
        let scoop = &self.bodies[index];
        let welds: Vec<Weld> = self
            .bodies
            .iter()
            .filter(|b| b.id != scoop.id && b.piece.distance(b.to_local(scoop.position)) < RADIUS)
            .filter_map(|other| {
                let points: Vec<[Vec3; 2]> = samples()
                    .iter()
                    .map(|&p| [p, other.to_local(scoop.to_world(p))])
                    .filter(|[p, q]| {
                        other.piece.distance(*q) <= 0.0
                            && scoop.piece.holds_at(*p)
                            && other.piece.holds_at(*q)
                    })
                    .collect();
                (!points.is_empty()).then(|| Weld::new([scoop.id, other.id], points))
            })
            .collect();
        self.welds.extend(welds);
    }

    /// Scoops that lost everything they were welded to may still be stuck in something else.
    pub fn renew_grips(&mut self) {
        let loose = |b: &Body| {
            b.is_scoop() && !b.founded && !self.welds.iter().any(|w| w.ids.contains(&b.id))
        };
        let loose: Vec<usize> = (0..self.bodies.len())
            .filter(|&i| loose(&self.bodies[i]))
            .collect();
        for i in loose {
            self.grip(i);
        }
    }

    /// Decides which cluster every scoop belongs to, once that is known for everything else, whose
    /// clusters are in `owners`. A scoop goes with what it is stuck in, or else stays on the ground, or
    /// else goes with the scoops it is stuck to.
    pub fn hang_scoops(&self, owners: &mut [u32]) {
        let bodies = &self.bodies;
        let index: HashMap<u32, usize> =
            bodies.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        // The other scoops that each one is stuck to, and its firmest hold on anything else.
        let mut beside: HashMap<usize, Vec<usize>> = HashMap::default();
        let mut firmest: HashMap<usize, (usize, usize)> = HashMap::default();
        for weld in &self.welds {
            let [Some(&a), Some(&b)] = weld.ids.map(|id| index.get(&id)) else {
                continue;
            };
            for (i, j) in [(a, b), (b, a)] {
                if !bodies[i].is_scoop() {
                    continue;
                }
                if bodies[j].is_scoop() {
                    beside.entry(i).or_default().push(j);
                } else {
                    let hold = firmest.entry(i).or_default();
                    *hold = (*hold).max((weld.strength(), j));
                }
            }
        }

        let mut found = vec![false; bodies.len()];
        let mut pending = Vec::new();
        let scoops: Vec<usize> = (0..bodies.len())
            .filter(|&i| bodies[i].is_scoop())
            .collect();
        for &i in &scoops {
            let owner = match firmest.get(&i) {
                Some(&(_, j)) => owners[j],
                None if bodies[i].founded => bodies[i].id,
                None => continue,
            };
            owners[i] = owner;
            found[i] = true;
            pending.push(i);
        }
        // Those on the ground come first, so that a pile stays there when a tower beside it falls.
        pending.sort_by_key(|&i| (owners[i] != bodies[i].id, bodies[i].id));
        let mut rest = scoops.into_iter();
        let mut next = 0;
        loop {
            if let Some(&i) = pending.get(next) {
                next += 1;
                for &j in beside.get(&i).into_iter().flatten() {
                    if !found[j] {
                        found[j] = true;
                        owners[j] = owners[i];
                        pending.push(j);
                    }
                }
            } else if let Some(i) = rest.by_ref().find(|&i| !found[i]) {
                // Nothing holds these, so one of them has to lead the others.
                owners[i] = bodies[i].id;
                found[i] = true;
                pending.push(i);
            } else {
                break;
            }
        }
    }

    /// Lets scoops sleep along with what they are stuck in. A tower of the first scene doesn't wake up
    /// for a bit of ice cream.
    pub fn rest_scoops(&mut self) {
        let asleep: HashMap<u32, bool> = self
            .bodies
            .iter()
            .filter(|b| !b.is_scoop())
            .map(|b| (b.id, b.asleep))
            .collect();
        for body in self.bodies.iter_mut().filter(|b| b.is_scoop()) {
            if asleep.get(&body.cluster) == Some(&true) {
                body.asleep = true;
                body.velocity = Vec3::ZERO;
                body.spin = Vec3::ZERO;
            }
        }
    }

    /// Squashes scoops between something heavy and whatever that is falling on, or they would prop it
    /// up. `contacts` are those that involve scoops. Returns whether there were any.
    pub fn squash(&mut self, contacts: &[Contact]) -> bool {
        if contacts.is_empty() {
            return false;
        }
        let mut masses: HashMap<u32, f32> = HashMap::default();
        for body in self.bodies.iter().filter(|b| !b.asleep) {
            *masses.entry(body.cluster).or_default() += body.piece.mass;
        }
        // Whether a body is pressing in this direction with enough weight behind it.
        let presses = |body: &Body, dir: Vec3, point: Vec3| {
            let mass = masses.get(&body.cluster).copied().unwrap_or(0.0);
            mass > SQUASHING_MASS && body.velocity_at(point).dot(dir) > SQUASHING_SPEED
        };
        let mut squashed: Vec<u32> = Vec::new();
        for contact in contacts {
            let a = &self.bodies[contact.a];
            let b = contact.b.map(|b| &self.bodies[b]);
            let pressed = presses(a, -contact.normal, contact.point)
                || b.is_some_and(|b| presses(b, contact.normal, contact.point));
            if pressed && self.closing_speed(contact) > SQUASHING_SPEED {
                let scoops = [Some(a), b].into_iter().flatten().filter(|b| b.is_scoop());
                squashed.extend(scoops.map(|b| b.id));
            }
        }
        squashed.sort_unstable();
        squashed.dedup();
        for &id in &squashed {
            if let Some(body) = self.bodies.iter().find(|b| b.id == id) {
                self.effects.push(Effect::Chip {
                    tower: Some(TOWER),
                    point: body.position,
                    out: Vec3::Y,
                    glass: true,
                });
            }
            self.remove(id);
        }
        !squashed.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        solid::{Solid, tests::box_triangles},
        structure::tests::{run, shoot, skyscraper},
    };

    const DT: f32 = 1.0 / 60.0;

    /// One tower whose front face is at z = 6.
    fn world() -> World {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 60.0, 12.0), 0.0);
        world
    }

    /// Lobs a scoop, follows it until it sticks, and returns the highest point it reached.
    fn lob(world: &mut World, from: Vec3, dir: Vec3) -> f32 {
        let mut scoop = Scoop::lob(from, dir.normalize());
        let mut top = from.y;
        while !scoop.finished() {
            world.advance_scoop(&mut scoop, DT);
            top = top.max(scoop.position.y);
        }
        world.step(DT);
        top
    }

    fn scoops(world: &World) -> Vec<&Body> {
        world.bodies.iter().filter(|b| b.is_scoop()).collect()
    }

    #[test]
    fn a_scoop_is_a_round_ball_of_200_kg() {
        let piece = template();
        assert!((piece.mass * CONCRETE / WEIGHT - 1.0).abs() < 0.05);
        let dir = Vec3::new(0.3, -0.7, 0.5).normalize();
        assert!((piece.distance(dir * 1.0)).abs() < 0.03);
    }

    #[test]
    fn aimed_at_45_degrees_it_peaks_50_m_up() {
        let mut world = World::default();
        let top = lob(&mut world, Vec3::Y * 20.0, Vec3::new(0.0, 1.0, -1.0));
        assert!((top - 70.0).abs() < 0.5, "{top}");
        // It lands on the ground and stays there.
        run(&mut world, 1.0);
        let [scoop] = scoops(&world)[..] else {
            panic!()
        };
        assert!(scoop.anchored && scoop.asleep);
        let height = scoop.position.y;
        assert!((0.0..0.35).contains(&height), "{height}");
    }

    #[test]
    fn it_sinks_in_by_30_percent_and_stays() {
        let mut world = world();
        lob(&mut world, Vec3::new(1.0, 30.0, 20.0), Vec3::NEG_Z);
        let [scoop] = scoops(&world)[..] else {
            panic!()
        };
        // That is 27 cm from the centre of the ball to the wall.
        let out = scoop.position.z - 6.0;
        assert!((0.1..0.35).contains(&out), "{out}");
        assert_eq!(scoop.cluster, 0);
        let before = scoop.position;
        run(&mut world, 3.0);
        assert_eq!(scoops(&world)[0].position, before);
        assert!(
            world.bodies.iter().all(|b| b.asleep),
            "it shouldn't wake a tower"
        );
    }

    #[test]
    fn grazing_a_corner_is_enough() {
        let mut world = world();
        lob(&mut world, Vec3::new(6.55, 30.0, 20.0), Vec3::NEG_Z);
        assert_eq!(scoops(&world)[0].cluster, 0);
        lob(&mut world, Vec3::new(8.0, 40.0, 20.0), Vec3::NEG_Z);
        assert!(scoops(&world)[1].founded, "a miss ends on the ground");
    }

    #[test]
    fn scoops_pile_up_on_each_other() {
        let mut world = world();
        for _ in 0..6 {
            lob(&mut world, Vec3::new(0.0, 30.0, 30.0), Vec3::NEG_Z);
        }
        let scoops = scoops(&world);
        assert_eq!(scoops.len(), 6);
        assert!(scoops.iter().all(|b| b.cluster == 0));
        let outermost = scoops.iter().map(|b| b.position.z).fold(0.0, f32::max);
        assert!(outermost > 10.0, "{outermost}");
    }

    #[test]
    fn a_pile_falls_when_its_hold_is_shot_away() {
        let mut world = world();
        for _ in 0..3 {
            lob(&mut world, Vec3::new(0.0, 30.0, 30.0), Vec3::NEG_Z);
        }
        // Past the outer scoops, through the innermost one and the wall behind it.
        let y = scoops(&world)
            .iter()
            .map(|b| b.position.y)
            .fold(0.0, f32::max);
        shoot(&mut world, Vec3::new(40.0, y, 5.0), Vec3::NEG_X);
        run(&mut world, 6.0);
        for scoop in scoops(&world) {
            assert!(scoop.position.y < 5.0, "still up at {}", scoop.position);
            assert!(scoop.position.y > -1.1, "sank to {}", scoop.position);
        }
    }

    #[test]
    fn scoops_go_along_with_a_falling_tower_and_do_not_hold_it_up() {
        let mut world = world();
        // One touches both the ground and the tower.
        lob(
            &mut world,
            Vec3::new(0.0, 1.5, 20.0),
            Vec3::new(0.0, 0.02, -1.0),
        );
        lob(&mut world, Vec3::new(0.0, 50.0, 20.0), Vec3::NEG_Z);
        for x in [-6.0, -1.5, 2.5] {
            shoot(&mut world, Vec3::new(x, 15.0, 80.0), Vec3::NEG_Z);
        }
        world.step(DT);
        let high = scoops(&world).into_iter().find(|b| b.position.y > 40.0);
        let id = high.unwrap().cluster;
        let top = world.bodies.iter().find(|b| b.id == id).unwrap();
        assert!(!top.is_scoop() && top.position.y > 20.0);
        run(&mut world, 20.0);
        let height = world
            .bodies
            .iter()
            .map(|b| b.bounds().1.y)
            .fold(0.0, f32::max);
        assert!(height < 35.0, "still {height} m tall");
    }

    #[test]
    fn it_sticks_to_buildings_and_to_what_cannot_be_destroyed() {
        let mut world = skyscraper();
        let count = world.bodies.len();
        lob(&mut world, Vec3::new(3.0, 60.0, 90.0), Vec3::NEG_Z);
        run(&mut world, 1.0);
        assert_eq!(world.bodies.len(), count + 1);
        assert!(scoops(&world)[0].anchored);
        assert!(world.bodies.iter().all(|b| b.anchored));

        let mut world = World::default();
        let wall = box_triangles(Vec3::new(-9.0, 0.0, 0.0), Vec3::new(9.0, 60.0, 5.0));
        world.solids.push(Solid::from_triangles(&wall).unwrap());
        lob(&mut world, Vec3::new(0.0, 30.0, 20.0), Vec3::NEG_Z);
        run(&mut world, 1.0);
        assert!(scoops(&world)[0].anchored && scoops(&world)[0].position.y > 25.0);
    }

    #[test]
    fn the_oldest_scoop_makes_room() {
        let mut world = World::default();
        for i in 0..MAX_SCOOPS + 5 {
            world.add_scoop(Vec3::new(i as f32 * 3.0, 0.2, 0.0), Vec3::ZERO);
        }
        assert_eq!(scoops(&world).len(), MAX_SCOOPS);
        assert!(world.bodies.iter().all(|b| b.id >= 5));
    }
}
