//! Firing. Somebody who walks first reaches out with both arms, like a wizard, and the shot leaves from in front
//! of them once those are stretched out. Then the arms sink again, unless the next shot comes before that.
//! Without a walker, shots leave from the camera at once.
//!
//! Every weapon but the lightsaber and the laserBeam waits for a [`Fire`] and not for a tap.

use crate::{
    aim::Aim, input::PlayerInput, lab::LabState, on_foot::OnFoot, players::Player,
    settings::Settings, weapons::Weapon,
};
use bevy::{ecs::system::SystemParam, prelude::*};
use sdfengine_bevy::simulation::Simulation;
use sdfengine_core::physics::World;
use std::collections::VecDeque;

/// How long it takes to reach out, how long the arms stay there after a shot, and how long they take to sink, in
/// seconds.
const REACH_OUT: f32 = 0.14;
const LINGER: f32 = 0.25;
const SINK: f32 = 0.5;
/// Shots that wait for the arms leave one after the other, this many seconds apart.
const GAP: f32 = 0.07;
const MOST_WAITING: usize = 6;
/// Where shots start: all of what is fired is this far ahead of the player, and its middle that far above the feet, in
/// metres. Big balls would start around the player or even the camera otherwise.
const AHEAD: f32 = 1.0;
const CHEST: f32 = 1.4;
/// If something is closer than that, they start this far in front of it.
const SPARE: f32 = 0.3;
/// Once shots are further than this from whoever fired them, in metres, they can hit them too.
const GOT_AWAY: f32 = 1.0;
/// What bores through that anyway starts inside of it, if it would touch the player otherwise. This much room is left
/// between them, in metres.
const CLEAR: f32 = 0.5;
/// Shots turn to what is aimed at, unless that is further off from where the player looks than this. It is the cosine of
/// the angle.
const TURNS: f32 = 0.8;
/// Shots go to what is under the crosshair, as far as this.
const SIGHT: f32 = 400.0;

/// A shot leaves this weapon now, from here and in this direction. The weapon that is chosen takes it.
#[derive(Message)]
pub struct Fire {
    pub weapon: Weapon,
    pub from: Vec3,
    pub dir: Dir3,
    pub launched: Launched,
}

/// Is on everything in the air. What was launched first moves first, whatever order Bevy keeps them in.
#[derive(Component, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Launched {
    pub number: u32,
    /// Who fired it, if a player did.
    pub by: Option<Entity>,
}

/// The bodies of those who fire, which their own shots start close to.
#[derive(SystemParam)]
pub struct Shooters<'w, 's>(Query<'w, 's, (Entity, &'static Player, &'static mut OnFoot)>);

impl Shooters<'_, '_> {
    /// Moves a shot with this radius on, which is here now. Nobody is hit by their own before that got away from them.
    pub fn spare<T>(
        &mut self,
        shot: &Launched,
        (at, radius): (Vec3, f32),
        world: &mut World,
        act: impl FnOnce(&mut World) -> T,
    ) -> T {
        let shooter = shot.by.and_then(|by| self.0.get_mut(by).ok());
        let close = |body: &OnFoot| body.lab.is_touched(at, radius + GOT_AWAY);
        match shooter.filter(|(.., body)| close(body)) {
            Some((.., mut body)) => body.lab.spare(world, act),
            None => act(world),
        }
    }

    /// A shot with this radius, that went this fast and has this mass, got stuck or burst here. That hurts whoever it touches,
    /// but never the one who fired it.
    pub fn land(&mut self, shot: &Launched, (at, radius): (Vec3, f32), velocity: Vec3, mass: f32) {
        for (player, _, mut body) in self.0.iter_mut().sort::<&Player>() {
            if shot.by != Some(player) {
                body.lab.get_hit(at, radius, velocity, mass);
            }
        }
    }
}

/// The shots that wait for the arms, and how far those are.
#[derive(Component, Default)]
pub struct Cast {
    /// Where each was aimed at, as seen from the camera.
    waiting: VecDeque<Vec3>,
    /// What they are to be fired with.
    weapon: Weapon,
    /// From 0, where they hang down, to 1.
    reach: f32,
    /// Seconds since the last shot.
    since: f32,
}

impl Cast {
    /// How far the arms are stretched out, from 0 to 1, slower at both ends.
    pub fn share(&self) -> f32 {
        self.reach * self.reach * (3.0 - 2.0 * self.reach)
    }

    /// Moves the arms. Returns where a shot is aimed at that leaves now.
    fn step(&mut self, dt: f32) -> Option<Vec3> {
        self.since += dt;
        if self.waiting.is_empty() {
            if self.since > LINGER {
                self.reach = (self.reach - dt / SINK).max(0.0);
            }
            return None;
        }
        self.reach = (self.reach + dt / REACH_OUT).min(1.0);
        if self.reach < 1.0 || self.since < GAP {
            return None;
        }
        self.since = 0.0;
        self.waiting.pop_front()
    }
}

pub struct CastPlugin;

impl Plugin for CastPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Fire>();
    }
}

/// Turns taps into shots.
pub fn cast(
    mut players: Query<(Entity, &Player, &PlayerInput, &mut Cast, &mut OnFoot)>,
    mut fires: MessageWriter<Fire>,
    mut lab: ResMut<LabState>,
    mut simulation: ResMut<Simulation>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    for (player, _, input, mut cast, mut body) in players.iter_mut().sort::<&Player>() {
        let (weapon, pov) = (input.weapon, &input.pov);
        let aim = |seen| Aim::new(pov, seen);
        if weapon != cast.weapon || weapon.is_blade() {
            cast.waiting.clear();
            cast.weapon = weapon;
        }
        if weapon.is_blade() {
            // The lightsaber has its own use for taps.
            cast.reach = 0.0;
            continue;
        }
        let Some(stance) = body.stance().filter(|_| body.is_walking()) else {
            *cast = Cast {
                weapon,
                ..default()
            };
            for Aim { eye, dir } in input.taps.iter().copied().filter_map(aim) {
                fires.write(Fire {
                    weapon,
                    from: eye + *dir * weapon.starts_ahead(),
                    dir,
                    launched: lab.launch(Some(player)),
                });
            }
            continue;
        };
        cast.waiting.extend(&input.taps);
        cast.waiting.truncate(MOST_WAITING);
        if !stance.upright {
            cast.waiting.clear();
        }
        let Some(mut aim) = cast.step(time.delta_secs()).and_then(aim) else {
            continue;
        };
        // The camera is where the player was a moment ago. Without this, shots would leave to the side of somebody who runs.
        aim.eye += (stance.at - pov.player()).with_y(0.0);
        let chest = stance.at + Vec3::Y * (CHEST - 1.0);
        let radius = weapon.radius(&settings);
        let bores = weapon == Weapon::SingularityLauncher;
        // They look and fire past their own body.
        let (from, dir) = (body.lab).spare(&mut simulation.0, |world| {
            from_chest(world, chest, aim, radius, bores)
        });
        fires.write(Fire {
            weapon,
            from,
            dir,
            launched: lab.launch(Some(player)),
        });
    }
}

/// A shot from in front of the chest to what is aimed at, of something with this radius. `bores` says whether it goes
/// through whatever can be carved.
fn from_chest(
    world: &World,
    chest: Vec3,
    Aim { eye, dir }: Aim,
    radius: f32,
    bores: bool,
) -> (Vec3, Dir3) {
    let target = eye + *dir * world.first_hit(eye, *dir, SIGHT).unwrap_or(SIGHT);
    // It starts in front of them also if they look up or down. Otherwise it would start in the floor or above their head,
    // and the camera is there.
    let front = dir.with_y(0.0).normalize_or(*dir);
    let wanted = AHEAD + radius;
    let clear = radius + CLEAR;
    let wall = world.first_hit(chest, front, wanted + SPARE);
    let mut ahead = wall.map_or(wanted, |far| (far - SPARE).max(0.0));
    // No further than what they aim at, such as a place on the floor.
    ahead = ahead.min((target - chest).dot(front).max(clear));
    let stops = || world.first_solid(chest, front, 0.0, clear).is_some();
    if bores && ahead < clear && !stops() {
        ahead = clear;
    }
    let mut from = chest + front * ahead;
    // Whatever is fired doesn't start in the floor. From higher up, it still goes to the same place.
    if let Some(gap) = world.first_hit(from, Vec3::NEG_Y, radius) {
        from.y += radius - gap;
    }
    let to = Dir3::new(target - from).ok();
    let dir = to.filter(|to| to.dot(*dir) > TURNS).unwrap_or(dir);
    (from, dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Somebody who looks along -z from here.
    fn ahead(eye: Vec3) -> Aim {
        let dir = Dir3::NEG_Z;
        Aim { eye, dir }
    }

    /// The number of steps until a shot leaves.
    fn wait(cast: &mut Cast) -> usize {
        (1..100)
            .find(|_| cast.step(DT).is_some())
            .expect("it leaves")
    }

    #[test]
    fn arms_reach_out_before_a_shot_and_stay_there_for_the_next() {
        let mut cast = Cast::default();
        cast.waiting.push_back(Vec3::NEG_Z);
        let first = wait(&mut cast);
        assert!((8..=10).contains(&first), "{first}");
        assert_eq!(cast.share(), 1.0);
        // Another one soon after leaves at once.
        (0..6).for_each(|_| assert!(cast.step(DT).is_none()));
        cast.waiting.push_back(Vec3::NEG_Z);
        assert_eq!(wait(&mut cast), 1);
        // While they sink, it takes a part of the time.
        (0..30).for_each(|_| assert!(cast.step(DT).is_none()));
        assert!((0.1..0.9).contains(&cast.share()));
        cast.waiting.push_back(Vec3::NEG_Z);
        assert!((2..first).contains(&wait(&mut cast)));
        (0..60).for_each(|_| assert!(cast.step(DT).is_none()));
        assert_eq!(cast.share(), 0.0);
    }

    #[test]
    fn shots_start_ahead_of_the_player_and_never_behind_a_wall() {
        let mut world = World::default();
        // Its front is at -20.
        world.add_tower(0.0, -26.0, Vec3::new(12.0, 40.0, 12.0), 0.0);
        let chest = Vec3::new(0.0, 1.4, 0.0);
        let eye = Vec3::new(0.0, 2.6, 0.0);
        let (from, dir) = from_chest(&world, chest, ahead(eye), 0.25, false);
        assert!((from.distance(chest) - AHEAD - 0.25).abs() < 1e-3);
        // It meets the wall where the crosshair is.
        let at = from + *dir * ((-20.0 - from.z) / dir.z);
        assert!(at.distance(Vec3::new(0.0, 2.6, -20.0)) < 0.1, "{at}");
        let close = Vec3::NEG_Z * 19.0;
        let (from, _) = from_chest(&world, chest + close, ahead(eye + close), 0.25, false);
        assert!(from.z > -19.8 && from.z < -19.5, "{}", from);
        // A big ball that bores through it doesn't touch the player either.
        let (from, _) = from_chest(&world, chest + close, ahead(eye + close), 3.0, true);
        assert!(from.z < -22.4, "{}", from);
    }

    #[test]
    fn nothing_starts_around_the_player_wherever_they_look() {
        let world = World::default();
        let chest = Vec3::new(0.0, 1.4, 0.0);
        let eye = Vec3::new(0.0, 2.6, 0.0);
        for n in -14..=14 {
            let pitch = n as f32 * 0.1;
            let dir = Dir3::new(Quat::from_rotation_x(pitch) * Vec3::NEG_Z).unwrap();
            for radius in [0.25, 1.0, 3.0] {
                let (from, flies) =
                    from_chest(&world, chest, Aim { eye, dir }, radius, radius > 2.0);
                let gap = -from.z - radius;
                // All the way ahead, unless they look at the floor in front of that.
                let least = if pitch < -0.3 { CLEAR } else { AHEAD };
                assert!(gap > least - 1e-3, "{pitch} {radius}: {from}");
                assert!(
                    flies.dot(*dir) > TURNS - 1e-3,
                    "{pitch} {radius}: {flies:?}"
                );
            }
        }
    }

    #[test]
    fn shots_fly_where_the_player_faces() {
        let world = World::default();
        let chest = Vec3::new(3.0, 1.4, -2.0);
        let eye = chest + Vec3::Y * 1.2;
        for n in 0..8 {
            let turn = Quat::from_rotation_y(n as f32 * std::f32::consts::FRAC_PI_4);
            let dir = Dir3::new(turn * Vec3::new(0.0, 0.2, -1.0)).unwrap();
            for radius in [0.25, 3.0] {
                let (from, dir) = from_chest(&world, chest, Aim { eye, dir }, radius, false);
                // As seen by the player, neither to the left nor to the right.
                let start = turn.inverse() * (from - chest);
                let flies = turn.inverse() * *dir;
                assert!(
                    start.x.abs() < 1e-3 && flies.x.abs() < 1e-3,
                    "{start} {flies}"
                );
                assert!((start.z + AHEAD + radius).abs() < 1e-3, "{start}");
            }
        }
    }

    #[test]
    fn big_things_start_above_the_floor_and_go_to_the_same_place() {
        let mut world = World::default();
        let chest = Vec3::new(0.0, 1.4, 0.0);
        let eye = Vec3::new(0.0, 2.6, 0.0);
        let down = Dir3::new(Vec3::new(0.0, -0.1, -1.0)).unwrap();
        for radius in [0.25, 1.0, 3.0] {
            let (from, dir) = from_chest(&world, chest, Aim { eye, dir: down }, radius, false);
            assert!(from.y >= radius - 1e-3, "{radius}: {}", from);
            let at = from + *dir * (-from.y / dir.y);
            assert!(at.distance(Vec3::NEG_Z * 26.0) < 0.1, "{radius}: {at}");
        }
        // The same on a roof.
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 40.0, 12.0), 0.0);
        let up = Vec3::Y * 40.0;
        let (from, _) = from_chest(&world, chest + up, ahead(eye + up), 3.0, true);
        assert!(from.y > 42.9, "{}", from);
    }
}
