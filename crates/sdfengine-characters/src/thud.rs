//! How hard somebody presses on what they stand on, besides their weight. Whoever lands has all of the speed of their fall
//! to get rid of, and whoever jumps has to push themselves off. What is below them gets as much of a push as they do:
//! a raft dips, jelly and webs give way further, and crates are kicked down.

/// Knees give, so a landing is passed on over about this long, in seconds.
const GIVES: f32 = 0.15;
/// Whoever comes down slower than this just puts their feet down, in metres a second.
const STEPS: f32 = 1.0;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Thud {
    /// What is left of the speed that they came down with, in metres a second.
    left: f32,
    /// What they press with now, besides their weight, in metres per second squared.
    presses: f32,
}

impl Thud {
    /// They come down on something, and this fast as seen from there.
    pub fn land(&mut self, speed: f32) {
        if speed > STEPS {
            self.left = speed;
        }
    }

    /// Goes on by one step. `off` is how much speed they get in it as they push themselves off.
    pub fn step(&mut self, is_on_feet: bool, off: f32, dt: f32) {
        let now = self.left * (dt / GIVES).min(1.0);
        self.left = if is_on_feet { self.left - now } else { 0.0 };
        self.presses = if is_on_feet { now / dt } else { 0.0 } + off / dt;
    }

    pub fn presses(&self) -> f32 {
        self.presses
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landing_passes_on_all_of_its_speed() {
        for dt in [1.0 / 30.0, 1.0 / 60.0, 1.0 / 240.0] {
            let mut thud = Thud::default();
            thud.land(6.0);
            let mut sum = 0.0;
            for _ in 0..(1.0 / dt) as usize {
                thud.step(true, 0.0, dt);
                sum += thud.presses() * dt;
            }
            assert!((sum - 6.0).abs() < 0.01, "{sum}");
        }
    }
}
