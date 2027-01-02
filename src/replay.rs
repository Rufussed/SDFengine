//! Plays the same game again from nothing but the player's input, and tells whether the same happens, to the last bit.
//! The key O starts the scene again and records each step. Pressed once more, it plays that back and compares the two.
//!
//! `?check` at the end of the page's address, or `--check` for the desktop app, goes through all scenes with a made-up
//! player, and shows a code for what became of each. Computers that show the same codes went through the same.
//!
//! What was changed in the panel isn't recorded, so leave that alone in between. That goes for adding and removing the
//! second player too. What both do is recorded.

use crate::{
    blood::Spilt, busy, camera::Pov, controls, files, input::PlayerInput, on_foot::OnFoot,
    players::Player, scenes, weapons::Weapon,
};
use bevy::prelude::*;
use sdfengine_bevy::{
    simulation::Simulation,
    water_view::{Flood, SteadyWater},
};
use sdfengine_core::{
    fingerprint::{Fingerprint, Print},
    maths,
    physics::World as Physics,
};
use std::{collections::VecDeque, mem};

/// How often the states are compared, in steps. 60 are a second.
const EVERY: usize = 60;
/// How long the made-up player plays each scene, in steps, and how long they keep each weapon.
const CHECKS_FOR: usize = 480;
const KEEPS: usize = 40;
/// Every so many weapons, they throw a fireball at something that can burn.
const LIGHTS: usize = 4;
/// The check goes this many times as fast as the game, if the computer can. That changes nothing about what happens.
const HURRIES: f32 = 4.0;

pub struct ReplayPlugin;

impl Plugin for ReplayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tape>().add_systems(Update, press);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Doing {
    #[default]
    Nothing,
    Recording,
    Playing,
    Checking,
    /// For `busy.rs`. All players are made up, and it goes like a real game.
    Busy,
}

/// The state of everything that happens, in short.
#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    world: Fingerprint,
    water: u32,
    /// In litres.
    blood: u32,
    player: Print,
}

impl State {
    fn of<'a>(
        simulation: &Simulation,
        flood: &Flood,
        spilt: &Spilt,
        bodies: impl Iterator<Item = &'a OnFoot>,
    ) -> Self {
        let mut player = Print::default();
        for stance in bodies.filter_map(OnFoot::stance) {
            player.vector(stance.at);
        }
        Self {
            world: simulation.0.fingerprint(),
            water: flood.print(),
            blood: spilt.litres().to_bits(),
            player,
        }
    }

    /// What isn't the same in the two.
    fn differences(&self, other: &Self) -> Vec<&'static str> {
        let (one, two) = (&self.world, &other.world);
        let all = [
            ("bodies", one.bodies != two.bodies),
            ("shapes", one.shapes != two.shapes),
            ("elastic things", one.elastics != two.elastics),
            ("webs", one.strings != two.strings),
            ("water", self.water != other.water),
            ("blood", self.blood != other.blood),
            ("player", self.player != other.player),
        ];
        all.iter().filter(|(_, is)| *is).map(|(n, _)| *n).collect()
    }

    fn add_to(&self, print: &mut Print) {
        let world = &self.world;
        for own in [world.bodies, world.shapes, world.elastics, world.strings] {
            print.whole(own.short());
        }
        [self.water, self.blood, self.player.short()]
            .into_iter()
            .for_each(|n| print.whole(n));
    }
}

/// How far the check has got.
#[derive(Default)]
struct Check {
    /// The numbers of the scenes that are still to come. The first one is playing.
    left: VecDeque<usize>,
    /// The state of the one that is playing.
    print: Print,
    /// Of all that are done.
    all: Print,
    lines: Vec<String>,
}

impl Check {
    /// What is shown of it.
    fn text(&self) -> String {
        let first = match self.left.front() {
            Some(number) => {
                format!("Scene {number} plays by itself. This goes on through all of them.")
            }
            None => format!("All scenes: {}", spelt(self.all.short())),
        };
        format!("{first}\n{}", self.lines.join("\n"))
    }
}

/// The input of every player in each step since the scene was opened, and the state after each second.
#[derive(Resource, Default)]
pub struct Tape {
    doing: Doing,
    /// What to do from the first step of the next scene on.
    next: Doing,
    restarts: bool,
    /// As [`crate::lab::LabState::scene`] counts them, and the steps that were made in it.
    scene: u32,
    step: usize,
    inputs: Vec<Vec<PlayerInput>>,
    states: Vec<State>,
    /// The first second in which a state wasn't the same, and what was different.
    parted: Option<(usize, Vec<&'static str>)>,
    check: Check,
}

impl Tape {
    /// Called at the start of each step with the number of the scene, and the bodies and the input of all players. Returns
    /// what they do instead, if something is played.
    pub fn next(
        &mut self,
        scene: u32,
        physics: &Physics,
        bodies: &[&OnFoot],
        inputs: &[PlayerInput],
    ) -> Option<Vec<PlayerInput>> {
        if self.scene != scene {
            self.scene = scene;
            self.doing = mem::take(&mut self.next);
            self.step = 0;
            self.parted = None;
            self.check.print = Print::default();
            if self.doing == Doing::Recording {
                self.inputs.clear();
                self.states.clear();
            }
        }
        let step = self.step;
        self.step += 1;
        match self.doing {
            Doing::Nothing => None,
            Doing::Recording => {
                self.inputs.push(inputs.to_vec());
                None
            }
            Doing::Playing => self.inputs.get(step).cloned(),
            Doing::Checking => {
                // Anybody else just stands there.
                let others = bodies.iter().skip(1).map(|_| PlayerInput::default());
                let first = bodies.first().map(|body| made_up(step, 0, body, physics));
                Some(first.into_iter().chain(others).collect())
            }
            Doing::Busy => {
                let all = bodies.iter().enumerate();
                Some(
                    all.map(|(n, body)| made_up(step, n, body, physics))
                        .collect(),
                )
            }
        }
    }

    /// Whether the scene is to start again, since this was last asked.
    pub fn take_restart(&mut self) -> bool {
        mem::take(&mut self.restarts)
    }

    pub fn stop(&mut self) {
        (self.doing, self.next) = (Doing::Nothing, Doing::Nothing);
    }

    /// Has made-up players play the next scene that is opened.
    pub fn start_busy(&mut self) {
        self.stop();
        self.next = Doing::Busy;
    }

    /// Whether any scene is open.
    pub fn has_scene(&self) -> bool {
        self.scene > 0
    }

    /// Whether that scene isn't there yet.
    pub fn is_waiting(&self) -> bool {
        self.next == Doing::Busy
    }

    /// How many steps they have played.
    pub fn busy_step(&self) -> Option<usize> {
        (self.doing == Doing::Busy).then_some(self.step)
    }

    /// Takes in the state after a whole second.
    fn compare(&mut self, second: usize, state: State) {
        match self.doing {
            Doing::Nothing | Doing::Busy => {}
            Doing::Recording => self.states.push(state),
            Doing::Checking => state.add_to(&mut self.check.print),
            Doing::Playing => {
                let differences =
                    (self.states.get(second)).map_or(Vec::new(), |was| was.differences(&state));
                if self.parted.is_none() && !differences.is_empty() {
                    self.parted = Some((second + 1, differences));
                }
            }
        }
    }

    /// What came out of playing it again.
    fn result(&self) -> String {
        let seconds = self.states.len();
        match &self.parted {
            None => format!("Played {seconds} seconds again: the same to the last bit."),
            Some((second, what)) => format!(
                "Played {seconds} seconds again: different after {second}, in {}.",
                what.join(", ")
            ),
        }
    }
}

/// What somebody does who doesn't need to be there: walks about in front of everything, and fires one weapon after the other.
/// Every now and then they set fire to what can burn. `seat` is their number, as each does something else.
fn made_up(step: usize, seat: usize, body: &OnFoot, physics: &Physics) -> PlayerInput {
    let time = step as f32 / 60.0 + seat as f32 * 2.3;
    let (turn, within) = (step / KEEPS + seat * 5, step % KEEPS);
    let kindling = (body.stance())
        .filter(|_| turn % LIGHTS == 1)
        .and_then(|stance| kindling(physics, stance.at));
    let pov = body.stance().map_or(Pov::default(), |stance| {
        // Towards the middle of the level, more or less.
        let to_middle = maths::atan2(stance.at.x, stance.at.z);
        let yaw = to_middle + 0.7 * maths::sin(0.9 * time);
        let pitch = 0.2 * maths::sin(1.7 * time) - 0.05;
        Pov::behind(stance.at + Vec3::Y * 1.6, yaw, pitch, 4.0)
    });
    let (weapon, pov) = match kindling {
        Some((ahead, from)) => {
            let to = Pov::looking(from, ahead);
            (Weapon::Fireball, to)
        }
        None => (Weapon::ALL[turn % Weapon::ALL.len()], pov),
    };
    PlayerInput {
        go: Vec2::new(maths::sin(0.5 * time), 1.0),
        runs: turn % 3 == 1,
        jumps: step % 130 == 100,
        grasps: step % 300 > 150,
        ducks: step % 240 == 180 || step % 240 == 230,
        swaps_view: step == 1 && !body.is_walking(),
        holds_fire: within > 5,
        taps: if within == 5 || within == 25 {
            vec![Vec3::new(0.05 * (turn % 3) as f32, 0.0, -1.0)]
        } else {
            Vec::new()
        },
        levels: step == 200,
        weapon,
        pov,
        ..default()
    }
}

/// The way to the nearest thing of the scene that can burn and doesn't yet, and where somebody at `from` has their eyes.
fn kindling(physics: &Physics, from: Vec3) -> Option<(Vec3, Vec3)> {
    let eyes = from + Vec3::Y * 1.6;
    let fuel = (physics.bodies.iter())
        .filter(|body| body.can_burn() && !body.is_burning() && !body.is_spawned())
        // Nor the players themselves, or anybody else.
        .filter(|body| !physics.members.contains_key(&body.id))
        .map(|body| body.position - eyes);
    let nearest = fuel.min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?;
    Some((nearest.try_normalize()?, eyes))
}

/// O records, then plays back, and stops whatever goes on after that.
pub fn press(
    keys: Res<ButtonInput<KeyCode>>,
    mut tape: ResMut<Tape>,
    mut steady: ResMut<SteadyWater>,
    mut time: ResMut<Time<Virtual>>,
) {
    if controls::take_check() {
        let left: VecDeque<_> = files::own_scenes().iter().map(|s| s.number).collect();
        if let Some(&first) = left.front() {
            tape.check = Check { left, ..default() };
            tape.next = Doing::Checking;
            controls::go_to_scene(first);
        }
    }
    if keys.just_pressed(KeyCode::KeyO) && !scenes::ctrl_held(&keys) {
        let next = match tape.doing {
            Doing::Nothing if tape.next == Doing::Nothing => Doing::Recording,
            // Less than a second has nothing to compare.
            Doing::Recording if !tape.states.is_empty() => Doing::Playing,
            _ => Doing::Nothing,
        };
        tape.stop();
        tape.next = next;
        tape.restarts = next != Doing::Nothing;
    }
    let is_steady = |doing| !matches!(doing, Doing::Nothing | Doing::Busy);
    let is_steady = is_steady(tape.doing) || is_steady(tape.next);
    if steady.0 != is_steady {
        steady.0 = is_steady;
    }
    let checks = [tape.doing, tape.next].contains(&Doing::Checking);
    let speed = if checks { HURRIES } else { 1.0 };
    if time.relative_speed() != speed {
        time.set_relative_speed(speed);
    }
}

/// Looks at the state at the end of each second, and says how it goes.
pub fn note(
    mut tape: ResMut<Tape>,
    simulation: Res<Simulation>,
    flood: Res<Flood>,
    spilt: Res<Spilt>,
    players: Query<(&Player, &OnFoot)>,
) {
    let tape = &mut *tape;
    if tape.doing == Doing::Nothing {
        return;
    }
    if tape.step == 1 && tape.doing == Doing::Recording {
        controls::show_problems("Recording. Press O again to play it back.");
    }
    if tape.step == 1 && tape.doing == Doing::Checking {
        controls::show_problems(&tape.check.text());
        busy::start_check();
    }
    if tape.step.is_multiple_of(EVERY) {
        let state = {
            let players = players.iter().sort::<&Player>();
            State::of(&simulation, &flood, &spilt, players.map(|(_, body)| body))
        };
        tape.compare(tape.step / EVERY - 1, state);
    }
    match tape.doing {
        Doing::Playing if tape.step >= tape.inputs.len() => {
            controls::show_problems(&tape.result());
            tape.stop();
        }
        Doing::Checking if tape.step >= CHECKS_FOR => go_on(tape),
        _ => {}
    }
}

/// Writes down the code of a scene of the check, and goes to the next one.
fn go_on(tape: &mut Tape) {
    let check = &mut tape.check;
    let number = check.left.pop_front().unwrap_or(0);
    let code = check.print.short();
    check.all.whole(code);
    let times = busy::end_check(CHECKS_FOR);
    check
        .lines
        .push(format!("Scene {number}: {}, {times}", spelt(code)));
    let next = check.left.front().copied();
    controls::show_problems(&check.text());
    tape.stop();
    if let Some(next) = next {
        tape.next = Doing::Checking;
        controls::go_to_scene(next);
    }
}

/// A number that is easy to compare by eye.
fn spelt(code: u32) -> String {
    format!("{:04x} {:04x}", code >> 16, code & 0xFFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(n: f32) -> State {
        let mut player = Print::default();
        player.number(n);
        State {
            world: Fingerprint::default(),
            water: 0,
            blood: 0,
            player,
        }
    }

    #[test]
    fn a_tape_plays_what_was_recorded_and_finds_where_it_parts() {
        let world = Physics::default();
        let mut tape = Tape {
            next: Doing::Recording,
            ..default()
        };
        // Two players, who each do something else.
        let inputs = [0.1, 0.2, 0.3].map(|x| {
            [Vec2::X, Vec2::Y].map(|way| PlayerInput {
                go: way * x,
                ..default()
            })
        });
        for input in &inputs {
            assert_eq!(tape.next(1, &world, &[], input), None);
        }
        tape.compare(0, state(1.0));
        tape.compare(1, state(2.0));
        tape.stop();
        tape.next = Doing::Playing;
        let other = [PlayerInput::default(), PlayerInput::default()];
        for input in &inputs {
            assert_eq!(
                tape.next(2, &world, &[], &other).as_deref(),
                Some(&input[..])
            );
        }
        tape.compare(0, state(1.0));
        assert!(tape.result().contains("the same"));
        tape.compare(1, state(2.1));
        assert_eq!(tape.parted, Some((2, vec!["player"])));
        // Another scene ends it.
        assert_eq!(tape.next(3, &world, &[], &other), None);
        assert_eq!(tape.doing, Doing::Nothing);
    }
}
