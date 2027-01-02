//! Sines, powers and the like that come out the same on every computer, to the last bit.
//!
//! `x.sin()` of the standard library asks the system it runs on, and Linux, Windows and browsers round it in different ways.
//! One such difference is enough for a tower to fall the other way. So whatever decides what happens uses these instead, and
//! `tests/repeatable.rs` looks for those that don't. The square root, rounding and plain arithmetic are the same everywhere
//! anyway, and so is everything of glam, as the features of Rapier in `Cargo.toml` see to that.

pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

pub fn sin_cos(x: f32) -> (f32, f32) {
    libm::sincosf(x)
}

pub fn tan(x: f32) -> f32 {
    libm::tanf(x)
}

pub fn asin(x: f32) -> f32 {
    libm::asinf(x)
}

pub fn acos(x: f32) -> f32 {
    libm::acosf(x)
}

pub fn atan(x: f32) -> f32 {
    libm::atanf(x)
}

/// The angle of the point that is `y` up and `x` to the right.
pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

pub fn exp(x: f32) -> f32 {
    libm::expf(x)
}

pub fn ln(x: f32) -> f32 {
    libm::logf(x)
}

pub fn tanh(x: f32) -> f32 {
    libm::tanhf(x)
}

pub fn cbrt(x: f32) -> f32 {
    libm::cbrtf(x)
}

/// The long side of a right-angled triangle with these short sides.
pub fn hypot(x: f32, y: f32) -> f32 {
    libm::hypotf(x, y)
}

pub fn powf(x: f32, power: f32) -> f32 {
    libm::powf(x, power)
}

/// `x` times itself, in a fixed order.
pub fn powi(x: f32, power: i32) -> f32 {
    let product = (0..power.unsigned_abs()).fold(1.0, |product, _| product * x);
    if power < 0 { 1.0 / product } else { product }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// If one of these changes, recordings of before no longer play the same.
    #[test]
    fn they_are_the_same_to_the_last_bit() {
        let mut print = crate::fingerprint::Print::default();
        for n in 0..1000 {
            let x = n as f32 * 0.0137 - 6.0;
            let share = (x / 8.0).clamp(-1.0, 1.0);
            for y in [
                sin(x),
                cos(x),
                sin_cos(x).0,
                tan(x),
                asin(share),
                acos(share),
                atan(x),
                atan2(x, 0.7),
                exp(x),
                ln(x.abs() + 0.1),
                cbrt(x),
                tanh(x),
                hypot(x, 2.3),
                powf(x.abs(), 1.7),
                powi(x, 3),
                powi(x + 0.001, -2),
            ] {
                print.number(y);
            }
        }
        assert_eq!(print.short(), 2_704_912_866);
    }

    #[test]
    fn whole_powers() {
        assert_eq!(powi(3.0, 4), 81.0);
        assert_eq!(powi(2.0, -2), 0.25);
        assert_eq!(powi(5.0, 0), 1.0);
    }
}
