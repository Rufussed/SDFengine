//! Tells the web page which scenes it comes with, since a page can't look into a folder. The Linux app
//! looks for itself, so it doesn't have to be built again when there is another one. See `src/files.rs`.

use std::{env, fs};

const SCENES: &str = "assets/scenes";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return;
    }
    println!("cargo:rerun-if-changed={SCENES}");
    let files = fs::read_dir(SCENES).expect("the folder with the scenes can be read");
    let names = files.map(|file| file.expect("a scene can be read").file_name());
    let names: Vec<_> = names.filter_map(|name| name.into_string().ok()).collect();
    // No name can have a slash in it.
    println!("cargo:rustc-env=SCENE_FILES={}", names.join("/"));
}
