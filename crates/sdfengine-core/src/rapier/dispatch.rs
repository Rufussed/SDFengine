//! Tells Rapier where fields touch each other, and the ordinary shapes that other things have: boxes,
//! balls and capsules. It uses the same points and distances as `World::find_contacts`.

use super::shape::{Field, turn_box};
use crate::maths;
use glam::Vec3;
use rapier3d::parry::{
    math::Pose,
    query::{
        ClosestPoints, Contact, ContactManifold, NonlinearRigidMotion, PersistentQueryDispatcher,
        QueryDispatcher, ShapeCastHit, ShapeCastOptions, ShapeCastStatus, ShapeDistance,
        ShapeIntersection, TrackedContact, Unsupported,
        details::{ContactManifoldsWorkspace, NormalConstraints},
    },
    shape::{Cuboid, PackedFeatureId, Shape},
};
use std::f32::consts::FRAC_PI_4;

/// Contacts whose normals differ by less than this, as a cosine, are solved together as one flat patch.
const SAME_PATCH: f32 = 0.95;
/// At most this many places are looked at in two shapes that touch. The rest adds nothing but time.
const MOST_POINTS: usize = 9;
/// Two things are deep in each other from this share of the thickness of the thinner one on. Ways out that are less alike
/// than this, as a cosine, don't agree then.
const DEEP: f32 = 0.2;
const AGREES: f32 = 0.3;
/// Of two things that don't touch yet, places that are further apart than the nearest by more than this are left out, in
/// metres. Rapier only asks for less than that, unless they are fast.
const AS_NEAR: f32 = 0.05;
/// Distance between the points on the surface of a box, in metres.
const BOX_SPACING: f32 = 0.25;

/// Where two shapes touch. All in the space of the first, except `on_second`.
#[derive(Clone, Copy)]
struct Touch {
    on_first: Vec3,
    on_second: Vec3,
    /// Out of the first shape.
    normal: Vec3,
    distance: f32,
    /// Tells it from other touches of the same two shapes, and is the same in the next step.
    id: u32,
}

impl Touch {
    /// As seen from the other shape.
    fn swapped(self, second_to_first: &Pose) -> Self {
        Self {
            on_first: self.on_second,
            on_second: self.on_first,
            normal: second_to_first.rotation.inverse() * -self.normal,
            ..self
        }
    }
}

/// Points keep their place within their shape, so that is what they are recognised by.
fn id_of(p: Vec3, side: u32) -> u32 {
    let mixed = p.to_array().iter().fold(side, |sum, n| {
        (sum ^ n.to_bits())
            .wrapping_mul(0x9E37_79B1)
            .rotate_left(13)
    });
    mixed & 0x3FFF_FFFF
}

/// Balls that fill a round shape, if it is one. Those along a capsule overlap.
fn as_balls(shape: &dyn Shape) -> Option<Vec<(Vec3, f32)>> {
    if let Some(ball) = shape.as_ball() {
        return Some(vec![(Vec3::ZERO, ball.radius)]);
    }
    let capsule = shape.as_capsule()?;
    let (a, b) = (capsule.segment.a, capsule.segment.b);
    let gaps = (a.distance(b) / (capsule.radius * 0.5)).ceil().max(1.0) as usize;
    let along = move |i| a.lerp(b, i as f32 / gaps as f32);
    Some((0..=gaps).map(|i| (along(i), capsule.radius)).collect())
}

/// Points all over the surface of a box, corners and edges included.
fn box_points(half: Vec3) -> impl Iterator<Item = Vec3> {
    let gaps = (half * 2.0 / BOX_SPACING)
        .ceil()
        .clamp(Vec3::ONE, Vec3::splat(12.0))
        .as_uvec3();
    let at = move |x: u32, y: u32, z: u32| {
        (glam::UVec3::new(x, y, z).as_vec3() / gaps.as_vec3() * 2.0 - 1.0) * half
    };
    (0..=gaps.x).flat_map(move |x| {
        (0..=gaps.y).flat_map(move |y| {
            (0..=gaps.z)
                .filter(move |z| {
                    [(x, gaps.x), (y, gaps.y), (*z, gaps.z)]
                        .iter()
                        .any(|&(n, last)| n == 0 || n == last)
                })
                .map(move |z| at(x, y, z))
        })
    })
}

/// Tests points of the second shape against the first.
fn points_in_field(
    field: &Field,
    points: impl Iterator<Item = Vec3>,
    second: &Pose,
    margin: f32,
    side: u32,
    found: &mut Vec<Touch>,
) {
    found.extend(points.filter_map(|q| {
        let p = second * q;
        let (distance, normal) = field.near(p, margin)?;
        Some(Touch {
            on_first: p - normal * distance,
            on_second: q,
            normal,
            distance,
            id: id_of(q, side),
        })
    }));
}

/// Where a field touches any other shape, or `None` if that isn't supported.
fn touches(field: &Field, other: &dyn Shape, pos: &Pose, margin: f32) -> Option<Vec<Touch>> {
    let mut found = Vec::new();
    let back = pos.inverse();
    let flip = |touches: Vec<Touch>| touches.into_iter().map(|t| t.swapped(&back));
    if let Some(second) = other.as_shape::<Field>() {
        let near = turn_box(field.bounds(), &back, margin);
        points_in_field(field, second.points(near), pos, margin, 1, &mut found);
        let near = turn_box(second.bounds(), pos, margin);
        let mut others = Vec::new();
        points_in_field(second, field.points(near), &back, margin, 2, &mut others);
        found.extend(flip(others));
    } else if let Some(balls) = as_balls(other) {
        for (n, (centre, radius)) in balls.into_iter().enumerate() {
            let middle = pos * centre;
            let touches = field.touches_ball(middle, radius + margin).into_iter();
            found.extend(touches.enumerate().map(|(k, (distance, normal))| Touch {
                on_first: middle - normal * distance,
                on_second: centre - back.rotation * normal * radius,
                normal,
                distance: distance - radius,
                id: (n * 8 + k) as u32,
            }));
        }
    } else if let Some(cuboid) = other.as_cuboid() {
        let points = box_points(cuboid.half_extents);
        points_in_field(field, points, pos, margin, 1, &mut found);
        let half = cuboid.half_extents;
        let near = turn_box((-half, half), pos, margin);
        let inside = field.points(near).filter_map(|p| {
            let (distance, normal) = box_surface(cuboid, back * p);
            let q = back * p;
            (distance < margin).then(|| Touch {
                on_first: q - normal * distance,
                on_second: p,
                normal,
                distance,
                id: id_of(p, 2),
            })
        });
        let inside: Vec<Touch> = inside.collect();
        found.extend(flip(inside));
    } else {
        let space = other.as_halfspace()?;
        // Solid behind a plane through its origin.
        let up = pos.rotation * space.normal;
        let floor = pos.translation.dot(up);
        found.extend(field.points(field.bounds()).filter_map(|p| {
            let distance = p.dot(up) - floor;
            (distance < margin).then(|| Touch {
                on_first: p,
                on_second: back * (p - up * distance),
                normal: -up,
                distance,
                id: id_of(p, 2),
            })
        }));
    }
    Some(found)
}

/// Distance to a box around the origin, negative inside, and the way out.
fn box_surface(cuboid: &Cuboid, p: Vec3) -> (f32, Vec3) {
    let out = p.abs() - cuboid.half_extents;
    let outside = out.max(Vec3::ZERO);
    let distance = outside.length();
    if distance > 1e-6 {
        return (distance, outside * p.signum() / distance);
    }
    let axis = out.max_position();
    let mut normal = Vec3::ZERO;
    normal[axis] = 1f32.copysign(p[axis]);
    (out[axis], normal)
}

/// When two fields are deep in each other, some of their points are past the middle, and the nearest way out for those
/// is the opposite one. Then both would hold each other there. So this keeps only those that agree with the most.
fn take_one_way_out(found: &mut Vec<Touch>, g1: &dyn Shape, g2: &dyn Shape) {
    let thin = |shape: &dyn Shape| {
        let (lo, hi) = shape.as_shape::<Field>()?.bounds();
        Some((hi - lo).min_element())
    };
    let (Some(one), Some(other)) = (thin(g1), thin(g2)) else {
        return;
    };
    let deepest = found.iter().map(|t| -t.distance).fold(0.0, f32::max);
    if deepest < DEEP * one.min(other) {
        return;
    }
    let way: Vec3 = (found.iter())
        .map(|t| t.normal * (-t.distance).max(0.0))
        .sum();
    if let Some(way) = way.try_normalize() {
        found.retain(|t| t.normal.dot(way) > AGREES);
    }
}

/// Something fast is looked for further ahead. What it reaches first counts then, and not what is beside that.
fn keep_nearest(found: &mut Vec<Touch>) {
    let nearest = found.iter().map(|t| t.distance);
    let nearest = nearest.fold(f32::INFINITY, f32::min).max(0.0);
    found.retain(|t| t.distance < nearest + AS_NEAR);
}

/// Leaves the touches that matter: the outermost in eight directions, which decide whether something
/// balances, and the deepest.
fn thin_out(found: &mut Vec<Touch>) {
    if found.len() <= MOST_POINTS {
        return;
    }
    let normal = found.iter().map(|t| t.normal).sum::<Vec3>();
    let (t1, t2) = normal.normalize_or(Vec3::Y).any_orthonormal_pair();
    let furthest = |dir: Vec3| {
        let far = |t: &Touch| t.on_first.dot(dir);
        (0..found.len()).max_by(|&i, &j| far(&found[i]).total_cmp(&far(&found[j])))
    };
    let mut picks: Vec<usize> = (0..8)
        .filter_map(|k| {
            let angle = k as f32 * FRAC_PI_4 + 0.3;
            furthest(t1 * maths::cos(angle) + t2 * maths::sin(angle))
        })
        .chain((0..found.len()).min_by(|&i, &j| found[i].distance.total_cmp(&found[j].distance)))
        .collect();
    picks.sort_unstable();
    picks.dedup();
    *found = picks.into_iter().map(|i| found[i]).collect();
}

/// All touches between two shapes of which at least one is a field.
fn find(pos12: &Pose, g1: &dyn Shape, g2: &dyn Shape, margin: f32) -> Option<Vec<Touch>> {
    if let Some(field) = g1.as_shape::<Field>() {
        return touches(field, g2, pos12, margin);
    }
    let field = g2.as_shape::<Field>()?;
    let found = touches(field, g1, &pos12.inverse(), margin)?;
    let swapped = found
        .into_iter()
        .map(|t| t.swapped(&pos12.inverse()))
        .collect();
    Some(swapped)
}

pub struct FieldDispatcher;

impl<M: Default + Clone, C: Default + Copy> PersistentQueryDispatcher<M, C> for FieldDispatcher {
    fn contact_manifolds(
        &self,
        pos12: &Pose,
        g1: &dyn Shape,
        g2: &dyn Shape,
        prediction: f32,
        manifolds: &mut Vec<ContactManifold<M, C>>,
        _: &mut Option<ContactManifoldsWorkspace>,
    ) -> Result<(), Unsupported> {
        let mut found = find(pos12, g1, g2, prediction).ok_or(Unsupported)?;
        take_one_way_out(&mut found, g1, g2);
        keep_nearest(&mut found);
        thin_out(&mut found);
        // One manifold for each side that is touched.
        let mut patches: Vec<Vec<Touch>> = Vec::new();
        for touch in found {
            let same = |patch: &&mut Vec<Touch>| patch[0].normal.dot(touch.normal) > SAME_PATCH;
            match patches.iter_mut().find(same) {
                Some(patch) => patch.push(touch),
                None => patches.push(vec![touch]),
            }
        }
        let known: Vec<TrackedContact<C>> = manifolds
            .iter()
            .flat_map(|m| m.points.iter().copied())
            .collect();
        manifolds.resize_with(patches.len(), ContactManifold::new);
        for (manifold, patch) in manifolds.iter_mut().zip(patches) {
            let normal = patch.iter().map(|t| t.normal).sum::<Vec3>().normalize();
            manifold.local_n1 = normal;
            manifold.local_n2 = pos12.rotation.inverse() * -normal;
            manifold.points.clear();
            manifold.points.extend(patch.iter().map(|t| {
                let id = PackedFeatureId::vertex(t.id);
                TrackedContact::new(t.on_first, t.on_second, id, id, t.distance)
            }));
            // Carries over how hard each one pushed in the last step.
            manifold.match_contacts(&known);
        }
        Ok(())
    }

    fn contact_manifold_convex_convex(
        &self,
        _: &Pose,
        _: &dyn Shape,
        _: &dyn Shape,
        _: Option<&dyn NormalConstraints>,
        _: Option<&dyn NormalConstraints>,
        _: f32,
        _: &mut ContactManifold<M, C>,
    ) -> Result<(), Unsupported> {
        Err(Unsupported)
    }
}

impl QueryDispatcher for FieldDispatcher {
    fn intersection_test(
        &self,
        pos12: &Pose,
        g1: &dyn Shape,
        g2: &dyn Shape,
    ) -> Result<ShapeIntersection, Unsupported> {
        let found = find(pos12, g1, g2, 0.0).ok_or(Unsupported)?;
        Ok(ShapeIntersection {
            intersecting: !found.is_empty(),
            subshape1: 0,
            subshape2: 0,
        })
    }

    fn distance(
        &self,
        _: &Pose,
        _: &dyn Shape,
        _: &dyn Shape,
    ) -> Result<ShapeDistance, Unsupported> {
        Err(Unsupported)
    }

    fn contact(
        &self,
        pos12: &Pose,
        g1: &dyn Shape,
        g2: &dyn Shape,
        prediction: f32,
    ) -> Result<Option<Contact>, Unsupported> {
        let found = find(pos12, g1, g2, prediction).ok_or(Unsupported)?;
        let deepest = found
            .into_iter()
            .min_by(|a, b| a.distance.total_cmp(&b.distance));
        Ok(deepest.map(|t| {
            let back = pos12.rotation.inverse() * -t.normal;
            Contact::new(t.on_first, t.on_second, t.normal, back, t.distance)
        }))
    }

    fn closest_points(
        &self,
        _: &Pose,
        _: &dyn Shape,
        _: &dyn Shape,
        _: f32,
    ) -> Result<ClosestPoints, Unsupported> {
        Err(Unsupported)
    }

    /// Only for round shapes, such as a walking player.
    fn cast_shapes(
        &self,
        pos12: &Pose,
        velocity: Vec3,
        g1: &dyn Shape,
        g2: &dyn Shape,
        options: ShapeCastOptions,
    ) -> Result<Option<ShapeCastHit>, Unsupported> {
        if let (Some(field), Some(balls)) = (g1.as_shape::<Field>(), as_balls(g2)) {
            return Ok(sweep(field, &balls, pos12, velocity, options));
        }
        let (Some(balls), Some(field)) = (as_balls(g1), g2.as_shape::<Field>()) else {
            return Err(Unsupported);
        };
        let back = pos12.inverse();
        let hit = sweep(field, &balls, &back, back.rotation * -velocity, options);
        Ok(hit.map(ShapeCastHit::swapped))
    }

    fn cast_shapes_nonlinear(
        &self,
        _: &NonlinearRigidMotion,
        _: &dyn Shape,
        _: &NonlinearRigidMotion,
        _: &dyn Shape,
        _: f32,
        _: f32,
        _: bool,
    ) -> Result<Option<ShapeCastHit>, Unsupported> {
        Err(Unsupported)
    }
}

/// Moves balls towards a field until one of them gets within the target distance.
fn sweep(
    field: &Field,
    balls: &[(Vec3, f32)],
    pose: &Pose,
    velocity: Vec3,
    options: ShapeCastOptions,
) -> Option<ShapeCastHit> {
    /// Counts as touching, and the least it moves at once, in metres.
    const CLOSE: f32 = 0.002;
    const STEP: f32 = 0.02;
    let speed = velocity.length();
    if speed < 1e-6 {
        return None;
    }
    let mut time = 0.0;
    for _ in 0..500 {
        let at = |centre: Vec3| pose * centre + velocity * time;
        let gaps = balls
            .iter()
            .map(|&(c, r)| field.distance(at(c)) - r - options.target_distance);
        let gap = gaps.fold(f32::INFINITY, f32::min);
        if gap < CLOSE {
            // The distances can be too short, so this looks where exactly it touches.
            let mut nearest: Option<(f32, Vec3, Vec3, f32)> = None;
            for &(centre, radius) in balls {
                let reach = radius + options.target_distance + CLOSE;
                for (distance, normal) in field.touches_ball(at(centre), reach) {
                    let gap = distance - radius;
                    let leaves = velocity.dot(normal) > -1e-3 * speed;
                    if (!leaves || options.stop_at_penetration)
                        && nearest.is_none_or(|(least, ..)| gap < least)
                    {
                        nearest = Some((gap, centre, normal, radius));
                    }
                }
            }
            if let Some((gap, centre, normal, radius)) = nearest {
                let within = time == 0.0 && gap < options.target_distance;
                let back = pose.rotation.inverse() * -normal;
                return Some(ShapeCastHit {
                    time_of_impact: time,
                    witness1: at(centre) - normal * (gap + radius),
                    witness2: centre + back * radius,
                    normal1: normal,
                    normal2: back,
                    status: if within {
                        ShapeCastStatus::PenetratingOrWithinTargetDist
                    } else {
                        ShapeCastStatus::Converged
                    },
                    subshape1: 0,
                    subshape2: 0,
                });
            }
        }
        time += gap.max(STEP) / speed;
        if time > options.max_time_of_impact {
            return None;
        }
    }
    None
}
