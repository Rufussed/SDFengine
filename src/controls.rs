//! What the web page tells the game: which on-screen move buttons are held, whether it has captured
//! the mouse, and when to go to the next scene or swap weapons. Also what the game tells the page. The page's side of
//! this is in `index.html`.

use bevy::math::Vec2;
use sdfengine_core::fade::FadeRule;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use wasm_bindgen::prelude::wasm_bindgen;

static HELD: Mutex<Vec2> = Mutex::new(Vec2::ZERO);
static MOUSE_CAPTURED: AtomicBool = AtomicBool::new(false);
static NEXT_SCENE: AtomicBool = AtomicBool::new(false);
static SCENE: AtomicUsize = AtomicUsize::new(0);
static FADE_RULE: Mutex<Option<FadeRule>> = Mutex::new(None);
static SWAP_WEAPON: AtomicBool = AtomicBool::new(false);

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

/// Called by the page when the Next button is pressed.
#[wasm_bindgen]
pub fn next_scene() {
    NEXT_SCENE.store(true, Ordering::Relaxed);
}

/// Whether Next was pressed since this was last asked.
pub fn take_next_scene() -> bool {
    NEXT_SCENE.swap(false, Ordering::Relaxed)
}

/// Called by the page if its address names a scene, as in `?scene=7`. The first one is 1.
#[wasm_bindgen]
pub fn go_to_scene(number: usize) {
    SCENE.store(number, Ordering::Relaxed);
}

/// The number of the scene that was asked for since this was last asked. The first one is 1.
pub fn take_scene() -> Option<usize> {
    Some(SCENE.swap(0, Ordering::Relaxed)).filter(|&number| number > 0)
}

static CHECK: AtomicBool = AtomicBool::new(false);

/// Called by the page if its address has `?check`, and by the desktop app for `--check`. See `replay.rs`.
#[wasm_bindgen]
pub fn check() {
    CHECK.store(true, Ordering::Relaxed);
}

/// Whether that was asked for since this was last asked.
pub fn take_check() -> bool {
    CHECK.swap(false, Ordering::Relaxed)
}

static BUSY: Mutex<Option<String>> = Mutex::new(None);

/// Called by the page if its address has `?busy`, and by the desktop app for `--busy`, with the numbers of scenes as in
/// "2,8", or nothing. See `busy.rs`.
#[wasm_bindgen]
pub fn busy(scenes: String) {
    if let Ok(mut busy) = BUSY.lock() {
        *busy = Some(scenes);
    }
}

/// Whether that was asked for since this was last asked.
pub fn take_busy() -> Option<String> {
    BUSY.lock().ok()?.take()
}

/// Called by the page if its address has numbers for the fade rule, as in `?fade=1,2,6`: the thickness and
/// the length below which debris fades, in metres, and the seconds that it takes.
#[wasm_bindgen]
pub fn set_fade_rule(thickness: f32, length: f32, seconds: f32) {
    let rule = FadeRule {
        thickness,
        length,
        volume: f32::INFINITY,
        seconds,
    };
    ask_for_fade_rule(rule);
}

/// The same for two numbers, as in `?fade=8,6`: the volume below which debris fades, in cubic metres, and
/// the seconds.
#[wasm_bindgen]
pub fn set_fade_volume(volume: f32, seconds: f32) {
    ask_for_fade_rule(FadeRule::under(volume).lasting(seconds));
}

fn ask_for_fade_rule(rule: FadeRule) {
    if rule.is_sensible()
        && let Ok(mut known) = FADE_RULE.lock()
    {
        *known = Some(rule);
    }
}

/// The fade rule from the page's address, if there is one.
pub fn fade_rule() -> Option<FadeRule> {
    FADE_RULE.lock().ok().and_then(|rule| *rule)
}

static SETTINGS: Mutex<Vec<(String, f32)>> = Mutex::new(Vec::new());

/// Called by the page when somebody changes a number in its panel, by its name in `settings.rs`. The name
/// "reset" sets everything back.
#[wasm_bindgen]
pub fn change_setting(id: String, to: f32) {
    if let Ok(mut changes) = SETTINGS.lock() {
        changes.push((id, to));
    }
}

/// What was changed there since this was last asked.
pub fn take_settings() -> Vec<(String, f32)> {
    (SETTINGS.lock()).map_or(Vec::new(), |mut changes| std::mem::take(&mut changes))
}

/// Gives the page what its panel shows, as JSON. The desktop app draws its own, see `panel.rs`.
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
pub fn show_settings(json: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_name = showSettings)]
            fn show_settings(json: &str);
        }
        show_settings(json);
    }
}

/// Called by the page when the weapon button is pressed.
#[wasm_bindgen]
pub fn swap_weapon() {
    SWAP_WEAPON.store(true, Ordering::Relaxed);
}

/// Whether the weapon button was pressed since this was last asked.
pub fn take_swap_weapon() -> bool {
    SWAP_WEAPON.swap(false, Ordering::Relaxed)
}

static CHOSEN_WEAPON: Mutex<Option<String>> = Mutex::new(None);

/// Called by the page when somebody picks a weapon in the panel, by the name that is shown.
#[wasm_bindgen]
pub fn choose_weapon(name: String) {
    if let Ok(mut chosen) = CHOSEN_WEAPON.lock() {
        *chosen = Some(name);
    }
}

/// The weapon that was picked since this was last asked.
pub fn take_chosen_weapon() -> Option<String> {
    CHOSEN_WEAPON.lock().ok()?.take()
}

static LAB: Mutex<(bool, bool, bool)> = Mutex::new((false, false, false));
static SECOND_PLAYER: AtomicBool = AtomicBool::new(false);

/// Called by the page for its button that adds or removes the second player.
#[wasm_bindgen]
pub fn press_second_player() {
    SECOND_PLAYER.store(true, Ordering::Relaxed);
}

/// Whether that was pressed since this was last asked.
pub fn take_second_player_button() -> bool {
    SECOND_PLAYER.swap(false, Ordering::Relaxed)
}

/// Called by the page for the buttons of `lab.rs`: "walk", "jump" or "blast".
#[wasm_bindgen]
pub fn press_lab(button: &str) {
    if let Ok(mut lab) = LAB.lock() {
        match button {
            "walk" => lab.0 = true,
            "jump" => lab.1 = true,
            _ => lab.2 = true,
        }
    }
}

/// Whether each of these was pressed since this was last asked.
pub fn take_walk_button() -> bool {
    LAB.lock().is_ok_and(|mut lab| std::mem::take(&mut lab.0))
}

pub fn take_jump_button() -> bool {
    LAB.lock().is_ok_and(|mut lab| std::mem::take(&mut lab.1))
}

pub fn take_blast_button() -> bool {
    LAB.lock().is_ok_and(|mut lab| std::mem::take(&mut lab.2))
}

/// Shows how fast the physics runs. The desktop app has this in its title bar.
#[cfg(target_arch = "wasm32")]
pub fn show_stats(text: &str) {
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = showStats)]
        fn show_stats(text: &str);
    }
    show_stats(text);
}

/// Tells the page whether two players share its view now, for its crosshairs and its button.
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
pub fn show_split(is_split: bool) {
    #[cfg(target_arch = "wasm32")]
    {
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_name = showSplit)]
            fn show_split(is_split: bool);
        }
        show_split(is_split);
    }
}

/// Shows the page's crosshair for a game controller, or hides it. The mouse has it on the page's own account.
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
pub fn show_aim(shown: bool) {
    #[cfg(target_arch = "wasm32")]
    {
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_name = showAim)]
            fn show_aim(shown: bool);
        }
        show_aim(shown);
    }
}

/// Tells the page the name of the weapon that this player has now, counted from 0.
pub fn show_weapon(player: u32, name: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_name = showWeapon)]
            fn show_weapon(player: u32, name: &str);
        }
        show_weapon(player, name);
    }
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("Weapon of player {}: {name}", player + 1);
}

/// Lists what is wrong with a scene on the page. An empty text clears the list.
pub fn show_problems(text: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_name = showProblems)]
            fn show_problems(text: &str);
        }
        show_problems(text);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if !text.is_empty() {
        eprintln!("{text}");
    }
}

/// Tells on the page that the game can't go on, and why.
pub fn show_failure(text: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_name = showFailure)]
            fn show_failure(text: &str);
        }
        show_failure(text);
    }
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{text}");
}

/// Draws this share of the usual pixels along each side of the screen. See `sharpness.rs`.
#[cfg(target_arch = "wasm32")]
pub fn set_sharpness(share: f32) {
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = setSharpness)]
        fn set_sharpness(share: f32);
    }
    set_sharpness(share);
}

/// What the browser calls the graphics chip, or nothing outside of one. Bevy isn't told.
pub fn chip_name() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(js_name = chipName)]
            fn chip_name() -> String;
        }
        chip_name()
    }
    #[cfg(not(target_arch = "wasm32"))]
    String::new()
}
