//! Ragdolls: figures of 17 limbs that hang together by links. Each limb is an ordinary body with a fine grid, so that
//! everything that carves, hits or pushes a building does the same to them, and limbs can be shot off.

use crate::boot::{self, SOLE};
use glam::{Quat, Vec3};
use sdfengine_core::{
    links::{Link, Member},
    physics::World,
    piece::Piece,
    props::{self, Prop},
    snow::Boot,
    substance::Substance,
};
use std::{f32::consts::PI, sync::Mutex};

/// The tower number of ragdolls, which decides their colour.
pub const DOLL: u32 = props::CRATE - 1;

/// The one of the ragdoll that a player becomes when knocked over. Each [`seat`](crate::lab::Lab::seat) has its own.
pub const fn fallen_player(seat: u32) -> u32 {
    DOLL - 1 - seat
}

/// What they are as [`Member`]s. The number of a whole one is the id that its chest had at first. A part is its place in
/// [`LIMBS`], and is as big as in there times the size.
pub const KIND: &str = "ragdoll";

/// Somewhat heavier than people are.
const DOLL_DENSITY: f32 = 0.45;
/// How far apart the grid nodes are, in metres.
const DOLL_CELL: f32 = 0.025;
/// Those of a hand are closer together by this much, as it is so thin.
const HAND_CELL: f32 = 0.6;
/// How tall [`LIMBS`] are together, in metres, and the steps in which other ragdolls differ from that.
pub const DOLL_HEIGHT: f32 = 2.0;
const HEIGHT_STEP: f32 = 0.25;
const LIMB: Prop = Prop {
    hole: 0.06,
    scrap: 0.0012,
    is_limb: true,
};
/// Half the width of a hand, half the length of its straight part, and how thick it is as a share of its width. It is
/// 19 cm long then.
const HAND_RADIUS: f32 = 0.05;
pub(crate) const HAND_HALF: f32 = 0.045;
const HAND_FLAT: f32 = 0.6;
/// From the wrist to the middle of the hand, in metres.
pub const PALM: f32 = 0.07;
/// Whatever cuts more than this away around a joint takes the limb off, in metres for a ragdoll of the usual size.
pub const NEAR: f32 = 0.012;

/// A limb of a ragdoll that stands with its arms stretched out to the sides and its palms down: a capsule, except for
/// the feet, which are the boots of `boot.rs`. That of a hand is flattened, and that of a shoulder just a ball.
pub struct Limb {
    /// The bone that it is in a humanoid rig, as Mixamo and many other tools call it.
    pub name: &'static str,
    /// Its middle, as seen from between the feet.
    pub at: Vec3,
    /// Zero for a boot.
    pub radius: f32,
    /// Half the length of its straight part.
    pub half: f32,
    /// How thick it is along its x axis, as a share of how wide it is along z.
    pub flat: f32,
    /// How far it is turned from upright about the z axis, in radians.
    pub lies: f32,
}

const fn limb(name: &'static str, at: [f32; 3], radius: f32, half: f32, lies: f32) -> Limb {
    Limb {
        name,
        at: Vec3::from_array(at),
        radius,
        half,
        flat: 1.0,
        lies: lies * PI,
    }
}

/// A hand, which is stretched out like its arm.
const fn hand(name: &'static str, x: f32) -> Limb {
    Limb {
        flat: HAND_FLAT,
        ..limb(name, [x, 1.575, 0.0], HAND_RADIUS, HAND_HALF, 0.5)
    }
}

const fn foot(name: &'static str, x: f32) -> Limb {
    let at = [x, boot::MIDDLE.y, boot::MIDDLE.z];
    limb(name, at, 0.0, 0.0, 0.0)
}

impl Limb {
    pub fn is_boot(&self) -> bool {
        self.radius == 0.0
    }

    /// In cubic metres.
    pub(crate) fn volume(&self) -> f32 {
        if self.is_boot() {
            return boot::VOLUME;
        }
        PI * self.radius * self.radius * self.flat * (2.0 * self.half + 4.0 / 3.0 * self.radius)
    }
}

/// Which limb of [`LIMBS`] is which, named like the bones of a humanoid rig: `SPINE2` is the chest, `UP_LEGS` are
/// the thighs and `LEGS` the shins. Of a pair, the right one comes first and has the lower x, as a ragdoll faces +z.
pub const SPINE2: usize = 0;
pub const HIPS: usize = 1;
pub const HEAD: usize = 2;
pub const ARMS: [usize; 2] = [3, 4];
pub const FORE_ARMS: [usize; 2] = [5, 6];
pub const UP_LEGS: [usize; 2] = [7, 8];
pub const LEGS: [usize; 2] = [9, 10];
pub const FEET: [usize; 2] = [11, 12];
pub const SHOULDERS: [usize; 2] = [13, 14];
pub const HANDS: [usize; 2] = [15, 16];

/// A figure that is [`DOLL_HEIGHT`] tall.
pub const LIMBS: [Limb; 17] = [
    limb("Spine2", [0.0, 1.42, 0.0], 0.165, 0.11, 0.0),
    limb("Hips", [0.0, 1.11, 0.0], 0.155, 0.055, 0.5),
    limb("Head", [0.0, 1.835, 0.0], 0.13, 0.035, 0.0),
    limb("RightArm", [-0.395, 1.575, 0.0], 0.06, 0.13, 0.5),
    limb("LeftArm", [0.395, 1.575, 0.0], 0.06, 0.13, 0.5),
    limb("RightForeArm", [-0.715, 1.575, 0.0], 0.055, 0.13, 0.5),
    limb("LeftForeArm", [0.715, 1.575, 0.0], 0.055, 0.13, 0.5),
    limb("RightUpLeg", [-0.12, 0.765, 0.0], 0.085, 0.175, 0.0),
    limb("LeftUpLeg", [0.12, 0.765, 0.0], 0.085, 0.175, 0.0),
    limb("RightLeg", [-0.12, 0.3, 0.0], 0.07, 0.16, 0.0),
    limb("LeftLeg", [0.12, 0.3, 0.0], 0.07, 0.16, 0.0),
    foot("RightFoot", -0.12),
    foot("LeftFoot", 0.12),
    limb("RightShoulder", [-0.23, 1.575, 0.0], 0.09, 0.0, 0.0),
    limb("LeftShoulder", [0.23, 1.575, 0.0], 0.09, 0.0, 0.0),
    hand("RightHand", -0.88 - PALM),
    hand("LeftHand", 0.88 + PALM),
];

/// The eyes, as seen from the middle of the head of somebody who faces +z, and their radius. In metres for the
/// usual size.
pub const EYES: [Vec3; 2] = [Vec3::new(-0.05, 0.04, 0.112), Vec3::new(0.05, 0.04, 0.112)];
pub const EYE_RADIUS: f32 = 0.028;

/// Where two limbs meet, and how far they bend about x, y and z, in radians.
pub(crate) struct Joint {
    pub limbs: [usize; 2],
    pub at: [f32; 3],
    pub limits: [[f32; 2]; 3],
}

const fn joint(limbs: [usize; 2], at: [f32; 3], limits: [[f32; 2]; 3]) -> Joint {
    Joint { limbs, at, limits }
}

const SHOULDER: [[f32; 2]; 3] = [[-1.4, 1.4], [-1.2, 1.2], [-1.4, 1.4]];
/// Shoulders give way a little, as if there were a collarbone.
const COLLAR: [[f32; 2]; 3] = [[-0.15, 0.15], [-0.15, 0.15], [-0.15, 0.15]];
/// So far that a hand can lie flat on the ground whichever way the forearm comes down, as that doesn't twist by itself.
const WRIST: [[f32; 2]; 3] = [[-1.7, 1.7], [-1.7, 1.7], [-1.7, 1.7]];
const KNEE: [[f32; 2]; 3] = [[0.0, 2.2], [-0.05, 0.05], [-0.05, 0.05]];
/// The toes go down further than up.
const ANKLE: [[f32; 2]; 3] = [[-0.8, 1.3], [-0.2, 0.2], [-0.2, 0.2]];

pub(crate) const JOINTS: [Joint; 16] = [
    joint(
        [SPINE2, HIPS],
        [0.0, 1.245, 0.0],
        [[-0.4, 0.8], [-1.5, 1.5], [-0.3, 0.3]],
    ),
    joint(
        [SPINE2, HEAD],
        [0.0, 1.69, 0.0],
        [[-0.6, 0.6], [-1.5, 1.5], [-0.4, 0.4]],
    ),
    joint([SPINE2, SHOULDERS[0]], [-0.16, 1.575, 0.0], COLLAR),
    joint([SPINE2, SHOULDERS[1]], [0.16, 1.575, 0.0], COLLAR),
    joint([SHOULDERS[0], ARMS[0]], [-0.23, 1.575, 0.0], SHOULDER),
    joint([SHOULDERS[1], ARMS[1]], [0.23, 1.575, 0.0], SHOULDER),
    joint(
        [ARMS[0], FORE_ARMS[0]],
        [-0.56, 1.575, 0.0],
        [[-0.1, 0.1], [0.0, 2.3], [-0.1, 0.1]],
    ),
    joint(
        [ARMS[1], FORE_ARMS[1]],
        [0.56, 1.575, 0.0],
        [[-0.1, 0.1], [-2.3, 0.0], [-0.1, 0.1]],
    ),
    joint([FORE_ARMS[0], HANDS[0]], [-0.88, 1.575, 0.0], WRIST),
    joint([FORE_ARMS[1], HANDS[1]], [0.88, 1.575, 0.0], WRIST),
    joint(
        [HIPS, UP_LEGS[0]],
        [-0.12, 1.02, 0.0],
        [[-1.8, 0.4], [-0.4, 0.4], [-0.5, 0.2]],
    ),
    joint(
        [HIPS, UP_LEGS[1]],
        [0.12, 1.02, 0.0],
        [[-1.8, 0.4], [-0.4, 0.4], [-0.2, 0.5]],
    ),
    joint([UP_LEGS[0], LEGS[0]], [-0.12, 0.52, 0.0], KNEE),
    joint([UP_LEGS[1], LEGS[1]], [0.12, 0.52, 0.0], KNEE),
    joint([LEGS[0], FEET[0]], [-0.12, boot::ANKLE.y, 0.0], ANKLE),
    joint([LEGS[1], FEET[1]], [0.12, boot::ANKLE.y, 0.0], ANKLE),
];

/// From the middle of a boot to where the ankle is.
fn to_ankle(limb: usize) -> Vec3 {
    boot::ANKLE.with_x(LIMBS[limb].at.x) - LIMBS[limb].at
}

/// The boot that is this limb of a ragdoll, from the middle of the limb and how that is turned.
pub fn boot_of(limb: usize, at: Vec3, turn: Quat, size: f32) -> Boot {
    Boot {
        sole: &SOLE,
        ankle: at + turn * to_ankle(limb) * size,
        turn,
        size,
    }
}

/// How tall and heavy a ragdoll is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Build {
    /// In metres. It is rounded to steps of 25 cm, so that ragdolls can share their grids.
    pub height: f32,
    /// Where 1 is concrete.
    pub density: f32,
}

impl Build {
    /// How many times bigger than [`LIMBS`] it is.
    fn size(&self) -> f32 {
        let steps = (self.height / HEIGHT_STEP).round().max(1.0);
        steps * HEIGHT_STEP / DOLL_HEIGHT
    }
}

impl Default for Build {
    fn default() -> Self {
        Self {
            height: DOLL_HEIGHT,
            density: DOLL_DENSITY,
        }
    }
}

/// How heavy ragdolls are, where 1 is concrete.
pub const USUAL_DOLL_DENSITY: f32 = DOLL_DENSITY;

/// How much a ragdoll with the density of concrete weighs, where 1 is a cubic metre of it.
pub fn doll_volume() -> f32 {
    LIMBS.iter().map(Limb::volume).sum()
}

/// A boot for somebody who is this many times bigger than usual.
fn boot_piece(size: f32, cell: f32) -> Piece {
    let middle = (boot::LOW + boot::HIGH) * 0.5;
    let box_size = (boot::HIGH - boot::LOW) * size + 4.0 * cell;
    let mut piece = Piece::with_cell(box_size, cell);
    piece.carve_everywhere(|p| -size * boot::distance(p / size + middle));
    piece
}

/// A capsule along y that is thinner along x, for somebody who is this many times bigger than usual.
fn flat_piece(limb: &Limb, size: f32, cell: f32) -> Piece {
    let (wide, half) = (limb.radius * size, limb.half * size);
    let radii = Vec3::new(wide * limb.flat, wide, wide);
    let box_size = (radii + Vec3::Y * half) * 2.0 + 4.0 * cell;
    let mut piece = Piece::with_cell(box_size, cell);
    piece.carve_everywhere(|p| {
        let p = p.with_y(p.y - p.y.clamp(-half, half));
        // Close to the distance to an ellipsoid, and exact on its surface.
        let (near, steep) = ((p / radii).length(), (p / (radii * radii)).length());
        if steep < 1e-6 {
            return radii.x;
        }
        near * (1.0 - near) / steep
    });
    piece
}

/// The limbs, each with its middle as its origin. All ragdolls of the same size share their grids.
pub(crate) fn limb_pieces(size: f32) -> Vec<Piece> {
    static KNOWN: Mutex<Vec<(f32, Vec<Piece>)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, pieces)) = known.iter().find(|(s, _)| *s == size) {
        return pieces.clone();
    }
    let pieces: Vec<Piece> = {
        // Bigger ones have more cells, but not as many as if those stayed the same.
        let cell = DOLL_CELL * size.sqrt();
        let make = |limb: &Limb| {
            let mut piece = if limb.is_boot() {
                boot_piece(size, cell)
            } else if limb.flat < 1.0 {
                flat_piece(limb, size, cell * HAND_CELL)
            } else {
                Piece::capsule(limb.radius * size, limb.half * size, 2.0 * cell, cell)
            };
            (piece.density, piece.substance) = (DOLL_DENSITY, Substance::Wood);
            piece.recentre();
            // Cuts look different from the outside, and bleed. See `blood.rs`.
            piece.keep_skin();
            piece
        };
        LIMBS.iter().map(make).collect()
    };
    known.push((size, pieces.clone()));
    pieces
}

/// What a [`World`] can do with ragdolls.
pub trait Ragdolls {
    /// Somebody without any strength, 2 m tall, who stands at `feet`. Returns the ids of their
    /// [limbs](LIMBS). `tower` is [`DOLL`] or that of a [`fallen_player`].
    fn add_doll(&mut self, feet: Vec3, turn: Quat, tower: u32, velocity: Vec3) -> Vec<u32>;

    /// The same for somebody of another height and weight.
    fn add_doll_of(
        &mut self,
        build: Build,
        feet: Vec3,
        turn: Quat,
        tower: u32,
        velocity: Vec3,
    ) -> Vec<u32>;

    /// The eyes that ragdolls have, as far as there is still some head behind them: the body and which of
    /// [`EYES`] it is, its middle and its radius. `players` are the heads of those players who fell.
    fn eyes(&self, players: &[u32]) -> Vec<(u32, usize, Vec3, f32)>;

    /// Lets everything that is left of a ragdoll fade, also what was cut off it, and its blood.
    fn bury(&mut self, doll: u32);
}

impl Ragdolls for World {
    fn add_doll(&mut self, feet: Vec3, turn: Quat, tower: u32, velocity: Vec3) -> Vec<u32> {
        self.add_doll_of(Build::default(), feet, turn, tower, velocity)
    }

    fn add_doll_of(
        &mut self,
        build: Build,
        feet: Vec3,
        turn: Quat,
        tower: u32,
        velocity: Vec3,
    ) -> Vec<u32> {
        let upright = |limb: &Limb| Quat::from_rotation_z(limb.lies);
        let size = build.size();
        let pieces = limb_pieces(size);
        let ids: Vec<u32> = (LIMBS.iter().zip(&pieces))
            .map(|(limb, piece)| {
                let mut piece = piece.clone();
                let (at, turn) = (feet + turn * limb.at * size, turn * upright(limb));
                piece.set_density(build.density);
                self.add_prop(piece, at, turn, tower, LIMB, velocity)
            })
            .collect();
        if tower == DOLL {
            for (limb, &id) in ids.iter().enumerate() {
                let part = Member {
                    kind: KIND,
                    whole: ids[SPINE2],
                    part: limb,
                    at: Vec3::ZERO,
                    turn: Quat::IDENTITY,
                    size,
                    fades: false,
                    sticks: true,
                    sole: FEET.contains(&limb).then(|| (&SOLE, to_ankle(limb))),
                };
                self.members.insert(id, part);
            }
        }
        for joint in &JOINTS {
            // Both ends are upright where the doll stands, whichever way the limbs lie.
            let place = |n: usize| {
                let back = upright(&LIMBS[n]).inverse();
                let from_middle = Vec3::from_array(joint.at) - LIMBS[n].at;
                (back * from_middle * size, back)
            };
            let places = joint.limbs.map(place);
            let gap = |side: usize| {
                let piece = &pieces[joint.limbs[side]];
                piece.distance(places[side].0).max(0.0)
            };
            self.links.push(Link {
                ids: joint.limbs.map(|n| ids[n]),
                places,
                gaps: [gap(0), gap(1)],
                near: NEAR * size,
                limits: joint.limits,
            });
        }
        ids
    }

    fn eyes(&self, players: &[u32]) -> Vec<(u32, usize, Vec3, f32)> {
        let mut eyes = Vec::new();
        for body in self.bodies.iter().filter(|b| b.is_limb()) {
            let (size, shift) = match self.members.get(&body.id) {
                Some(part) if part.part == HEAD => (part.size, part.at),
                None if players.contains(&body.id) => (1.0, Vec3::ZERO),
                _ => continue,
            };
            for (n, eye) in EYES.into_iter().enumerate() {
                let place = |eye: Vec3| (eye * size - shift) * body.scale;
                let behind = place(eye.with_z(eye.z - EYE_RADIUS));
                if body.piece.distance(behind) < 0.0 {
                    let radius = EYE_RADIUS * size * body.scale;
                    eyes.push((body.id, n, body.to_world(place(eye)), radius));
                }
            }
        }
        eyes
    }

    fn bury(&mut self, doll: u32) {
        let is_of_it = |part: &Member| part.kind == KIND && part.whole == doll;
        for part in self.members.values_mut().filter(|part| is_of_it(part)) {
            part.fades = true;
        }
        let members = &self.members;
        let is_limb = |id: &u32| members.get(id).is_some_and(is_of_it);
        // What shrinks doesn't hold together.
        self.links.retain(|link| !link.ids.iter().any(is_limb));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::{
        bullets::Hole,
        saber::{Blade, Slash},
    };

    const DT: f32 = 1.0 / 60.0;
    const IN_LIMBS: f32 = 0.05;

    fn run(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            world.step(DT);
        }
    }

    /// Half a turn from the left to the right, in as many steps as in the game.
    fn swing(world: &mut World, at: Vec3) {
        let blade = |n: usize| {
            let angle = (n as f32 * 10.0 - 90.0).to_radians();
            let dir = Vec3::new(
                sdfengine_core::maths::sin(angle),
                0.0,
                -sdfengine_core::maths::cos(angle),
            );
            Blade {
                hilt: at + dir * 0.6,
                dir,
                length: 2.0,
                thickness: 0.1,
                in_limbs: IN_LIMBS,
            }
        };
        for n in 0..18 {
            let (from, to) = (blade(n), blade(n + 1));
            world.slash(&Slash { from, to });
        }
    }

    #[test]
    fn a_blade_cuts_it_with_a_slot_as_thin_as_itself() {
        let mut world = World::default();
        world.add_doll(Vec3::new(0.0, 0.0, -1.5), Quat::IDENTITY, DOLL, Vec3::ZERO);
        let mass = |world: &World| world.bodies.iter().map(|b| b.piece.mass).sum::<f32>();
        let before = mass(&world);
        // Through both thighs.
        swing(&mut world, Vec3::Y * 0.76);
        assert_eq!(world.bodies.len(), LIMBS.len() + 2);
        let lost = (before - mass(&world)) / 0.45;
        let expected = 2.0 * std::f32::consts::PI * 0.085 * 0.085 * IN_LIMBS;
        assert!((lost / expected - 1.0).abs() < 0.3, "{lost} of {expected}");
        assert_eq!(world.links.len(), JOINTS.len());
    }

    #[test]
    fn a_doll_loses_what_is_shot_off_and_comes_to_rest() {
        let mut world = World::default();
        let limbs = world.add_doll(Vec3::Y * 0.02, Quat::IDENTITY, DOLL, Vec3::ZERO);
        assert_eq!(world.links.len(), JOINTS.len());
        // Three rounds next to each other through the middle of the right upper arm.
        let arm = LIMBS[ARMS[1]].at;
        for up in [-0.05, 0.0, 0.05] {
            let from = Vec3::new(arm.x, arm.y + up, 5.0);
            let mut bullet = world.launch_bullet(from, Vec3::NEG_Z, 50.0, Hole::default());
            while !bullet.finished() {
                world.advance_bullet(&mut bullet, 1.0);
            }
        }
        // Both halves of the arm are still there, and each holds on to its end.
        assert_eq!(world.bodies.len(), LIMBS.len() + 1);
        assert_eq!(world.links.len(), JOINTS.len());
        run(&mut world, 12.0);
        // Everything that the chest is still joined to.
        let mut seen = vec![limbs[SPINE2]];
        let mut next = 0;
        while let Some(&id) = seen.get(next) {
            let more: Vec<u32> = world.linked_to(id).filter(|n| !seen.contains(n)).collect();
            seen.extend(more);
            next += 1;
        }
        assert!(seen.contains(&limbs[HEAD]));
        assert!(!seen.contains(&limbs[FORE_ARMS[1]]));
        for body in &world.bodies {
            let at = body.position;
            assert!(at.y > 0.0 && at.y < 0.6, "at {at}");
            // The part that was shot off slides for a few metres after it lands.
            assert!(at.with_y(0.0).length() < 4.5, "at {at}");
            assert!(body.asleep, "{} {}", body.velocity, body.spin);
        }
    }
}
