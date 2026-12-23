//! What the web page tells the game: which on-screen move buttons are held, and whether it has
//! captured the mouse. The page's side of this is in `index.html`.

use bevy::math::Vec2;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use wasm_bindgen::prelude::wasm_bindgen;

static HELD: Mutex<Vec2> = Mutex::new(Vec2::ZERO);
static MOUSE_CAPTURED: AtomicBool = AtomicBool::new(false);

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

/// Called by the page when it captures the mouse for looking around, or lets go of it.
#[wasm_bindgen]
pub fn capture_mouse(captured: bool) {
    MOUSE_CAPTURED.store(captured, Ordering::Relaxed);
}

pub fn mouse_captured() -> bool {
    MOUSE_CAPTURED.load(Ordering::Relaxed)
}
