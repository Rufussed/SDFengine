//! Glass shards, dust and spray, and the faint dust of debris that fades. A small simulation on the CPU, drawn as a single mesh that
//! is rebuilt every frame.

use crate::physics::{Effect, World};
use glam::{Mat3, Quat, Vec2, Vec3};
use std::f32::consts::TAU;

const MAX_SHARDS: usize = 1500;
/// Dust covers a lot of the screen, so it is the expensive kind.
const MAX_DUST: usize = 220;
/// How thick dust looks everywhere: lower is thinner, and 0 is none. Puffs overlap, so a cloud of many
/// thins out less than a single one.
const DUST_DENSITY: f32 = 0.55;
const MAX_SPRAY: usize = 160;
/// What fading debris gives off, see `fade.rs`. It has a limit of its own, so that a big collapse doesn't
/// use up the dust of the next hit.
const MAX_CRUMBS: usize = 90;
/// Puffs that each fading piece gives off in a second, as long as there aren't too many pieces.
const CRUMBS_PER_SECOND: f32 = 3.0;
/// How long those last, in seconds.
const CRUMBS_LIFE: (f32, f32) = (1.2, 2.4);
/// How thick they look next to other dust. 0 is none.
const CRUMBS_DENSITY: f32 = 0.9;
/// Their colour is that of the piece, with this much of the colour of dust in it.
const CRUMBS_PALE: f32 = 0.35;
/// Sparks of the lightsaber: at most so many, how many in each burst, how long they last in seconds, how thick
/// they are in metres, and how long their streaks are, as seconds of flight.
const MAX_SPARKS: usize = 120;
const SPARKS_PER_BURST: usize = 4;
const SPARK_LIFE: (f32, f32) = (0.08, 0.3);
const SPARK_SIZE: f32 = 0.018;
const SPARK_STREAK: f32 = 0.03;
const SPARK_COLOR: Vec3 = Vec3::new(1.0, 0.42, 0.06);
const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
const DUST_COLOR: Vec3 = Vec3::new(0.50, 0.48, 0.45);
const SPRAY_COLOR: Vec3 = Vec3::new(0.80, 0.88, 0.92);

/// What a soft puff is made of.
#[derive(Clone, Copy, PartialEq)]
enum Puff {
    /// Floats up from where something was hit.
    Dust,
    /// Falls.
    Spray,
    /// The same as dust, but from debris that fades.
    Crumbs,
}

enum Kind {
    Shard {
        rotation: Quat,
        spin: Vec3,
        /// Corners of the triangle, before rotation.
        shape: [Vec3; 3],
        landed: bool,
    },
    Puff {
        of: Puff,
        growth: f32,
        /// Picks a different cloud pattern for each puff.
        seed: f32,
        opacity: f32,
    },
    /// A bright streak that falls.
    Spark,
}

struct Particle {
    kind: Kind,
    position: Vec3,
    velocity: Vec3,
    color: Vec3,
    size: f32,
    age: f32,
    life: f32,
}

/// Vertices for the renderer. Every three make a triangle.
#[derive(Default)]
pub struct Vertices {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
}

pub struct Particles {
    particles: Vec<Particle>,
    random: u32,
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            particles: Vec::new(),
            random: 0x9E37_79B9,
        }
    }
}

impl Particles {
    /// A random number between `lo` and `hi`.
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        lo + (hi - lo) * (self.random >> 8) as f32 / (1 << 24) as f32
    }

    /// A random point in a ball of radius 1.
    fn in_ball(&mut self) -> Vec3 {
        let angle = self.range(0.0, TAU);
        let y = self.range(-1.0, 1.0);
        let flat = (1.0 - y * y).sqrt();
        let radius = self.range(0.0, 1.0).cbrt();
        Vec3::new(flat * angle.cos(), y, flat * angle.sin()) * radius
    }

    fn count_shards(&self) -> usize {
        let is_shard = |p: &&Particle| matches!(p.kind, Kind::Shard { .. });
        self.particles.iter().filter(is_shard).count()
    }

    fn count(&self, puff: Puff) -> usize {
        let is_one = |p: &&Particle| matches!(p.kind, Kind::Puff { of, .. } if of == puff);
        self.particles.iter().filter(is_one).count()
    }

    fn add_shards(
        &mut self,
        count: usize,
        size: f32,
        color: Option<Vec3>,
        mut place: impl FnMut(&mut Self) -> (Vec3, Vec3),
    ) {
        let Some(color) = color else { return };
        for _ in 0..count.min(MAX_SHARDS.saturating_sub(self.count_shards())) {
            let (position, velocity) = place(self);
            let size = size * self.range(0.25, 0.8);
            let start = self.range(0.0, TAU);
            let shape = [0.0, 1.0, 2.0].map(|corner| {
                let angle = start + (corner + self.range(-0.25, 0.25)) * TAU / 3.0;
                Vec3::new(angle.cos(), 0.0, angle.sin()) * size * self.range(0.5, 1.0)
            });
            let turn = self.in_ball() * 3.0;
            let spin = self.in_ball() * 14.0;
            let life = self.range(3.0, 6.0);
            self.particles.push(Particle {
                kind: Kind::Shard {
                    rotation: Quat::from_scaled_axis(turn),
                    spin,
                    shape,
                    landed: false,
                },
                position,
                velocity,
                color,
                size,
                age: 0.0,
                life,
            });
        }
    }

    fn add_dust(
        &mut self,
        count: usize,
        size: f32,
        mut place: impl FnMut(&mut Self) -> (Vec3, Vec3),
    ) {
        for _ in 0..count.min(MAX_DUST.saturating_sub(self.count(Puff::Dust))) {
            let (position, velocity) = place(self);
            let size = size * self.range(0.7, 1.3);
            let shade = self.range(0.85, 1.15);
            let life = self.range(2.0, 4.5);
            let kind = Kind::Puff {
                growth: size * self.range(0.5, 0.9),
                seed: self.range(0.0, 60.0).floor(),
                opacity: self.range(0.35, 0.6) * DUST_DENSITY,
                of: Puff::Dust,
            };
            self.particles.push(Particle {
                kind,
                position,
                velocity,
                color: DUST_COLOR * shade,
                size,
                age: 0.0,
                life,
            });
        }
    }

    /// Adds a burst of spray. Flies off like the water it came from.
    fn add_spray(&mut self, count: usize, point: Vec3, velocity: Vec3) {
        let room = MAX_SPRAY.saturating_sub(self.count(Puff::Spray));
        for _ in 0..count.min(room) {
            let size = self.range(0.35, 0.9);
            let kind = Kind::Puff {
                growth: self.range(0.2, 0.5),
                seed: self.range(0.0, 60.0).floor(),
                opacity: self.range(0.4, 0.75),
                of: Puff::Spray,
            };
            let position = point + self.in_ball() * 0.5;
            let velocity = velocity * self.range(0.7, 1.1) + self.in_ball() * 1.5;
            let life = self.range(1.2, 3.0);
            self.particles.push(Particle {
                kind,
                position,
                velocity,
                color: SPRAY_COLOR,
                size,
                age: 0.0,
                life,
            });
        }
    }

    /// Adds a few sparks that fly off roughly this way.
    fn add_sparks(&mut self, point: Vec3, out: Vec3) {
        let is_spark = |p: &&Particle| matches!(p.kind, Kind::Spark);
        let room = MAX_SPARKS.saturating_sub(self.particles.iter().filter(is_spark).count());
        for _ in 0..SPARKS_PER_BURST.min(room) {
            let velocity = (out * 0.6 + self.in_ball()) * self.range(0.5, 4.0);
            let life = self.range(SPARK_LIFE.0, SPARK_LIFE.1);
            self.particles.push(Particle {
                kind: Kind::Spark,
                position: point,
                velocity,
                color: SPARK_COLOR,
                size: SPARK_SIZE,
                age: 0.0,
                life,
            });
        }
    }

    /// Lets debris that fades give off a faint trickle of dust. `color` gives that of a tower by its number,
    /// or `None` if it can't be seen. Call it once a frame.
    pub fn trickle(&mut self, dt: f32, world: &World, color: impl Fn(u32) -> Option<Vec3>) {
        let fading: Vec<_> = (world.bodies.iter())
            .filter(|body| body.is_fading() && !body.piece.shell.is_empty())
            .filter_map(|body| Some((body, color(body.tower)?)))
            .collect();
        // With many pieces each gives off less, so that none goes without.
        let life = (CRUMBS_LIFE.0 + CRUMBS_LIFE.1) / 2.0;
        let share = MAX_CRUMBS as f32 / (life * fading.len().max(1) as f32);
        let chance = CRUMBS_PER_SECOND.min(share) * dt;
        let mut room = MAX_CRUMBS.saturating_sub(self.count(Puff::Crumbs));
        for (body, color) in fading {
            if room == 0 {
                break;
            }
            if self.range(0.0, 1.0) >= chance {
                continue;
            }
            room -= 1;
            let shell = &body.piece.shell;
            let at = self.range(0.0, shell.len() as f32) as usize;
            let position = body.to_world(shell[at.min(shell.len() - 1)]);
            // Goes by the size it had, so that the last bit goes in a little cloud.
            let side = (body.piece.mass / body.piece.density).cbrt() / body.scale;
            let size = side * self.range(0.3, 0.5);
            let kind = Kind::Puff {
                of: Puff::Crumbs,
                growth: size * self.range(0.4, 0.8),
                seed: self.range(0.0, 60.0).floor(),
                opacity: self.range(0.35, 0.6) * DUST_DENSITY * CRUMBS_DENSITY,
            };
            let velocity = body.velocity * 0.3 + self.in_ball() * 0.4;
            let shade = self.range(0.9, 1.1);
            let life = self.range(CRUMBS_LIFE.0, CRUMBS_LIFE.1);
            self.particles.push(Particle {
                kind,
                position,
                velocity,
                color: color.lerp(DUST_COLOR, CRUMBS_PALE) * shade,
                size,
                age: 0.0,
                life,
            });
        }
    }

    /// Starts the particles for something that happened. `glass` is the tower's tint, or `None` if
    /// it is concrete, which only raises dust.
    pub fn burst(&mut self, effect: &Effect, glass: Option<Vec3>) {
        match *effect {
            Effect::Glass {
                point,
                out,
                radius,
                speed,
                ..
            } => {
                let (t1, t2) = out.any_orthonormal_pair();
                self.add_shards(70, 1.0, glass, |s| {
                    let spread = s.in_ball();
                    let side = (t1 * spread.x + t2 * spread.z) * radius;
                    let burst = out * s.range(0.15, 1.0) * speed + side * speed * 0.12;
                    (point + side + out * 0.4, burst + s.in_ball() * 3.0)
                });
                self.add_dust(6, 2.0, |s| {
                    let side = s.in_ball() * radius * 0.7;
                    (point + side + out, out * s.range(0.1, 0.4) * speed + side)
                });
            }
            Effect::Crack {
                point,
                normal,
                reach,
                ..
            } => {
                let (t1, t2) = normal.any_orthonormal_pair();
                let along = |s: &mut Self| {
                    let angle = s.range(0.0, TAU);
                    (t1 * angle.cos() + t2 * angle.sin()) * reach
                };
                self.add_shards(60, 1.0, glass, |s| {
                    let away = along(s);
                    (point + away, away * s.range(0.3, 1.2) + s.in_ball() * 6.0)
                });
                self.add_dust(18, 2.5, |s| {
                    let away = along(s) * s.range(0.4, 1.0);
                    (point + away, away * s.range(0.3, 0.9) + s.in_ball() * 2.0)
                });
            }
            Effect::Slam {
                point,
                normal,
                speed,
                ..
            } => {
                let (t1, t2) = normal.any_orthonormal_pair();
                let strength = (speed / 20.0).min(1.5);
                self.add_dust((3.0 + 5.0 * strength) as usize, 2.0 + 2.0 * strength, |s| {
                    // Rolls outwards along the surface that was hit.
                    let angle = s.range(0.0, TAU);
                    let away = t1 * angle.cos() + t2 * angle.sin();
                    let velocity =
                        away * s.range(4.0, 14.0) * strength + normal * s.range(0.5, 3.0);
                    (point + away * s.range(0.0, 3.0) + normal, velocity)
                });
                self.add_shards((14.0 * strength) as usize, 1.0, glass, |s| {
                    let velocity = (s.in_ball() + normal) * speed * 0.4;
                    (point + normal * 0.5 + s.in_ball(), velocity)
                });
            }
            Effect::Thud { point, normal } => self.add_dust(14, 2.0, |s| {
                let spread = s.in_ball();
                (point + normal + spread, (spread + normal * 0.6) * 12.0)
            }),
            Effect::Spray { point, velocity } => self.add_spray(3, point, velocity),
            Effect::Spark { point, out, .. } => self.add_sparks(point, out),
            Effect::Chip {
                point,
                out,
                glass: broken,
                ..
            } => {
                let velocity = |s: &mut Self| (out + s.in_ball() * 0.7) * s.range(2.0, 9.0);
                if broken {
                    self.add_shards(18, 0.45, glass, |s| {
                        (point + out * 0.1 + s.in_ball() * 0.3, velocity(s))
                    });
                }
                self.add_dust(2, 0.8, |s| (point + out * 0.3, velocity(s) * 0.3));
            }
        }
    }

    pub fn step(&mut self, dt: f32, world: &World) {
        self.particles.retain_mut(|p| {
            p.age += dt;
            match &mut p.kind {
                Kind::Shard {
                    rotation,
                    spin,
                    landed,
                    ..
                } if !*landed => {
                    p.velocity += GRAVITY * dt;
                    p.velocity *= 1.0 - 0.25 * dt;
                    p.position += p.velocity * dt;
                    *rotation = (Quat::from_scaled_axis(*spin * dt) * *rotation).normalize();
                    if let Some((depth, normal)) = world.surface_at(p.position) {
                        p.position += normal * depth;
                        let into = p.velocity.dot(normal);
                        if into < 0.0 {
                            // Bounces a little and loses some sideways speed.
                            p.velocity = (p.velocity - normal * into) * 0.6 - normal * into * 0.3;
                            *spin *= 0.6;
                        }
                        if normal.y > 0.7 && p.velocity.length() < 1.0 {
                            *landed = true;
                            // Come to rest lying flat.
                            *rotation = Quat::from_rotation_arc(Vec3::Y, normal);
                            p.position += normal * 0.05;
                        }
                    }
                }
                Kind::Shard { .. } => {}
                Kind::Spark => {
                    p.velocity += GRAVITY * dt;
                    p.position += p.velocity * dt;
                }
                Kind::Puff {
                    growth,
                    of: Puff::Spray,
                    ..
                } => {
                    p.velocity += GRAVITY * dt;
                    p.position += p.velocity * dt;
                    p.size += *growth * dt;
                    if world.surface_at(p.position).is_some() {
                        return false;
                    }
                }
                Kind::Puff { growth, .. } => {
                    p.velocity *= (1.0 - 1.6 * dt).max(0.0);
                    p.velocity.y += 0.25 * dt;
                    p.position += p.velocity * dt;
                    let bottom = p.position - Vec3::Y * p.size * 0.3;
                    if world.ground {
                        p.position.y = p.position.y.max(p.size * 0.3);
                    } else if let Some((depth, normal)) = world.surface_at(bottom) {
                        p.position += normal * depth;
                    }
                    p.size += *growth * dt;
                }
            }
            p.age < p.life
        });
    }

    /// Builds triangles for all particles, with dust turned to face the camera.
    pub fn vertices(&self, eye: Vec3, facing: Mat3) -> Vertices {
        let mut out = Vertices::default();
        let mut push = |position: Vec3, normal: Vec3, uv: Vec2, color: Vec3, alpha: f32| {
            out.positions.push(position.to_array());
            out.normals.push(normal.to_array());
            out.uvs.push(uv.to_array());
            out.colors.push(color.extend(alpha).to_array());
        };
        let mut dust = Vec::new();
        for p in &self.particles {
            match &p.kind {
                Kind::Shard {
                    rotation, shape, ..
                } => {
                    // Shrinks away in its last second.
                    let scale = (p.life - p.age).min(1.0);
                    let normal = *rotation * Vec3::Y;
                    for corner in shape {
                        let corner = p.position + *rotation * *corner * scale;
                        // A negative uv tells the shader that this is glass.
                        push(corner, normal, Vec2::NEG_ONE, p.color, 1.0);
                    }
                }
                Kind::Spark => {
                    // A thin sliver from where it is to where it was, turned to face the camera.
                    let tail = p.position - p.velocity * SPARK_STREAK;
                    let side = p.velocity.cross(p.position - eye).normalize_or(Vec3::X) * p.size;
                    let left = 1.0 - p.age / p.life;
                    for corner in [p.position + side, p.position - side, tail] {
                        // A uv this low tells the shader that this shines by itself.
                        push(corner, facing.z_axis, Vec2::splat(-2.0), p.color, left);
                    }
                }
                Kind::Puff { seed, opacity, .. } => {
                    dust.push((p.position.distance_squared(eye), p, *seed, *opacity));
                }
            }
        }

        // See-through things have to be drawn from back to front.
        dust.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (distance_squared, p, seed, opacity) in dust {
            let left = 1.0 - p.age / p.life;
            // Thins out close to the camera, where it would fill the screen.
            let near = (distance_squared.sqrt() / (p.size * 2.0) - 0.5).clamp(0.0, 1.0);
            let alpha = opacity * left * (p.age * 8.0).min(1.0) * near;
            for (x, y) in [(-1, -1), (1, -1), (1, 1), (-1, -1), (1, 1), (-1, 1)] {
                let (x, y) = (x as f32, y as f32);
                let corner = p.position + (facing.x_axis * x + facing.y_axis * y) * p.size;
                // The whole part of u is the seed. The rest runs from 0.1 to 0.9 across the puff.
                let uv = Vec2::new(seed + 0.5 + 0.4 * x, 0.5 + 0.4 * y);
                push(corner, facing.z_axis, uv, p.color, alpha);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glass(point: Vec3, out: Vec3) -> Effect {
        Effect::Glass {
            tower: 0,
            point,
            out,
            radius: 3.0,
            speed: 25.0,
        }
    }

    #[test]
    fn shards_land_on_the_ground_and_disappear() {
        let mut particles = Particles::default();
        let world = World::default();
        particles.burst(&glass(Vec3::new(0.0, 20.0, 0.0), Vec3::Z), Some(Vec3::ONE));
        assert!(particles.count_shards() > 0 && particles.count(Puff::Dust) > 0);
        for _ in 0..7 * 60 {
            particles.step(1.0 / 60.0, &world);
            for p in &particles.particles {
                assert!(p.position.is_finite() && p.position.y > -1e-3);
            }
        }
        assert!(particles.particles.is_empty());
    }

    #[test]
    fn fading_debris_gives_off_a_little_dust_of_its_own_color() {
        // The number of puffs after some seconds, for so many pieces that fade.
        let after = |pieces: usize| {
            let mut world = World::default();
            for i in 0..pieces {
                let at = i as f32 * 4.0;
                world.add_tower(at, 0.0, Vec3::splat(2.0), 0.0);
                world.bodies[i].scale = 0.5;
            }
            let mut particles = Particles::default();
            let red = Vec3::new(0.8, 0.0, 0.0);
            for _ in 0..240 {
                particles.trickle(1.0 / 60.0, &world, |tower| (tower != 0).then_some(red));
                particles.step(1.0 / 60.0, &world);
                assert!(particles.count(Puff::Crumbs) <= MAX_CRUMBS);
            }
            assert!(particles.particles.iter().all(|p| p.color.x > p.color.y));
            particles.count(Puff::Crumbs)
        };
        assert_eq!(after(0), 0);
        assert_eq!(after(1), 0, "the only piece is invisible");
        assert!((1..=30).contains(&after(6)));
        assert!(after(200) > MAX_CRUMBS / 2);
    }

    #[test]
    fn shards_bounce_off_towers() {
        let mut particles = Particles::default();
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(40.0, 60.0, 10.0), 0.0);
        // Thrown straight at the wall.
        particles.burst(
            &glass(Vec3::new(0.0, 40.0, 15.0), Vec3::NEG_Z),
            Some(Vec3::ONE),
        );
        for _ in 0..120 {
            particles.step(1.0 / 60.0, &world);
        }
        let through = particles
            .particles
            .iter()
            .filter(|p| matches!(p.kind, Kind::Shard { .. }) && p.position.z < 4.9)
            .count();
        assert_eq!(through, 0);
    }

    #[test]
    fn the_number_of_particles_is_limited() {
        let mut particles = Particles::default();
        for _ in 0..200 {
            particles.burst(&glass(Vec3::Y * 50.0, Vec3::Z), Some(Vec3::ONE));
        }
        assert_eq!(particles.count_shards(), MAX_SHARDS);
        assert_eq!(particles.count(Puff::Dust), MAX_DUST);
        let vertices = particles.vertices(Vec3::ZERO, Mat3::IDENTITY);
        assert_eq!(vertices.positions.len(), MAX_SHARDS * 3 + MAX_DUST * 6);
    }
}
