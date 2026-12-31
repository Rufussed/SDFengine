//! Carved pieces and indestructible solids as a shape of Rapier's, by their distance fields. Nothing is
//! simplified: the same grids are carved, drawn and collided with.

use crate::{
    piece::{Bounds, Piece, points_within},
    solid::Solid,
};
use glam::Vec3;
use rapier3d::parry::{
    bounding_volume::{Aabb, BoundingSphere, BoundingVolume},
    mass_properties::MassProperties,
    math::{Pose, Vector},
    query::{PointProjection, PointQuery, Ray, RayCast, RayIntersection},
    shape::{FeatureId, Shape, ShapeType, TypedShape},
};

/// A solid that is given by the distance to its surface.
#[derive(Clone)]
pub enum Field {
    /// Relative to its centre of mass.
    Piece(Piece),
    /// In world space.
    Solid(Solid),
}

impl Field {
    pub fn bounds(&self) -> Bounds {
        match self {
            Self::Piece(piece) => (piece.min, piece.min + piece.size()),
            Self::Solid(solid) => (solid.min, solid.max),
        }
    }

    /// The distance to the surface, negative inside, and the way out, if that is less than `margin`.
    pub fn near(&self, p: Vec3, margin: f32) -> Option<(f32, Vec3)> {
        match self {
            Self::Piece(piece) => piece.near_surface(p, margin),
            Self::Solid(solid) => Some(solid.surface(p)).filter(|(d, _)| *d < margin),
        }
    }

    /// Never more than the distance to the surface.
    pub fn distance(&self, p: Vec3) -> f32 {
        match self {
            Self::Piece(piece) => piece.distance(p),
            Self::Solid(solid) => solid.round_surface(p).0,
        }
    }

    /// Where a ball around `centre` touches: the distances from there to the surface, and the ways out.
    pub fn touches_ball(&self, centre: Vec3, radius: f32) -> Vec<(f32, Vec3)> {
        match self {
            Self::Piece(piece) => {
                let touches = piece.touches_ball(centre, radius).into_iter();
                touches.map(|t| (t.distance, t.normal)).collect()
            }
            Self::Solid(solid) => {
                let touch = Some(solid.round_surface(centre)).filter(|(d, _)| *d < radius);
                touch.into_iter().collect()
            }
        }
    }

    /// The points on its surface that are tested against other shapes, as far as they lie in a box.
    pub fn points(&self, area: Bounds) -> impl Iterator<Item = Vec3> {
        let (points, groups): (&[Vec3], &[Bounds]) = match self {
            Self::Piece(piece) => (&piece.shell, &piece.shell_groups),
            Self::Solid(solid) => (&solid.points, &solid.point_groups),
        };
        points_within(points, groups, area)
    }
}

impl Shape for Field {
    fn compute_local_aabb(&self) -> Aabb {
        let (min, max) = self.bounds();
        Aabb::new(min, max)
    }

    fn compute_local_bounding_sphere(&self) -> BoundingSphere {
        self.compute_local_aabb().bounding_sphere()
    }

    fn clone_dyn(&self) -> Box<dyn Shape> {
        Box::new(self.clone())
    }

    fn scale_dyn(&self, _: Vector, _: u32) -> Option<Box<dyn Shape>> {
        None
    }

    /// These come from the piece itself, see `Engine::follow`.
    fn mass_properties(&self, _: f32) -> MassProperties {
        MassProperties::default()
    }

    fn shape_type(&self) -> ShapeType {
        ShapeType::Custom
    }

    fn as_typed_shape(&self) -> TypedShape<'_> {
        TypedShape::Custom(self)
    }

    fn ccd_thickness(&self) -> f32 {
        let (min, max) = self.bounds();
        (max - min).min_element() * 0.5
    }

    fn ccd_angular_thickness(&self) -> f32 {
        std::f32::consts::FRAC_PI_2
    }
}

impl PointQuery for Field {
    fn project_local_point(&self, p: Vector, solid: bool) -> PointProjection {
        let (distance, normal) = self.near(p, f32::INFINITY).unwrap_or((0.0, Vec3::Y));
        let is_inside = distance < 0.0;
        let point = if is_inside && solid {
            p
        } else {
            p - normal * distance
        };
        PointProjection {
            is_inside,
            point,
            subshape: 0,
        }
    }

    fn project_local_point_and_get_feature(&self, p: Vector) -> (PointProjection, FeatureId) {
        (self.project_local_point(p, false), FeatureId::Unknown)
    }
}

impl RayCast for Field {
    fn cast_local_ray_and_get_normal(
        &self,
        ray: &Ray,
        longest: f32,
        _solid: bool,
    ) -> Option<RayIntersection> {
        const CLOSE: f32 = 0.005;
        let speed = ray.dir.length();
        let at_box = self.compute_local_aabb();
        let mut time = at_box.cast_local_ray(ray, longest, true)?;
        for _ in 0..200 {
            let p = ray.point_at(time);
            let gap = self.distance(p);
            if gap < CLOSE {
                let (_, normal) = self.near(p, CLOSE * 2.0)?;
                return Some(RayIntersection::new(time, normal, FeatureId::Unknown));
            }
            time += gap / speed;
            if time > longest
                || !at_box
                    .loosened(CLOSE)
                    .contains_local_point(ray.point_at(time))
            {
                return None;
            }
        }
        None
    }
}

/// A box in one space, as the box around it in another.
pub fn turn_box((lo, hi): Bounds, pose: &Pose, margin: f32) -> Bounds {
    let around = Aabb::new(lo, hi).transform_by(pose).loosened(margin);
    (around.mins, around.maxs)
}
