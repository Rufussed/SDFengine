//! How players get hurt, die and come back. What hurts them and how they fall is in `lab/life.rs` of the characters. This
//! says when weapons can find them, hands the dying over to the enemies, who do the rest of that in the same way, and
//! gives the dead a new body: after some seconds, or sooner if they jump.

use crate::{
    camera::Pov,
    cast::Launched,
    chase::Chase,
    input::PlayerInput,
    lab::LabState,
    on_foot::OnFoot,
    players::Player,
    ripples::{Ripples, SEA},
    settings::Settings,
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;
use sdfengine_core::timing;

/// Nobody comes back sooner than this, in seconds, or the jump that they died in would already count.
const SOONEST: f32 = 0.5;
/// Whoever fell into the sea is back after this, in seconds. The ripples have spread a little by then.
const AFTER_SPLASH: f32 = 2.0;
/// Whoever is dead and no higher than this above the sea fell into it, in metres.
const IN_SEA: f32 = 3.0;

/// How long somebody has been dead, in seconds.
#[derive(Component, Default)]
pub struct Dead(f32);

/// Limbs that were cut are only in the world to be seen, and to bleed.
pub fn hide_wounds(mut players: Query<(&Player, &mut OnFoot)>, mut simulation: ResMut<Simulation>) {
    let _time = timing::span("players: getting hurt");
    for (_, mut body) in players.iter_mut().sort::<&Player>() {
        body.lab.hide_wounds(&mut simulation.0);
    }
}

pub fn show_wounds(mut players: Query<(&Player, &mut OnFoot)>, mut simulation: ResMut<Simulation>) {
    let _time = timing::span("players: getting hurt");
    for (_, mut body) in players.iter_mut().sort::<&Player>() {
        body.lab.show_wounds(&mut simulation.0);
    }
}

/// Lets weapons find the players, if there is anything that could hit them: shots, or somebody else with a blade. Those who
/// have limbs already need that in any case.
pub fn expose(
    mut players: Query<(&Player, &mut OnFoot)>,
    shots: Query<(), With<Launched>>,
    mut simulation: ResMut<Simulation>,
) {
    let _time = timing::span("players: getting hurt");
    let any = !shots.is_empty() || players.iter().len() > 1;
    for (_, mut body) in players.iter_mut().sort::<&Player>() {
        if any || body.lab.has_limbs() {
            body.lab.expose(&mut simulation.0);
        }
    }
}

/// Finds out what those did to them.
pub fn conceal(
    mut players: Query<(&Player, &mut OnFoot)>,
    mut simulation: ResMut<Simulation>,
    time: Res<Time>,
) {
    let _time = timing::span("players: getting hurt");
    for (_, mut body) in players.iter_mut().sort::<&Player>() {
        body.lab.conceal(&mut simulation.0, time.delta_secs());
    }
}

/// Lets those die who have to, and the dead come back.
#[allow(clippy::type_complexity)]
pub fn end_and_begin(
    mut players: Query<(
        &Player,
        &PlayerInput,
        &mut OnFoot,
        &mut Dead,
        &mut Pov,
        &mut Chase,
    )>,
    mut state: ResMut<LabState>,
    mut ripples: ResMut<Ripples>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    let _time = timing::span("players: getting hurt");
    let enemies = state.enemies();
    for (_, input, mut body, mut dead, mut pov, mut chase) in players.iter_mut().sort::<&Player>() {
        if let Some(dying) = body.lab.take_dying() {
            enemies.take_in(&simulation.0, dying);
        }
        if let Some(at) = body.lab.take_splash() {
            ripples.start(at.xz(), 1.0);
        }
        if !body.lab.is_dead(enemies) {
            dead.0 = 0.0;
            continue;
        }
        dead.0 += time.delta_secs();
        let is_in_sea = (body.stance()).is_some_and(|stance| stance.at.y < SEA + IN_SEA);
        let waits = if is_in_sea {
            AFTER_SPLASH.min(settings.respawns_after)
        } else {
            settings.respawns_after
        };
        if dead.0 >= waits || (input.jumps && dead.0 >= SOONEST) {
            body.respawn(&mut simulation.0, &mut pov, &mut chase);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{on_foot, settings::Settings};
    use sdfengine_characters::lab::life::Harm;
    use std::time::Duration;

    const DT: f32 = 1.0 / 60.0;

    /// Two players on solid ground, or above the sea, and the systems that this is about.
    fn game(has_ground: bool) -> (App, [Entity; 2]) {
        let mut app = App::new();
        let mut simulation = Simulation::default();
        simulation.0.ground = has_ground;
        let bodies = [0, 1].map(|n| {
            let mut body = OnFoot::default();
            body.lab.seat = n;
            body.stand_at(&mut simulation.0, Vec3::X * 3.0 * n as f32);
            body
        });
        app.insert_resource(simulation)
            .init_resource::<LabState>()
            .init_resource::<Ripples>()
            .init_resource::<Settings>()
            .init_resource::<Time>();
        let step = |mut simulation: ResMut<Simulation>| simulation.0.step(DT);
        app.add_systems(
            Update,
            (
                hide_wounds,
                on_foot::walk,
                expose,
                conceal,
                end_and_begin,
                crate::enemies::flee,
                step,
                show_wounds,
            )
                .chain(),
        );
        let mut n = 0;
        let players = bodies.map(|body| {
            n += 1;
            let player = (Player(n - 1), body, Pov::default());
            app.world_mut().spawn(player).id()
        });
        (app, players)
    }

    fn run(app: &mut App, seconds: f32) {
        for _ in 0..(seconds / DT).round() as u32 {
            let step = Duration::from_secs_f32(DT);
            app.world_mut().resource_mut::<Time>().advance_by(step);
            app.update();
        }
    }

    fn body(app: &App, player: Entity) -> &OnFoot {
        app.world().get::<OnFoot>(player).unwrap()
    }

    #[test]
    fn the_dead_come_back_after_a_while_or_with_a_jump() {
        for jumps in [false, true] {
            let (mut app, [first, second]) = game(true);
            app.world_mut().resource_mut::<Settings>().life.impact = 10.0;
            run(&mut app, 0.5);
            let mut body_of = app.world_mut().get_mut::<OnFoot>(second).unwrap();
            body_of.lab.harm(Harm::Impact);
            run(&mut app, 2.0);
            // On their knees, and nothing brings them back from there.
            assert!(body(&app, second).lab.is_gone());
            // They sway for 5 seconds, and lie there for another 5.
            run(&mut app, 4.5);
            assert!(body(&app, second).lab.is_gone());
            if jumps {
                let mut input = app.world_mut().get_mut::<PlayerInput>(second).unwrap();
                input.jumps = true;
            }
            run(&mut app, 0.1);
            assert_eq!(body(&app, second).lab.is_gone(), !jumps);
            run(&mut app, 5.0);
            for player in [first, second] {
                assert_eq!(body(&app, player).lab.health(), Some(1.0));
                assert!(body(&app, player).stance().unwrap().upright);
            }
        }
    }

    #[test]
    fn whoever_falls_into_the_sea_leaves_ripples_and_comes_back() {
        let (mut app, [first, _]) = game(false);
        let mut lowest = 0.0_f32;
        let (mut ripples, mut back) = (None, None);
        for step in 0..1200 {
            run(&mut app, DT);
            let at = body(&app, first).stance().unwrap().at.y;
            if ripples.is_none()
                && app
                    .world()
                    .resource::<Ripples>()
                    .0
                    .iter()
                    .any(|r| r.w > 0.0)
            {
                ripples = Some(step);
            }
            if at > lowest + 100.0 {
                back = Some(step);
                break;
            }
            lowest = lowest.min(at);
        }
        assert!((SEA - 5.0..SEA + 1.0).contains(&lowest), "{lowest}");
        let waited = back
            .zip(ripples)
            .map(|(back, fell)| (back - fell) as f32 * DT);
        assert!(
            waited.is_some_and(|waited| (1.9..2.1).contains(&waited)),
            "{waited:?}"
        );
        assert_eq!(body(&app, first).lab.health(), Some(1.0));
    }
}
