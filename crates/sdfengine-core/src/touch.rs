//! Where exactly a ball touches a piece.
//!
//! The distances in a grid are right at the surface, but near cuts and odd shapes they can be too short
//! further out, and nothing beyond the box around a piece is in the grid at all. A ball that trusted them
//! would rest on thin air. So this looks for the solid points that really are the nearest.

use crate::piece::Piece;
use glam::{UVec3, Vec3};

/// Directions that are closer together than this, as a cosine, lead to the same side of a piece.
const SAME_SIDE: f32 = 0.75;
/// At most this many places are looked at, and at most this many are touched at once.
const MOST_TRIED: usize = 8;
const MOST_FOUND: usize = 4;

/// Where a ball touches something.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    /// From the middle of the ball to the surface, negative if the middle is inside.
    pub distance: f32,
    /// The way out, towards the ball.
    pub normal: Vec3,
}

impl Piece {
    /// All the places where a ball around `centre` touches the piece, the nearest first: one for each side
    /// of it, such as the two walls of a crack.
    pub fn touches_ball(&self, centre: Vec3, radius: f32) -> Vec<Touch> {
        if self.distance(centre) >= radius {
            // This is never too long.
            return Vec::new();
        }
        if let Some((depth, normal)) = self.penetration(centre) {
            return vec![Touch {
                distance: -depth,
                normal,
            }];
        }
        let on_box = centre.clamp(self.min, self.min + self.size());
        if self.grid_distance(on_box) < -radius {
            // Nothing is cut from it near here, so only the box matters.
            let (distance, normal) = self.clearance(centre);
            return vec![Touch { distance, normal }];
        }

        let mut found: Vec<Touch> = Vec::new();
        let mut tried: Vec<Vec3> = Vec::new();
        let is_near = |dir: Vec3, others: &[Vec3]| others.iter().any(|o| o.dot(dir) > SAME_SIDE);
        for (_, start) in self.solid_nodes(centre, radius + self.cell) {
            let dir = (start - centre).normalize_or(Vec3::NEG_Y);
            if is_near(dir, &tried) {
                continue;
            }
            tried.push(dir);
            let (distance, dir) = self.nearest_from(centre, start);
            let known = |t: &Touch| t.normal.dot(-dir) > SAME_SIDE;
            if distance < radius && !found.iter().any(known) {
                found.push(Touch {
                    distance,
                    normal: -dir,
                });
            }
            if tried.len() == MOST_TRIED || found.len() == MOST_FOUND {
                break;
            }
        }
        found.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        found
    }

    /// The solid nodes within reach of a point, with how far they are, the nearest first.
    fn solid_nodes(&self, centre: Vec3, reach: f32) -> Vec<(f32, Vec3)> {
        let last = (self.dims - 1).as_vec3();
        let lo = ((centre - reach - self.min) / self.cell).ceil();
        let hi = ((centre + reach - self.min) / self.cell).floor();
        if lo.cmpgt(last).any() || hi.cmplt(Vec3::ZERO).any() {
            return Vec::new();
        }
        let (lo, hi) = (lo.max(Vec3::ZERO).as_uvec3(), hi.min(last).as_uvec3());
        let mut nodes = Vec::new();
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let n = UVec3::new(x, y, z);
                    let p = self.min + n.as_vec3() * self.cell;
                    let distance = p.distance(centre);
                    if distance < reach && self.grid[self.index(n)] < 0.0 {
                        nodes.push((distance, p));
                    }
                }
            }
        }
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        nodes
    }

    /// Starts from a solid point, and slides along the surface to where that is nearest to `centre`.
    /// Returns how far that is, and in which direction.
    fn nearest_from(&self, centre: Vec3, start: Vec3) -> (f32, Vec3) {
        let mut dir = (start - centre).normalize_or(Vec3::NEG_Y);
        let mut best = self.first_solid(centre, dir, start.distance(centre));
        let mut turn = 0.4;
        // Right at the surface there is nothing closer, and it would look for that behind itself forever.
        while turn > 0.01 && best > 1e-4 {
            let (u, v) = dir.any_orthonormal_pair();
            let mut better = false;
            for side in [u, -u, v, -v] {
                let to = (dir + side * turn).normalize();
                // Only worth following if it is solid a little closer than the best so far.
                let closer = best - 1e-4;
                if self.distance(centre + to * closer) < 0.0 {
                    best = self.first_solid(centre, to, closer);
                    dir = to;
                    better = true;
                    break;
                }
            }
            if !better {
                turn *= 0.5;
            }
        }
        (best, dir)
    }

    /// Goes back from a solid point towards `centre` until that is about to leave the solid.
    fn first_solid(&self, centre: Vec3, dir: Vec3, from: f32) -> f32 {
        let (mut solid, mut empty) = (from, 0.0);
        let step = self.cell * 0.25;
        while solid > step {
            if self.distance(centre + dir * (solid - step)) >= 0.0 {
                empty = solid - step;
                break;
            }
            solid -= step;
        }
        for _ in 0..8 {
            let middle = (solid + empty) * 0.5;
            if self.distance(centre + dir * middle) < 0.0 {
                solid = middle;
            } else {
                empty = middle;
            }
        }
        solid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ball_touches_only_what_is_there() {
        // A ball in a box: its corners are empty.
        let piece = Piece::ball(3.0, 0.0, 0.25, 1.0);
        let middle = piece.box_centre();
        let dir = Vec3::new(1.0, 0.8, 0.9).normalize();
        assert!(piece.touches_ball(middle + dir * 4.1, 1.0).is_empty());
        for dir in [dir, Vec3::X, Vec3::new(1.0, 0.2, -0.3).normalize()] {
            let found = piece.touches_ball(middle + dir * 3.9, 1.0);
            assert_eq!(found.len(), 1, "{found:?}");
            let touch = found[0];
            assert!((touch.distance - 0.9).abs() < 0.04, "{touch:?}");
            assert!(touch.normal.dot(dir) > 0.97, "{touch:?}");
        }
    }

    #[test]
    fn a_ball_whose_middle_is_at_the_surface_is_done_in_no_time() {
        let piece = Piece::ball(3.0, 0.0, 0.25, 1.0);
        let middle = piece.box_centre();
        for deep in [0.0, 1e-5, 1e-3] {
            let centre = middle + Vec3::X * (3.0 - deep);
            let (distance, _) = piece.nearest_from(centre, middle + Vec3::X * 2.75);
            assert!(distance < 0.05, "{deep}: {distance}");
        }
    }

    #[test]
    fn a_ball_in_a_gap_touches_both_sides() {
        // A slot of 1.4 m wide.
        let mut piece = Piece::cuboid(Vec3::splat(10.0));
        let middle = (piece.dims.x - 1) as f32 * 0.5;
        let (width, cell) = (piece.dims.x as usize, piece.cell);
        for (n, d) in std::sync::Arc::make_mut(&mut piece.grid)
            .iter_mut()
            .enumerate()
        {
            *d = d.max(0.7 - ((n % width) as f32 - middle).abs() * cell);
        }
        let top = piece.box_centre() + Vec3::Y * 5.0;
        let found = piece.touches_ball(top + Vec3::Y * 0.5, 1.0);
        assert!(found.len() == 2, "{found:?}");
        assert!(found[0].normal.x * found[1].normal.x < 0.0, "{found:?}");
        assert!(found.iter().all(|t| t.normal.y > 0.3), "{found:?}");
    }
}
