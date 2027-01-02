//! Measures what takes how long while everybody is busy. `--busy` for the Linux app, or `?busy` at the end of the page's
//! address, has made-up players fight their way through a few scenes, first one alone and then two. What they do is in
//! `replay.rs`. In the end there is a report, which the Linux app also writes to `target/busy.txt` before it quits.
//! `--busy 2,8` or `?busy=2,8` takes other scenes, and `--busy 2,8 10` or `?busy=2,8+10` only plays each for 10 seconds.
//!
//! It plays at the usual speed with everything on the screen, unlike the check, so that it is like a real game. The names of
//! what is measured come from the `timing::span`s all over the code, and from the phases of a frame below. Nothing of this
//! changes what happens.

use crate::{
    blood::Spilt,
    controls,
    files::{self, OwnScene},
    players::Player,
    replay::Tape,
    second_player::SecondPlayer,
};
use bevy::{
    diagnostic::DiagnosticsStore,
    platform::time::Instant,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        renderer::{RenderAdapterInfo, RenderGraph, RenderGraphSystems},
        view::window::prepare_windows,
    },
};
use sdfengine_bevy::simulation::Simulation;
use sdfengine_core::timing;
use std::{
    collections::{BTreeMap, VecDeque},
    fmt::Write,
    sync::OnceLock,
};

/// The scenes that are played if nobody says which: the skyscraper, the castle and the quiver tree.
const USUAL: [usize; 3] = [2, 4, 8];
/// How long each is played, in seconds.
const LASTS: usize = 25;
/// How many steps at the start don't count, as the graphics card is still getting ready. 60 are a second.
const SETTLES: usize = 60;
/// The share of the frames that count as the slowest ones.
const SLOWEST: f32 = 0.05;
/// What takes less than this in all columns, in milliseconds, isn't worth a line.
const WORTH: f64 = 0.05;

// The phases of a frame, for all time that has no better name.
const GAME: &str = "game: the rest";
const HANDING_OVER: &str = "drawing: handing over";
const PREPARING: &str = "drawing: getting ready";
const WAITING: &str = "waiting for the screen or the chip";
const COMMANDS: &str = "drawing: writing commands";
const SUBMITTING: &str = "drawing: sending commands";
const SHOWING: &str = "drawing: showing the picture";
const BETWEEN: &str = "between frames";

/// All but the steps of the simulation.
fn is_about_the_picture(name: &str) -> bool {
    let phases = [GAME, WAITING, BETWEEN, OUTSIDE];
    phases.contains(&name) || name.starts_with("picture") || name.starts_with("drawing")
}

/// When nobody does any work.
fn is_idle(name: &str) -> bool {
    [WAITING, BETWEEN].contains(&name)
}

/// What the check calls everything but the steps.
const OUTSIDE: &str = "outside";

fn clock() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// For the check, which doesn't care how long drawing takes: starts to measure.
pub fn start_check() {
    timing::start(clock, OUTSIDE);
}

/// What the steps took since then.
pub fn end_check(steps: usize) -> String {
    let mut spent = timing::take();
    timing::stop();
    spent.retain(|(name, _)| !is_about_the_picture(name));
    let all: f64 = spent.iter().map(|(_, time)| time).sum();
    let most = spent.iter().max_by(|a, b| a.1.total_cmp(&b.1));
    let most = most.map_or("nothing", |(name, _)| name);
    let each = all * 1e3 / steps.max(1) as f64;
    format!("{each:.1} ms a step, most for {most}")
}

pub struct BusyPlugin;

impl Plugin for BusyPlugin {
    fn build(&self, app: &mut App) {
        // The times of the graphics chip cost a little themselves, so they are only there if they were asked for.
        #[cfg(not(target_arch = "wasm32"))]
        if std::env::args().nth(1).as_deref() == Some("--busy") {
            controls::busy(std::env::args().skip(2).collect::<Vec<_>>().join(" "));
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
        }
        app.init_resource::<Busy>()
            .add_systems(First, || timing::turn_to(GAME))
            .add_systems(Last, measure);
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .add_systems(
                Render,
                (
                    (|| timing::turn_to(PREPARING)).before(RenderSystems::ExtractCommands),
                    (|| timing::turn_to(WAITING))
                        .in_set(RenderSystems::PrepareViews)
                        .before(prepare_windows),
                    (|| timing::turn_to(PREPARING))
                        .in_set(RenderSystems::PrepareViews)
                        .after(prepare_windows),
                    (|| timing::turn_to(PREPARING)).in_set(RenderSystems::Cleanup),
                    (|| timing::turn_to(BETWEEN)).after(RenderSystems::PostCleanup),
                ),
            )
            .add_systems(
                RenderGraph,
                (
                    (|| timing::turn_to(COMMANDS)).before(RenderGraphSystems::Begin),
                    (|| timing::turn_to(SUBMITTING))
                        .after(RenderGraphSystems::Render)
                        .before(RenderGraphSystems::Submit),
                    (|| timing::turn_to(SHOWING)).after(RenderGraphSystems::Finish),
                ),
            );
    }
}

/// One scene with one or two players.
#[derive(Clone)]
struct Run {
    scene: OwnScene,
    players: usize,
    /// For each frame that counts, the seconds that each thing took.
    frames: Vec<Vec<(&'static str, f64)>>,
    /// For the graphics chip, in milliseconds altogether.
    chip: BTreeMap<String, f64>,
    /// Steps that were made in those frames.
    steps: usize,
    /// How many of everything there are, each second.
    counts: Vec<Counts>,
}

#[derive(Clone, Copy, Default)]
struct Counts {
    bodies: usize,
    awake: usize,
    burning: usize,
    meshes: usize,
    litres: f32,
    /// The frames that were measured up to then.
    frames: usize,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Doing {
    #[default]
    Nothing,
    /// The players for the next run come or go.
    Gathering,
    Playing,
}

#[derive(Resource, Default)]
struct Busy {
    doing: Doing,
    /// The first one is playing.
    left: VecDeque<Run>,
    done: Vec<Run>,
    /// Of each run, in steps.
    lasts: usize,
    /// The step in which the time was last taken, once it counts.
    last_step: Option<usize>,
    /// Up to when the times of the graphics chip were taken.
    chip_seen: Option<Instant>,
}

impl Busy {
    /// Takes the numbers of scenes, and after them how many seconds to play each, as in "2,8 10". Both can be missing.
    fn plan(&mut self, wanted: &str) {
        let (scenes, seconds) = wanted.trim().split_once(' ').unwrap_or((wanted, ""));
        let seconds = seconds.trim().parse().unwrap_or(LASTS);
        self.lasts = seconds.clamp(3, 600) * 60;
        let numbers: Vec<usize> = (scenes.split(','))
            .filter_map(|number| number.trim().parse().ok())
            .collect();
        let numbers = if numbers.is_empty() {
            USUAL.to_vec()
        } else {
            numbers
        };
        let all = files::own_scenes();
        let scenes = numbers
            .iter()
            .filter_map(|n| all.iter().find(|s| s.number == *n));
        let run = |scene: &OwnScene, players| Run {
            scene: scene.clone(),
            players,
            frames: Vec::new(),
            chip: BTreeMap::new(),
            steps: 0,
            counts: Vec::new(),
        };
        self.left = scenes.flat_map(|s| [run(s, 1), run(s, 2)]).collect();
        self.done.clear();
        self.doing = Doing::Gathering;
    }
}

/// Goes from one run to the next, and takes the time at the end of each frame.
#[allow(clippy::too_many_arguments)]
fn measure(
    mut busy: ResMut<Busy>,
    mut tape: ResMut<Tape>,
    mut second: ResMut<SecondPlayer>,
    players: Query<&Player>,
    simulation: Res<Simulation>,
    spilt: Res<Spilt>,
    meshes: Query<&Mesh3d>,
    windows: Query<&Window>,
    chip: Res<RenderAdapterInfo>,
    times: Option<Res<DiagnosticsStore>>,
    mut exit: MessageWriter<AppExit>,
) {
    let busy = &mut *busy;
    if let Some(wanted) = controls::take_busy() {
        busy.plan(&wanted);
    }
    match (busy.doing, busy.left.front_mut()) {
        (Doing::Nothing, _) => return,
        (_, None) => busy.doing = Doing::Nothing,
        (Doing::Gathering, Some(run)) => {
            second.is_wanted = run.players > 1;
            // Before that, the scene that opens first is still on its way, and would be taken for the one to play.
            if tape.has_scene() && players.iter().count() == run.players {
                controls::show_problems(&format!(
                    "Measuring scene {} with {}. Leave everything alone until this is over.",
                    run.scene.number,
                    people(run.players)
                ));
                tape.start_busy();
                controls::go_to_scene(run.scene.number);
                (busy.doing, busy.last_step) = (Doing::Playing, None);
            }
        }
        (Doing::Playing, Some(run)) => {
            let step = tape.busy_step();
            if let (Some(step), Some(last)) = (step, busy.last_step) {
                run.frames.push(timing::take());
                run.steps += step - last;
                busy.last_step = Some(step);
                if let Some(times) = &times {
                    add_chip(times, &mut busy.chip_seen, &mut run.chip);
                }
                if step / 60 > last / 60 {
                    let bodies = &simulation.0.bodies;
                    run.counts.push(Counts {
                        bodies: bodies.len(),
                        awake: bodies.iter().filter(|body| !body.asleep).count(),
                        burning: bodies.iter().filter(|body| body.is_burning()).count(),
                        meshes: meshes.iter().count(),
                        // Nothing at all comes as -0.
                        litres: spilt.litres() + 0.0,
                        frames: run.frames.len(),
                    });
                }
            } else if let Some(step) = step.filter(|step| *step >= SETTLES) {
                timing::start(clock, HANDING_OVER);
                busy.last_step = Some(step);
                busy.chip_seen = Some(Instant::now());
            }
            // Somebody may have stopped it.
            if step.is_none_or(|step| step >= busy.lasts) && !tape.is_waiting() {
                tape.stop();
                timing::stop();
                busy.done.extend(busy.left.pop_front());
                busy.doing = Doing::Gathering;
            }
        }
    }
    if busy.left.is_empty() {
        busy.doing = Doing::Nothing;
        second.is_wanted = false;
        let sizes = windows.iter().map(|window| {
            let size = window.physical_size();
            format!("{} x {}", size.x, size.y)
        });
        let sizes: Vec<_> = sizes.collect();
        let report = format!(
            "{} ({}), windows at the end: {}\n{}",
            chip.name,
            chip.backend,
            sizes.join(", "),
            report(&busy.done)
        );
        controls::show_problems(&report);
        #[cfg(not(target_arch = "wasm32"))]
        {
            save(&report);
            exit.write(AppExit::Success);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = &mut exit;
        return;
    }
    timing::turn_to(HANDING_OVER);
}

#[cfg(not(target_arch = "wasm32"))]
fn save(report: &str) {
    let path = files::in_project("target/busy.txt");
    let folder = path.parent().unwrap_or(&path);
    let saved = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&path, report));
    match saved {
        Ok(()) => eprintln!("This is also in {}", path.display()),
        Err(problem) => eprintln!("It couldn't be saved: {problem}"),
    }
}

/// Adds what the graphics chip told since last time. That is always a few frames late.
fn add_chip(
    times: &DiagnosticsStore,
    seen: &mut Option<Instant>,
    chip: &mut BTreeMap<String, f64>,
) {
    let mut latest = *seen;
    for diagnostic in times.iter() {
        let path = diagnostic.path().as_str();
        let pass = path.strip_prefix("render/");
        let Some(pass) = pass.and_then(|pass| pass.strip_suffix("/elapsed_gpu")) else {
            continue;
        };
        // Both windows have passes of the same name.
        for measured in diagnostic.measurements() {
            if seen.is_none_or(|seen| measured.time > seen) {
                *chip.entry(pass.to_owned()).or_default() += measured.value;
                latest = latest.max(Some(measured.time));
            }
        }
    }
    *seen = latest;
}

fn people(count: usize) -> String {
    if count == 1 {
        "1 player".into()
    } else {
        format!("{count} players")
    }
}

/// How long everything but waiting took in a frame, in seconds.
fn work(frame: &[(&'static str, f64)]) -> f64 {
    let busy = frame.iter().filter(|(name, _)| !is_idle(name));
    busy.map(|(_, time)| time).sum()
}

/// The mean milliseconds of each thing in these frames.
fn means(frames: &[&Vec<(&'static str, f64)>]) -> BTreeMap<&'static str, f64> {
    let mut means = BTreeMap::new();
    for (name, time) in frames.iter().copied().flatten() {
        *means.entry(*name).or_default() += time * 1e3 / frames.len() as f64;
    }
    means
}

/// Everything in columns: for each run the mean of all frames, and of the slowest ones.
fn report(runs: &[Run]) -> String {
    let mut text = String::new();
    for pair in runs.chunk_by(|a, b| a.scene == b.scene) {
        let scene = &pair[0].scene;
        let _ = writeln!(text, "\nScene {}, {}", scene.number, scene.name());
        for run in pair {
            let _ = writeln!(text, "{}", summary(run));
        }
        let mut columns = Vec::new();
        let mut head = format!("{:44}", "milliseconds a frame");
        for run in pair {
            let mut frames: Vec<_> = run.frames.iter().collect();
            columns.push(means(&frames));
            frames.sort_by(|a, b| work(b).total_cmp(&work(a)));
            frames.truncate(((frames.len() as f32 * SLOWEST) as usize).max(1));
            columns.push(means(&frames));
            let _ = write!(head, "{:>12}{:>12}", people(run.players), "slowest 5%");
        }
        let _ = writeln!(text, "{head}");
        let names: std::collections::BTreeSet<_> =
            columns.iter().flat_map(|column| column.keys()).collect();
        let mut names: Vec<_> = names.into_iter().collect();
        let of = |column: &BTreeMap<&str, f64>, name: &str| column.get(name).copied();
        let most = |name: &str| {
            let times = columns.iter().filter_map(|column| of(column, name));
            times.fold(0.0, f64::max)
        };
        names.retain(|name| most(name) >= WORTH);
        names.sort_by(|a, b| most(b).total_cmp(&most(a)));
        for name in names {
            let _ = write!(text, "{name:44}");
            for column in &columns {
                let _ = write!(text, "{:12.2}", of(column, name).unwrap_or(0.0));
            }
            let _ = writeln!(text);
        }
        let passes: std::collections::BTreeSet<_> =
            pair.iter().flat_map(|run| run.chip.keys()).collect();
        for pass in passes {
            let _ = write!(text, "{:44}", format!("graphics chip: {pass}"));
            for run in pair {
                let time = run.chip.get(pass).copied().unwrap_or(0.0);
                let _ = write!(
                    text,
                    "{:12.2}{:12}",
                    time / run.frames.len().max(1) as f64,
                    ""
                );
            }
            let _ = writeln!(text);
        }
        for run in pair {
            let _ = write!(text, "{}", seconds(run));
        }
    }
    text
}

fn summary(run: &Run) -> String {
    let time: f64 = run.frames.iter().flatten().map(|(_, time)| time).sum();
    let count = run.frames.len().max(1) as f64;
    let mut works: Vec<f64> = run.frames.iter().map(|frame| work(frame) * 1e3).collect();
    works.sort_by(f64::total_cmp);
    let at = |share: f64| {
        let n = (works.len() as f64 * share) as usize;
        works.get(n.min(works.len().saturating_sub(1))).copied()
    };
    let chip: f64 = run.chip.values().sum::<f64>() / count;
    format!(
        "{}: {:.0} frames a second, the game at {:.0}% of its speed, {:.2} steps a frame. The processor works \
         {:.1} ms a frame, 1 in 20 takes over {:.1}, the longest {:.1}. The chip: {chip:.1} ms",
        people(run.players),
        count / time.max(1e-9),
        100.0 * run.steps as f64 / 60.0 / time.max(1e-9),
        run.steps as f64 / count,
        works.iter().sum::<f64>() / count,
        at(0.95).unwrap_or(0.0),
        at(1.0).unwrap_or(0.0),
    )
}

/// How much there was of everything as it went on, and what that did to the frames.
fn seconds(run: &Run) -> String {
    let mut text = format!(
        "{}, second by second: bodies, awake, burning, meshes, litres of blood, ms of work a frame\n",
        people(run.players)
    );
    let mut from = 0;
    for (n, counts) in run.counts.iter().enumerate() {
        let frames = &run.frames[from..counts.frames];
        from = counts.frames;
        let time: f64 = frames.iter().map(|frame| work(frame)).sum();
        let _ = writeln!(
            text,
            "{:3}{:7}{:7}{:7}{:7}{:7.1}{:8.1}",
            n + 1,
            counts.bodies,
            counts.awake,
            counts.burning,
            counts.meshes,
            counts.litres,
            time * 1e3 / frames.len().max(1) as f64
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_tells_work_from_waiting() {
        let mut busy = Busy::default();
        busy.plan("2");
        assert_eq!(busy.left.len(), 2);
        for run in &mut busy.left {
            let share = run.players as f64;
            run.frames = vec![vec![("physics", 0.004 * share), (WAITING, 0.012)]; 40];
            run.frames[7][0].1 = 0.030;
            run.steps = 40;
            run.chip.insert("shadows".into(), 80.0);
        }
        let report = report(&busy.left.into_iter().collect::<Vec<_>>());
        assert!(report.contains("Scene 2, skyscraper"), "{report}");
        assert!(report.contains("the longest 30.0"), "{report}");
        assert!(report.contains("The chip: 2.0 ms"), "{report}");
        // The one slow frame is half of the slowest 5%.
        let line = report.lines().find(|line| line.starts_with("physics"));
        let numbers: Vec<_> = line.unwrap().split_whitespace().skip(1).collect();
        assert_eq!(numbers, ["4.65", "17.00", "8.55", "19.00"]);
    }

    #[test]
    fn scenes_can_be_chosen() {
        let mut busy = Busy::default();
        busy.plan("");
        assert_eq!(busy.left.len(), 2 * USUAL.len());
        busy.plan("1,3,999 10");
        assert_eq!(busy.lasts, 600);
        let numbers: Vec<_> = busy.left.iter().map(|run| run.scene.number).collect();
        assert_eq!(numbers, [1, 1, 3, 3]);
    }
}
