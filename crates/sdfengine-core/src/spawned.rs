//! What is thrown into the world during play, such as crates, ragdolls, stones and scoops, and a limit to how many of
//! those there are. Beyond that the oldest fade, with everything that broke off them. See `fade.rs`. Soft ones can't
//! shrink, so those just go.
//!
//! What a level came with is never counted, and neither is a patch, as that is a part of what it mends.

use crate::physics::{Body, World};

impl Body {
    /// Whether it, or what it broke off, was thrown in during play.
    pub fn is_spawned(&self) -> bool {
        self.spawned.is_some()
    }
}

impl World {
    /// Notes that these bodies were thrown in just now, as one thing. Stones and scoops are noted by themselves.
    pub fn note_spawned(&mut self, ids: &[u32]) {
        let number = ids.iter().min().copied();
        for body in self.bodies.iter_mut().filter(|b| ids.contains(&b.id)) {
            body.spawned = number;
        }
    }

    /// Lets the oldest things that were thrown in fade, until no more than `most` are left. One that fell to pieces
    /// counts once, for as long as any of them stays. What fades already doesn't count.
    pub fn limit_spawned(&mut self, most: usize) {
        let staying = |b: &&Body| !b.discarded && !b.is_fading();
        let mut numbers: Vec<u32> = (self.bodies.iter().filter(staying))
            .filter_map(|b| b.spawned)
            .chain(self.elastics.iter().filter_map(|e| e.spawned))
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        let excess = numbers.len().saturating_sub(most);
        for &number in &numbers[..excess] {
            self.discard(number);
        }
    }

    fn discard(&mut self, number: u32) {
        self.elastics.retain(|e| e.spawned != Some(number));
        let mut ids = Vec::new();
        for body in &mut self.bodies {
            if body.spawned == Some(number) {
                body.discarded = true;
                ids.push(body.id);
            }
        }
        for id in &ids {
            if let Some(member) = self.members.get_mut(id) {
                member.fades = true;
            }
        }
        // What shrinks doesn't hold together.
        self.links
            .retain(|link| !link.ids.iter().any(|id| ids.contains(id)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        behaviour::{Change, Nature},
        props::Cube,
        ready::Ready,
        scoops::Scoop,
        trebuchet::Stone,
    };
    use glam::{Quat, Vec3};

    const DT: f32 = 1.0 / 60.0;

    fn run(world: &mut World, most: usize, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            world.limit_spawned(most);
            world.step(DT);
        }
    }

    fn throw_crate(world: &mut World, x: f32) -> u32 {
        let at = Vec3::new(x, 0.5, 0.0);
        let id = world.add_cube(at, Quat::IDENTITY, Cube::default(), Vec3::ZERO);
        world.note_spawned(&[id]);
        id
    }

    fn drop_stone(world: &mut World, at: Vec3) {
        let mut stone = Stone::lob(at, Vec3::ZERO);
        while !stone.finished() {
            world.advance_stone(&mut stone, DT);
        }
    }

    fn drop_scoop(world: &mut World, at: Vec3) {
        let mut scoop = Scoop::lob(at, Vec3::ZERO);
        while !scoop.finished() {
            world.advance_scoop(&mut scoop, DT);
        }
    }

    #[test]
    fn the_oldest_go_first_whatever_they_are() {
        let mut world = World::default();
        // This one was there before, and doesn't count.
        let own = world.add_crate(
            Vec3::new(-9.0, 0.5, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
            Vec3::ZERO,
        );
        drop_stone(&mut world, Vec3::new(0.0, 3.0, 0.0));
        drop_scoop(&mut world, Vec3::new(9.0, 3.0, 0.0));
        let crates = [18.0, 27.0].map(|x| throw_crate(&mut world, x));
        run(&mut world, 4, 1.0);
        assert_eq!(world.bodies.len(), 5);
        assert!(world.bodies.iter().all(|b| !b.is_fading()));

        let size = |world: &World| world.bodies.iter().find(|b| b.is_stone()).map(|b| b.radius);
        let before = size(&world).unwrap();
        run(&mut world, 2, 3.0);
        let now = size(&world).unwrap();
        assert!((0.4..0.7).contains(&(now / before)), "{now} of {before} m");
        let stone = world.bodies.iter().find(|b| b.is_stone()).unwrap();
        assert!(
            (stone.position.y - now).abs() < 0.05,
            "it lies on the ground"
        );
        run(&mut world, 2, 3.5);
        let mut left: Vec<u32> = world.bodies.iter().map(|b| b.id).collect();
        left.sort_unstable();
        assert_eq!(left, [own, crates[0], crates[1]]);
    }

    #[test]
    fn what_broke_counts_as_one_and_goes_as_a_whole() {
        let mut world = World::default();
        let first = throw_crate(&mut world, 0.0);
        let second = throw_crate(&mut world, 9.0);
        let i = world.bodies.iter().position(|b| b.id == first).unwrap();
        let old = world.bodies.swap_remove(i);
        let halves = old.piece.clone().crack_along(Vec3::ZERO, Vec3::X, Vec3::Y);
        assert_eq!(halves.len(), 2);
        world.replace(old, halves, &mut Vec::new());
        run(&mut world, 2, 1.0);
        assert_eq!(world.bodies.len(), 3);
        run(&mut world, 1, 6.5);
        let left: Vec<u32> = world.bodies.iter().map(|b| b.id).collect();
        assert_eq!(left, [second]);
    }

    #[test]
    fn soft_crates_count_too() {
        let crates_of = |name| Nature::of_crates().with(&Change::swapped(Ready::named(name)));
        let jelly = crates_of("jelly");
        let mut world = World::default();
        let ids = [0.0, 9.0, 18.0].map(|x| throw_crate(&mut world, x));
        world.soften_crate(ids[0], &jelly);
        world.soften_crate(ids[1], &jelly);
        world.limit_spawned(3);
        assert_eq!((world.elastics.len(), world.bodies.len()), (2, 1));
        world.limit_spawned(2);
        assert_eq!((world.elastics.len(), world.bodies.len()), (1, 1));
        // One that is rigid again is still as old as before.
        let wood = crates_of("wood");
        world.turn_crates(&wood, Vec3::ZERO);
        assert_eq!((world.elastics.len(), world.bodies.len()), (0, 2));
        run(&mut world, 1, 6.5);
        let left: Vec<u32> = world.bodies.iter().map(|b| b.id).collect();
        assert_eq!(left, [ids[2]]);
    }

    #[test]
    fn a_scoop_goes_from_a_wall_without_harming_it() {
        let mut world = World::default();
        world.add_tower(0.0, 0.0, Vec3::new(4.0, 6.0, 4.0), 0.0);
        let mass = world.bodies[0].piece.mass;
        drop_scoop(&mut world, Vec3::new(0.0, 9.0, 0.0));
        // And one that sticks to that one.
        drop_scoop(&mut world, Vec3::new(0.0, 11.0, 0.0));
        run(&mut world, 1, 3.0);
        assert!(world.bodies.iter().any(|b| b.is_scoop() && b.is_fading()));
        run(&mut world, 1, 6.0);
        let scoops: Vec<_> = world.bodies.iter().filter(|b| b.is_scoop()).collect();
        assert_eq!(scoops.len(), 1);
        // It fell onto the tower, where it sticks or lies now.
        let low = scoops[0].bounds().0.y;
        assert!((5.0..6.5).contains(&low), "{low}");
        let tower = world.bodies.iter().find(|b| !b.is_scoop()).unwrap();
        assert_eq!((world.bodies.len(), tower.piece.mass), (2, mass));
        assert!(tower.position.distance(Vec3::Y * 3.0) < 0.05);
    }
}
