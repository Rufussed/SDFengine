//! Which sides of an object are fused to its neighbours, for objects in a building.
//!
//! Every side is, unless a custom property says otherwise. Two objects are only joined if neither of
//! them has the side that faces the other one off. What isn't joined still touches, so it rests on its
//! neighbour, and can slide or topple off.

use crate::level::BoxShape;
use glam::{Mat3, Quat, Vec3};

/// The custom property of each side, with the axis of the object that it faces along and the direction
/// on that. Front and back are as Blender's views show them, with its y axis turned to -z.
pub const SIDES: [(&str, usize, f32); 6] = [
    ("bond_left", 0, -1.0),
    ("bond_right", 0, 1.0),
    ("bond_bottom", 1, -1.0),
    ("bond_top", 1, 1.0),
    ("bond_back", 2, -1.0),
    ("bond_front", 2, 1.0),
];

/// The direction that a side faces along the object's own axes, by its name without `bond_`.
pub fn side(name: &str) -> Option<Vec3> {
    let known = |(key, ..): &&(&str, usize, f32)| key.strip_prefix("bond_") == Some(name);
    let &(_, axis, sign) = SIDES.iter().find(known)?;
    Some(Vec3::AXES[axis] * sign)
}

/// Objects count as touching from this distance, in metres.
const TOUCH: f32 = 0.1;

/// The sides of an object that are not fused, in the order of [`SIDES`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bonds {
    pub off: [bool; 6],
}

impl Bonds {
    /// For an object with a negative scale. Its box is measured with the x axis the other way round,
    /// because a rotation can't mirror.
    pub fn mirrored(mut self) -> Self {
        self.off.swap(0, 1);
        self
    }

    /// Whether the side that faces the ground is fused, if the object is turned like this.
    pub fn hold_below(&self, rotation: Quat) -> bool {
        let down = rotation.inverse() * Vec3::NEG_Y;
        let sides = SIDES.iter().zip(self.off);
        let lowest = sides
            .max_by(|((_, a, x), _), ((_, b, y), _)| (down[*a] * x).total_cmp(&(down[*b] * y)));
        lowest.is_some_and(|(_, off)| !off)
    }

    /// Whether the side of `own` that `other` is on is fused. If it reaches in from several sides, one
    /// of them is enough. If it only touches an edge, both sides that meet there have to be.
    fn hold(&self, own: &BoxShape, other: &BoxShape) -> bool {
        if self.off == [false; 6] {
            return true;
        }
        let (sides, only_edge) = sides_towards(own, other);
        let mut fused = sides.iter().zip(self.off).filter(|(on, _)| **on);
        if only_edge {
            fused.all(|(_, off)| !off)
        } else {
            fused.any(|(_, off)| !off)
        }
    }
}

/// Whether two objects that touch are fused.
pub fn are_bonded(a: (&BoxShape, &Bonds), b: (&BoxShape, &Bonds)) -> bool {
    a.1.hold(a.0, b.0) && b.1.hold(b.0, a.0)
}

/// The sides of `own` that `other` is on, in the order of [`SIDES`], and whether it only touches the edge
/// or the corner between them.
fn sides_towards(own: &BoxShape, other: &BoxShape) -> ([bool; 6], bool) {
    let back = own.rotation.inverse();
    let own_half = own.size * 0.5;
    let half = Mat3::from_quat(back * other.rotation).abs() * (other.size * 0.5);
    let middle = back * (other.centre - own.centre);
    let (lo, hi) = (middle - half, middle + half);
    // How far it reaches into this object from each side. A side that it doesn't reach at all, or that
    // it reaches from the opposite one, doesn't count.
    let depths = SIDES.map(|(_, axis, sign)| {
        let (near, far) = if sign > 0.0 {
            (hi[axis], lo[axis])
        } else {
            (-lo[axis], -hi[axis])
        };
        let depth = own_half[axis] - far;
        let from_here = near > own_half[axis] - TOUCH && depth < 2.0 * own_half[axis] - TOUCH;
        from_here.then_some(depth.max(0.0))
    });
    let least = depths
        .iter()
        .flatten()
        .fold(f32::INFINITY, |a, b| a.min(*b));
    if least < f32::INFINITY {
        // Something at a corner overlaps two sides, but it lies against the one it is less deep in.
        let sides = depths.map(|depth| depth.is_some_and(|depth| depth < least + TOUCH));
        let several = sides.iter().filter(|on| **on).count() > 1;
        return (sides, several && least < TOUCH);
    }
    // One goes through the other, so they touch along the sides that the other sticks out of.
    let sticks_out = SIDES.map(|(_, axis, sign)| {
        let end = if sign > 0.0 { hi[axis] } else { -lo[axis] };
        end > own_half[axis] + TOUCH
    });
    if sticks_out == [false; 6] {
        return ([true; 6], false); // It lies inside.
    }
    (sticks_out, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cuboid(centre: Vec3, size: Vec3) -> BoxShape {
        BoxShape {
            centre,
            size,
            rotation: Quat::IDENTITY,
            round: false,
        }
    }

    fn names(own: &BoxShape, other: &BoxShape) -> Vec<&'static str> {
        let (sides, _) = sides_towards(own, other);
        let on = SIDES.iter().zip(sides).filter(|(_, on)| *on);
        on.map(|((name, ..), _)| &name[5..]).collect()
    }

    #[test]
    fn neighbours_are_on_the_side_they_touch() {
        let block = cuboid(Vec3::ZERO, Vec3::new(4.0, 2.0, 2.0));
        for (at, side, opposite) in [
            (Vec3::NEG_X * 4.0, "left", "right"),
            (Vec3::Y * 2.0, "top", "bottom"),
            // Blender's front is towards its -y, which is z here.
            (Vec3::Z * 2.0, "front", "back"),
        ] {
            let other = cuboid(at, block.size);
            assert_eq!(names(&block, &other), [side]);
            assert_eq!(names(&other, &block), [opposite]);
        }
    }

    #[test]
    fn sides_turn_with_the_object() {
        let mut block = cuboid(Vec3::ZERO, Vec3::splat(2.0));
        // Its right side ends up on top.
        block.rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let above = cuboid(Vec3::Y * 2.0, Vec3::splat(2.0));
        assert_eq!(names(&block, &above), ["right"]);
        assert_eq!(names(&above, &block), ["bottom"]);
    }

    #[test]
    fn overlapping_objects_have_sides_as_well() {
        // Two walls that meet at a corner, flush with the end of the first.
        let front = cuboid(Vec3::new(0.0, 5.0, 0.0), Vec3::new(20.0, 10.0, 1.0));
        let side = cuboid(Vec3::new(9.5, 5.0, -5.5), Vec3::new(1.0, 10.0, 10.0));
        assert_eq!(names(&front, &side), ["back"]);
        assert_eq!(names(&side, &front), ["front"]);
        // A floor that is let into a wall.
        let floor = cuboid(Vec3::new(0.0, 5.0, -4.7), Vec3::new(18.0, 1.0, 9.0));
        assert_eq!(names(&floor, &front), ["front"]);
        assert_eq!(names(&front, &floor), ["back"]);
        // A pillar that goes through a floor.
        let pillar = cuboid(Vec3::new(0.0, 5.0, -5.0), Vec3::new(1.0, 10.0, 1.0));
        assert_eq!(names(&pillar, &floor), ["left", "right", "back", "front"]);
        assert_eq!(names(&floor, &pillar), ["bottom", "top"]);
        // The same at the corner of the floor, level with its edges.
        let pillar = cuboid(Vec3::new(-8.5, 5.0, -8.7), Vec3::new(1.0, 10.0, 1.0));
        assert_eq!(names(&pillar, &floor), ["right", "front"]);
    }

    #[test]
    fn the_side_that_faces_the_ground_turns_with_the_object() {
        let mut bonds = Bonds::default();
        bonds.off[2] = true;
        assert!(!bonds.hold_below(Quat::from_rotation_y(1.0)));
        // Upside down, and on its side.
        assert!(bonds.hold_below(Quat::from_rotation_x(3.1)));
        assert!(bonds.hold_below(Quat::from_rotation_z(1.5)));
    }
}
