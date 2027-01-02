//! A bar over the head of each player that shows how much they can still take. Each camera has its own of each, which
//! faces it.

use crate::{camera, on_foot::OnFoot, players::Player};
use bevy::{camera::visibility::RenderLayers, light::NotShadowCaster, prelude::*};
use sdfengine_bevy::views::View;

/// How wide and high it is, and the rim around it, in metres.
const SIZE: Vec2 = Vec2::new(0.8, 0.09);
const RIM: f32 = 0.02;
/// How far it is above the middle of somebody who stands, and of somebody who lies there, in metres.
const ABOVE: f32 = 1.3;
const ABOVE_FALLEN: f32 = 0.8;
/// It is yellow below the first share of the hit points, and red below the second.
const WORSE: f32 = 0.6;
const BAD: f32 = 0.3;

pub struct HealthBarPlugin;

impl Plugin for HealthBarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_look)
            .add_systems(Update, draw.after(camera::fly));
    }
}

/// Is on the bar of a player that one of the cameras sees. Its only child is the part that shrinks.
#[derive(Component, Clone, Copy, PartialEq)]
struct Bar {
    of: Player,
    seen_by: usize,
}

#[derive(Component)]
struct Left;

/// What all bars share. The mesh is a square metre.
#[derive(Resource)]
struct BarLook {
    mesh: Handle<Mesh>,
    back: Handle<StandardMaterial>,
    /// For those who are well, worse and in a bad way.
    left: [Handle<StandardMaterial>; 3],
}

fn prepare_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut plain = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            unlit: true,
            fog_enabled: false,
            ..default()
        })
    };
    commands.insert_resource(BarLook {
        mesh: meshes.add(Rectangle::new(1.0, 1.0)),
        back: plain(Color::srgb(0.03, 0.03, 0.04)),
        left: [
            plain(Color::srgb(0.2, 0.85, 0.25)),
            plain(Color::srgb(0.95, 0.75, 0.1)),
            plain(Color::srgb(0.95, 0.12, 0.08)),
        ],
    });
}

/// Which of the colours goes with a share of the hit points.
fn color_of(share: f32) -> usize {
    usize::from(share < WORSE) + usize::from(share < BAD)
}

/// Where the part is that is left of the bar, as the bar sees it: it shrinks towards the left.
fn left_of(share: f32) -> Transform {
    let width = SIZE.x * share;
    Transform::from_xyz((width - SIZE.x) * 0.5, 0.0, 0.005)
        .with_scale(Vec3::new(width, SIZE.y, 1.0))
}

#[allow(clippy::type_complexity)]
fn draw(
    players: Query<(&Player, &OnFoot)>,
    cameras: Query<(&View, &Transform), Without<Bar>>,
    mut bars: Query<(Entity, &Bar, &mut Transform, &mut Visibility, &Children), Without<View>>,
    mut left: Query<
        (&mut Transform, &mut MeshMaterial3d<StandardMaterial>),
        (With<Left>, Without<Bar>, Without<View>),
    >,
    look: Res<BarLook>,
    steps: Res<Time<Fixed>>,
    mut commands: Commands,
) {
    let all = || {
        let views = || cameras.iter().map(|(view, _)| view.0);
        (players.iter()).flat_map(move |(of, _)| views().map(|view| (*of, view)))
    };
    for (bar, known, ..) in &bars {
        if !all().any(|pair| pair == (known.of, known.seen_by)) {
            commands.entity(bar).despawn();
        }
    }
    for (of, seen_by) in all() {
        if !bars.iter().any(|(_, bar, ..)| *bar == Bar { of, seen_by }) {
            spawn(&mut commands, &look, Bar { of, seen_by });
        }
    }
    for (_, bar, mut at, mut visibility, parts) in &mut bars {
        let body = players.iter().find(|(player, _)| **player == bar.of);
        let camera = cameras.iter().find(|(view, _)| view.0 == bar.seen_by);
        let (Some((_, body)), Some((_, camera))) = (body, camera) else {
            continue;
        };
        let stance = body.seen(steps.overstep_fraction());
        let share = body.lab.health().filter(|share| *share > 0.0);
        let Some((stance, share)) = stance.zip(share) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        let above = if stance.upright { ABOVE } else { ABOVE_FALLEN };
        *at =
            Transform::from_translation(stance.at + Vec3::Y * above).with_rotation(camera.rotation);
        for part in parts {
            if let Ok((mut place, mut material)) = left.get_mut(*part) {
                place.set_if_neq(left_of(share));
                let color = MeshMaterial3d(look.left[color_of(share)].clone());
                material.set_if_neq(color);
            }
        }
    }
}

fn spawn(commands: &mut Commands, look: &BarLook, bar: Bar) {
    let layer: RenderLayers = View(bar.seen_by).alone();
    let size = (SIZE + 2.0 * RIM).extend(1.0);
    let quad = |material: &Handle<StandardMaterial>, at: Transform| {
        (
            Mesh3d(look.mesh.clone()),
            MeshMaterial3d(material.clone()),
            at,
            NotShadowCaster,
            layer.clone(),
        )
    };
    commands.spawn((
        bar,
        Transform::default(),
        Visibility::Hidden,
        layer.clone(),
        children![
            quad(&look.back, Transform::from_scale(size)),
            (Left, quad(&look.left[0], left_of(1.0))),
        ],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shrinks_towards_the_left_and_turns_red() {
        for share in [1.0, 0.5, 0.1] {
            let at = left_of(share);
            let ends = [-0.5, 0.5].map(|x| at.transform_point(Vec3::X * x).x);
            assert!((ends[0] + SIZE.x * 0.5).abs() < 1e-5);
            assert!((ends[1] - ends[0] - SIZE.x * share).abs() < 1e-5);
        }
        assert_eq!([1.0, 0.5, 0.1].map(color_of), [0, 1, 2]);
    }
}
