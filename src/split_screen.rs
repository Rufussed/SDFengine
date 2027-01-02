//! Players who share a window each get a part of it: two halves, side by side, or one above the other if the window is higher
//! than it is wide. Whoever is alone in theirs has all of it. `index.html` puts its crosshairs in the middles of the same parts.

use crate::{camera, controls, players::Player};
use bevy::{
    camera::{RenderTarget, Viewport},
    prelude::*,
    window::{PrimaryWindow, WindowRef},
};

pub struct SplitScreenPlugin;

impl Plugin for SplitScreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, share_window.before(camera::fly));
    }
}

/// The part with number `n` of a window of this size that so many share, in pixels: where it starts, and its size.
fn part(size: UVec2, n: u32, of: u32) -> (UVec2, UVec2) {
    let along = if size.x > size.y { UVec2::X } else { UVec2::Y };
    let edge = |n: u32| size * n / of.max(1);
    let (from, to) = (edge(n) * along, edge(n + 1) * along);
    (from, to - from + size * (UVec2::ONE - along))
}

/// Gives each player who looks into the first window their part of it, whatever its size is now.
fn share_window(
    window: Single<&Window, With<PrimaryWindow>>,
    mut players: Query<(&Player, &mut Camera, &RenderTarget)>,
    mut was_split: Local<bool>,
) {
    let is_here =
        |target: &RenderTarget| matches!(target, RenderTarget::Window(WindowRef::Primary));
    let count = players
        .iter()
        .filter(|(.., target)| is_here(target))
        .count() as u32;
    let size = window.physical_size();
    let here = (players.iter_mut().sort::<&Player>()).filter(|(.., target)| is_here(target));
    for (n, (_, mut camera, _)) in here.enumerate() {
        let (from, size) = part(size, n as u32, count);
        // A hidden page can have no size at all, and nothing can be drawn into that.
        let wanted = (count > 1 && size.min_element() > 0).then_some((from, size));
        let now = (camera.viewport.as_ref()).map(|now| (now.physical_position, now.physical_size));
        if now != wanted {
            camera.viewport = wanted.map(|(from, size)| Viewport {
                physical_position: from,
                physical_size: size,
                ..default()
            });
        }
    }
    if (count > 1) != *was_split {
        *was_split = count > 1;
        controls::show_split(*was_split);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_fill_the_window_without_a_gap() {
        for size in [UVec2::new(1281, 720), UVec2::new(719, 1280)] {
            let [(a, a_size), (b, b_size)] = [0, 1].map(|n| part(size, n, 2));
            assert_eq!((a, b + b_size), (UVec2::ZERO, size));
            // They touch along the longer side.
            let along = if size.x > size.y { UVec2::X } else { UVec2::Y };
            assert_eq!(b, a_size * along);
        }
        let alone = UVec2::new(300, 200);
        assert_eq!(part(alone, 0, 1), (UVec2::ZERO, alone));
    }
}
