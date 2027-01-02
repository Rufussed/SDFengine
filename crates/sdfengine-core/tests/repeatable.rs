//! Looks through the code for what would make the game go differently on another computer. `src/maths.rs` tells why.
//! `examples/same_everywhere.rs` of the characters then shows whether it really goes the same.

use std::{fs, path::Path};

/// All of the engine core and the characters, and what `src/turns.rs` of the game goes through.
const WHOLE: [&str; 19] = [
    "crates/sdfengine-core/src",
    "crates/sdfengine-characters/src",
    "src/arms.rs",
    "src/beam.rs",
    "src/camera.rs",
    "src/cast.rs",
    "src/enemies.rs",
    "src/fireball.rs",
    "src/gingerbread.rs",
    "src/input.rs",
    "src/lab.rs",
    "src/lobber.rs",
    "src/patches.rs",
    "src/replay.rs",
    "src/rifle.rs",
    "src/saber.rs",
    "src/shots.rs",
    "src/substances.rs",
    "src/water_strike.rs",
];

/// The functions that every system rounds in its own way. `maths` has them too.
const ROUNDED: [&str; 21] = [
    "sin", "cos", "sin_cos", "tan", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "exp",
    "exp2", "ln", "log", "log2", "log10", "powf", "powi", "cbrt", "hypot",
];

/// Adds all Rust files in a folder, or the file itself.
fn files(path: &Path, found: &mut Vec<std::path::PathBuf>) {
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            files(&entry.unwrap().path(), found);
        }
    } else if path.extension().is_some_and(|end| end == "rs") {
        found.push(path.into());
    }
}

#[test]
fn nothing_depends_on_the_computer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all = Vec::new();
    for path in WHOLE {
        files(&root.join(path), &mut all);
    }
    assert!(all.len() > 100, "only {} files", all.len());
    let mut wrong = Vec::new();
    for path in all {
        if path.ends_with("maths.rs") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let name = path.strip_prefix(&root).unwrap().display();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            for function in ROUNDED {
                let is_used = code.contains(&format!(".{function}("))
                    || code.contains(&format!("f32::{function}"))
                    || code.contains(&format!("f64::{function}"));
                if is_used {
                    wrong.push(format!("{name}:{}: take {function} of `maths`", n + 1));
                }
            }
        }
        // The maps of the standard library go through their contents in another order each time.
        let statements = text.split(';').map(str::trim);
        if statements
            .clone()
            .any(|s| s.contains("use std::") && s.contains("HashMap"))
            || statements
                .clone()
                .any(|s| s.contains("use std::") && s.contains("HashSet"))
            || text.contains("std::collections::Hash")
        {
            wrong.push(format!(
                "{name}: take the maps and sets of `crate::collections`"
            ));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
