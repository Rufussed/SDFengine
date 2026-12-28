//! Reading the files of scenes while the game runs, so that a changed scene needs no new build. The
//! Linux app reads them from the disk, and the web page downloads them: its side of this is in
//! `index.html`.
//!
//! Either way, a scene is asked for with [`request`] and turns up in [`take_arrived`] later on.

use std::sync::Mutex;

/// A file that was asked for.
pub struct Arrived {
    /// As it was asked for.
    pub path: String,
    /// What is in it, or why it can't be read.
    pub contents: Result<Vec<u8>, String>,
}

/// The last file that arrived and wasn't used yet.
static ARRIVED: Mutex<Option<Arrived>> = Mutex::new(None);
/// The path of a file that the player opened, until the game asks.
static OPENED: Mutex<Option<String>> = Mutex::new(None);

fn put<T>(place: &Mutex<Option<T>>, thing: T) {
    if let Ok(mut place) = place.lock() {
        *place = Some(thing);
    }
}

fn take<T>(place: &Mutex<Option<T>>) -> Option<T> {
    place.lock().ok()?.take()
}

/// The file that arrived since this was last asked.
pub fn take_arrived() -> Option<Arrived> {
    take(&ARRIVED)
}

/// The path of a scene that the player opened since this was last asked, for [`request`].
pub fn take_opened() -> Option<String> {
    take(&OPENED)
}

/// The last part of a path.
pub fn name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[cfg(not(target_arch = "wasm32"))]
pub use disk::{Watch, listed, open, request};
#[cfg(target_arch = "wasm32")]
pub use page::{listed, request};

/// The Linux app.
#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use super::{ARRIVED, Arrived, OPENED, put};
    use std::{
        fs,
        path::{Path, PathBuf},
        time::{Duration, Instant, SystemTime},
    };

    /// Where the scenes of the game are, below one of the folders that [`listed`] looks in.
    const SCENES: &str = "assets/scenes";
    /// How often a file is looked at to see whether it changed.
    const LOOK_EVERY: Duration = Duration::from_millis(250);

    /// The path of one of the game's own scenes.
    pub fn listed(file: &str) -> String {
        // The folder the game was started from, the one the program is in, and the one it was built in.
        let program = std::env::current_exe().ok();
        let beside = program.as_deref().and_then(Path::parent);
        let folders = [Path::new(""), Path::new(env!("CARGO_MANIFEST_DIR"))];
        let mut paths = (folders.into_iter().chain(beside)).map(|f| f.join(SCENES).join(file));
        let found = paths.find(|path| path.exists());
        let path = found.unwrap_or_else(|| PathBuf::from(SCENES).join(file));
        path.to_string_lossy().into_owned()
    }

    /// Opens a file that the player chose.
    pub fn open(path: &Path) {
        put(&OPENED, path.to_string_lossy().into_owned());
    }

    /// Reads a file. It is there at once.
    pub fn request(path: &str) {
        let contents = fs::read(path).map_err(|problem| format!("{path}: {problem}"));
        let path = path.to_owned();
        put(&ARRIVED, Arrived { path, contents });
    }

    /// Tells one version of a file from another.
    type Stamp = (SystemTime, u64);

    fn stamp(path: &str) -> Option<Stamp> {
        let about = fs::metadata(path).ok()?;
        Some((about.modified().ok()?, about.len()))
    }

    /// Notices when a file is saved again.
    pub struct Watch {
        path: String,
        /// The version that was read.
        read: Option<Stamp>,
        /// The version that was there at the last look.
        seen: Option<Stamp>,
        looked: Instant,
    }

    impl Watch {
        /// Starts watching a file that is about to be read.
        pub fn new(path: &str) -> Self {
            let now = stamp(path);
            Self {
                path: path.to_owned(),
                read: now,
                seen: now,
                looked: Instant::now(),
            }
        }

        /// Whether there is a new version of the file to read.
        pub fn is_changed(&mut self) -> bool {
            if self.looked.elapsed() < LOOK_EVERY {
                return false;
            }
            self.looked = Instant::now();
            self.look(stamp(&self.path))
        }

        /// The same, given the version that is there now. A new one has to look the same twice, since
        /// Blender may still be writing it at first.
        fn look(&mut self, now: Option<Stamp>) -> bool {
            let finished = now == self.seen;
            self.seen = now;
            let changed = now.is_some() && now != self.read && finished;
            if changed {
                self.read = now;
            }
            changed
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_changed_file_is_read_once_it_is_finished() {
            let version = |length| Some((SystemTime::UNIX_EPOCH, length));
            let mut watch = Watch {
                path: String::new(),
                read: version(1),
                seen: version(1),
                looked: Instant::now(),
            };
            assert!(!watch.look(version(1)));
            // Being written, or replaced.
            assert!(!watch.look(version(2)));
            assert!(!watch.look(version(3)));
            assert!(!watch.look(None));
            assert!(!watch.look(None));
            assert!(!watch.look(version(4)));
            assert!(watch.look(version(4)));
            assert!(!watch.look(version(4)));
        }

        #[test]
        fn the_scenes_are_found() {
            assert!(Path::new(&listed("scene2.glb")).exists());
        }
    }
}

/// The web page.
#[cfg(target_arch = "wasm32")]
mod page {
    use super::{ARRIVED, Arrived, OPENED, put};
    use wasm_bindgen::prelude::wasm_bindgen;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = loadScene)]
        fn load_scene(path: &str);
    }

    /// The address of one of the game's own scenes, from that of the page.
    pub fn listed(file: &str) -> String {
        format!("scenes/{file}")
    }

    /// Has the page download a file, or look up one that was dropped on it.
    pub fn request(path: &str) {
        load_scene(path);
    }

    /// Called by the page when a file has arrived.
    #[wasm_bindgen]
    pub fn scene_arrived(path: String, contents: Vec<u8>) {
        let contents = Ok(contents);
        put(&ARRIVED, Arrived { path, contents });
    }

    /// Called by the page when a file can't be had.
    #[wasm_bindgen]
    pub fn scene_missing(path: String, problem: String) {
        let contents = Err(problem);
        put(&ARRIVED, Arrived { path, contents });
    }

    /// Called by the page when a file is dropped on it.
    #[wasm_bindgen]
    pub fn open_scene(path: String) {
        put(&OPENED, path);
    }
}
