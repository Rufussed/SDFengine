//! Loads levels and says how much of them is shared between copies: `sharing level.glb ...`.

use sdfengine_core::{level::Level, physics::World};
use std::{collections::HashMap, sync::Arc, time::Instant};

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).unwrap();
        let start = Instant::now();
        let mut level = Level::from_glb(&bytes).unwrap();
        let read = start.elapsed().as_secs_f32();
        let world = World::from_level(&mut level);
        let built = start.elapsed().as_secs_f32() - read;
        let mut grids: HashMap<usize, (usize, usize)> = HashMap::new();
        for body in &world.bodies {
            let grid = &body.piece.grid;
            let entry = grids
                .entry(Arc::as_ptr(grid) as usize)
                .or_insert((grid.len(), 0));
            entry.1 += 1;
        }
        let megabytes = |nodes: usize| nodes as f32 * 4.0 / 1e6;
        let own: usize = grids.values().map(|(nodes, _)| nodes).sum();
        let all: usize = grids.values().map(|(nodes, copies)| nodes * copies).sum();
        println!(
            "{path}: {} bodies, {} grids; {:.1} MB, would be {:.1} MB unshared; read {read:.2} s, built {built:.2} s",
            world.bodies.len(),
            grids.len(),
            megabytes(own),
            megabytes(all),
        );
    }
}
