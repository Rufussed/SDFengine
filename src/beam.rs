//! The laserBeam: like the lightsaber, only longer and green. It is there while the mouse button or a finger
//! is held down, and points at the crosshair. Somebody who walks holds it in the right hand, stretched out ahead.
//! Without a walker it comes from beside the camera. What it cuts is up to the engine's `saber.rs`.

use crate::{
    arms::{self, Arms},
    camera::{self, Held, Pov},
    glow::{self, Layer},
    on_foot::{self, OnFoot},
    players::Player,
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::{self, Simulation};
use sdfengine_core::saber::{Blade, Slash};

/// How long the arm takes to reach out, and to sink again, in seconds. The beam is there once it is stretched out.
const REACH_OUT: f32 = 0.14;
const SINK: f32 = 0.4;
/// It cuts once its end moved this far, in metres. One that is held still cuts what moves into it, every so many
/// steps.
const CUTS_EVERY: f32 = 0.1;
const STILL: u32 = 10;
/// If the hand is this far from where it was, somebody was moved there, and nothing is cut on the way.
const JUMPED: f32 = 3.0;
/// It gives off sparks once in so many steps.
const SPARKS_EVERY: u32 = 2;
/// Where it starts without a walker, as seen from the camera.
const BESIDE_CAMERA: Vec3 = Vec3::new(0.5, -0.5, -1.5);

pub struct BeamPlugin;

impl Plugin for BeamPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BeamSize>()
            .add_systems(
                FixedUpdate,
                (
                    reach.after(on_foot::walk).before(arms::hold),
                    cut.after(arms::hold).before(simulation::step),
                ),
            )
            .add_systems(
                Update,
                (spawn, draw)
                    .chain()
                    .after(camera::fly)
                    .after(weapons::swap),
            );
    }
}

/// How long and how thick it is, in metres. Can be changed at any time.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct BeamSize {
    pub length: f32,
    pub thickness: f32,
}

impl Default for BeamSize {
    fn default() -> Self {
        Self {
            length: 20.0,
            thickness: 0.1,
        }
    }
}

#[derive(Component, Default)]
pub struct Beam {
    /// How far the arm is stretched out, from 0 to 1.
    reach: f32,
    is_on: bool,
    /// Where it cut last, and how many steps ago.
    last: Option<Blade>,
    steps: u32,
    /// Steps since it gave off sparks.
    dark: u32,
}

impl Beam {
    /// How far the arm is stretched out, from 0 to 1, slower at both ends.
    pub fn share(&self) -> f32 {
        self.reach * self.reach * (3.0 - 2.0 * self.reach)
    }

    /// Moves the arm. The beam comes on once that is stretched out, and goes off at once.
    fn step(&mut self, is_held: bool, dt: f32) {
        let by = if is_held { dt / REACH_OUT } else { -dt / SINK };
        self.reach = (self.reach + by).clamp(0.0, 1.0);
        self.is_on = is_held && self.reach >= 1.0;
    }

    /// Whether it is to cut now that it is here, and if so, on its way from where.
    fn cuts_from(&mut self, now: Blade) -> Option<Blade> {
        let near = |last: &Blade| last.hilt.distance(now.hilt) < JUMPED;
        let last = self.last.filter(near);
        self.steps += 1;
        if last.is_some_and(|last| now.moved(&last) < CUTS_EVERY && self.steps < STILL) {
            return None;
        }
        (self.last, self.steps) = (Some(now), 0);
        Some(last.unwrap_or(now))
    }
}

/// A beam from here, that ends where the crosshair is. It always aims that far, so that it doesn't jerk about when
/// it has cut through something and there is nothing else behind.
fn aimed(hilt: Vec3, pov: &Pov, size: &BeamSize) -> Blade {
    let pov = pov.on_player();
    let camera = pov.transform();
    let ahead = camera.rotation * Vec3::NEG_Z;
    let end = camera.translation + ahead * (pov.distance() + size.length);
    Blade {
        hilt,
        dir: (end - hilt).normalize_or(ahead),
        length: size.length,
        thickness: size.thickness,
        in_limbs: size.thickness,
    }
}

/// Where it starts without a walker.
fn beside_camera(pov: &Pov) -> Vec3 {
    pov.transform().transform_point(BESIDE_CAMERA)
}

/// Stretches the arm out while the button is held, before the arms move.
fn reach(mut players: Query<(&mut Beam, &Held, &Weapon, &OnFoot)>, time: Res<Time>) {
    for (mut beam, held, weapon, body) in &mut players {
        let on_feet = body.stance().is_some_and(|stance| stance.upright);
        let can = *weapon == Weapon::LaserBeam && (on_feet || !body.is_walking());
        beam.step(can && held.is_down(), time.delta_secs());
    }
}

/// Cuts what it went through since the last time.
fn cut(
    mut players: Query<(&Player, &mut Beam, &OnFoot, &Arms, &Pov)>,
    mut simulation: ResMut<Simulation>,
    size: Res<BeamSize>,
) {
    for (_, mut beam, body, arms, pov) in players.iter_mut().sort::<&Player>() {
        let hilt = if body.is_walking() {
            let stand = arms::stand(body, pov);
            (stand.zip(arms.now)).map(|((feet, turn), [_, arm])| feet + turn * arm.palm)
        } else {
            Some(beside_camera(pov))
        };
        let Some(hilt) = hilt.filter(|_| beam.is_on) else {
            beam.last = None;
            continue;
        };
        let to = aimed(hilt, pov, &size);
        beam.dark += 1;
        if beam.dark >= SPARKS_EVERY {
            beam.dark = 0;
            simulation.0.spark(&to);
        }
        if let Some(from) = beam.cuts_from(to) {
            simulation.0.slash(&Slash { from, to });
        }
    }
}

/// Is on the entities that show the beam of this player.
#[derive(Component)]
struct OfBeam(Entity);

/// Makes what shows the beams of new players, and takes away that of those who left.
fn spawn(
    new: Query<Entity, Added<Beam>>,
    players: Query<&Beam>,
    shown: Query<(Entity, &OfBeam)>,
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (layer, OfBeam(player)) in &shown {
        if !players.contains(*player) {
            commands.entity(layer).despawn();
        }
    }
    let (middle, glow) = (Color::srgb(0.75, 1.0, 0.7), Color::srgb(0.05, 1.0, 0.1));
    for player in &new {
        for (layer, _) in glow::spawn(&mut commands, &mut materials, middle, glow) {
            commands.entity(layer).insert(OfBeam(player));
        }
    }
}

fn draw(
    players: Query<(&Beam, &OnFoot, &Arms, &Pov)>,
    size: Res<BeamSize>,
    steps: Res<Time<Fixed>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    layers: Query<(Entity, Ref<Layer>, &OfBeam)>,
) {
    // Between the last two steps, like the one who holds it.
    let share = steps.overstep_fraction();
    for (entity, layer, OfBeam(player)) in &layers {
        if size.is_changed() || layer.is_added() {
            let mesh = meshes.add(layer.mesh(size.length, size.thickness));
            commands.entity(entity).insert(Mesh3d(mesh));
        }
        let Ok((beam, body, arms, pov)) = players.get(*player) else {
            continue;
        };
        let hilt = if body.is_walking() {
            let feet = body.seen(share).map(|stance| stance.at - Vec3::Y);
            let turn = arms::stand(body, pov).map(|(_, turn)| turn);
            let hand = arms.seen(share).map(|(arms, _)| arms[1].palm);
            (feet.zip(turn).zip(hand)).map(|((feet, turn), hand)| feet + turn * hand)
        } else {
            Some(beside_camera(pov))
        };
        let blade = hilt
            .filter(|_| beam.is_on)
            .map(|hilt| aimed(hilt, pov, &size));
        match blade {
            Some(blade) => {
                let at = glow::place(blade.hilt, blade.dir, blade.length);
                commands.entity(entity).insert((at, Visibility::Visible));
            }
            None => {
                commands.entity(entity).insert(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn it_comes_on_once_the_arm_is_stretched_out_and_goes_off_at_once() {
        let mut beam = Beam::default();
        let steps = (1..60).find(|_| {
            beam.step(true, DT);
            beam.is_on
        });
        assert!(steps.is_some_and(|n| (8..=10).contains(&n)), "{steps:?}");
        beam.step(false, DT);
        assert!(!beam.is_on && beam.share() > 0.5);
    }

    #[test]
    fn it_ends_at_the_crosshair() {
        let ahead = Vec3::new(0.3, -0.2, -1.0).normalize();
        let pov = Pov::looking(Vec3::Y * 30.0, ahead);
        let blade = aimed(beside_camera(&pov), &pov, &BeamSize::default());
        let end = Vec3::Y * 30.0 + ahead * BeamSize::default().length;
        assert!(blade.tip().distance(end) < 2.0, "{}", blade.tip());
        let to_end = (blade.tip() - Vec3::Y * 30.0).normalize();
        assert!(to_end.dot(ahead) > 0.99999);
    }

    #[test]
    fn it_cuts_as_it_moves_and_now_and_then_when_still() {
        let pov = Pov::looking(Vec3::ZERO, Vec3::NEG_Z);
        let at = |x: f32| aimed(Vec3::X * x, &pov, &BeamSize::default());
        let mut beam = Beam::default();
        assert_eq!(beam.cuts_from(at(0.0)), Some(at(0.0)), "at once");
        assert_eq!(beam.cuts_from(at(0.0)), None);
        assert_eq!(beam.cuts_from(at(0.5)), Some(at(0.0)), "it moved");
        let still = (1..30).find(|_| beam.cuts_from(at(0.5)).is_some());
        assert_eq!(still, Some(STILL as usize));
        // Nothing between two places that are far apart.
        assert_eq!(beam.cuts_from(at(9.0)), Some(at(9.0)));
    }
}
