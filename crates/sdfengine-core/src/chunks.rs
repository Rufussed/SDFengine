//! Loose chunks that fly off where something breaks: small solids with six uneven sides, shaped after what they
//! broke out of. They tumble, bounce, come to rest and shrink away.
//!
//! They only look like debris. Nothing in the physics feels them, and they don't feel each other. The debris
//! that does count is made of pieces, see `piece.rs`.

use crate::{
    maths,
    physics::{Body, Effect, World},
    random::Random,
    solid::Solid,
    substance::Substance,
    surface_style::SurfaceStyle,
};
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::TAU;

/// How many chunks a hit makes for each square metre of surface that it lays open, and at least and at most.
const PER_AREA: f32 = 1.0;
const LEAST: usize = 5;
pub const MOST: usize = 20;
/// How many there can be at once.
const MAX_CHUNKS: usize = 300;
/// How long they last, in seconds, and how much of that they spend shrinking.
const LIFE: (f32, f32) = (4.0, 7.0);
const SHRINKING: f32 = 0.8;
/// The length of a chunk from a hole or a crack of 1 m in radius, in metres, and the power of the radius that it
/// grows with. Bits of up to a few cubic metres don't become pieces, so these can be big.
const LENGTH: f32 = 0.5;
const GROWTH: f32 = 0.6;
/// The most of a radius that counts for that, in metres.
const WIDEST: f32 = 3.0;
const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
/// Chunks that start deeper than this inside something are left out, in metres.
const TOO_DEEP: f32 = 2.0;
/// Below this speed, in metres per second, a chunk that touches something comes to rest.
const REST_SPEED: f32 = 0.7;
/// How often one that rests looks whether there is still something below it, in seconds.
const LOOK_AGAIN: f32 = 0.2;

/// The number of chunks for a hit that lays open so many square metres.
pub fn count_for(exposed: f32) -> usize {
    ((exposed * PER_AREA) as usize).clamp(LEAST, MOST)
}

/// What decides the shape of the chunks that come out of something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Makeup {
    pub substance: Substance,
    /// That of its inside.
    pub style: SurfaceStyle,
}

impl Makeup {
    /// Whether the edges between the sides show. Broken glass always has sharp ones, like its cuts.
    fn is_sharp(self) -> bool {
        self.style != SurfaceStyle::Smooth || self.substance == Substance::Glass
    }

    /// How long, high and wide a chunk is, where the longest side is 1, and how much its far end is squeezed
    /// to a point. The first of each pair is the least, and the second the most.
    fn proportions(self) -> ([(f32, f32); 3], (f32, f32)) {
        match (self.substance, self.style) {
            (Substance::Glass, _) => ([(1.0, 1.0), (0.10, 0.18), (0.4, 0.9)], (0.6, 0.95)),
            (Substance::Wood, _) => ([(1.3, 1.9), (0.12, 0.25), (0.15, 0.35)], (0.2, 0.8)),
            (_, SurfaceStyle::Jagged) => ([(1.0, 1.0), (0.3, 0.6), (0.4, 0.8)], (0.5, 0.9)),
            (Substance::Iron, _) => ([(0.8, 0.8), (0.2, 0.4), (0.4, 0.8)], (0.0, 0.3)),
            (Substance::Concrete | Substance::Snow | Substance::Sand, _) => {
                ([(1.0, 1.0), (0.5, 0.9), (0.6, 1.0)], (0.0, 0.4))
            }
        }
    }

    /// The share of its speed that a chunk keeps when it bounces.
    fn bounce(self) -> f32 {
        match self.substance {
            Substance::Glass => 0.3,
            Substance::Concrete => 0.25,
            Substance::Wood => 0.4,
            Substance::Iron => 0.35,
            Substance::Snow | Substance::Sand => 0.02,
        }
    }
}

/// The corners of each side, counterclockwise when seen from outside. Bits 0, 1 and 2 of a corner's number say on
/// which side of the middle it is along x, y and z.
const SIDES: [[usize; 4]; 6] = [
    [0, 4, 6, 2],
    [1, 3, 7, 5],
    [0, 1, 5, 4],
    [2, 6, 7, 3],
    [0, 2, 3, 1],
    [4, 5, 7, 6],
];

/// The corners of the two triangles of a side, as places in [`SIDES`].
const TRIANGLES: [usize; 6] = [0, 1, 2, 0, 2, 3];

struct Chunk {
    tower: u32,
    bounce: f32,
    /// Relative to its middle.
    corners: [Vec3; 8],
    /// The way out at each corner, if light rolls over its edges.
    normals: Option<[Vec3; 8]>,
    /// Half its size along each of its axes.
    half: Vec3,
    position: Vec3,
    rotation: Quat,
    velocity: Vec3,
    /// The axis it turns around, times radians per second.
    spin: Vec3,
    /// Where it broke out. Patterns and images continue from there.
    origin: Vec3,
    age: f32,
    life: f32,
    /// Seconds until it looks for something below it again, if it rests.
    resting: Option<f32>,
}

impl Chunk {
    /// How much of its size is left.
    fn scale(&self) -> f32 {
        ((self.life - self.age) / SHRINKING).clamp(0.0, 1.0)
    }

    /// How far it reaches from its middle in some direction, about.
    fn reach(&self, dir: Vec3) -> f32 {
        let along = self.rotation.inverse() * dir;
        (along * self.half).length() * self.scale()
    }

    /// Turns the flattest side that nearly faces the surface below towards that.
    fn lie_down(&mut self, normal: Vec3, share: f32) {
        let up = self.rotation.inverse() * normal;
        // Flat things lie on their big sides.
        let axis = (up.abs() / self.half).max_position();
        let mut side = Vec3::ZERO;
        side[axis] = up[axis].signum();
        let turn = Quat::from_rotation_arc(self.rotation * side, normal);
        self.rotation = (Quat::IDENTITY.slerp(turn, share) * self.rotation).normalize();
    }
}

/// Vertices for the renderer, in the world. Every three make a triangle.
#[derive(Default)]
pub struct Vertices {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Where each point was before its chunk broke out, for patterns and images.
    pub patterns: Vec<[f32; 3]>,
    /// How its chunk is turned, as a quaternion.
    pub rotations: Vec<[f32; 4]>,
}

/// All loose chunks.
#[derive(Default)]
pub struct Chunks {
    chunks: Vec<Chunk>,
    random: Random,
}

impl Chunks {
    pub fn clear(&mut self) {
        self.chunks.clear();
    }

    /// The numbers of the towers that they come from, each once.
    pub fn towers(&self) -> Vec<u32> {
        let mut towers: Vec<u32> = self.chunks.iter().map(|chunk| chunk.tower).collect();
        towers.sort_unstable();
        towers.dedup();
        towers
    }

    /// Adds the chunks for something that happened to a tower that is made like this.
    pub fn burst(&mut self, effect: &Effect, makeup: Makeup) {
        match *effect {
            Effect::Glass {
                tower,
                point,
                out,
                radius,
                speed,
                chunks,
            } => self.add(tower, makeup, chunks, radius, |random| {
                let side = random.in_ball().reject_from(out) * radius * 0.8;
                let away = out * speed * random.range(0.2, 0.6);
                (
                    point + side + out * 0.3,
                    away + side + random.in_ball() * 3.0,
                )
            }),
            Effect::Crack {
                tower,
                point,
                normal,
                reach,
                chunks,
            } => {
                let (u, v) = normal.any_orthonormal_pair();
                self.add(tower, makeup, chunks, reach, |random| {
                    let angle = random.range(0.0, TAU);
                    let out = u * maths::cos(angle) + v * maths::sin(angle);
                    let velocity = out * random.range(1.5, 5.0) + random.in_ball() * 2.0;
                    (point + out * reach * random.range(0.9, 1.15), velocity)
                });
            }
            Effect::Slam {
                tower,
                point,
                normal,
                chunks,
                ..
            } => {
                let (u, v) = normal.any_orthonormal_pair();
                self.add(tower, makeup, chunks, 2.0, |random| {
                    let angle = random.range(0.0, TAU);
                    let away = u * maths::cos(angle) + v * maths::sin(angle);
                    let velocity = away * random.range(2.0, 9.0) + normal * random.range(1.0, 5.0);
                    (
                        point + away * random.range(0.5, 3.0) + normal * 0.5,
                        velocity,
                    )
                });
            }
            Effect::Chip {
                tower: Some(tower),
                point,
                out,
                chunks,
                ..
            } => self.add(tower, makeup, chunks, 0.3, |random| {
                let velocity = (out + random.in_ball() * 0.7) * random.range(2.0, 7.0);
                (point + out * 0.15 + random.in_ball() * 0.15, velocity)
            }),
            Effect::Chip { tower: None, .. }
            | Effect::Thud { .. }
            | Effect::Spray { .. }
            | Effect::Blaze { .. }
            | Effect::Steam { .. }
            | Effect::Spark { .. } => {}
        }
    }

    /// Adds up to `count` chunks. `radius` is that of the hole, and `place` comes up with a position and a velocity.
    fn add(
        &mut self,
        tower: u32,
        makeup: Makeup,
        count: usize,
        radius: f32,
        mut place: impl FnMut(&mut Random) -> (Vec3, Vec3),
    ) {
        let random = &mut self.random;
        for _ in 0..count.min(MAX_CHUNKS - self.chunks.len()) {
            let (position, velocity) = place(random);
            // Many small ones, and a few big ones.
            let vary = 0.5 + 1.3 * maths::powi(random.range(0.0, 1.0), 2);
            let length = LENGTH * maths::powf(radius.min(WIDEST), GROWTH) * vary;
            let (corners, half) = shape(random, makeup, length);
            // Small ones spin faster.
            let spin = random.in_ball() * (4.0 / length.max(0.1)).min(25.0);
            self.chunks.push(Chunk {
                tower,
                bounce: makeup.bounce(),
                normals: (!makeup.is_sharp()).then(|| rounded_normals(&corners)),
                corners,
                half,
                position,
                rotation: Quat::from_scaled_axis(random.in_ball() * TAU),
                velocity,
                spin,
                origin: position,
                age: 0.0,
                life: random.range(LIFE.0, LIFE.1),
                resting: None,
            });
        }
    }

    pub fn step(&mut self, dt: f32, world: &World) {
        if self.chunks.is_empty() {
            return;
        }
        let around = Surroundings::of(&self.chunks, world);
        self.chunks.retain_mut(|chunk| {
            let is_new = chunk.age == 0.0;
            chunk.age += dt;
            if let Some(wait) = &mut chunk.resting {
                *wait -= dt;
                if *wait > 0.0 {
                    return chunk.age < chunk.life;
                }
            } else {
                chunk.velocity += GRAVITY * dt;
                chunk.position += chunk.velocity * dt;
                chunk.rotation =
                    (Quat::from_scaled_axis(chunk.spin * dt) * chunk.rotation).normalize();
            }

            // One that rests has to find what it lies on, although it was pushed out of that.
            let spare = if chunk.resting.is_some() { 0.05 } else { 0.0 };
            let touch =
                |dir: Vec3| around.surface_at(chunk.position + dir * (chunk.reach(dir) + spare));
            // What is below it, or else what it flies into.
            let fast = chunk.velocity.length() > 3.0;
            let below = touch(Vec3::NEG_Y);
            let ahead = || fast.then(|| touch(chunk.velocity.normalize())).flatten();
            let Some((depth, normal)) = below.or_else(ahead) else {
                chunk.resting = None;
                return chunk.age < chunk.life;
            };
            if is_new && depth > TOO_DEEP {
                return false;
            }
            chunk.position += normal * (depth - spare).max(0.0);
            if chunk.resting.is_some() {
                chunk.resting = Some(LOOK_AGAIN);
                return chunk.age < chunk.life;
            }
            let into = chunk.velocity.dot(normal).min(0.0);
            let along = chunk.velocity - normal * into;
            chunk.velocity = along * 0.7 - normal * into * chunk.bounce;
            // It rolls the way it goes.
            let roll = normal.cross(along) / chunk.half.max_element().max(0.05);
            chunk.spin = (chunk.spin * 0.4 + roll * 0.5).clamp_length_max(25.0);
            if normal.y > 0.5 && chunk.velocity.length() < 3.0 {
                chunk.lie_down(normal, 0.35);
                if chunk.velocity.length() < REST_SPEED {
                    chunk.lie_down(normal, 1.0);
                    chunk.velocity = Vec3::ZERO;
                    chunk.spin = Vec3::ZERO;
                    chunk.resting = Some(0.0);
                }
            }
            chunk.age < chunk.life
        });
    }

    /// The triangles of all chunks from towers that `wanted` picks.
    pub fn vertices(&self, wanted: impl Fn(u32) -> bool) -> Vertices {
        let mut out = Vertices::default();
        for chunk in self.chunks.iter().filter(|chunk| wanted(chunk.tower)) {
            let turn = Mat3::from_quat(chunk.rotation);
            let scale = chunk.scale();
            for side in SIDES {
                for triangle in TRIANGLES.map(|n| side[n]).chunks_exact(3) {
                    let [a, b, c] = [0, 1, 2].map(|n| chunk.corners[triangle[n]]);
                    let flat = (b - a).cross(c - a).normalize_or(Vec3::Y);
                    for &corner in triangle {
                        let at = chunk.corners[corner];
                        let normal = chunk.normals.map_or(flat, |normals| normals[corner]);
                        let position = chunk.position + turn * at * scale;
                        out.positions.push(position.to_array());
                        out.normals.push((turn * normal).to_array());
                        out.patterns.push((chunk.origin + at).to_array());
                        out.rotations.push(chunk.rotation.to_array());
                    }
                }
            }
        }
        out
    }
}

/// The corners of a new chunk, and half its size along each axis.
fn shape(random: &mut Random, makeup: Makeup, length: f32) -> ([Vec3; 8], Vec3) {
    let (sizes, squeeze) = makeup.proportions();
    let half = Vec3::from(sizes.map(|(least, most)| random.range(least, most))) * length * 0.5;
    let squeezed = 1.0 - random.range(squeeze.0, squeeze.1);
    let corners = std::array::from_fn(|corner| {
        // Each corner sits somewhere else, so all edges have their own length.
        let mut along = |axis: usize, least: f32| {
            let side = if corner >> axis & 1 == 1 { 1.0 } else { -1.0 };
            side * random.range(least, 1.0)
        };
        let at = Vec3::new(along(0, 0.6), along(1, 0.5), along(2, 0.5));
        let taper = if at.x > 0.0 { squeezed } else { 1.0 };
        at * Vec3::new(1.0, taper, taper) * half
    });
    (corners, half * 0.85)
}

/// The way out at each corner: the average of the sides that meet there.
fn rounded_normals(corners: &[Vec3; 8]) -> [Vec3; 8] {
    let mut normals = [Vec3::ZERO; 8];
    for side in SIDES {
        let [a, b, c, d] = side.map(|corner| corners[corner]);
        let normal = (c - a).cross(d - b).normalize_or_zero();
        for corner in side {
            normals[corner] += normal;
        }
    }
    normals.map(|normal| normal.normalize_or(Vec3::Y))
}

/// What the chunks could touch in this step.
struct Surroundings<'a> {
    ground: bool,
    solids: Vec<&'a Solid>,
    /// Each with a ball around it, as its centre and its squared radius.
    bodies: Vec<(&'a Body, Vec3, f32)>,
}

impl<'a> Surroundings<'a> {
    fn of(chunks: &[Chunk], world: &'a World) -> Self {
        /// Further than a chunk reaches and moves in one step.
        const MARGIN: f32 = 3.0;
        let places = || chunks.iter().map(|chunk| chunk.position);
        let lo = places().fold(Vec3::INFINITY, Vec3::min) - MARGIN;
        let hi = places().fold(Vec3::NEG_INFINITY, Vec3::max) + MARGIN;
        let near = |(other_lo, other_hi): (Vec3, Vec3)| {
            lo.cmple(other_hi).all() && other_lo.cmple(hi).all()
        };
        let bodies = world.bodies.iter().filter(|body| near(body.bounds()));
        Self {
            ground: world.ground,
            solids: (world.solids.iter())
                .filter(|solid| near((solid.min, solid.max)))
                .collect(),
            bodies: bodies
                .map(|body| {
                    let centre = body.to_world(body.piece.box_centre());
                    (body, centre, body.piece.size().length_squared() * 0.25)
                })
                .collect(),
        }
    }

    /// The same as [`World::surface_at`], but quicker.
    fn surface_at(&self, point: Vec3) -> Option<(f32, Vec3)> {
        if self.ground && point.y < 0.0 {
            return Some((-point.y, Vec3::Y));
        }
        let in_solid = self.solids.iter().find_map(|solid| {
            let (distance, normal) = solid.surface(point);
            (distance < 0.0).then_some((-distance, normal))
        });
        in_solid.or_else(|| {
            let mut near = (self.bodies.iter())
                .filter(|(_, centre, reach)| centre.distance_squared(point) < *reach);
            near.find_map(|(body, ..)| {
                let (depth, normal) = body.piece.penetration(body.to_local(point))?;
                Some((depth, body.rotation * normal))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bullets::Hole;

    const CONCRETE: Makeup = Makeup {
        substance: Substance::Concrete,
        style: SurfaceStyle::Smooth,
    };

    fn all_makeups() -> Vec<Makeup> {
        use SurfaceStyle::*;
        let substances = [
            Substance::Glass,
            Substance::Concrete,
            Substance::Wood,
            Substance::Iron,
        ];
        let styles = [Smooth, FlatShaded, Faceted, Chiselled, Jagged];
        (substances.into_iter())
            .flat_map(|substance| styles.map(|style| Makeup { substance, style }))
            .collect()
    }

    fn hit(chunks: usize) -> Effect {
        Effect::Glass {
            tower: 3,
            point: Vec3::new(0.0, 5.0, 0.0),
            out: Vec3::Z,
            radius: 3.0,
            speed: 25.0,
            chunks,
        }
    }

    #[test]
    fn a_hit_makes_five_to_twenty_by_its_surface() {
        assert_eq!([0.0, 2.2, 12.5, 400.0].map(count_for), [5, 5, 12, 20]);
    }

    #[test]
    fn a_cannonball_and_a_bullet_make_as_many_as_they_should() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(14.0, 70.0, 14.0), 0.0);
        let mut shot = world.launch(Vec3::new(0.0, 20.0, 50.0), Vec3::NEG_Z, 3.0, 1000.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
        let made = |effects: &[Effect]| {
            let mut chunks = Chunks::default();
            for effect in effects {
                chunks.burst(effect, CONCRETE);
            }
            chunks.chunks.len()
        };
        let through: Vec<_> = (world.effects.drain(..))
            .filter(|effect| matches!(effect, Effect::Glass { .. }))
            .collect();
        assert_eq!(made(&through), MOST);
        let from = Vec3::new(0.0, 40.0, 50.0);
        let mut bullet = world.launch_bullet(from, Vec3::NEG_Z, 1000.0, Hole::default());
        while !bullet.finished() {
            world.advance_bullet(&mut bullet, 2.5);
        }
        assert_eq!(made(&world.effects), LEAST);
    }

    #[test]
    fn all_sides_face_out() {
        let mut random = Random::default();
        for makeup in all_makeups() {
            for _ in 0..200 {
                let (corners, _) = shape(&mut random, makeup, 1.0);
                let normals = rounded_normals(&corners);
                let middle = corners.iter().sum::<Vec3>() / 8.0;
                for side in SIDES {
                    let [a, b, c, d] = side.map(|corner| corners[corner]);
                    let normal = (c - a).cross(d - b);
                    assert!(
                        normal.dot((a + b + c + d) * 0.25 - middle) > 0.0,
                        "{makeup:?}"
                    );
                    assert!(side.iter().all(|&corner| normals[corner].is_normalized()));
                }
            }
        }
    }

    #[test]
    fn they_come_to_rest_on_the_ground_and_disappear() {
        for makeup in all_makeups() {
            let mut chunks = Chunks::default();
            let world = World::default();
            chunks.burst(&hit(MOST), makeup);
            assert_eq!(chunks.towers(), [3]);
            for step in 0..8 * 60 {
                chunks.step(1.0 / 60.0, &world);
                for chunk in &chunks.chunks {
                    assert!(chunk.position.is_finite() && chunk.position.y > -0.01);
                }
                if step == 239 {
                    let resting = chunks.chunks.iter().filter(|c| c.resting.is_some());
                    assert!(
                        resting.count() * 10 >= chunks.chunks.len() * 8,
                        "{makeup:?}"
                    );
                }
            }
            assert!(chunks.chunks.is_empty());
        }
    }

    /// Falls once the block that it lies on is gone.
    #[test]
    fn they_lie_on_bodies() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(20.0, 10.0, 20.0), 0.0);
        let mut chunks = Chunks::default();
        chunks.add(0, CONCRETE, 1, 1.0, |_| (Vec3::Y * 12.0, Vec3::ZERO));
        let height = |chunks: &Chunks| chunks.chunks[0].position.y;
        for _ in 0..180 {
            chunks.step(1.0 / 60.0, &world);
        }
        assert!(
            (10.0..10.4).contains(&height(&chunks)),
            "{}",
            height(&chunks)
        );
        world.bodies.clear();
        for _ in 0..45 {
            chunks.step(1.0 / 60.0, &world);
        }
        assert!(height(&chunks) < 9.5, "{}", height(&chunks));
    }

    #[test]
    fn their_number_is_limited() {
        let mut chunks = Chunks::default();
        for _ in 0..200 {
            chunks.burst(&hit(MOST), CONCRETE);
        }
        assert_eq!(chunks.chunks.len(), MAX_CHUNKS);
        assert_eq!(
            chunks.vertices(|tower| tower == 3).positions.len(),
            MAX_CHUNKS * 36
        );
        assert!(chunks.vertices(|tower| tower == 4).positions.is_empty());
    }
}
