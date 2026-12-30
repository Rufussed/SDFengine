//! Draws with fewer pixels where the graphics chip can't keep up, and with more again once it can. A
//! laptop with a very sharp screen has many more pixels than most, and every one of them costs time.
//!
//! [`Governor`] decides, from how long frames take. The page then makes the canvas smaller and stretches
//! it to the same size on screen, see `setSharpness` in `index.html`. The shadow maps get half as many pixels along
//! each side meanwhile. Browsers only: the Linux app always draws every pixel.

#[cfg(target_arch = "wasm32")]
pub use browser::SharpnessPlugin;

/// Frames are looked at in groups of this many, or fewer if those take this many seconds.
const GROUP: u32 = 30;
const GROUP_TIME: f32 = 1.0;
/// Longer frames don't count, in seconds. Something was loading, or the page was out of sight.
const PAUSE: f32 = 1.0;
/// Longer than this per frame looks jerky, and up to this it is smooth. In seconds.
const SLOW: f32 = 1.0 / 48.0;
const SMOOTH: f32 = 1.0 / 55.0;
/// How long the graphics chip should take for a frame, in seconds.
const GOAL: f32 = 0.014;
/// Slow groups in a row before anything changes.
const SLOW_GROUPS: u32 = 2;
/// Sharpness goes up by this much at a time, and is a multiple of half of it.
const STEP: f32 = 0.1;
/// How many seconds everything has to be smooth before it tries more pixels, at first and at most. It
/// doubles whenever that was too much.
const PATIENCE: f32 = 8.0;
const MOST_PATIENCE: f32 = 240.0;
/// If fewer pixels don't make frames at least this much shorter, they aren't what costs the time.
const GAIN: f32 = 0.95;
/// How many seconds to wait after that before trying it again. Something else may have changed.
const REST: f32 = 60.0;

/// Picks the sharpness: the share of the usual pixels to draw, along each side of the screen.
struct Governor {
    sharpness: f32,
    /// The least that still looks fine.
    least: f32,
    frames: u32,
    /// Seconds that those frames took, and that the graphics chip needed for their work.
    spent: f32,
    drawing: f32,
    slow_groups: u32,
    /// Seconds for which everything was smooth.
    smooth: f32,
    patience: f32,
    /// Seconds for which it leaves the sharpness alone.
    rest: f32,
    /// The last change, until it is clear what came of it.
    tried: Option<Change>,
}

struct Change {
    from: f32,
    /// Seconds per frame before that.
    frame: f32,
}

impl Governor {
    fn new(least: f32) -> Self {
        Self {
            sharpness: 1.0,
            least,
            frames: 0,
            spent: 0.0,
            drawing: 0.0,
            slow_groups: 0,
            smooth: 0.0,
            patience: PATIENCE,
            rest: 0.0,
            tried: None,
        }
    }

    /// Call this every frame with the seconds since the last one, and the seconds it took the graphics
    /// chip lately to finish what it was given. Returns the new sharpness when that changes.
    fn frame(&mut self, seconds: f32, drawing: f32) -> Option<f32> {
        if seconds > PAUSE {
            (self.frames, self.spent, self.drawing) = (0, 0.0, 0.0);
            return None;
        }
        self.frames += 1;
        self.spent += seconds;
        self.drawing += drawing;
        if self.frames < GROUP && self.spent < GROUP_TIME {
            return None;
        }
        let count = self.frames as f32;
        let (total, frame, drawing) = (self.spent, self.spent / count, self.drawing / count);
        (self.frames, self.spent, self.drawing) = (0, 0.0, 0.0);
        let before = self.sharpness;
        self.group(total, frame, drawing);
        (self.sharpness != before).then_some(self.sharpness)
    }

    /// Takes in the average of a group of frames that took `total` seconds.
    fn group(&mut self, total: f32, frame: f32, drawing: f32) {
        self.rest = (self.rest - total).max(0.0);
        // When the processor is what holds things up, the chip is done long before the next frame.
        let chip_is_slow = frame > SLOW && drawing > 0.8 * frame;
        self.slow_groups = if chip_is_slow {
            self.slow_groups + 1
        } else {
            0
        };
        self.smooth = if frame < SMOOTH {
            self.smooth + total
        } else {
            0.0
        };

        if self.smooth >= self.patience {
            self.smooth = 0.0;
            let more = (self.sharpness + STEP).min(1.0);
            let expected = drawing * (more / self.sharpness).powi(2);
            if more > self.sharpness && expected < GOAL {
                self.tried = Some(Change {
                    from: self.sharpness,
                    frame,
                });
                self.sharpness = more;
            }
            return;
        }
        if self.slow_groups < SLOW_GROUPS {
            return;
        }
        self.slow_groups = 0;
        match self.tried.take() {
            Some(change) if change.from < self.sharpness => {
                // More pixels were too much after all.
                self.sharpness = change.from;
                self.patience = (self.patience * 2.0).min(MOST_PATIENCE);
                return;
            }
            Some(change) if frame > change.frame * GAIN => {
                // Fewer pixels were no help, so it might as well look good.
                self.sharpness = change.from;
                self.rest = REST;
                return;
            }
            _ => {}
        }
        if self.rest > 0.0 {
            return;
        }
        // The time goes with the number of pixels, which goes with the square of this.
        let wanted = self.sharpness * (GOAL / frame).sqrt().max(0.7);
        let half = STEP * 0.5;
        let less = ((wanted / half).floor() * half).clamp(self.least, 1.0);
        if less < self.sharpness {
            self.tried = Some(Change {
                from: self.sharpness,
                frame,
            });
            self.sharpness = less;
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::Governor;
    use crate::{controls, sky};
    use bevy::{
        light::DirectionalLightShadowMap,
        platform::time::Instant,
        prelude::*,
        render::{Render, RenderApp, RenderSystems, renderer::RenderQueue},
        window::PrimaryWindow,
    };
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    /// The least sharpness on a screen with two or more pixels for each point, and on an ordinary one,
    /// where every pixel shows.
    const LEAST_FINE: f32 = 0.6;
    const LEAST_COARSE: f32 = 0.75;

    /// Microseconds that the graphics chip took lately, and whether it is being timed right now.
    static DRAWING: AtomicU32 = AtomicU32::new(0);
    static TIMING: AtomicBool = AtomicBool::new(false);

    pub struct SharpnessPlugin;

    impl Plugin for SharpnessPlugin {
        fn build(&self, app: &mut App) {
            app.add_systems(Update, adapt);
            if let Some(render) = app.get_sub_app_mut(RenderApp) {
                render.add_systems(Render, time_drawing.in_set(RenderSystems::Cleanup));
            }
        }
    }

    fn adapt(
        mut governor: Local<Option<Governor>>,
        time: Res<Time<Real>>,
        window: Single<&Window, With<PrimaryWindow>>,
        mut shadows: ResMut<DirectionalLightShadowMap>,
    ) {
        let governor = governor.get_or_insert_with(|| {
            Governor::new(if window.scale_factor() >= 1.5 {
                LEAST_FINE
            } else {
                LEAST_COARSE
            })
        });
        let drawing = DRAWING.load(Ordering::Relaxed) as f32 * 1e-6;
        if let Some(sharpness) = governor.frame(time.delta_secs(), drawing) {
            controls::set_sharpness(sharpness);
            shadows.size = if sharpness < 1.0 {
                sky::SHADOW_PIXELS / 2
            } else {
                sky::SHADOW_PIXELS
            };
        }
    }

    /// Finds out how long it takes until the graphics chip is done with the frame that was just sent.
    fn time_drawing(queue: Res<RenderQueue>) {
        if TIMING.swap(true, Ordering::Relaxed) {
            return;
        }
        let start = Instant::now();
        queue.on_submitted_work_done(move || {
            DRAWING.store(start.elapsed().as_micros() as u32, Ordering::Relaxed);
            TIMING.store(false, Ordering::Relaxed);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays this many seconds on a machine whose frames take `fixed` seconds and `pixels` more at full
    /// sharpness. Returns the lowest and the last sharpness, and how often it changed.
    fn play(governor: &mut Governor, seconds: f32, fixed: f32, pixels: f32) -> (f32, f32, u32) {
        let (mut now, mut lowest, mut changes) = (0.0, governor.sharpness, 0);
        while now < seconds {
            let drawing = fixed + pixels * governor.sharpness.powi(2);
            let frame = drawing.max(1.0 / 60.0);
            now += frame;
            if governor.frame(frame, drawing).is_some() {
                lowest = lowest.min(governor.sharpness);
                changes += 1;
            }
        }
        (lowest, governor.sharpness, changes)
    }

    #[test]
    fn a_quick_chip_draws_everything() {
        let mut governor = Governor::new(0.6);
        assert_eq!(play(&mut governor, 60.0, 0.001, 0.010), (1.0, 1.0, 0));
    }

    #[test]
    fn a_slow_chip_draws_less_until_it_is_smooth() {
        let mut governor = Governor::new(0.6);
        play(&mut governor, 5.0, 0.002, 0.030);
        let frame = 0.002 + 0.030 * governor.sharpness.powi(2);
        assert!(frame < SLOW, "{frame}");
        // And it stays there, without going up and down.
        let (_, _, changes) = play(&mut governor, 300.0, 0.002, 0.030);
        assert!(changes <= 4, "{changes}");
        // Never less than what looks fine.
        let mut hopeless = Governor::new(0.6);
        assert_eq!(play(&mut hopeless, 20.0, 0.0, 0.2).1, 0.6);
    }

    #[test]
    fn even_the_slowest_get_help_soon() {
        let mut governor = Governor::new(0.6);
        assert_eq!(play(&mut governor, 12.0, 0.0, 0.5).1, 0.6);
    }

    #[test]
    fn it_gets_sharp_again() {
        let mut governor = Governor::new(0.6);
        play(&mut governor, 10.0, 0.0, 0.035);
        assert!(governor.sharpness < 1.0);
        play(&mut governor, 90.0, 0.0, 0.008);
        assert_eq!(governor.sharpness, 1.0);
    }

    #[test]
    fn fewer_pixels_only_if_they_help() {
        // The water or something else keeps the chip busy.
        let mut governor = Governor::new(0.6);
        assert_eq!(play(&mut governor, 30.0, 0.040, 0.0001).1, 1.0);
        // The processor can't keep up.
        let mut governor = Governor::new(0.6);
        for _ in 0..1000 {
            assert_eq!(governor.frame(0.040, 0.005), None);
        }
    }

    #[test]
    fn a_pause_changes_nothing() {
        let mut governor = Governor::new(0.6);
        for _ in 0..200 {
            assert_eq!(governor.frame(1.5, 1.5), None);
        }
    }
}
