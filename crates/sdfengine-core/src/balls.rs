//! The balls that weapons lob: scoops of ice cream and trebuchet stones. How big and heavy they are and how fast
//! they start can change while the game runs, so each one in flight knows its own numbers.

use crate::{maths, piece::Piece, substance::Substance};
use std::{f32::consts::PI, sync::Mutex};

/// How far above its start a ball gets when it is aimed up at 45 degrees at the usual speed, in metres.
const PEAK: f32 = 50.0;
const GRAVITY: f32 = 9.81;
/// The distance between the nodes of a ball's grid, as a share of its radius, and at most, in metres. Fine enough
/// for it to look round. The empty space around it in the grid is just as wide, so that no part of it lies on
/// the box around it.
const CELL: f32 = 0.25;
const MOST_CELL: f32 = 0.25;
/// The grids of this many different balls are kept.
const KEPT: usize = 8;

/// The numbers of a ball. In metres, and metres per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ball {
    pub radius: f32,
    /// Where 1 is concrete. It decides how hard a ball hits, but not how it flies.
    pub density: f32,
    /// How fast it is lobbed.
    pub speed: f32,
}

impl Ball {
    /// In cubic metres.
    pub fn volume(&self) -> f32 {
        PI * 4.0 / 3.0 * maths::powi(self.radius, 3)
    }

    /// The body that it turns into. All balls of the same size share a grid until they are cut.
    pub fn piece(&self) -> Piece {
        static KNOWN: Mutex<Vec<(f32, Piece)>> = Mutex::new(Vec::new());
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let same = known.iter().find(|(radius, _)| *radius == self.radius);
        let mut piece = if let Some((_, piece)) = same {
            piece.clone()
        } else {
            let cell = (CELL * self.radius).min(MOST_CELL);
            let mut piece = Piece::ball(self.radius, cell, cell, 1.0);
            piece.substance = Substance::Concrete;
            if known.len() == KEPT {
                known.remove(0);
            }
            known.push((self.radius, piece.clone()));
            piece
        };
        piece.set_density(self.density);
        piece
    }
}

/// How fast balls are lobbed, unless something else is asked for.
pub fn lob_speed() -> f32 {
    // Upwards at 45 degrees, half of the energy goes into height.
    (4.0 * GRAVITY * PEAK).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn balls_of_any_size_weigh_what_they_should_and_share_their_grids() {
        for radius in [0.25, 1.0, 3.0] {
            let light = Ball {
                radius,
                density: 0.5,
                speed: 1.0,
            };
            let heavy = Ball {
                density: 4.0,
                ..light
            };
            for ball in [light, heavy] {
                let expected = ball.volume() * ball.density;
                let mass = ball.piece().mass;
                assert!((mass / expected - 1.0).abs() < 0.05, "{mass} {expected}");
            }
            assert!(Arc::ptr_eq(&light.piece().grid, &heavy.piece().grid));
        }
    }
}
