//! Somebody to walk around as in any scene, and the crates and ragdolls of one of them. What they do is in the
//! engine's `props.rs` and `rapier/lab.rs`, and `figure.rs` draws the one who walks.

use crate::{
    camera::{self, Pov},
    cast::{self, Fire},
    controls, enemies,
    gamepad::Pad,
    gingerbread::Gingerbread,
    settings::Settings,
    weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{self, Simulation, StepTimes};
use sdfengine_characters::{
    arms::Arm,
    enemies::Enemies,
    lab::{Lab, Stance},
    spider::Spiders,
};
use sdfengine_core::{
    physics::World as Physics,
    random::Random,
    rapier::rapier3d::prelude::{QueryFilter, Ray},
    rig::{Creature, RigPart},
};
use std::f32::consts::{PI, TAU};

/// The name of the scene with the crates and the walker: the skyscraper, which is 50 m wide.
const SKYSCRAPER: &str = "skyscraper";
/// The one with the snow, where the player starts on foot too.
const GARDEN: &str = "snow-garden";
/// The one with flights of stairs to walk on.
const STAIRS: &str = "stairs";
/// The one with elastic things.
const JELLY: &str = "jelly";
/// The one with the spider webs.
const WEB: &str = "web";
const HOOP: &str = "hoop-web";
/// The one with the soft characters.
const GINGERBREAD: &str = "gingerbread";
/// How far above the walker's middle the camera looks, in metres. How far behind them it is, is in the settings.
const ABOVE: f32 = 1.6;
/// The space between that place and a ceiling above somebody who crouches, in metres.
const BELOW_CEILING: f32 = 0.25;
/// How far in front of the camera thrown things appear, in metres.
const THROW_FROM: f32 = 2.0;

/// The shots that B fires: how many, how long between two of them, and how far apart they fly.
const BLASTS: usize = 19;
const BLAST_PAUSE: f32 = 0.2;
const BLAST_GAP: f32 = 4.5;

pub struct LabPlugin;

impl Plugin for LabPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LabState>()
            .add_systems(FixedUpdate, walk.before(simulation::step))
            .add_systems(
                Update,
                (
                    (choose_view, follow_walker).chain().before(camera::fly),
                    throw.after(cast::cast),
                    show_speed,
                ),
            );
    }
}

/// The crates and dolls of the scene that is showing, and whether the player walks or flies.
#[derive(Resource, Default)]
pub struct LabState {
    lab: Lab,
    /// Whoever is made of jelly, which can be the player.
    pub gingerbread: Gingerbread,
    /// How the walker stood one step ago.
    was: Option<Stance>,
    /// How far the camera lags behind the ups and downs of their steps, in metres, and how high they were last.
    bump: f32,
    was_seen_at: f32,
    walks: bool,
    jumps: bool,
    /// Whether the walker crouches.
    crouches: bool,
    /// How much lower the camera looks as something is above the walker, in metres.
    under: f32,
    /// Where the camera flew before it went behind the walker.
    flew_at: Option<Pov>,
    /// How many shots at the foot of the building are still to come, and in how many seconds the next.
    blasts: (usize, f32),
    /// Counts the scenes that were opened, so that the old things go.
    scene: u32,
}

impl LabState {
    /// Called for each new scene, with the parts of the creatures in it and those as a whole. Some of the game's own get
    /// things to play with, by their `name`. If it is a new version of the one that was showing, whoever walks there stays
    /// where they are. Returns what is wrong with any of the creatures.
    pub fn open(
        &mut self,
        physics: &mut Physics,
        parts: &[RigPart],
        creatures: &[Creature],
        name: &str,
        is_again: bool,
    ) -> Vec<String> {
        let walked = self.stance().map(|stance| stance.at - Vec3::Y);
        let (walks, crouches, flew_at) = (self.walks, self.crouches, self.flew_at.take());
        *self = Self {
            scene: self.scene + 1,
            ..default()
        };
        self.lab.spiders = Spiders::awaken(physics, parts);
        let (soft, problems) = Gingerbread::awaken(physics, &mut self.lab, creatures);
        self.gingerbread = soft;
        match name {
            SKYSCRAPER => self.lab.furnish_skyscraper(physics),
            GARDEN => self.lab.furnish_garden(physics),
            STAIRS => self.lab.furnish_stairs(physics),
            WEB => self.lab.furnish_web(physics),
            HOOP => self.lab.furnish_hoop(physics),
            JELLY => self.lab.furnish_jelly(physics),
            GINGERBREAD if !self.gingerbread.is_player() => {
                self.gingerbread = Gingerbread::wake(physics, &mut self.lab);
            }
            _ => {}
        }
        self.walks = self.lab.walker.is_some();
        if is_again && let Some(feet) = walked {
            // A little higher, as the floor may be a little higher now.
            self.lab.add_walker(physics, feet + Vec3::Y * 0.1);
            (self.walks, self.crouches, self.flew_at) = (walks, crouches, flew_at);
        }
        problems
    }

    /// The shots that are due now: where they start, and which way they fly. They are the same each time,
    /// so that a collapse can be compared before and after a change.
    pub fn blasts(&mut self) -> Vec<(Vec3, Vec3)> {
        let (left, wait) = &mut self.blasts;
        let mut due = Vec::new();
        while *left > 0 && *wait <= 0.0 {
            let across = (BLASTS - *left) as f32 - (BLASTS - 1) as f32 / 2.0;
            due.push((Vec3::new(across * BLAST_GAP, 8.0, 150.0), Vec3::NEG_Z));
            *left -= 1;
            *wait += BLAST_PAUSE;
        }
        due
    }

    /// Changes with every scene that is opened.
    pub fn scene(&self) -> u32 {
        self.scene
    }

    /// The one who walks, if there is anybody.
    pub fn stance(&self) -> Option<Stance> {
        self.lab.stance()
    }

    /// The same for drawing. The physics takes 60 steps a second, and many screens show more pictures than that,
    /// so this is between the last two steps. `share` is how far, from 0 to 1.
    pub fn seen(&self, share: f32) -> Option<Stance> {
        let stance = self.lab.stance()?;
        let Some(was) = self.was.filter(|was| was.at.distance(stance.at) < JUMPED) else {
            return Some(stance);
        };
        let legs = [0, 1].map(|n| was.legs[n].towards(&stance.legs[n], share));
        let at = was.at.lerp(stance.at, share);
        let turn = (stance.hips - was.hips + PI).rem_euclid(TAU) - PI;
        Some(Stance {
            at,
            legs,
            hips: was.hips + turn * share,
            lean: was.lean.slerp(stance.lean, share),
            bend: was.bend + (stance.bend - was.bend) * share,
            ducked: was.ducked + (stance.ducked - was.ducked) * share,
            coiled: was.coiled + (stance.coiled - was.coiled) * share,
            released: was.released + (stance.released - was.released) * share,
            ..stance
        })
    }

    /// The head of the ragdoll that the player is while they are knocked over.
    pub fn fallen_head(&self) -> Option<u32> {
        self.lab.fallen_head()
    }

    /// See [`Lab::hold`].
    pub fn hold(
        &mut self,
        physics: &mut Physics,
        facing: Quat,
        hands: [Vec3; 2],
    ) -> Option<[Arm; 2]> {
        self.lab.hold(physics, facing, hands)
    }

    pub fn enemies(&mut self) -> &mut Enemies {
        &mut self.lab.enemies
    }

    pub fn spiders(&mut self) -> &mut Spiders {
        &mut self.lab.spiders
    }

    pub fn is_walking(&self) -> bool {
        self.walks && self.lab.walker.is_some()
    }
}

/// Whoever moves this far in one step, in metres, was put there.
const JUMPED: f32 = 2.0;
/// How quickly the camera makes up for a step that the walker went up or down: this much of the way in a second.
const FOLLOWS: f32 = 7.0;

/// P or V goes from walking to flying and back, in any scene. The first time, somebody drops from where the camera is, or from
/// the edge of the level if it is past that.
/// On a controller, Y does that. X crouches and stands up again, as the d-pad does down and up. Space or A jumps, and B on
/// the keyboard shoots at the foot of the building.
fn choose_view(
    time: Res<Time>,
    (keys, pad): (Res<ButtonInput<KeyCode>>, Res<Pad>),
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    mut pov: Single<&mut Pov>,
) {
    let asked = controls::take_walk_button() || pad.swapped_view;
    if asked || keys.any_just_pressed([KeyCode::KeyP, KeyCode::KeyV]) {
        state.walks = !state.walks;
        if state.walks && state.lab.walker.is_none() {
            let at = pov.transform().translation;
            let feet = Lab::above_floor(&simulation.0, at - Vec3::Y);
            state.lab.add_walker(&mut simulation.0, feet);
        }
        if let Some(before) = state.flew_at.take() {
            **pov = before;
        }
    }
    if keys.just_pressed(KeyCode::KeyB) | controls::take_blast_button() {
        state.blasts = (BLASTS, 0.0);
    }
    state.blasts.1 -= time.delta_secs();
    if state.is_walking() {
        if keys.just_pressed(KeyCode::KeyX) {
            state.crouches = !state.crouches;
        }
        state.crouches = pad.crouches.unwrap_or(state.crouches);
    }
    state.jumps |= keys.just_pressed(KeyCode::Space) | controls::take_jump_button() | pad.jumped;
}

/// Moves the walker where the keys, the buttons or the controller's stick point, as seen by the camera. They run while Shift is held.
pub fn walk(
    (keys, pad): (Res<ButtonInput<KeyCode>>, Res<Pad>),
    mut state: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    pov: Single<&Pov>,
    time: Res<Time>,
) {
    let jumps = std::mem::take(&mut state.jumps);
    let mut go = Vec2::ZERO;
    if state.is_walking() {
        let held = camera::key_direction(&keys);
        let held = Vec2::new(held.x, held.z) + controls::direction() + pad.go;
        let ahead = pov.ahead();
        let ahead = Vec2::new(ahead.x, ahead.z).normalize_or(Vec2::NEG_Y);
        go = (ahead * held.y - ahead.perp() * -held.x).clamp_length_max(1.0);
        if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            go *= settings.player.running;
        }
    }
    state.was = state.stance();
    state.lab.abilities = settings.player;
    let crouches = state.crouches;
    state.lab.crouch(crouches);
    (state.lab).walk(&mut simulation.0, go, jumps, time.delta_secs());
}

/// Keeps the camera behind the walker, and out of walls.
fn follow_walker(
    mut state: ResMut<LabState>,
    simulation: Res<Simulation>,
    steps: Res<Time<Fixed>>,
    settings: Res<Settings>,
    time: Res<Time>,
    mut pov: Single<&mut Pov>,
) {
    let state = &mut *state;
    let Some(engine) = simulation.0.engine.as_ref().filter(|_| state.is_walking()) else {
        return;
    };
    let Some(stance) = state.seen(steps.overstep_fraction()) else {
        return;
    };
    // On stairs, the body goes up step by step, and the camera glides.
    let rose = stance.at.y - state.was_seen_at;
    state.was_seen_at = stance.at.y;
    if stance.grounded && stance.upright && rose.abs() < 0.5 {
        state.bump += rose;
    }
    state.bump *= (-FOLLOWS * time.delta_secs()).exp();
    // Only walls that stand get in its way, and it sees past threads.
    let is_wall = |handle, _: &_| !engine.is_thread(handle);
    let fixed = QueryFilter::only_fixed().predicate(&is_wall);
    let queries = engine.rapier.query_pipeline_with_filter(fixed);
    // Whoever crouches can be where there is no room for it above them.
    let mut under = 0.0;
    if stance.ducked > 0.0 {
        let up = Ray::new(stance.at, Vec3::Y);
        let room = queries.cast_ray(&up, ABOVE + BELOW_CEILING, true);
        under = room.map_or(0.0, |(_, room)| ABOVE + BELOW_CEILING - room);
    }
    state.under += (under - state.under) * (1.0 - (-FOLLOWS * time.delta_secs()).exp());
    let pivot = stance.at + Vec3::Y * (ABOVE - state.bump - state.under);
    let back = Ray::new(pivot, -pov.ahead());
    let wanted = settings.camera_distance;
    let free = queries.cast_ray(&back, wanted, true);
    let distance = free.map_or(wanted, |(_, distance)| (distance - 0.3).max(0.5));
    state.flew_at.get_or_insert_with(|| pov.clone());
    pov.follow(pivot, distance);
}

/// Throws a crate or a ragdoll towards what was aimed at.
fn throw(
    mut fires: MessageReader<Fire>,
    weapon: Res<Weapon>,
    state: Res<LabState>,
    settings: Res<Settings>,
    mut simulation: ResMut<Simulation>,
    mut random: Local<Random>,
) {
    let throws = matches!(*weapon, Weapon::CrateThrower | Weapon::RagdollThrower);
    let physics = &mut simulation.0;
    if !throws {
        fires.clear();
        return;
    }
    // Not into the camera, if it comes from there.
    let ahead = if state.is_walking() { 0.0 } else { THROW_FROM };
    for Fire { from, dir } in fires.read() {
        let from = *from + **dir * ahead;
        let turn = Quat::from_rotation_y((-dir.x).atan2(-dir.z));
        if *weapon == Weapon::CrateThrower {
            let velocity = **dir * settings.cube_speed;
            physics.add_cube(from, turn, settings.cube, velocity);
        } else {
            let velocity = **dir * settings.doll_speed;
            let density = settings.doll_density;
            enemies::fire(physics, &mut random, density, from, velocity);
        }
    }
}

/// Tells once a second how long the steps of the physics take.
fn show_speed(
    time: Res<Time<Real>>,
    mut last: Local<f32>,
    mut frames: Local<u32>,
    mut times: ResMut<StepTimes>,
    simulation: Res<Simulation>,
    #[cfg(not(target_arch = "wasm32"))] mut window: Single<
        &mut Window,
        With<bevy::window::PrimaryWindow>,
    >,
) {
    *frames += 1;
    let since = time.elapsed_secs() - *last;
    if since < 1.0 {
        return;
    }
    let count = times.0.len().max(1) as f32;
    let mean = times.0.iter().sum::<f32>() / count;
    let worst = times.0.iter().copied().fold(0.0, f32::max);
    let awake = simulation.0.bodies.iter().filter(|b| !b.asleep).count();
    let text = format!(
        "{mean:.1} ms a step, worst {worst:.1}, {awake} pieces moving, {:.0} fps",
        *frames as f32 / since
    );
    (*last, *frames) = (time.elapsed_secs(), 0);
    times.0.clear();
    #[cfg(target_arch = "wasm32")]
    controls::show_stats(&text);
    #[cfg(not(target_arch = "wasm32"))]
    {
        window.title = format!("SDFengine, {text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_walker_is_drawn_between_two_steps_but_not_on_the_way_of_a_jump_in_place() {
        let mut physics = Physics::default();
        let mut state = LabState::default();
        state.lab.add_walker(&mut physics, Vec3::ZERO);
        state.was = state.stance();
        let before = state.was.unwrap().at;
        state.lab.add_walker(&mut physics, Vec3::X * 0.1);
        let seen = state.seen(0.5).unwrap();
        assert!(seen.at.distance(before + Vec3::X * 0.05) < 1e-5);
        assert!(
            seen.legs[0]
                .hip
                .distance(state.was.unwrap().legs[0].hip + Vec3::X * 0.05)
                < 1e-5
        );
        state.lab.add_walker(&mut physics, Vec3::X * 9.0);
        assert_eq!(state.seen(0.5).unwrap().at, before + Vec3::X * 9.0);
    }
}
