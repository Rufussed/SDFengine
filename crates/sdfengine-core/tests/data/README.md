# Files for the tests

`castle-wall.glb`, `castle.glb`, `glass-towers.glb`, `naming-sample.glb`, `odd-shapes.glb`, `skyscraper.glb`, `small-tanks.glb` and `water-chambers.glb` are copies of the game's scenes as they were on 29 December 2026, and `roof-tanks.glb` is one that the game no longer has. The tests use these and not the ones in `assets/scenes`, so that those can be changed in Blender without failing a test. The same goes for the examples. Don't update them along with the scenes, unless a test needs it.

`attached.glb` has a post, a crate and a door, each with ordinary and `-colvis` objects parented to it. `lamps.glb` has a wall of loose blocks with lamps. `tree.glb` has the trunk and two of the ten limbs of Rufus's quiver tree, `assets/scenes/scene08-quiver-tree.glb`, without images. `web.glb` is scene 18 as it was when it was new.

That every scene of the game can be read is tested in `src/scenes.rs`.
