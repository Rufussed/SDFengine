# Files for the tests

`scene1.glb` to `scene9.glb` are copies of the game's scenes as they were on 29 December 2026. The tests use these and not the ones in `assets/scenes`, so that those can be changed in Blender without failing a test. The same goes for the examples. Don't update them along with the scenes, unless a test needs it.

That every scene of the game can be read is tested in `src/scenes.rs`.
