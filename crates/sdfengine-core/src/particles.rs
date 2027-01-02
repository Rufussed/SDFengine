//! Dust, spray and sparks, and the faint dust of debris that fades. A small simulation on the CPU, drawn as a single mesh that
//! is rebuilt every frame.

use crate::{
    fire::{self, Ember},
    maths,
    physics::{Effect, World},
    random::Random,
};
use glam::{Mat3, Vec2, Vec3, Vec3Swizzles};
use std::f32::consts::TAU;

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
/// Flames and the smoke of fires: at most so many of each. Smoke covers the most of the screen, and many puffs behind
/// each other were what cost a laptop's graphics chip the most in a burning tree.
const MAX_FLAMES: usize = 170;
const MAX_SMOKE: usize = 55;
/// How many flames or puffs of smoke a square metre of fire gives off in a second, as long as there is room.
const FIRE_RATE: f32 = 45.0;
/// How long those last, in seconds.
const FLAME_LIFE: (f32, f32) = (0.35, 0.8);
/// How far above where it starts a flame can get, and how far aside it may move before it has to look for a roof
/// again, in metres.
const FLAMES_REACH: f32 = 6.0;
const ROOF_HOLDS: f32 = 0.3;
const SMOKE_LIFE: (f32, f32) = (1.6, 3.4);
const SMOKE_COLOR: Vec3 = Vec3::new(0.075, 0.07, 0.068);
/// Added to the seed of a flame, to tell the shader that it is one.
const FLAME_SEED: f32 = 100.0;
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
    /// Rises from fires.
    Smoke,
}

enum Kind {
    Puff {
        of: Puff,
        growth: f32,
        /// Picks a different cloud pattern for each puff.
        seed: f32,
        opacity: f32,
    },
    /// A bright streak that falls.
    Spark,
    /// Licks upwards and shrinks.
    Flame { seed: f32, roof: Roof },
}

/// What is above a flame, which stops there. Flames don't live for long, so it is only looked for again when one has
/// moved aside.
#[derive(Clone, Copy)]
struct Roof {
    /// Where it was looked for from, or has to be.
    from: Vec3,
    /// How high it is, once that is known.
    height: Option<f32>,
}

impl Roof {
    fn follow(&mut self, flame: Vec3, world: &World) {
        if let Some(height) = self.height {
            if (flame - self.from).xz().length_squared() < ROOF_HOLDS * ROOF_HOLDS {
                return;
            }
            // Never from above what stopped it already.
            self.from = flame.with_y(flame.y.min(height - 0.02));
        }
        self.height = Some(world.roof_above(self.from, FLAMES_REACH));
    }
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
    random: Random,
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            particles: Vec::new(),
            random: Random::default(),
        }
    }
}

impl Particles {
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        self.random.range(lo, hi)
    }

    fn in_ball(&mut self) -> Vec3 {
        self.random.in_ball()
    }

    fn count(&self, puff: Puff) -> usize {
        let is_one = |p: &&Particle| matches!(p.kind, Kind::Puff { of, .. } if of == puff);
        self.particles.iter().filter(is_one).count()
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
            let side = maths::cbrt(body.piece.mass / body.piece.density) / body.scale;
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

    /// Adds a flame that starts from a point in the open, which is where it looks for a roof.
    fn add_flame(&mut self, from: Vec3, at: Vec3, velocity: Vec3, size: f32) {
        let is_flame = |p: &&Particle| matches!(p.kind, Kind::Flame { .. });
        if self.particles.iter().filter(is_flame).count() >= MAX_FLAMES {
            return;
        }
        let seed = self.range(0.0, 60.0).floor();
        let life = self.range(FLAME_LIFE.0, FLAME_LIFE.1);
        self.particles.push(Particle {
            kind: Kind::Flame {
                seed,
                roof: Roof { from, height: None },
            },
            position: at,
            velocity,
            color: Vec3::ZERO,
            size,
            age: 0.0,
            life,
        });
    }

    fn add_smoke(&mut self, at: Vec3, velocity: Vec3, size: f32, color: Vec3, opacity: f32) {
        if self.count(Puff::Smoke) >= MAX_SMOKE {
            return;
        }
        let kind = Kind::Puff {
            of: Puff::Smoke,
            growth: size * self.range(0.35, 0.6),
            seed: self.range(0.0, 60.0).floor(),
            opacity,
        };
        let shade = self.range(0.8, 1.3);
        let life = self.range(SMOKE_LIFE.0, SMOKE_LIFE.1);
        self.particles.push(Particle {
            kind,
            position: at,
            velocity,
            color: color * shade,
            size,
            age: 0.0,
            life,
        });
    }

    /// Lets everything that is on fire give off flames and smoke. `leaves` are bits of what burns outside of the
    /// world, see `attached.rs`, all of which has the area `leaf_area`. Call it once a frame.
    pub fn burn(&mut self, dt: f32, world: &World, leaves: &[Ember], leaf_area: f32) {
        let area = world.burning_area();
        let all = area + leaf_area;
        if all <= 0.0 {
            return;
        }
        // Big fires have to share what there is.
        let most = (MAX_FLAMES + MAX_SMOKE) as f32;
        let wanted = (all * FIRE_RATE).clamp(4.0, most) * dt;
        let count = wanted.floor() + f32::from(self.range(0.0, 1.0) < wanted.fract());
        for _ in 0..count as usize {
            let ember = if self.range(0.0, all) < area {
                world.ember(area, &mut self.random)
            } else {
                let i = self.range(0.0, leaves.len() as f32) as usize;
                leaves.get(i).copied()
            };
            if let Some(ember) = ember {
                self.smoulder(ember);
            }
        }
    }

    /// What a single bit of a fire gives off, as far as it is its turn. That depends on its stage.
    fn smoulder(&mut self, ember: Ember) {
        let Ember {
            at,
            out,
            stage,
            size,
        } = ember;
        let wide = 0.55 * size.max(0.02).sqrt();
        let burns = (fire::BURNS..fire::DIES_DOWN).contains(&stage);
        if burns {
            // It is biggest in the middle.
            let big = if stage.floor() == fire::BURNS + 1.0 {
                1.5
            } else {
                1.0
            };
            let size = (0.1 + wide) * big * self.range(0.7, 1.25);
            let rise = Vec3::Y * self.range(0.7, 1.6) * big;
            let velocity = rise + out * 0.35 + self.in_ball() * 0.25;
            let at = at + out * size * 0.3;
            self.add_flame(at, at, velocity, size);
        }
        let smokes = match stage.floor() {
            fire::BLACK => 0.12,
            fire::SMOULDERS | fire::DIES_DOWN => 0.35,
            _ if burns => 0.22,
            _ => 0.04,
        };
        if self.range(0.0, 1.0) < smokes {
            // That of flames starts above them.
            let up = if burns { 0.5 } else { 0.0 };
            let size = (0.12 + 0.75 * wide) * self.range(0.7, 1.2);
            let velocity = Vec3::Y * self.range(0.6, 1.3) + out * 0.2 + self.in_ball() * 0.25;
            let opacity = self.range(0.3, 0.5);
            let at = at + out * size * 0.4 + Vec3::Y * up;
            self.add_smoke(at, velocity, size, SMOKE_COLOR, opacity);
        }
    }

    /// The tail of a fireball.
    pub fn trail(&mut self, at: Vec3, velocity: Vec3, radius: f32) {
        let place = at + self.in_ball() * radius * 0.6;
        let size = radius * self.range(0.5, 0.95);
        let speed = velocity * 0.12 + self.in_ball() * 0.8 + Vec3::Y * 0.5;
        self.add_flame(place, place, speed, size);
        if self.range(0.0, 1.0) < 0.3 {
            let opacity = self.range(0.15, 0.3);
            let size = radius * 0.7;
            self.add_smoke(place, speed * 0.4, size, SMOKE_COLOR, opacity);
        }
    }

    /// Starts the particles for something that happened.
    pub fn burst(&mut self, effect: &Effect) {
        match *effect {
            Effect::Glass {
                point,
                out,
                radius,
                speed,
                ..
            } => {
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
                    (t1 * maths::cos(angle) + t2 * maths::sin(angle)) * reach
                };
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
                    let away = t1 * maths::cos(angle) + t2 * maths::sin(angle);
                    let velocity =
                        away * s.range(4.0, 14.0) * strength + normal * s.range(0.5, 3.0);
                    (point + away * s.range(0.0, 3.0) + normal, velocity)
                });
            }
            Effect::Thud { point, normal } => self.add_dust(14, 2.0, |s| {
                let spread = s.in_ball();
                (point + normal + spread, (spread + normal * 0.6) * 12.0)
            }),
            Effect::Spray { point, velocity } => self.add_spray(3, point, velocity),
            Effect::Spark { point, out, .. } => self.add_sparks(point, out),
            Effect::Blaze { point, out, radius } => {
                for _ in 0..34 {
                    // Splashes out sideways over the surface.
                    let side = self.in_ball();
                    let velocity = side.reject_from(out) * 7.0 * radius.sqrt()
                        + out * self.range(0.3, 3.0)
                        + Vec3::Y;
                    let size = radius * self.range(0.6, 1.3);
                    let place = point + (out + side) * radius * 0.5;
                    // Some start inside of what was hit.
                    self.add_flame(point + out * 0.1, place, velocity, size);
                }
                for _ in 0..8 {
                    let at = point + (out + self.in_ball()) * radius;
                    let velocity = out + self.in_ball() + Vec3::Y;
                    self.add_smoke(at, velocity, radius * 1.2, SMOKE_COLOR, 0.3);
                }
            }
            Effect::Steam { point, out } => {
                let velocity = out * 0.3 + self.in_ball() * 0.3 + Vec3::Y * 1.3;
                let size = self.range(0.15, 0.3);
                self.add_smoke(point + out * 0.1, velocity, size, SPRAY_COLOR, 0.45);
            }
            Effect::Chip { point, out, .. } => {
                let velocity = |s: &mut Self| (out + s.in_ball() * 0.7) * s.range(2.0, 9.0);
                self.add_dust(2, 0.8, |s| (point + out * 0.3, velocity(s) * 0.3));
            }
        }
    }

    pub fn step(&mut self, dt: f32, world: &World) {
        self.particles.retain_mut(|p| {
            p.age += dt;
            match &mut p.kind {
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
                Kind::Flame { roof, .. } => {
                    roof.follow(p.position, world);
                    p.velocity *= (1.0 - 1.5 * dt).max(0.0);
                    p.velocity.y += 2.2 * dt;
                    p.position += p.velocity * dt;
                }
                Kind::Puff {
                    growth,
                    of: Puff::Smoke,
                    ..
                } => {
                    // Goes through ceilings, because looking for those would cost too much.
                    p.velocity *= (1.0 - 0.7 * dt).max(0.0);
                    p.velocity.y += 0.7 * dt;
                    p.position += p.velocity * dt;
                    p.size += *growth * dt;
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
                Kind::Spark => {
                    // A thin sliver from where it is to where it was, turned to face the camera.
                    let tail = p.position - p.velocity * SPARK_STREAK;
                    let side = p.velocity.cross(p.position - eye).normalize_or(Vec3::X) * p.size;
                    let left = 1.0 - p.age / p.life;
                    for corner in [p.position + side, p.position - side, tail] {
                        // A negative uv tells the shader that this shines by itself.
                        push(corner, facing.z_axis, Vec2::NEG_ONE, p.color, left);
                    }
                }
                Kind::Puff {
                    of, seed, opacity, ..
                } => {
                    // Smoke thins out from farther away, because it stays for as long as the fire does.
                    let clears = if *of == Puff::Smoke { 6.0 } else { 2.0 };
                    dust.push((p.position.distance_squared(eye), p, *seed, *opacity, clears));
                }
                Kind::Flame { seed, .. } => {
                    let seed = seed + FLAME_SEED;
                    dust.push((p.position.distance_squared(eye), p, seed, 1.0, 2.0));
                }
            }
        }

        // See-through things have to be drawn from back to front.
        dust.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (distance_squared, p, seed, opacity, clears) in dust {
            let left = 1.0 - p.age / p.life;
            // Thins out close to the camera, where it would fill the screen.
            let near = (distance_squared.sqrt() / (p.size * clears) - 0.5).clamp(0.0, 1.0);
            if near == 0.0 {
                continue;
            }
            if seed >= FLAME_SEED {
                // Upright, and taller than wide. The shader needs its age instead of a colour.
                let alpha = (p.age * 14.0).min(1.0) * near;
                let up = (Vec3::Y * 0.8 + facing.y_axis * 0.4).normalize() * p.size * 1.6;
                let right = facing.x_axis * p.size;
                // Cut off where it reaches a roof.
                let roof = match &p.kind {
                    Kind::Flame { roof, .. } => roof.height.unwrap_or(f32::INFINITY),
                    _ => f32::INFINITY,
                };
                let top = ((roof - p.position.y) / up.y - 0.5).min(1.0);
                if top <= -1.0 {
                    continue;
                }
                for (x, y) in [
                    (-1.0, -1.0),
                    (1.0, -1.0),
                    (1.0, top),
                    (-1.0, -1.0),
                    (1.0, top),
                    (-1.0, top),
                ] {
                    let corner = p.position + right * x + up * (y + 0.5);
                    let uv = Vec2::new(seed + 0.5 + 0.4 * x, 0.5 + 0.4 * y);
                    push(corner, facing.z_axis, uv, Vec3::splat(1.0 - left), alpha);
                }
                continue;
            }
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
    use crate::{foliage::Foliage, piece::Piece};
    use glam::Quat;

    fn glass(point: Vec3, out: Vec3) -> Effect {
        Effect::Glass {
            tower: 0,
            point,
            out,
            radius: 3.0,
            speed: 25.0,
            chunks: 0,
        }
    }

    #[test]
    fn dust_stays_above_the_ground_and_disappears() {
        let mut particles = Particles::default();
        let world = World::default();
        particles.burst(&glass(Vec3::new(0.0, 20.0, 0.0), Vec3::Z));
        assert!(particles.count(Puff::Dust) > 0);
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
    fn fires_give_off_smoke_first_and_then_flames() {
        let mut particles = Particles::default();
        let world = World::default();
        let flames = |particles: &Particles| {
            let is_one = |p: &&Particle| matches!(p.kind, Kind::Flame { .. });
            particles.particles.iter().filter(is_one).count()
        };
        let mut give = |stage: f32| {
            particles.particles.clear();
            let ember = Ember {
                at: Vec3::Y,
                out: Vec3::Y,
                stage,
                size: 0.1,
            };
            for _ in 0..180 {
                particles.burn(1.0 / 60.0, &world, &[ember], 3.0);
                particles.step(1.0 / 60.0, &world);
            }
            (particles.count(Puff::Smoke), flames(&particles))
        };
        let [black, glows, burns, dies, ash] = [1.5, 2.5, 4.5, 6.5, 7.5].map(&mut give);
        assert!(black.0 > 0 && black.0 < glows.0, "{black:?} {glows:?}");
        assert!(black.1 + glows.1 + dies.1 + ash.1 == 0 && burns.1 > 20);
        assert!(burns.1 <= MAX_FLAMES && ash.0 < glows.0);
    }

    #[test]
    fn flames_stop_at_a_roof_but_not_beside_it() {
        // The highest point that is drawn of flames from a fire at this height, under a roof from 3 to 3.5 m.
        let highest = |x: f32, y: f32, is_leaf: bool| {
            let mut world = World::default();
            let roof = Piece::with_cell(Vec3::new(4.0, 0.5, 4.0), 0.25);
            let i = world.place(roof, Vec3::new(0.0, 3.25, 0.0), Quat::IDENTITY, true);
            world.bodies[i].foliage = is_leaf.then(Foliage::default);
            let mut particles = Particles::default();
            let ember = Ember {
                at: Vec3::new(x, y, 0.0),
                out: Vec3::Y,
                stage: 4.5,
                size: 0.3,
            };
            let mut highest = 0.0f32;
            for _ in 0..90 {
                particles.burn(1.0 / 60.0, &world, &[ember], 3.0);
                let is_flame = |p: &Particle| matches!(p.kind, Kind::Flame { .. });
                particles.particles.retain(is_flame);
                particles.step(1.0 / 60.0, &world);
                let drawn = particles.vertices(Vec3::Z * 20.0, Mat3::IDENTITY);
                highest = drawn.positions.iter().fold(highest, |y, p| y.max(p[1]));
            }
            highest
        };
        let under = highest(0.0, 2.0, false);
        assert!((2.9..3.05).contains(&under), "{under}");
        assert!(highest(5.0, 2.0, false) > 3.6);
        assert!(highest(0.0, 3.5, false) > 4.5, "on top of it");
        assert!(highest(0.0, 2.0, true) > 3.6, "leaves are no roof");
    }

    #[test]
    fn the_number_of_particles_is_limited() {
        let mut particles = Particles::default();
        for _ in 0..200 {
            particles.burst(&glass(Vec3::Y * 50.0, Vec3::Z));
        }
        assert_eq!(particles.count(Puff::Dust), MAX_DUST);
        let vertices = particles.vertices(Vec3::ZERO, Mat3::IDENTITY);
        assert_eq!(vertices.positions.len(), MAX_DUST * 6);
    }
}
