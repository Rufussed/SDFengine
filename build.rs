//! Tells the web page which scenes it comes with, since a page can't look into a folder. The Linux app
//! looks for itself, so it doesn't have to be built again when there is another one. See `src/files.rs`.
//!
//! Also puts what was saved for these scenes into the page, see `src/saved.rs`.

use std::{env, fmt::Write, fs, path::Path};

const SCENES: &str = "assets/scenes";
/// How the names of the files end that settings were saved in.
const OVERRIDES: &str = "-overrides.txt";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return;
    }
    println!("cargo:rerun-if-changed={SCENES}");
    let files = fs::read_dir(SCENES).expect("the folder with the scenes can be read");
    let names = files.map(|file| file.expect("a scene can be read").file_name());
    let names: Vec<_> = names.filter_map(|name| name.into_string().ok()).collect();
    write_overrides(&names);
    // No name can have a slash in it.
    println!("cargo:rustc-env=SCENE_FILES={}", names.join("/"));
}

/// Writes down the names and texts of the saved settings, as Rust that `src/saved.rs` includes.
fn write_overrides(names: &[String]) {
    let mut code = "&[".to_owned();
    for name in names.iter().filter(|name| name.ends_with(OVERRIDES)) {
        let text = fs::read_to_string(Path::new(SCENES).join(name));
        let text = text.expect("saved settings can be read");
        write!(code, "({name:?}, {text:?}),").expect("a text can be added to");
    }
    code.push(']');
    let folder = env::var("OUT_DIR").expect("Cargo says where to write");
    fs::write(Path::new(&folder).join("overrides.rs"), code).expect("there is room for that");
}
