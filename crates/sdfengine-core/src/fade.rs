//! The fade rule: small debris shrinks to nothing and is gone, which frees its grid and the time that
//! its physics takes. Meanwhile it gives off a little dust, see `Particles::trickle`.
//!
//! It is for loose bits that broke off something. Whatever still stands, hangs on something else or was
//! never broken stays, however small it is, and so do trebuchet stones, until the game throws them out, see `spawned.rs`. A scoop that is only nicked stays as
//! well, but the bits of one that was smashed are ordinary rubble, see `scoops.rs`.

use crate::{
    collections::HashMap,
    maths,
    physics::{Body, Contact, World},
    piece::Piece,
    timing,
};
use glam::Vec3;
use std::{borrow::Cow, sync::Arc};

/// Which debris fades, and how fast. All limits count together, and those that are infinite never matter.
/// Every world has its own, see [`World::fade_rule`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FadeRule {
    /// The two shorter sides both have to be less than this, in metres...
    pub thickness: f32,
    /// ...and the longest side less than this. All are measured along the axes of the piece itself.
    pub length: f32,
    /// It has to have less material than this, in cubic metres.
    pub volume: f32,
    /// How many seconds it takes to disappear.
    pub seconds: f32,
}

impl FadeRule {
    /// The rule for scenes that don't have their own.
    /// Two cubic metres are as much as 1 x 1 x 2 m. SDFify shows these numbers as its defaults, so change
    /// them in `tools/sdfify/scene_settings.py` as well.
    pub const USUAL: Self = Self {
        thickness: f32::INFINITY,
        length: f32::INFINITY,
        volume: 2.0,
        seconds: 6.0,
    };

    /// Covers everything with less material than this, in cubic metres, whatever its shape.
    pub const fn under(volume: f32) -> Self {
        Self {
            volume,
            ..Self::USUAL
        }
    }

    /// The same, but it takes this many seconds.
    pub const fn lasting(self, seconds: f32) -> Self {
        Self { seconds, ..self }
    }

    /// Whether a world can work with these numbers.
    pub fn is_sensible(&self) -> bool {
        let limits = [self.thickness, self.length, self.volume];
        !limits.iter().any(|limit| limit.is_nan()) && self.seconds.is_finite() && self.seconds > 0.0
    }
}

/// What a scene says about its fade rule. Whatever it leaves out is up to the game.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OwnFade {
    /// In cubic metres.
    pub volume: Option<f32>,
    pub seconds: Option<f32>,
}

impl OwnFade {
    /// A rule with the changes that the scene wants.
    pub fn change(self, rule: FadeRule) -> FadeRule {
        FadeRule {
            seconds: self.seconds.unwrap_or(rule.seconds),
            ..self.volume.map_or(rule, FadeRule::under)
        }
    }
}

impl Default for FadeRule {
    fn default() -> Self {
        Self::USUAL
    }
}

/// At this share of its size, debris is too small to see and goes. The physics can't handle a size of
/// nothing at all.
const GONE: f32 = 0.05;
/// A contact is one that carries weight if its direction is at least this much up or down.
const CARRIES: f32 = 0.3;

impl FadeRule {
    /// Whether a piece is small enough to fade.
    pub fn covers(&self, piece: &Piece) -> bool {
        let fits = |size: Vec3| {
            let mut sides = size.to_array();
            sides.sort_by(f32::total_cmp);
            sides[1] < self.thickness && sides[2] < self.length
        };
        if piece.mass >= self.volume * piece.density {
            return false;
        }
        // The box has up to one empty cell on each side. This settles it for nearly everything.
        fits(piece.size() - 2.0 * piece.cell) && fits(piece.extent())
    }
}

impl Body {
    /// Whether it broke off something and holds nothing up.
    fn is_debris(&self) -> bool {
        let worth_keeping =
            self.is_scoop() || self.is_stone() || self.is_prop() && !self.is_scrap();
        self.version > self.prints && !self.anchored && !worth_keeping
    }

    /// Whether the fade rule has started to shrink it.
    pub fn is_fading(&self) -> bool {
        self.scale < 1.0
    }

    /// Its piece as it was before it started to fade.
    pub fn full_size(&self) -> Cow<'_, Piece> {
        if !self.is_fading() {
            return Cow::Borrowed(&self.piece);
        }
        let mut piece = self.piece.clone();
        piece.shrink(1.0 / self.scale);
        Cow::Owned(piece)
    }
}

impl World {
    /// Shrinks all debris that the fade rule covers by one step, and removes what has become too small.
    pub(crate) fn fade_debris(&mut self, dt: f32) {
        let _time = timing::span("fading debris");
        let rule = self.fade_rule;
        // Those that are part of something bigger stay, which is quicker to find out than how big they are.
        let mut sizes: HashMap<u32, u32> = HashMap::default();
        for body in &self.bodies {
            *sizes.entry(body.cluster).or_default() += 1;
        }
        let small: Vec<usize> = (0..self.bodies.len())
            .filter(|&i| {
                let body = &self.bodies[i];
                if body.discarded {
                    return true;
                }
                if sizes[&body.cluster] > 1 {
                    return false;
                }
                let buried = self.members.get(&body.id).is_some_and(|part| part.fades);
                // What is on fire burns down instead, unless it had started to fade.
                let burns = body.is_burning() && !body.is_fading();
                buried && !body.anchored || !burns && body.is_debris() && rule.covers(&body.piece)
            })
            .collect();
        let mut gone = Vec::new();
        for i in small {
            let id = self.bodies[i].id;
            let hangs = self.hinges.iter().any(|h| h.involves(id)) || self.is_linked(id);
            if hangs {
                continue;
            }
            if !self.bodies[i].is_fading() {
                // From here on, `wake_above_fading` sees to what still touches it.
                let (lo, hi) = self.bodies[i].bounds();
                self.wake_near(lo, hi);
            }
            let body = &mut self.bodies[i];
            let scale = body.scale - (1.0 - GONE) * dt / rule.seconds;
            if scale <= GONE {
                gone.push(id);
                continue;
            }
            body.piece.shrink(scale / body.scale);
            body.radius *= scale / body.scale;
            body.scale = scale;
            // It has to follow the ground as it gets smaller, unless it sticks to something.
            if sizes[&body.cluster] == 1 {
                body.wake();
            }
        }
        for id in gone {
            let Some(i) = self.bodies.iter().position(|b| b.id == id) else {
                continue;
            };
            if self.bodies[i].is_scoop() {
                // Others may stick to it.
                self.remove(id);
                continue;
            }
            let bounds = self.bodies.swap_remove(i).bounds();
            // Water can go there now.
            self.changed.push(bounds);
        }
    }

    /// Wakes whatever sleeps on top of fading debris, so that it sinks along with it instead of being
    /// left in the air.
    pub(crate) fn wake_above_fading(&mut self, contacts: &[Contact]) {
        for c in contacts {
            let Some(b) = c.b else { continue };
            // The normal points from b to a.
            for (below, above, up) in [(b, c.a, c.normal.y), (c.a, b, -c.normal.y)] {
                let above = &self.bodies[above];
                if up > CARRIES && above.asleep && self.bodies[below].is_fading() {
                    self.wake_cluster(above.cluster);
                }
            }
        }
    }
}

impl Piece {
    /// The size of the box that just fits around the material, along the piece's own axes.
    pub fn extent(&self) -> Vec3 {
        let none = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let (lo, hi) = self.solid_balls().fold(none, |(lo, hi), (p, radius)| {
            // The surface is always less than a cell away from the outermost nodes.
            let radius = radius.min(self.cell);
            (lo.min(p - radius), hi.max(p + radius))
        });
        (hi - lo).max(Vec3::ZERO)
    }

    /// Scales it about its centre of mass. The pattern on its surface and its skin are not scaled, so it
    /// has to be scaled back before it can be cut or drawn, see [`Body::full_size`].
    pub(crate) fn shrink(&mut self, factor: f32) {
        self.cell *= factor;
        self.min *= factor;
        for d in Arc::make_mut(&mut self.grid) {
            *d *= factor;
        }
        for p in Arc::make_mut(&mut self.shell) {
            *p *= factor;
        }
        for (lo, hi) in Arc::make_mut(&mut self.shell_groups) {
            (*lo, *hi) = (*lo * factor, *hi * factor);
        }
        self.mass *= maths::powi(factor, 3);
        self.inv_inertia *= maths::powi(factor, -5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{scoops, structure::Part};
    use glam::Quat;

    const DT: f32 = 1.0 / 60.0;

    /// A box on the ground that counts as broken off, in a world with the usual rule.
    fn debris(size: Vec3) -> World {
        let mut world = World::default();
        add(&mut world, size, size.y * 0.5);
        world.bodies[0].version = 1;
        world
    }

    fn add(world: &mut World, size: Vec3, height: f32) -> usize {
        let piece = Piece::with_cell(size, 0.1);
        world.place(piece, Vec3::Y * height, Quat::IDENTITY, false)
    }

    fn run(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT).round() as usize {
            world.step(DT);
        }
    }

    #[test]
    fn small_debris_shrinks_and_goes() {
        let mut world = debris(Vec3::new(0.9, 0.8, 1.9));
        run(&mut world, 3.0);
        let body = &world.bodies[0];
        let size = body.piece.size().z / 1.9;
        assert!((0.45..0.6).contains(&size), "{size} of its size");
        assert!(body.bounds().0.y.abs() < 0.05, "it lies on the ground");
        run(&mut world, 2.8);
        assert_eq!(world.bodies.len(), 1);
        run(&mut world, 0.4);
        assert!(world.bodies.is_empty());
    }

    #[test]
    fn any_axis_can_be_the_long_one() {
        let rule = FadeRule {
            thickness: 1.0,
            length: 2.0,
            ..FadeRule::under(f32::INFINITY)
        };
        let covers = |x, y, z| rule.covers(&Piece::with_cell(Vec3::new(x, y, z), 0.1));
        assert!(covers(1.9, 0.9, 0.9) && covers(0.9, 1.9, 0.9) && covers(0.9, 0.9, 1.9));
        assert!(!covers(1.1, 1.1, 0.5) && !covers(0.5, 0.5, 2.1));
    }

    #[test]
    fn a_volume_can_be_the_only_limit() {
        // Half a castle block of 4 x 2 x 2 m, which stays, and a bit less than that.
        let rule = FadeRule::under(8.0);
        let covers = |x, y, z| rule.covers(&Piece::with_cell(Vec3::new(x, y, z), 0.25));
        assert!(!covers(2.0, 2.0, 2.0) && !covers(4.0, 2.0, 1.0));
        assert!(covers(2.0, 2.0, 1.75) && covers(3.75, 2.0, 1.0));
    }

    #[test]
    fn only_the_material_is_measured() {
        // A bit of 0.8 m in a box of 3 m.
        let mut piece = Piece::with_cell(Vec3::splat(3.0), 0.1);
        piece.keep_boxes(&[(Vec3::ZERO, Vec3::splat(0.4))]);
        assert!((piece.extent() - 0.8).abs().max_element() < 0.05);
    }

    #[test]
    fn big_whole_and_joined_things_stay() {
        let mut big = debris(Vec3::splat(1.4));
        let mut whole = debris(Vec3::splat(0.8));
        whole.bodies[0].version = 0;
        let mut joined = debris(Vec3::splat(0.8));
        let other = add(&mut joined, Vec3::splat(0.8), 1.2);
        joined.bodies[other].cluster = joined.bodies[0].cluster;
        for world in [&mut big, &mut whole, &mut joined] {
            let before = world.bodies.len();
            run(world, 8.0);
            assert_eq!(world.bodies.len(), before);
            assert!(world.bodies.iter().all(|b| !b.is_fading()));
        }
    }

    #[test]
    fn a_nicked_scoop_stays_but_bits_of_it_go() {
        let left = |part| {
            let mut world = debris(Vec3::splat(1.4));
            world.fade_rule = FadeRule::under(8.0);
            world.bodies[0].tower = scoops::TOWER;
            world.bodies[0].part = part;
            run(&mut world, 6.2);
            world.bodies.len()
        };
        assert_eq!((left(Some(Part::Scoop)), left(None)), (1, 0));
    }

    #[test]
    fn what_rests_on_it_sinks_along() {
        let mut world = debris(Vec3::splat(0.8));
        let slab = add(&mut world, Vec3::new(3.0, 0.5, 3.0), 1.05);
        world.bodies[slab].asleep = true;
        run(&mut world, 9.0);
        assert_eq!(world.bodies.len(), 1);
        let left = &world.bodies[0];
        let (low, asleep) = (left.bounds().0.y, left.asleep);
        assert!(low.abs() < 0.05 && asleep, "{low} m up, asleep: {asleep}");
    }

    #[test]
    fn the_rule_can_be_changed() {
        let mut world = debris(Vec3::splat(1.5));
        world.fade_rule = FadeRule {
            thickness: 2.0,
            length: 2.0,
            volume: f32::INFINITY,
            seconds: 1.0,
        };
        run(&mut world, 1.1);
        assert!(world.bodies.is_empty());
    }

    #[test]
    fn a_shot_finishes_it_off() {
        let mut world = debris(Vec3::splat(0.9));
        run(&mut world, 1.0);
        let mut shot = world.launch(Vec3::new(0.0, 0.3, 9.0), Vec3::NEG_Z, 0.2, 20.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 5.0);
        }
        assert!(world.bodies.is_empty());
    }
}
