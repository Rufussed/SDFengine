//! What a standing building can carry.
//!
//! Its columns and walls share the load of everything above them, as one cross-section. A layer that
//! was damaged is looked at as a whole: losing a pillar or two is no problem, but once too little is
//! left, or it is all on one side, the building gives way there.

use crate::{
    chunks,
    physics::{Body, Effect, World},
    piece::Burden,
    structure::Part,
    substance::Substance,
};
use glam::{Mat3, Quat, Vec2, Vec3, Vec3Swizzles};

/// Height of the strip that is lost all the way across where a building gives way, in metres...
const GAP: f32 = 1.0;
/// ...and on the side under the most stress, so that it leans over that way. That side starts this
/// far behind the centre of mass of what is above, and goes on for this distance.
const BUCKLE_PAST: f32 = 6.0;
const BUCKLE_REACH: f32 = 80.0;
/// Its height is this share of the width of what still carried the building.
const BUCKLE_SLOPE: f32 = 0.15;
const MIN_BUCKLE: f32 = 6.0;
/// None of this is more than this share of the width, for small models.
const SMALL: f32 = 0.2;
/// Damage is looked at in layers this far apart, or further if there would be too many of them.
const LAYER: f32 = 0.5;
const MAX_LAYERS: f32 = 40.0;

/// A layer that can't carry what is above it.
struct Failure {
    /// How many times too much it is.
    overload: f32,
    /// Below the centre of mass of everything above.
    point: Vec3,
    /// The direction in which the stress was highest.
    towards: Vec3,
    /// The greatest distance between two things that carry there.
    width: f32,
}

/// Whether a body helps to carry a building. Floors do at their own height, where they lie between
/// what is above and below them.
fn carries(body: &Body) -> bool {
    matches!(body.part, Some(Part::Column | Part::Slab | Part::Cladding))
}

impl World {
    /// Whether a building is carried by several columns or walls together. A lone column is looked at
    /// in more detail in `structure.rs`.
    pub fn is_framed(&self, cluster: u32) -> bool {
        let mut towers = self
            .bodies
            .iter()
            .filter(|b| b.cluster == cluster && carries(b) && b.part != Some(Part::Slab))
            .map(|b| b.tower);
        towers
            .next()
            .is_some_and(|first| towers.any(|tower| tower != first))
    }

    /// Checks the layers of standing buildings between the given heights, and breaks each building
    /// at its weakest one if that can't carry what is above it. Returns whether any broke.
    pub fn check_frames(&mut self, anchored: &[u32], damage: &[(f32, f32)]) -> bool {
        let mut broke = false;
        for &cluster in anchored {
            if damage.is_empty() || !self.is_framed(cluster) {
                continue;
            }
            if let Some(failure) = self.weakest_layer(cluster, damage) {
                self.give_way(cluster, &failure);
                broke = true;
            }
        }
        broke
    }

    fn weakest_layer(&self, cluster: u32, damage: &[(f32, f32)]) -> Option<Failure> {
        let members = || self.bodies.iter().filter(|b| b.cluster == cluster);
        let burdens: Vec<Burden> = members()
            .map(|b| {
                let (lo, hi) = b.bounds();
                Burden {
                    bottom: lo.y,
                    top: hi.y,
                    mass: b.piece.mass + b.water_load,
                    centre: b.position.xz(),
                }
            })
            .collect();
        let ground = burdens.iter().fold(f32::INFINITY, |y, b| y.min(b.bottom));
        let roof = burdens.iter().fold(ground, |y, b| y.max(b.top));
        // The lowest layer rests on the ground, so it can't be missing.
        let mut layers: Vec<f32> = Vec::new();
        for (low, high) in damage {
            let (low, high) = (low.max(ground + LAYER), high.min(roof - LAYER));
            if low <= high {
                let steps = ((high - low) / LAYER).ceil().clamp(1.0, MAX_LAYERS);
                let layer = |n| low + (high - low) * n as f32 / steps;
                layers.extend((0..=steps as u32).map(layer));
            }
        }
        // Breaks close together damage the same layers. Each has to be looked at only once.
        layers.sort_unstable_by(f32::total_cmp);
        layers.dedup_by(|next, kept| *next - *kept < LAYER * 0.5);
        let carriers: Vec<&Body> = members().filter(|b| carries(b)).collect();
        layers
            .into_iter()
            .filter_map(|y| check_layer(carriers.iter().copied(), &burdens, y))
            .max_by(|a, b| a.overload.total_cmp(&b.overload))
    }

    /// Breaks a building in two at a layer.
    fn give_way(&mut self, cluster: u32, failure: &Failure) {
        let (point, towards) = (failure.point, failure.towards);
        let turn = Quat::from_rotation_arc(Vec3::X, towards);
        let most = failure.width * SMALL;
        let height = (failure.width * BUCKLE_SLOPE).max(MIN_BUCKLE.min(most));
        let (past, gap) = (BUCKLE_PAST.min(most), GAP.min(most * 0.5));
        let wedge = Vec3::new(BUCKLE_REACH, height * 0.5, BUCKLE_REACH);
        let wedge_centre = point + towards * (BUCKLE_REACH - past);
        let all_round = Vec3::new(500.0, gap * 0.5, 500.0);
        let (lo, hi) = (point.y - wedge.y, point.y + wedge.y);
        let ids: Vec<u32> = self
            .bodies
            .iter()
            .filter(|b| b.cluster == cluster && carries(b))
            .filter(|b| {
                let (bottom, top) = (b.bounds().0.y, b.bounds().1.y);
                // Floors in the wedge stay whole, unless the break goes right through them.
                if b.part == Some(Part::Slab) {
                    bottom < point.y && top > point.y
                } else {
                    bottom < hi && top > lo
                }
            })
            .map(|b| b.id)
            .collect();
        let tower = self.bodies.iter().find(|b| b.cluster == cluster);
        self.effects.push(Effect::Crack {
            tower: tower.map_or(0, |b| b.tower),
            point,
            normal: Vec3::Y,
            reach: past * 2.0,
            chunks: chunks::MOST,
        });
        for id in ids {
            let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            let (body_lo, body_hi) = self.bodies[i].bounds();
            let area = (body_lo.with_y(lo), body_hi.with_y(hi));
            self.carve(i, area, &mut Vec::new(), |body| {
                let back = body.rotation.inverse();
                let (gap_at, wedge_at) = (body.to_local(point), body.to_local(wedge_centre));
                // Both have to be cut, so no short-circuiting here.
                body.piece.carve_box(gap_at, back, all_round)
                    | body.piece.carve_box(wedge_at, back * turn, wedge)
            });
        }
    }
}

/// Beam theory: weight W, centred a distance e from the middle of a section with area A and second
/// moment I, loads the point p by W * (1 / A + e * p / I). Weaker materials count for less area.
fn check_layer<'a>(
    members: impl Iterator<Item = &'a Body>,
    burdens: &[Burden],
    y: f32,
) -> Option<Failure> {
    let usual = Substance::Concrete.strength();
    let mut above = 0.0;
    let mut moment = Vec2::ZERO;
    for burden in burdens {
        let mass = burden.mass_above(y);
        above += mass;
        moment += burden.centre * mass;
    }
    if above <= 0.0 {
        return None;
    }
    // The ends of every row of nodes, its middle and area, and how that is spread along it.
    let mut section: Vec<([Vec2; 2], Vec2, f32, Vec2)> = Vec::new();
    for body in members {
        let (lo, hi) = body.bounds();
        if y < lo.y || y > hi.y {
            continue;
        }
        let worth = body.strength() / usual;
        let turn = Mat3::from_quat(body.rotation);
        let to_world = |p: Vec3| (body.position + turn * p).xz();
        body.piece.each_run_in_layer(y - body.position.y, |run| {
            section.push((
                run.ends.map(to_world),
                to_world(run.middle),
                run.area * worth,
                turn.x_axis.xz() * run.spread,
            ));
        });
    }
    let area: f32 = section.iter().map(|(_, _, a, _)| a).sum();
    let weight = moment / above;
    let point = Vec3::new(weight.x, y, weight.y);
    if area <= 0.0 {
        return Some(Failure {
            overload: f32::INFINITY,
            point,
            towards: Vec3::X,
            width: 30.0,
        });
    }
    let centre = section.iter().map(|&(_, p, a, _)| p * a).sum::<Vec2>() / area;
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for &(_, p, a, spread) in &section {
        let p = p - centre;
        xx += (p.x * p.x + spread.x * spread.x) * a;
        yy += (p.y * p.y + spread.y * spread.y) * a;
        xy += (p.x * p.y + spread.x * spread.y) * a;
    }
    let det = (xx * yy - xy * xy).max(1e-3);
    let lean = weight - centre;
    let slope = Vec2::new(yy * lean.x - xy * lean.y, xx * lean.y - xy * lean.x) / det;
    // What is outermost is always at the end of a row.
    let ends = || section.iter().flat_map(|(ends, ..)| *ends);
    let reach = ends().map(|p| (p - centre).dot(slope)).fold(0.0, f32::max);
    let overload = above * (1.0 / area + reach) / usual;
    if overload <= 1.0 {
        return None;
    }
    let furthest = ends().map(|p| p.distance(centre));
    let towards = slope.normalize_or(Vec2::X);
    Some(Failure {
        overload,
        point,
        towards: Vec3::new(towards.x, 0.0, towards.y),
        width: 2.0 * furthest.fold(0.0, f32::max),
    })
}
