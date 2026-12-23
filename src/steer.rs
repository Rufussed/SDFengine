//! Which way the on-screen move buttons are being held. The buttons themselves are in `index.html`.

use bevy::math::Vec2;
use std::sync::Mutex;
use wasm_bindgen::prelude::wasm_bindgen;

static HELD: Mutex<Vec2> = Mutex::new(Vec2::ZERO);

/// Called by the page whenever a button is pressed or released. Each axis is -1, 0 or 1.
#[wasm_bindgen]
pub fn steer(right: f32, forward: f32) {
    if let Ok(mut held) = HELD.lock() {
        *held = Vec2::new(right, forward);
    }
}

pub fn direction() -> Vec2 {
    HELD.lock().map_or(Vec2::ZERO, |held| *held)
}
