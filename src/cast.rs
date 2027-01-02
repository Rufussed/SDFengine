//! Firing. Somebody who walks first reaches out with both arms, like a wizard, and the shot leaves from in front
//! of them once those are stretched out. Then the arms sink again, unless the next shot comes before that.
//! Without a walker, shots leave from the camera at once.
//!
//! Every weapon but the lightsaber and the laserBeam waits for a [`Fire`] and not for a tap.

use crate::{
    aim::{Aim, Sights},
    camera::{self, Tap},
    on_foot::OnFoot,
    players::Player,
    settings::Settings,
    weapons::{self, Weapon},
};
use bevy::prelude::*;
use sdfengine_bevy::simulation::Simulation;
use std::collections::VecDeque;

/// How long it takes to reach out, how long the arms stay there after a shot, and how long they take to sink, in
/// seconds.
const REACH_OUT: f32 = 0.14;
const LINGER: f32 = 0.25;
const SINK: f32 = 0.5;
/// Shots that wait for the arms leave one after the other, this many seconds apart.
const GAP: f32 = 0.07;
const MOST_WAITING: usize = 6;
/// Where shots start: this far ahead of the player's chest, and that above the feet, in metres.
const AHEAD: f32 = 1.0;
const CHEST: f32 = 1.4;
/// If something is closer than that, they start this far in front of it.
const SPARE: f32 = 0.3;
/// What is closer to the chest than this, in metres, isn't worth turning a shot for.
const BESIDE: f32 = 2.0;
/// Shots go to what is under the crosshair, as far as this.
const SIGHT: f32 = 400.0;

/// A shot leaves this weapon now, from here and in this direction.
#[derive(Message)]
pub struct Fire {
    pub weapon: Weapon,
    pub from: Vec3,
    pub dir: Dir3,
}

/// The shots that wait for the arms, and how far those are.
#[derive(Component, Default)]
pub struct Cast {
    /// Where on the screen each was aimed at.
    waiting: VecDeque<Vec2>,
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
    fn step(&mut self, dt: f32) -> Option<Vec2> {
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
        app.add_message::<Fire>()
            .add_systems(Update, cast.after(camera::fly).after(weapons::swap));
    }
}

/// Turns taps into shots.
pub fn cast(
    mut taps: MessageReader<Tap>,
    mut fires: MessageWriter<Fire>,
    mut players: Query<(Entity, &Player, &mut Cast, Ref<Weapon>, &OnFoot)>,
    simulation: Res<Simulation>,
    sights: Sights,
    settings: Res<Settings>,
    (time, steps): (Res<Time>, Res<Time<Fixed>>),
) {
    let taps: Vec<(Entity, Vec2)> = taps.read().map(|tap| (tap.by, tap.at)).collect();
    for (player, _, mut cast, weapon, body) in players.iter_mut().sort::<&Player>() {
        if weapon.is_changed() || weapon.is_blade() {
            cast.waiting.clear();
        }
        if weapon.is_blade() {
            // The lightsaber has its own use for taps.
            cast.reach = 0.0;
            continue;
        }
        let tapped = (taps.iter()).filter_map(|&(by, at)| (by == player).then_some(at));
        // Where they are drawn, so that shots come straight out of them.
        let walker = body
            .seen(steps.overstep_fraction())
            .filter(|_| body.is_walking());
        let Some(stance) = walker else {
            *cast = Cast::default();
            let aims = tapped.filter_map(|at| sights.at(player, at));
            fires.write_batch(aims.map(|Aim { eye, dir }| Fire {
                weapon: *weapon,
                from: eye + *dir * weapon.starts_ahead(),
                dir,
            }));
            continue;
        };
        cast.waiting.extend(tapped);
        cast.waiting.truncate(MOST_WAITING);
        if !stance.upright {
            cast.waiting.clear();
        }
        let shot = cast.step(time.delta_secs());
        let Some(aim) = shot.and_then(|at| sights.at(player, at)) else {
            continue;
        };
        let chest = stance.at + Vec3::Y * (CHEST - 1.0);
        let radius = weapon.radius(&settings);
        let (from, dir) = from_chest(&simulation.0, chest, aim, radius);
        fires.write(Fire {
            weapon: *weapon,
            from,
            dir,
        });
    }
}

/// Where a shot from in front of the chest starts, and which way it goes to what is aimed at. What is shot has this radius.
fn from_chest(
    world: &sdfengine_core::physics::World,
    chest: Vec3,
    Aim { eye, dir }: Aim,
    radius: f32,
) -> (Vec3, Dir3) {
    let target = eye + *dir * world.first_hit(eye, *dir, SIGHT).unwrap_or(SIGHT);
    let dir = if (target - chest).dot(*dir) > BESIDE {
        Dir3::new(target - chest).unwrap_or(dir)
    } else {
        dir
    };
    let ahead = match world.first_hit(chest, *dir, AHEAD + SPARE) {
        Some(far) => (far - SPARE).max(0.0),
        None => AHEAD,
    };
    let mut from = chest + *dir * ahead;
    // Whatever is fired doesn't start in the floor. From higher up, it still goes to the same place.
    if let Some(gap) = world.first_hit(from, Vec3::NEG_Y, radius) {
        from.y += radius - gap;
    }
    let dir = Dir3::new(target - from)
        .ok()
        .filter(|to| to.dot(*dir) > 0.5)
        .unwrap_or(dir);
    (from, dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdfengine_core::physics::World;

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
        cast.waiting.push_back(Vec2::ZERO);
        let first = wait(&mut cast);
        assert!((8..=10).contains(&first), "{first}");
        assert_eq!(cast.share(), 1.0);
        // Another one soon after leaves at once.
        (0..6).for_each(|_| assert!(cast.step(DT).is_none()));
        cast.waiting.push_back(Vec2::ZERO);
        assert_eq!(wait(&mut cast), 1);
        // While they sink, it takes a part of the time.
        (0..30).for_each(|_| assert!(cast.step(DT).is_none()));
        assert!((0.1..0.9).contains(&cast.share()));
        cast.waiting.push_back(Vec2::ZERO);
        assert!((2..first).contains(&wait(&mut cast)));
        (0..60).for_each(|_| assert!(cast.step(DT).is_none()));
        assert_eq!(cast.share(), 0.0);
    }

    #[test]
    fn shots_start_one_metre_ahead_and_never_behind_a_wall() {
        let mut world = World::default();
        // Its front is at -20.
        world.add_tower(0.0, -26.0, Vec3::new(12.0, 40.0, 12.0), 0.0);
        let chest = Vec3::new(0.0, 1.4, 0.0);
        let eye = Vec3::new(0.0, 2.6, 0.0);
        let (from, dir) = from_chest(&world, chest, ahead(eye), 0.25);
        assert!((from.distance(chest) - AHEAD).abs() < 1e-3);
        // It meets the wall where the crosshair is.
        let at = from + *dir * ((-20.0 - from.z) / dir.z);
        assert!(at.distance(Vec3::new(0.0, 2.6, -20.0)) < 0.1, "{at}");
        let close = Vec3::NEG_Z * 19.0;
        let (from, _) = from_chest(&world, chest + close, ahead(eye + close), 0.25);
        assert!(from.z > -19.8 && from.z < -19.5, "{}", from);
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
                let (from, dir) = from_chest(&world, chest, Aim { eye, dir }, radius);
                // As seen by the player, neither to the left nor to the right.
                let start = turn.inverse() * (from - chest);
                let flies = turn.inverse() * *dir;
                assert!(
                    start.x.abs() < 1e-3 && flies.x.abs() < 1e-3,
                    "{start} {flies}"
                );
                assert!(start.z < -0.9 && start.z > -1.01, "{start}");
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
            let (from, dir) = from_chest(&world, chest, Aim { eye, dir: down }, radius);
            assert!(from.y >= radius - 1e-3, "{radius}: {}", from);
            let at = from + *dir * (-from.y / dir.y);
            assert!(at.distance(Vec3::NEG_Z * 26.0) < 0.1, "{radius}: {at}");
        }
        // The same on a roof.
        world.add_tower(0.0, 0.0, Vec3::new(12.0, 40.0, 12.0), 0.0);
        let up = Vec3::Y * 40.0;
        let (from, _) = from_chest(&world, chest + up, ahead(eye + up), 3.0);
        assert!(from.y > 42.9, "{}", from);
    }
}
