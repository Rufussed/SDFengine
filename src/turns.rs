//! Everything in the game that decides what happens, in the order in which it does so in each step. That has to be the
//! same each time, or the same input wouldn't play the same game. Whatever is only looks isn't here.

use crate::{
    arms::{self, Arms},
    beam::{self, Beam},
    blood,
    cast::{self, Cast},
    enemies, fireball, gingerbread, input,
    lab::{self, LabState},
    lobber, made_of, on_foot, patches,
    players::Player,
    replay, respawn, rifle, ripples,
    saber::{self, Saber},
    shots, spawned, substances, trebuchet, water_strike,
};
use bevy::prelude::*;
use sdfengine_bevy::{fires, simulation, water_view::Flows};

pub struct TurnsPlugin;

impl Plugin for TurnsPlugin {
    fn build(&self, app: &mut App) {
        let player = (
            start_afresh,
            input::take,
            respawn::hide_wounds,
            lab::start_blasts,
            on_foot::swap_view,
            made_of::turn,
            on_foot::walk,
            saber::start,
            saber::move_on,
            beam::reach,
            arms::hold,
        );
        // Weapons only find the limbs of those on their feet in between these two.
        let (expose, conceal) = (respawn::expose, respawn::conceal);
        // Only the weapon in hand does something. What is fired flies from the next step on.
        let fire = (
            cast::cast,
            shots::fire,
            rifle::fire,
            lobber::fire,
            trebuchet::fire,
            patches::fire,
            fireball::fire,
            water_strike::fire,
            lab::throw,
            spawned::limit,
        );
        let fly = (
            shots::advance,
            rifle::advance,
            lobber::advance,
            trebuchet::advance,
            patches::advance,
            fireball::advance,
            water_strike::advance,
            saber::cut,
            beam::cut,
        );
        let others = (
            gingerbread::follow_player,
            made_of::follow,
            gingerbread::go_round,
            enemies::flee,
            enemies::walk_spiders,
            substances::treat_crates,
        );
        app.add_systems(
            FixedUpdate,
            (
                player.chain(),
                expose,
                fly.chain(),
                fire.chain(),
                conceal,
                respawn::end_and_begin,
                others.chain(),
            )
                .chain()
                .before(simulation::step),
        )
        .add_systems(
            FixedUpdate,
            (ripples::swallow, respawn::show_wounds, blood::flow)
                .chain()
                .after(simulation::step)
                .before(Flows),
        )
        .add_systems(
            FixedUpdate,
            replay::note.after(fires::burn).after(ripples::swallow),
        );
    }
}

/// Nothing that the players were doing goes on in the next scene, or it would matter which one came before.
fn start_afresh(
    lab: Res<LabState>,
    mut scene: Local<u32>,
    mut players: Query<(&mut Arms, &mut Beam, &mut Cast, &mut Saber), With<Player>>,
) {
    if *scene == lab.scene() {
        return;
    }
    *scene = lab.scene();
    for (mut arms, mut beam, mut cast, mut saber) in &mut players {
        *arms = Arms::default();
        *beam = Beam::default();
        *cast = Cast::default();
        *saber = Saber::default();
    }
}
