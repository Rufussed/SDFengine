//! Ordinary meshes that are parented to something carvable, like leaves to a branch. They go wherever that goes.
//! Nothing collides with them and nothing cuts them. When what they are on breaks up, each stays with the
//! fragment that it is on, and if the material there is gone, so is the mesh.
//!
//! They can burn too, all of a mesh at once, through the same stages as in `fire.rs`. At the end they are gone.

use crate::{
    collections::HashMap,
    fire::{self, Ember, Heat},
    level::Visual,
    physics::{Body, Effect, World},
};
use glam::{Quat, Vec3};

/// How far from what is left of the material something can be and still be on it, in grid cells.
const HOLDS: f32 = 1.5;
/// Fires look at this many points of each mesh at most.
const SPOTS: usize = 12;
/// How close to those heat has to come to light it, and how far that of the mesh itself reaches, in metres.
const CATCHES: f32 = 0.15;
const REACHES: f32 = 0.3;
/// How big a bit of a burning mesh is for the flames it gives off, in metres.
const TUFT: f32 = 0.15;

/// Where a mesh is: scaled first, then turned, then moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub rotation: Quat,
    /// Less than 1 on debris that fades.
    pub scale: f32,
}

impl Pose {
    /// That of the tower that a body is or was part of. Fragments keep their place in it.
    fn of(body: &Body) -> Self {
        let corner = body.piece.min - body.piece.tower_corner * body.scale;
        Self {
            position: body.to_world(corner),
            rotation: body.rotation,
            scale: body.scale,
        }
    }

    fn apply(&self, p: Vec3) -> Vec3 {
        self.position + self.rotation * (p * self.scale)
    }

    fn undo(&self, p: Vec3) -> Vec3 {
        self.rotation.inverse() * (p - self.position) / self.scale
    }
}

/// One mesh that is attached to something.
pub struct Attachment {
    /// In the space of the tower that it is on. [`Self::pose`] takes it from there into the world.
    pub visual: Visual,
    /// `None` once what it was on is gone.
    pub pose: Option<Pose>,
    tower: u32,
    /// Where it holds on, in the same space as the mesh, and the body that this is part of now.
    anchor: Vec3,
    on: u32,
    /// The middles of some of its triangles, all over it.
    spots: Vec<Vec3>,
    /// How far it has burnt, as for the nodes in `fire.rs`, and whether it ever was on fire.
    pub stage: f32,
    pub is_black: bool,
}

impl Attachment {
    fn new(mut visual: Visual, world: &World) -> Self {
        let tower = visual.attached_to.map_or(u32::MAX, |tower| tower as u32);
        let bodies: Vec<&Body> = world.bodies.iter().filter(|b| b.tower == tower).collect();
        let pose = bodies.first().map(|body| Pose::of(body));
        if let Some(pose) = pose {
            let back = pose.rotation.inverse();
            visual.positions.iter_mut().for_each(|p| *p = pose.undo(*p));
            visual.normals.iter_mut().for_each(|n| *n = back * *n);
        }
        let anchor = find_anchor(&visual.positions, &bodies);
        let triangles = visual.positions.chunks_exact(3);
        let every = triangles.len().div_ceil(SPOTS).max(1);
        let middle = |corners: &[Vec3]| corners.iter().sum::<Vec3>() / 3.0;
        let spots = triangles.step_by(every).map(middle).collect();
        Self {
            visual,
            pose,
            tower,
            anchor,
            on: find_holder(anchor, &bodies).unwrap_or(u32::MAX),
            spots,
            stage: 0.0,
            is_black: false,
        }
    }

    /// Its spots in the world.
    fn spots(&self) -> impl Iterator<Item = Vec3> + use<'_> {
        let pose = self.pose;
        let spots = self.spots.iter();
        spots.filter_map(move |&p| Some(pose?.apply(p)))
    }

    /// Lets it burn for one step.
    fn burn(&mut self, heats: &[Heat], speed: f32, lit: &mut Vec<Heat>) {
        if self.stage == 0.0 {
            let is_hot = |p: Vec3| {
                let near = |heat: &Heat| p.distance(heat.at) < heat.radius + CATCHES;
                heats.iter().any(near)
            };
            if self.spots().any(is_hot) {
                self.stage = fire::BLACK;
                self.is_black = true;
            }
            return;
        }
        let before = self.stage;
        // No two go at the same pace.
        let luck = 0.7 + 0.6 * fire::chance(self.anchor * 50.0);
        self.stage += fire::leaf_pace(self.visual.flammable) * luck * speed * fire::TICK;
        if self.stage >= fire::GONE {
            self.pose = None;
        } else if (fire::BURNS..fire::DIES_DOWN).contains(&self.stage)
            && self.stage.floor() > before.floor()
        {
            lit.extend(self.spots().map(|at| Heat {
                at,
                radius: REACHES,
            }));
        }
    }
}

/// Everything in a level that is attached to something carvable.
#[derive(Default)]
pub struct Attached {
    pub all: Vec<Attachment>,
    /// The bodies that are left of each tower with something on it, with their versions.
    seen: HashMap<u32, Vec<(u32, u32)>>,
    /// The step of the world's fires that these have last burnt in.
    burnt: u32,
}

impl Attached {
    /// `visuals` are those from [`Level::take_attached`](crate::level::Level::take_attached), and `world` is what
    /// that level was built into, before anything moved.
    pub fn new(visuals: Vec<Visual>, world: &World) -> Self {
        let all = visuals.into_iter().map(|v| Attachment::new(v, world));
        Self {
            all: all.collect(),
            seen: HashMap::default(),
            burnt: 0,
        }
    }

    /// Lets everything that is flammable catch fire from what burns in the world, and the other way round. `is_wet` is
    /// as for [`World::douse`]. Call it after every [`World::step`].
    pub fn burn(&mut self, world: &mut World, mut is_wet: impl FnMut(Vec3, Vec3, f32) -> bool) {
        if self.burnt == world.fires.ticks {
            return;
        }
        self.burnt = world.fires.ticks;
        for one in &mut self.all {
            if one.visual.flammable <= 0.0 || one.pose.is_none_or(|pose| pose.scale < 1.0) {
                continue;
            }
            let fires = &mut world.fires;
            one.burn(&fires.heats, fires.speed, &mut fires.lit);
            if one.stage == 0.0 {
                continue;
            }
            let wet = one.spots().find(|p| is_wet(*p, Vec3::Y, TUFT));
            if let Some(point) = wet {
                one.stage = 0.0;
                let out = Vec3::Y;
                world.effects.push(Effect::Steam { point, out });
            }
        }
    }

    /// Bits of everything here that is on fire, for [`Particles::burn`](crate::particles::Particles::burn).
    pub fn embers(&self) -> Vec<Ember> {
        let burning = self.all.iter().filter(|one| one.stage > 0.0);
        let embers = burning.flat_map(|one| {
            one.spots().map(|at| Ember {
                at,
                out: Vec3::Y,
                stage: one.stage,
                size: TUFT,
            })
        });
        embers.collect()
    }

    /// Moves everything to where the bodies are now.
    pub fn update(&mut self, world: &World) {
        if self.all.is_empty() {
            return;
        }
        let mut left: HashMap<u32, Vec<&Body>> = HashMap::default();
        for one in &self.all {
            left.entry(one.tower).or_default();
        }
        for body in &world.bodies {
            if let Some(bodies) = left.get_mut(&body.tower) {
                bodies.push(body);
            }
        }
        // Most towers are the same as last time, and then there's nothing to look for.
        let mut broken = Vec::new();
        for (&tower, bodies) in &left {
            let now: Vec<_> = bodies.iter().map(|b| (b.id, b.version)).collect();
            if self.seen.get(&tower) != Some(&now) {
                self.seen.insert(tower, now);
                broken.push(tower);
            }
        }
        for one in self.all.iter_mut().filter(|one| one.pose.is_some()) {
            let bodies = &left[&one.tower];
            if broken.contains(&one.tower) {
                one.on = find_holder(one.anchor, bodies).unwrap_or(u32::MAX);
            }
            let on = bodies.iter().find(|body| body.id == one.on);
            one.pose = on.map(|body| Pose::of(body));
        }
    }
}

/// How far a point of a tower is from a fragment of it, negative inside, as if that wasn't fading.
fn distance(body: &Body, p: Vec3) -> f32 {
    let local = body.to_local(Pose::of(body).apply(p));
    body.piece.distance(local) / body.scale
}

/// The point where a mesh holds on to a tower: the corner that is deepest in the material, or if none is, the
/// point on the surface that is nearest to the closest corner.
fn find_anchor(corners: &[Vec3], on: &[&Body]) -> Vec3 {
    let near = |p: Vec3| {
        let far = on.iter().map(|body| distance(body, p));
        far.fold(f32::INFINITY, f32::min)
    };
    let closest = (corners.iter())
        .map(|&p| (p, near(p)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((corner, far)) = closest else {
        return Vec3::ZERO;
    };
    if far <= 0.0 {
        return corner;
    }
    let surface = on.iter().flat_map(|body| {
        let pose = Pose::of(body);
        let shell = body.piece.shell.iter();
        shell.map(move |&p| pose.undo(body.to_world(p)))
    });
    let to_corner = |p: &Vec3| p.distance_squared(corner);
    let nearest = surface.min_by(|a, b| to_corner(a).total_cmp(&to_corner(b)));
    nearest.unwrap_or(corner)
}

/// The fragment that an anchor is on, unless the material there is gone.
fn find_holder(anchor: Vec3, on: &[&Body]) -> Option<u32> {
    let all = on.iter().map(|body| (body, distance(body, anchor)));
    let (body, far) = all.min_by(|a, b| a.1.total_cmp(&b.1))?;
    let cell = body.piece.cell / body.scale;
    (far < HOLDS * cell).then_some(body.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{level::Level, structure::tests::run};

    fn scene(rapier: bool) -> (World, Attached) {
        let mut level = Level::from_glb(include_bytes!("../tests/data/attached.glb")).unwrap();
        assert_eq!(level.problems, [""; 0]);
        let visuals = level.take_attached();
        assert_eq!((visuals.len(), level.visuals.len()), (6, 1));
        let mut world = World::from_level(&mut level);
        #[cfg(feature = "rapier")]
        if rapier {
            world.use_rapier();
        }
        let _ = rapier;
        let attached = Attached::new(visuals, &world);
        (world, attached)
    }

    /// The middle of each mesh: flag, sign, lamp, bell, handle and knob.
    fn middles(attached: &mut Attached, world: &World) -> Vec<Option<Vec3>> {
        attached.update(world);
        let middle = |one: &Attachment| {
            let corners = &one.visual.positions;
            let middle = corners.iter().sum::<Vec3>() / corners.len() as f32;
            one.pose.map(|pose| pose.apply(middle))
        };
        attached.all.iter().map(middle).collect()
    }

    const PLACES: [Vec3; 6] = [
        Vec3::new(0.0, 7.0, 1.0),
        Vec3::new(0.0, 2.0, 1.0),
        Vec3::new(0.7, 7.0, 0.0),
        Vec3::new(-1.0, 6.0, 0.0),
        Vec3::new(10.0, 2.1, 0.0),
        Vec3::new(-8.2, 1.7, 0.35),
    ];

    #[test]
    fn everything_stays_where_it_was_modelled() {
        for rapier in [false, true] {
            let (mut world, mut attached) = scene(rapier);
            for _ in 0..2 {
                for (at, place) in middles(&mut attached, &world).iter().zip(PLACES) {
                    assert!(at.unwrap().distance(place) < 0.05, "{at:?} {place}");
                }
                run(&mut world, 2.0);
            }
        }
    }

    #[test]
    fn it_goes_with_the_part_of_the_post_that_it_is_on() {
        for rapier in [false, true] {
            let (mut world, mut attached) = scene(rapier);
            let mut shot = world.launch(Vec3::new(0.0, 4.0, 20.0), Vec3::NEG_Z, 0.9, 40.0);
            while !shot.finished() {
                world.advance_shot(&mut shot, 4.0);
            }
            run(&mut world, 4.0);
            let after = middles(&mut attached, &world);
            assert!(
                after[1].unwrap().distance(PLACES[1]) < 0.05,
                "the sign fell"
            );
            for n in [0, 2, 3] {
                assert!(after[n].unwrap().y < 5.0, "{n} hangs in the air");
            }
            // The collider of the lamp is where it is drawn, and the same distance from the bell.
            let colliders = world.bodies.iter().filter(|b| b.unbreakable);
            let mut gaps = colliders.map(|b| b.position.distance(after[2].unwrap()));
            assert!(gaps.any(|gap| gap < 0.05));
            let apart = |at: [Vec3; 2]| at[0].distance(at[1]);
            let now = apart([2, 3].map(|n| after[n].unwrap()));
            assert!((now - apart([PLACES[2], PLACES[3]])).abs() < 0.05);
        }
    }

    #[test]
    fn it_goes_when_the_material_below_it_goes() {
        let (mut world, mut attached) = scene(false);
        // Wide enough to take away the foot of the post and all that is on it.
        let mut shot = world.launch(Vec3::new(0.0, 2.0, 20.0), Vec3::NEG_Z, 3.0, 40.0);
        while !shot.finished() {
            world.advance_shot(&mut shot, 4.0);
        }
        let after = middles(&mut attached, &world);
        assert!(after[0].is_some() && after[1].is_none(), "{after:?}");
    }

    #[test]
    fn leaves_burn_as_a_whole_and_are_gone_then() {
        let (mut world, mut attached) = scene(false);
        // The post, which is stone, doesn't.
        attached.all[0].visual.flammable = 0.5;
        world.ignite(PLACES[0], 0.4);
        let mut stages = Vec::new();
        // Nine stages of 3.4 seconds.
        for _ in 0..60 * 40 {
            world.step(1.0 / 60.0);
            attached.burn(&mut world, |_, _, _| false);
            stages.push(attached.all[0].stage);
        }
        assert!(stages.is_sorted() && stages.iter().any(|s| (3.0..4.0).contains(s)));
        let after = middles(&mut attached, &world);
        assert!(after[0].is_none() && after[1..].iter().all(Option::is_some));
        assert!(!world.is_on_fire() && attached.all[1..].iter().all(|one| !one.is_black));
    }

    #[test]
    fn water_puts_leaves_out() {
        let (mut world, mut attached) = scene(false);
        attached.all[0].visual.flammable = 0.5;
        world.ignite(PLACES[0], 0.4);
        run(&mut world, 0.15);
        attached.burn(&mut world, |_, _, _| false);
        assert!(attached.all[0].stage > 0.0 && !attached.embers().is_empty());
        run(&mut world, 0.15);
        attached.burn(&mut world, |_, _, _| true);
        assert!(attached.all[0].stage == 0.0 && attached.all[0].is_black);
    }

    #[test]
    fn a_crate_with_a_handle_is_still_a_crate() {
        let (world, _) = scene(false);
        let crates = world.bodies.iter().filter(|b| b.position.x > 5.0);
        assert!(crates.filter(|b| !b.anchored).count() == 2);
    }

    /// The blocks of a dry-stacked wall aren't fused to anything, but what is attached to them is.
    #[test]
    fn lamps_stay_on_the_blocks_of_a_wall() {
        let bytes = include_bytes!("../tests/data/lamps.glb");
        let mut level = Level::from_glb(bytes).unwrap();
        let visuals = level.take_attached();
        let mut world = World::from_level(&mut level);
        let mut attached = Attached::new(visuals, &world);
        let start = middles(&mut attached, &world);
        run(&mut world, 2.0);
        // The last one of the top row hangs over by half, with or without lamps.
        assert_eq!(world.bodies.iter().filter(|b| b.is_laid()).count(), 15);
        assert_eq!(middles(&mut attached, &world), start);
        // Without what is below, the blocks above fall. From behind, because the lamps stop shots.
        for x in [4.0, 8.0, 12.0] {
            let mut shot = world.launch(Vec3::new(x, 1.0, -20.0), Vec3::Z, 1.9, 40.0);
            while !shot.finished() {
                world.advance_shot(&mut shot, 4.0);
            }
        }
        run(&mut world, 4.0);
        let fell =
            |(a, b): (&Option<Vec3>, &Option<Vec3>)| b.is_some_and(|b| b.y < a.unwrap().y - 1.0);
        let end = middles(&mut attached, &world);
        assert!(start.iter().zip(&end).any(fell), "{end:?}");
        // Each lamp is still where its collider is.
        for at in end.iter().flatten() {
            let mut colliders = world.bodies.iter().filter(|b| b.unbreakable);
            assert!(colliders.any(|b| b.position.distance(*at) < 0.05));
        }
    }

    #[test]
    fn a_knob_turns_with_its_door() {
        for rapier in [false, true] {
            let (mut world, mut attached) = scene(rapier);
            for body in world.bodies.iter_mut() {
                if (-9.5..-7.5).contains(&body.position.x) {
                    body.wake();
                    body.velocity = Vec3::NEG_Z * 2.0;
                }
            }
            run(&mut world, 1.0);
            let knob = middles(&mut attached, &world)[5].unwrap();
            assert!(knob.distance(PLACES[5]) > 0.3 && (knob.y - 1.7).abs() < 0.1);
        }
    }
}
