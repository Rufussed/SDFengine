//! Water sources, which keep pouring water into a scene, and how they are described in a level. Only
//! `water-complex` has them: `flip.rs` puts the water that comes out of them on its way.
//!
//! A source is any object. Water leaves through its whole surface, along the normals, or straight out of one
//! side if that was chosen. If the object can be carved, the water comes from what is left of its surface:
//! where it is cut away, nothing comes any more, and if it falls, the water goes along.

use crate::{
    collections::HashMap,
    maths,
    physics::{Body, World},
    random::Random,
};
use glam::{Vec2, Vec3};

/// Litres per minute of a source that doesn't say.
pub const USUAL_FLOW: f32 = 1000.0;
/// Water is at least this fast when it comes out, in metres per second. Nothing would keep it moving
/// otherwise.
const LEAST_SPEED: f32 = 0.5;
/// A source has about this many places where water comes out, at most.
const MAX_OUTLETS: f32 = 4000.0;
/// Outlets are this far apart if there aren't too many, in cells.
const SPACING: f32 = 0.5;
/// An outlet is gone if what it is on is further away than this, in cells.
const LOST: f32 = 0.5;
/// How steeply a side may lean away from the direction of the water and still let some out.
const FACING: f32 = 0.3;

/// A water source as the level describes it, in world space.
#[derive(Clone, Debug)]
pub struct Source {
    pub triangles: Vec<[Vec3; 3]>,
    /// The way that the side with the water faces, with a length of 1. `None` for the whole surface.
    pub side: Option<Vec3>,
    pub litres_per_minute: f32,
    /// In metres per second. Without one, it is as slow as the flow and the size of the side let it be.
    pub speed: Option<f32>,
    /// Whether it is a carvable object, which can break or fall.
    pub carvable: bool,
}

/// The outlets that are tried for a particle, until there is room in front of one.
const TRIES: u32 = 8;

/// A place on the surface of a source where water comes out.
struct Outlet {
    place: Vec3,
    direction: Vec3,
    /// The body that it is on, with its place and direction there. `None` if nothing can move it.
    held: Option<(u32, Vec3, Vec3)>,
}

/// A source at work.
pub struct Spring {
    outlets: Vec<Outlet>,
    /// How many outlets there were at first.
    whole: usize,
    /// Cubic metres per second with all of them, and metres per second.
    flow: f32,
    pub speed: f32,
    /// Particles that are due, and how many came out so far.
    due: f32,
    released: u32,
    random: Random,
}

impl Spring {
    /// `cell` is the size of the water's cells in metres.
    pub fn new(source: &Source, world: &World, cell: f32) -> Result<Self, &'static str> {
        let (places, area) = match source.side {
            Some(side) => {
                let (places, area) = places_on(&source.triangles, side, cell);
                (places.into_iter().map(|p| (p, side)).collect(), area)
            }
            None => places_all_over(&source.triangles, cell),
        };
        let outlet = |(place, direction)| {
            let mut outlet = Outlet {
                place,
                direction,
                held: None,
            };
            let holds = !source.carvable || outlet.take_hold(world, cell);
            holds.then_some(outlet)
        };
        let outlets: Vec<_> = places.into_iter().filter_map(outlet).collect();
        if outlets.is_empty() {
            return Err("A water source has no side that the water could come out of");
        }
        let flow = source.litres_per_minute / 1000.0 / 60.0;
        Ok(Self {
            whole: outlets.len(),
            outlets,
            flow,
            // It can't be slower than this, or it wouldn't fit through.
            speed: source.speed.unwrap_or(LEAST_SPEED).max(flow / area),
            due: 0.0,
            released: 0,
            random: Random::default(),
        })
    }

    /// The box around everywhere that the water goes at first, while it still has its speed.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        const GRAVITY: f32 = 9.81;
        let outlets = self.outlets.iter().flat_map(|outlet| {
            let velocity = outlet.direction * self.speed;
            // How long it goes up, and a while longer.
            let rise = velocity.y.max(0.0) / GRAVITY;
            let top = outlet.place + velocity * rise * Vec3::new(2.0, 0.5, 2.0);
            [outlet.place, top]
        });
        outlets.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p), hi.max(p))
        })
    }

    /// Where water can come out now.
    pub fn places(&self) -> impl Iterator<Item = Vec3> {
        self.outlets.iter().map(|outlet| outlet.place)
    }

    /// Whether nothing is left of it.
    pub fn is_dry(&self) -> bool {
        self.outlets.is_empty()
    }

    /// Follows what the outlets are on, and drops those that were cut away.
    pub fn follow(&mut self, world: &World, bodies: &HashMap<u32, &Body>, cell: f32) {
        self.outlets.retain_mut(|outlet| {
            let Some((id, place, direction)) = outlet.held else {
                return true;
            };
            if let Some(body) = bodies.get(&id) {
                outlet.place = body.to_world(place);
                outlet.direction = body.rotation * direction;
                if body.piece.distance(place) < LOST * cell {
                    return true;
                }
            }
            // Bodies that break get replaced by new ones, and it may be on one of those.
            outlet.take_hold(world, cell)
        });
    }

    /// The water that comes out in the next `dt` seconds: where and how fast, in metres. `particle` is the
    /// volume of one in cubic metres, `ahead` how far from the side they start at least, and `free` says
    /// whether there is room at a place.
    pub fn pour(
        &mut self,
        dt: f32,
        particle: f32,
        ahead: f32,
        bodies: &HashMap<u32, &Body>,
        free: impl Fn(Vec3) -> bool,
        mut release: impl FnMut(Vec3, Vec3),
    ) {
        /// Successive multiples of this spread evenly between whole numbers.
        const GOLDEN: f64 = 0.618_033_988_749_895;
        let share = self.outlets.len() as f32 / self.whole as f32;
        self.due += self.flow * share * dt / particle;
        while self.due >= 1.0 {
            self.due -= 1.0;
            // Some outlets can be blocked, such as those under a rock that lies on the ground.
            for _ in 0..TRIES {
                self.released = self.released.wrapping_add(1);
                let at = (f64::from(self.released) * GOLDEN).fract() * self.outlets.len() as f64;
                let outlet = &self.outlets[at as usize];
                // As if they had come out one after the other since the last step.
                let on_the_way = self.random.range(0.0, self.speed * dt);
                let place = outlet.place + outlet.direction * (ahead + on_the_way);
                if free(place) {
                    let body = outlet.held.and_then(|(id, ..)| bodies.get(&id));
                    let along = body.map_or(Vec3::ZERO, |body| body.velocity_at(outlet.place));
                    release(place, outlet.direction * self.speed + along);
                    break;
                }
            }
        }
    }
}

impl Outlet {
    /// Finds the body that it is on. Returns whether there is one.
    fn take_hold(&mut self, world: &World, cell: f32) -> bool {
        let far = LOST * cell;
        let found = world.bodies.iter().find(|body| {
            let (lo, hi) = body.bounds();
            self.place.cmpge(lo - far).all()
                && self.place.cmple(hi + far).all()
                && body.piece.distance(body.to_local(self.place)) < far
        });
        self.held = found.map(|body| {
            let direction = body.rotation.inverse() * self.direction;
            (body.id, body.to_local(self.place), direction)
        });
        found.is_some()
    }
}

/// The bodies of a world by their ids.
pub fn by_id(world: &World) -> HashMap<u32, &Body> {
    world.bodies.iter().map(|body| (body.id, body)).collect()
}

/// Places all over a mesh with the way that its surface faces there, and its area in square metres.
fn places_all_over(triangles: &[[Vec3; 3]], cell: f32) -> (Vec<(Vec3, Vec3)>, f32) {
    let areas: Vec<f32> = triangles
        .iter()
        .map(|[a, b, c]| (b - a).cross(c - a).length() * 0.5)
        .collect();
    let area: f32 = areas.iter().sum();
    if !area.is_finite() || area <= 0.0 {
        return (Vec::new(), 0.0);
    }
    // A closed mesh that was modelled inside out has a negative volume. A flat one has next to none.
    let start = triangles[0][0];
    let volume = |[a, b, c]: &[Vec3; 3]| (a - start).dot((b - start).cross(c - start)) / 6.0;
    let inside_out = triangles.iter().map(volume).sum::<f32>() < -1e-3 * maths::powf(area, 1.5);
    let outwards = if inside_out { -1.0 } else { 1.0 };

    let count = (area / maths::powi(SPACING * cell, 2)).clamp(1.0, MAX_OUTLETS) as usize;
    let mut places = Vec::with_capacity(count);
    // Each place stands for the same area, so triangles get as many as they are big.
    let (mut n, mut passed) = (0, 0.0);
    for (&[a, b, c], area_here) in triangles.iter().zip(areas) {
        passed += area_here;
        let normal = (b - a).cross(c - a).normalize_or_zero() * outwards;
        while n < count && (n as f32 + 0.5) * area / count as f32 <= passed {
            // Spread evenly over a square, which is then folded into the triangle.
            let mut across = [0.754_877_7, 0.569_840_3].map(|step| (n as f32 * step).fract());
            if across[0] + across[1] > 1.0 {
                across = across.map(|part| 1.0 - part);
            }
            places.push((a + (b - a) * across[0] + (c - a) * across[1], normal));
            n += 1;
        }
    }
    (places, area)
}

/// Places all over the side of a mesh that faces in a direction, and how big that side is as seen from there,
/// in square metres. The mesh can have any shape, and be flat.
fn places_on(triangles: &[[Vec3; 3]], direction: Vec3, cell: f32) -> (Vec<Vec3>, f32) {
    // Everything is seen from the front: `u` and `v` go across, and `direction` comes closer.
    let (u, v) = direction.any_orthonormal_pair();
    let across = |p: Vec3| Vec2::new(p.dot(u), p.dot(v));
    let corners = || triangles.iter().flatten().map(|&p| across(p));
    let lo = corners().fold(Vec2::INFINITY, Vec2::min);
    let hi = corners().fold(Vec2::NEG_INFINITY, Vec2::max);
    let size = hi - lo;
    if !size.is_finite() || size.min_element() <= 0.0 {
        return (Vec::new(), 0.0);
    }
    let spacing = (SPACING * cell).max((size.element_product() / MAX_OUTLETS).sqrt());
    // At least one along each axis, however narrow it is.
    let counts = (size / spacing).round().max(Vec2::ONE);
    let step = size / counts;
    let (columns, rows) = (counts.x as usize, counts.y as usize);
    // How close the closest side is at each place, and whether that faces the right way.
    let mut front = vec![(f32::NEG_INFINITY, false); columns * rows];
    for &[a, b, c] in triangles {
        let [pa, pb, pc] = [a, b, c].map(|p| (across(p) - lo) / step - 0.5);
        let whole = (pb - pa).perp_dot(pc - pa);
        if whole.abs() < 1e-9 {
            continue; // Seen from its edge.
        }
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let faces = normal.dot(direction).abs() > FACING;
        let first = pa.min(pb).min(pc).ceil().max(Vec2::ZERO).as_uvec2();
        let last = pa.max(pb).max(pc).floor().min(counts - 1.0).as_ivec2();
        for y in first.y as i32..=last.y {
            for x in first.x as i32..=last.x {
                let p = Vec2::new(x as f32, y as f32);
                let share_b = (p - pa).perp_dot(pc - pa) / whole;
                let share_c = (pb - pa).perp_dot(p - pa) / whole;
                if share_b < -1e-4 || share_c < -1e-4 || share_b + share_c > 1.0 + 1e-4 {
                    continue;
                }
                let height = (a + (b - a) * share_b + (c - a) * share_c).dot(direction);
                let place = &mut front[y as usize * columns + x as usize];
                if height > place.0 {
                    *place = (height, faces);
                }
            }
        }
    }
    let places = front.iter().enumerate().filter(|(_, (_, faces))| *faces);
    let places: Vec<Vec3> = places
        .map(|(i, &(height, _))| {
            let at = Vec2::new((i % columns) as f32, (i / columns) as f32) + 0.5;
            let at = lo + at * step;
            u * at.x + v * at.y + direction * height
        })
        .collect();
    let area = places.len() as f32 * step.element_product();
    (places, area)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::tests::box_triangles;

    #[test]
    fn water_comes_out_all_over_one_side() {
        let triangles = box_triangles(Vec3::ZERO, Vec3::new(2.0, 1.0, 0.5));
        let (places, area) = places_on(&triangles, Vec3::Y, 0.2);
        assert_eq!(places.len(), 20 * 5);
        assert!((area - 1.0).abs() < 1e-3, "{area}");
        assert!(places.iter().all(|p| (p.y - 1.0).abs() < 1e-4));
        let middle = places.iter().sum::<Vec3>() / places.len() as f32;
        assert!(middle.distance(Vec3::new(1.0, 1.0, 0.25)) < 1e-3);
        // Edges count for one side only.
        let (places, area) = places_on(&triangles, Vec3::NEG_X, 0.2);
        assert_eq!(places.len(), 10 * 5);
        assert!((area - 0.5).abs() < 1e-3, "{area}");
    }

    #[test]
    fn water_comes_out_all_around_along_the_normals() {
        let mut triangles = box_triangles(Vec3::NEG_ONE, Vec3::new(1.0, 0.0, 1.0));
        for _ in 0..2 {
            let (places, area) = places_all_over(&triangles, 0.2);
            assert!((area - 16.0).abs() < 1e-3, "{area}");
            assert!(places.len().abs_diff(1600) < 5, "{}", places.len());
            let middle = Vec3::Y * -0.5;
            assert!(
                places
                    .iter()
                    .all(|(p, normal)| (p - middle).dot(*normal) > 0.4)
            );
            let up = places.iter().filter(|(_, normal)| *normal == Vec3::Y);
            assert!(up.count().abs_diff(400) < 5);
            // The same if it is inside out.
            triangles = triangles.iter().map(|&[a, b, c]| [a, c, b]).collect();
        }
    }

    #[test]
    fn a_flat_ring_lets_water_out_where_it_is() {
        let at =
            |angle: f32, radius: f32| Vec3::new(maths::cos(angle), 0.0, maths::sin(angle)) * radius;
        let mut triangles = Vec::new();
        for k in 0..32 {
            let [a, b] = [k, k + 1].map(|k| k as f32 / 32.0 * std::f32::consts::TAU);
            triangles.push([at(a, 1.0), at(b, 1.0), at(b, 2.0)]);
            triangles.push([at(a, 1.0), at(b, 2.0), at(a, 2.0)]);
        }
        // It doesn't matter which way it was modelled to face.
        for direction in [Vec3::Y, Vec3::NEG_Y] {
            let (places, area) = places_on(&triangles, direction, 0.1);
            assert!((area - 9.42).abs() < 0.3, "{area}");
            assert!(places.iter().all(|p| (0.9..2.1).contains(&p.length())));
        }
    }
}
