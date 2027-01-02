//! Everybody of jelly with human bones inside, such as the gingerbread men: the first one of a scene is the player, and
//! all others go round in circles by themselves, walking, running and jumping as they like. They come from any level
//! that has a `humanoidCreature` of DungeonBuilder in it, whose armature says where the bones are. The scene called
//! `gingerbread` is older than that and has two without. How their bones move them is in `jelly_man.rs` of the
//! characters. Here is also what is stuck on those of gingerbread: eyes, a mouth, buttons and icing.

use crate::{
    arms::{self, Arms},
    figure::BRISK,
    input::PlayerInput,
    lab::LabState,
    on_foot::OnFoot,
    players::HasKeys,
    settings::Settings,
};
use bevy::{light::NotShadowCaster, platform::collections::HashMap, prelude::*};
use sdfengine_bevy::{
    pieces::{self},
    simulation::{SceneObject, Simulation},
};
use sdfengine_characters::{
    arms::{Arm, SHOULDER},
    jelly_man::{self, JellyMan, Joints, facing},
    lab::Lab,
    strides::Strides,
};
use sdfengine_core::{maths, physics::World as Physics, random::Random, rig::Creature, timing};
use std::f32::consts::PI;

/// How thick their bones are, as a radius in metres for somebody who is 2 m tall. Thicker ones make a firmer body.
const BONES: f32 = 0.03;

/// Whoever has this in the name of their shape or of a part of it gets eyes and icing.
const DOUGH: &str = "gingerbread";

/// The circle that the other ones go round: its radius in metres. They start on it, and it lies behind them.
const CIRCLE: f32 = 4.0;
/// For how long he walks or runs before he changes his mind, in seconds, and how likely it is that he runs then.
const LASTS: [f32; 2] = [1.5, 4.5];
const RUNS: f32 = 0.45;
/// How fast he walks and runs, as a share of the player's walking speed.
const WALKS_AT: f32 = 0.45;
const RUNS_AT: f32 = 1.3;
/// The time between two jumps, in seconds.
const JUMPS: [f32; 2] = [2.0, 7.0];
/// How strongly he is drawn back to the circle, for each metre that he is off.
const BACK: f32 = 0.6;

pub struct GingerbreadPlugin;

impl Plugin for GingerbreadPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, decorate.after(pieces::draw_pieces));
    }
}

/// Everybody made of jelly in a scene.
#[derive(Default)]
pub struct Gingerbread {
    player: Option<JellyMan>,
    circlers: Vec<Circler>,
    /// What is stuck on them: the id of each, where it sits in his shape at rest, its radius, and what it is.
    icing: Vec<(u32, Vec3, f32, Icing)>,
}

/// One who goes round.
struct Circler {
    man: JellyMan,
    /// His legs and arms.
    lab: Lab,
    middle: Vec3,
    runs: bool,
    /// Seconds until he changes his mind, and until he jumps.
    changes_in: f32,
    jumps_in: f32,
    random: Random,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Icing {
    White,
    Black,
    Red,
}

impl Gingerbread {
    /// Puts bones into the first two elastic things of a level, which both are gingerbread men of the usual build.
    pub fn wake(physics: &mut Physics, player: &mut Lab) -> Self {
        let mut all: Vec<(u32, u32)> = physics.elastics.iter().map(|e| (e.tower, e.id)).collect();
        all.sort_unstable();
        let mut made = Self::default();
        for (_, id) in all.into_iter().take(2) {
            if let Some(man) = JellyMan::with_bones(physics, id, BONES) {
                made.add(physics, player, man, true);
            }
        }
        made
    }

    /// Puts bones into all humanoids of a level, where their armatures have them. Returns what is wrong with any too.
    pub fn awaken(
        physics: &mut Physics,
        player: &mut Lab,
        creatures: &[Creature],
    ) -> (Self, Vec<String>) {
        let (mut made, mut problems) = (Self::default(), Vec::new());
        for one in creatures.iter().filter(|c| c.kind == jelly_man::KIND) {
            let is_body = |n: usize| one.carvables.contains(&n);
            let body = physics
                .elastics
                .iter()
                .find(|e| is_body(e.tower as usize))
                .map(|e| e.id);
            let man = body
                .ok_or_else(|| "has no carvable mesh that is elastic".to_owned())
                .and_then(|id| JellyMan::with_armature(physics, id, BONES, &one.joints));
            match man {
                Ok(man) => made.add(physics, player, man, one.is_called(DOUGH)),
                Err(problem) => problems.push(format!("{} {problem}", one.name)),
            }
        }
        (made, problems)
    }

    /// The first one is the player, and the next ones go round.
    fn add(&mut self, physics: &mut Physics, player: &mut Lab, man: JellyMan, iced: bool) {
        if iced {
            self.icing.extend(ice(physics, &man));
        }
        let (feet, faces) = (man.stood.at, man.stood.faces);
        if self.player.is_none() {
            player.add_walker(physics, feet);
            player.soft_body = Some(man.id);
            self.player = Some(man);
            return;
        }
        let mut lab = Lab {
            soft_body: Some(man.id),
            ..default()
        };
        lab.add_walker(physics, feet);
        self.circlers.push(Circler {
            man,
            lab,
            middle: feet - Quat::from_rotation_y(faces) * Vec3::Z * CIRCLE,
            runs: false,
            changes_in: LASTS[1],
            jumps_in: JUMPS[1],
            random: Random::default(),
        });
    }

    /// Whether the player has a body of jelly.
    pub fn is_player(&self) -> bool {
        self.player.is_some()
    }
}

/// The joints of an arm, for the bones.
fn joints(arm: Arm) -> [Vec3; 3] {
    [arm.shoulder, arm.elbow, arm.hand]
}

/// Moves the player's body to where their legs and arms are.
pub fn follow_player(
    state: Res<LabState>,
    mut simulation: ResMut<Simulation>,
    player: Single<(&OnFoot, &Arms, &PlayerInput), With<HasKeys>>,
) {
    let _time = timing::span("walking");
    let (body, arms, input) = *player;
    let (Some(man), Some(stance)) = (&state.gingerbread.player, body.stance()) else {
        return;
    };
    let (Some((feet, turn)), Some(held)) = (arms::stand(body, &input.pov), arms.now) else {
        return;
    };
    // The arms are as the player sees them, with the left one first.
    let [left, right] = held.map(|arm| joints(arm.map(|p| feet + turn * p)));
    let joints = Joints::of_walker(
        &man.build,
        &stance,
        facing(turn * Vec3::NEG_Z),
        [right, left],
    );
    man.follow(&mut simulation.0, &joints);
}

impl Circler {
    /// Where he wants to go, and whether he jumps now.
    fn wish(&mut self, at: Vec3, dt: f32) -> (Vec2, bool) {
        self.changes_in -= dt;
        if self.changes_in <= 0.0 {
            self.runs = self.random.range(0.0, 1.0) < RUNS;
            self.changes_in = self.random.range(LASTS[0], LASTS[1]);
        }
        self.jumps_in -= dt;
        let jumps = self.jumps_in <= 0.0;
        if jumps {
            self.jumps_in = self.random.range(JUMPS[0], JUMPS[1]);
        }
        let out = (at - self.middle).with_y(0.0);
        let far = out.length();
        let out = out.normalize_or(Vec3::Z);
        let way = Vec3::Y.cross(out) - out * ((far - CIRCLE) * BACK).clamp(-1.0, 1.0);
        let way = Vec2::new(way.x, way.z).normalize_or_zero();
        let speed = if self.runs { RUNS_AT } else { WALKS_AT };
        (way * speed, jumps)
    }

    fn step(&mut self, physics: &mut Physics, dt: f32) {
        let Some(stance) = self.lab.stance() else {
            return;
        };
        if !self.man.can_walk(physics) {
            // He lost a leg, his head or his middle.
            self.man.go_limp(physics);
            self.lab.remove_walker(physics);
            return;
        }
        let (go, jumps) = self.wish(stance.at, dt);
        self.lab.walk(physics, go, jumps, dt);
        let Some(stance) = self.lab.stance() else {
            return;
        };
        let front = Vec3::new(go.x, 0.0, go.y);
        // As the player's figure, his arms are as he sees them, with -z ahead.
        let turn = Quat::from_rotation_y(facing(front) + PI);
        let lean = turn.inverse() * stance.lean * turn;
        let feet = stance.at - Vec3::Y;
        let gait = arms::gait(&stance, BRISK);
        let hands = [-1.0, 1.0].map(|side| {
            let shoulder = Strides::leaned(lean, SHOULDER * Vec3::new(side, 1.0, 1.0));
            feet + turn * arms::hanging(side, shoulder, gait, &stance)
        });
        if let Some([left, right]) = self.lab.hold(physics, turn, hands) {
            let arms = [joints(right), joints(left)];
            let joints = Joints::of_walker(&self.man.build, &stance, facing(front), arms);
            self.man.follow(physics, &joints);
        }
    }
}

/// Lets the other ones go on.
pub fn go_round(
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    let _time = timing::span("walking");
    for circler in &mut state.gingerbread.circlers {
        circler.lab.abilities = settings.player;
        circler.step(&mut simulation.0, time.delta_secs());
    }
}

/// What is stuck on a man of gingerbread, found by looking at him from the front.
fn ice(physics: &Physics, man: &JellyMan) -> Vec<(u32, Vec3, f32, Icing)> {
    /// How far in front of him to start looking, in metres.
    const AHEAD: f32 = 0.5;
    let id = man.id;
    let Some(elastic) = physics.elastic(id) else {
        return Vec::new();
    };
    let turn = Quat::from_rotation_y(man.stood.faces);
    // The places below are for somebody who is 2 m tall.
    let size = man.build.size();
    let seen =
        |x: f32, y: f32, z: f32| elastic.at_rest(man.stood.at + turn * Vec3::new(x, y, z) * size);
    let mut spots = Vec::new();
    for side in [-1.0, 1.0] {
        spots.push((side * 0.085, 1.84, 0.032, Icing::Black));
        // Bands of icing around the wrists and ankles, as far as they can be seen from the front.
        for n in 0..5 {
            let across = (n as f32 - 2.0) * 0.045;
            let wave = if n % 2 == 0 { 0.014 } else { -0.014 };
            spots.push((
                side * (0.75 + across * 0.27 + wave),
                1.385 + across,
                0.016,
                Icing::White,
            ));
            spots.push((side * 0.285 + across, 0.24 + wave, 0.016, Icing::White));
        }
    }
    for n in 0..9 {
        // A smile, from one corner to the other.
        let angle = (n as f32 - 4.0) * 0.27;
        spots.push((
            0.12 * maths::sin(angle),
            1.79 - 0.12 * maths::cos(angle),
            0.014,
            Icing::White,
        ));
    }
    for (n, kind) in [Icing::Red, Icing::White, Icing::Red]
        .into_iter()
        .enumerate()
    {
        spots.push((0.0, 1.42 - 0.16 * n as f32, 0.034, kind));
    }
    let spots = spots.into_iter().filter_map(|(x, y, radius, kind)| {
        let from = seen(x, y, AHEAD);
        let way = (seen(x, y, AHEAD - 1.0) - from).normalize();
        let on = elastic.surface_along(from, way, AHEAD * size)?;
        Some((id, on, radius * size, kind))
    });
    spots.collect()
}

/// One bit of icing, by its number.
#[derive(Component)]
struct Stuck(usize);

/// What bits of icing share: a ball with a radius of 1 m, and a material for each kind.
struct IcingLook {
    ball: Handle<Mesh>,
    materials: HashMap<Icing, Handle<StandardMaterial>>,
}

/// Keeps the icing where the jelly under it goes, and takes it away with that.
#[allow(clippy::too_many_arguments)]
fn decorate(
    state: Res<LabState>,
    simulation: Res<Simulation>,
    steps: Res<Time<Fixed>>,
    mut look: Local<Option<IcingLook>>,
    mut scene: Local<u32>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut stuck: Query<(Entity, &Stuck, &mut Transform)>,
) {
    let icing = &state.gingerbread.icing;
    let share = steps.overstep_fraction();
    let place = |n: usize| {
        let (id, rest, radius, _) = icing.get(n)?;
        // It may sit on something that was cut off.
        let mut all = simulation.0.elastics.iter();
        let own = all.clone().find(|e| e.id == *id);
        let found = own.and_then(|e| e.carried(*rest, share));
        let (at, turn) = found.or_else(|| all.find_map(|e| e.carried(*rest, share)))?;
        let scale = Vec3::new(1.0, 1.0, 0.6) * *radius;
        let at = Transform::from_translation(at);
        Some(at.with_rotation(turn).with_scale(scale))
    };
    if *scene == state.scene() {
        for (entity, Stuck(n), mut transform) in &mut stuck {
            match place(*n) {
                Some(at) => *transform = at,
                None => commands.entity(entity).try_despawn(),
            }
        }
        return;
    }
    // The old ones went with their scene.
    *scene = state.scene();
    if icing.is_empty() {
        return;
    }
    let look = look.get_or_insert_with(|| {
        let mut paint = |color: Color| {
            materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.35,
                ..default()
            })
        };
        IcingLook {
            ball: meshes.add(Sphere::new(1.0).mesh().uv(16, 10)),
            materials: HashMap::from_iter([
                (Icing::White, paint(Color::linear_rgb(0.9, 0.87, 0.8))),
                (Icing::Black, paint(Color::BLACK)),
                (Icing::Red, paint(Color::linear_rgb(0.65, 0.02, 0.03))),
            ]),
        }
    });
    for (n, (.., kind)) in icing.iter().enumerate() {
        let Some(at) = place(n) else { continue };
        commands.spawn((
            Mesh3d(look.ball.clone()),
            MeshMaterial3d(look.materials[kind].clone()),
            at,
            NotShadowCaster,
            Stuck(n),
            SceneObject,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::{
        level::Level,
        saber::{Blade, Slash},
    };

    use std::f32::consts::TAU;

    const DT: f32 = 1.0 / 60.0;

    fn scene() -> (Physics, Lab, Gingerbread) {
        // A copy, so that whoever changes the scene in Blender doesn't break this.
        let level = include_bytes!("../crates/sdfengine-core/tests/data/gingerbread.glb");
        let mut physics = Physics::from_level(&mut Level::from_glb(level).unwrap());
        let mut player = Lab::default();
        let gingerbread = Gingerbread::wake(&mut physics, &mut player);
        (physics, player, gingerbread)
    }

    #[test]
    fn only_their_own_blade_goes_past_the_player() {
        let (mut physics, player, gingerbread) = scene();
        let id = gingerbread.player.as_ref().unwrap().id;
        assert_eq!(player.soft_body, Some(id));
        let at = player.stance().unwrap().at;
        let hits = |physics: &mut Physics| physics.first_hit(at + Vec3::Z * 3.0, Vec3::NEG_Z, 3.5);
        assert!(hits(&mut physics).is_some());
        assert!(physics.sparing(Some(id), hits).is_none());
        let blade = |y: f32| Blade {
            hilt: at + Vec3::new(-2.0, y, 0.0),
            dir: Vec3::X,
            length: 4.0,
            thickness: 0.05,
            in_limbs: 0.05,
        };
        let (from, to) = (blade(-0.2), blade(0.2));
        let slash = Slash { from, to };
        assert!(!physics.sparing(Some(id), |physics| physics.slash(&slash)));
        assert!(physics.slash(&slash));
    }

    #[test]
    fn the_second_one_goes_round_until_he_loses_a_leg() {
        let (mut physics, player, mut gingerbread) = scene();
        assert!(gingerbread.is_player() && player.walker.is_some());
        let mut circler = gingerbread.circlers.pop().unwrap();
        let (mut round, mut highest, mut last) = (0.0, 0.0_f32, Vec3::Z);
        for frame in 0..1800 {
            circler.step(&mut physics, DT);
            physics.step(DT);
            let at = circler.lab.stance().unwrap().at;
            let out = (at - circler.middle).with_y(0.0);
            if frame > 120 {
                let far = out.length();
                assert!((far - CIRCLE).abs() < 1.0, "{far} m from the middle");
            }
            round += maths::asin(out.normalize().cross(last).y).abs();
            (last, highest) = (out.normalize(), highest.max(at.y));
        }
        assert!(round > 2.0 * TAU, "only {round} radians");
        assert!(highest > 2.0, "he never jumped");
        assert!(circler.man.can_walk(&physics), "he is in one piece");

        // Right through both legs.
        let at = circler.lab.stance().unwrap().at;
        let blade = |x: f32| Blade {
            hilt: at + Vec3::new(x, -0.5, 1.5),
            dir: Vec3::NEG_Z,
            length: 3.0,
            thickness: 0.05,
            in_limbs: 0.05,
        };
        let (from, to) = (blade(-1.2), blade(1.2));
        assert!(physics.slash(&Slash { from, to }));
        for _ in 0..240 {
            circler.step(&mut physics, DT);
            physics.step(DT);
        }
        assert!(circler.lab.walker.is_none());
        let top = physics.elastic(circler.man.id).unwrap().bounds().1.y;
        assert!(top < 1.2, "he still stands: {top}");
    }

    #[test]
    fn humanoids_of_any_level_wake_up_and_the_second_goes_round() {
        let file = include_bytes!("../crates/sdfengine-core/tests/data/humanoids.glb");
        let kinds = sdfengine_characters::CREATURES;
        let mut level = Level::from_glb_with(file, 1.0, kinds).unwrap();
        let mut creatures = std::mem::take(&mut level.creatures);
        let mut physics = Physics::from_level(&mut level);
        let mut player = Lab::default();
        let (mut made, problems) = Gingerbread::awaken(&mut physics, &mut player, &creatures);
        assert!(problems.is_empty(), "{problems:?}");
        assert!(made.is_player() && player.stance().unwrap().at.z > 1.9);
        assert_eq!(made.icing.len(), 2 * 34);
        let mut circler = made.circlers.pop().unwrap();
        // He faces +x, so the middle is that much further the other way.
        assert!(circler.middle.distance(Vec3::new(-1.0, 0.0, -1.0)) < 0.02);
        for _ in 0..300 {
            circler.step(&mut physics, DT);
            physics.step(DT);
        }
        let at = circler.lab.stance().unwrap().at;
        let far = (at - circler.middle).with_y(0.0).length();
        assert!((far - CIRCLE).abs() < 1.0 && circler.man.can_walk(&physics));

        creatures[0].carvables.clear();
        let (_, problems) = Gingerbread::awaken(&mut physics, &mut Lab::default(), &creatures[..1]);
        assert_eq!(
            problems,
            ["humanoidCreature has no carvable mesh that is elastic"]
        );
    }

    #[test]
    fn all_icing_finds_its_place_on_the_dough() {
        let (physics, _, gingerbread) = scene();
        assert_eq!(gingerbread.icing.len(), 2 * 34);
        for (id, rest, ..) in gingerbread.icing {
            let elastic = physics.elastic(id).unwrap();
            assert!(elastic.carried(rest, 1.0).is_some());
        }
    }
}
