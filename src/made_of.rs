//! What players are made of, if that isn't flesh and blood. Somebody soft gets a body of jelly, which hangs on bones that
//! go wherever their limbs would be, see `jelly_man.rs` of the characters. What it is to be comes from `substances.rs`.

use crate::{
    arms::{self, Arms},
    eyes::EyeLook,
    gingerbread::joints,
    input::PlayerInput,
    lab::LabState,
    on_foot::OnFoot,
    players::Player,
    substances::Substances,
};
use bevy::prelude::*;
use sdfengine_bevy::{
    pieces::{self, OwnLook, PLAIN_ALPHA, SceneLook},
    scene_look::own_look,
    simulation::{Draws, SceneObject, Simulation},
    surfaces::SurfaceUniform,
};
use sdfengine_characters::{
    jelly_man::{JellyMan, Joints, facing},
    ragdoll::{EYE_RADIUS, EYES, HEAD, LIMBS, fallen_player},
};
use sdfengine_core::physics::World as Physics;

/// Somebody soft can be stretched this many times as far as a thing of the same substance before they tear, or they would
/// lose their feet when they run.
const TOUGHER: f32 = 2.0;

pub struct MadeOfPlugin;

impl Plugin for MadeOfPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                paint.before(Draws).after(crate::substances::use_changes),
                draw_eyes.after(pieces::draw_pieces),
            ),
        );
    }
}

/// The body of a player who is soft.
struct Soft {
    man: JellyMan,
    /// Where the eyes are in its shape at rest.
    eyes: [Vec3; 2],
}

#[derive(Component, Default)]
pub struct MadeOf {
    soft: Option<Soft>,
    scene: u32,
}

impl MadeOf {
    /// Gives a player a soft body where they stand, who faces along `ahead`.
    fn soften(
        &mut self,
        physics: &mut Physics,
        player: Player,
        body: &mut OnFoot,
        ahead: Vec3,
        now: &sdfengine_core::behaviour::Behaviour,
    ) {
        let Some(stance) = body.stance().filter(|stance| stance.upright) else {
            return;
        };
        let Some(elasticity) = now.elastic() else {
            return;
        };
        let (feet, faces) = (stance.at - Vec3::Y, facing(ahead));
        let tower = fallen_player(player.0);
        let made = JellyMan::of_figure(physics, feet, faces, elasticity, now.density, tower);
        let Ok(man) = made else {
            return;
        };
        let Some(elastic) = physics.elastic_mut(man.id) else {
            return;
        };
        // Their own shots start inside of them.
        elastic.is_spared = true;
        let turn = Quat::from_rotation_y(faces);
        let eyes = EYES.map(|eye| elastic.at_rest(feet + turn * (LIMBS[HEAD].at + eye)));
        body.lab.soft_body = Some(man.id);
        self.soft = Some(Soft { man, eyes });
    }

    /// Takes the soft body away.
    fn harden(&mut self, physics: &mut Physics, player: Player, body: &mut OnFoot) {
        if self.soft.take().is_some() {
            body.lab.soft_body = None;
            // Also what was cut off it.
            let tower = fallen_player(player.0);
            physics.elastics.retain(|elastic| elastic.tower != tower);
        }
    }
}

/// Turns players into what they are to be. Comes before they walk.
pub fn turn(
    mut players: Query<(&Player, &mut MadeOf, &mut OnFoot, &PlayerInput)>,
    substances: Res<Substances>,
    lab: Res<LabState>,
    mut simulation: ResMut<Simulation>,
) {
    let physics = &mut simulation.0;
    for (player, mut made, mut body, input) in players.iter_mut().sort::<&Player>() {
        if made.scene != lab.scene() {
            // The body went with its world.
            *made = MadeOf {
                scene: lab.scene(),
                ..default()
            };
        }
        if player.0 == 0 && lab.gingerbread.is_player() {
            // The level has a body for them.
            continue;
        }
        let (_, mut now) = substances.of_player(*player);
        now.tears_at *= TOUGHER;
        let is_soft = now.elastic().is_some() && body.lab.walker.is_some();
        if is_soft && made.soft.is_none() {
            made.soften(physics, *player, &mut body, input.pov.ahead(), &now);
        } else if !is_soft {
            made.harden(physics, *player, &mut body);
        } else {
            let tower = fallen_player(player.0);
            physics.change_behaviour(|other| (other == tower).then_some(now));
        }
    }
}

/// Moves soft bodies to where the legs and arms of their players are.
pub fn follow(
    players: Query<(&Player, &MadeOf, &OnFoot, &Arms, &PlayerInput)>,
    mut simulation: ResMut<Simulation>,
) {
    for (_, made, body, arms, input) in players.iter().sort::<&Player>() {
        if let Some(soft) = &made.soft {
            pose(&soft.man, &mut simulation.0, body, arms, input);
        }
    }
}

/// Moves one of them.
pub fn pose(
    man: &JellyMan,
    physics: &mut Physics,
    body: &OnFoot,
    arms: &Arms,
    input: &PlayerInput,
) {
    let (Some(stance), Some((feet, turn)), Some(held)) =
        (body.stance(), arms::stand(body, &input.pov), arms.now)
    else {
        return;
    };
    // The arms are as the player sees them, with the left one first.
    let [left, right] = held.map(|arm| joints(arm.map(|p| feet + turn * p)));
    let front = facing(turn * Vec3::NEG_Z);
    man.follow(
        physics,
        &Joints::of_walker(&man.build, &stance, front, [right, left]),
    );
}

/// Players look like what they are made of. Something soft takes on their own colour, so that they can be told apart.
fn paint(players: Query<&Player>, substances: Res<Substances>, mut look: ResMut<SceneLook>) {
    for player in &players {
        let usual = crate::figure::look_of(*player);
        let now = match substances.of_player(*player).0 {
            None => usual,
            Some(ready) if ready.is_soft() => OwnLook {
                tint: player.color().with_alpha(PLAIN_ALPHA),
                inside: None,
                surfaces: [SurfaceUniform::NONE; 2],
                makeup: None,
            },
            Some(ready) => own_look(&ready.surface(), ready.inside().as_ref(), ready.breaks_like),
        };
        let tower = fallen_player(player.0);
        if look.own.get(&tower) != Some(&now) {
            look.own.insert(tower, now);
        }
    }
}

/// One of the two eyes of somebody soft.
#[derive(Component)]
struct SoftEye(Player, usize);

fn draw_eyes(
    players: Query<(&Player, &MadeOf)>,
    simulation: Res<Simulation>,
    look: Res<EyeLook>,
    steps: Res<Time<Fixed>>,
    mut known: Query<(Entity, &SoftEye, &mut Transform)>,
    mut commands: Commands,
) {
    let share = steps.overstep_fraction();
    let place = |player: Player, n: usize| {
        let (_, made) = players.iter().find(|(other, _)| **other == player)?;
        let soft = made.soft.as_ref()?;
        let elastic = simulation.0.elastic(soft.man.id)?;
        let (at, turn) = elastic.carried(soft.eyes[n], share)?;
        let at = Transform::from_translation(at).with_rotation(turn);
        Some(at.with_scale(Vec3::splat(EYE_RADIUS)))
    };
    let mut there = Vec::new();
    for (entity, SoftEye(player, n), mut transform) in &mut known {
        if let Some(at) = place(*player, *n) {
            *transform = at;
            there.push((*player, *n));
        } else {
            commands.entity(entity).try_despawn();
        }
    }
    for (player, _) in &players {
        for n in 0..EYES.len() {
            if !there.contains(&(*player, n))
                && let Some(at) = place(*player, n)
            {
                commands.spawn((look.soft(at), SoftEye(*player, n), SceneObject));
            }
        }
    }
}
