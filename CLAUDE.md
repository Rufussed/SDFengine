# SDFengine: read this before changing anything

Solids that can be carved, burn, break and flood, in Rust. The README says what each file does and how to
play. This file says where things belong, what must stay true, and what goes wrong easily.

## Four parts

There are two things here: an **engine**, a toolkit for carvable worlds that any game could use, and one particular
**game** made with it. Together they have four parts. Engine drawing and characters may each use the engine core, but not each
other. The game may use all three. Nothing ever uses the game, and the core uses none of the others.

| | Part | What belongs there | Blender addon |
| --- | --- | --- | --- |
| 1 | **Engine core** | Solids, carving (by shots, blasts and blades), grids, substances, strength, breaking, collapses, hinges, rigid bodies. Fire and how it spreads. Water of both kinds, its sources, and how it puts out fire. Snow. Elastic things. Reading levels from GLB files. Draws nothing and **never uses Bevy** | **SDFify** (`tools/sdfify/`) prepares any object and its substance |
| 2 | **Engine drawing** | How all of that looks, in Bevy: shaders, materials, lamps, dust. With Godot, Godot would do this instead, so nothing may be decided here that changes what happens | |
| 3 | **Characters** | How anything alive moves: walking, climbing, arms, ragdolls, blood. All procedural animation, for the player, the enemies and the spiderCreature. No Bevy | |
| 4 | **Game** | Levels, weapons and what they feel like, how enemies behave, the sky, settings, menus, controls | **DungeonBuilder** (`tools/dungeon_builder.py`) makes this game's dungeons, objects and creatures |

**Where does new code go?** Ask: "Would a completely different game want this?"

- Yes, and it is about what things are made of or what happens to them: engine core.
- Yes, but it is only about how that looks: engine drawing.
- It is about how a body with limbs moves: characters. "Spiders can walk on walls."
- No: game. "This spider stares at the player."

If something is of two kinds, split it: the general part goes into the engine or the characters, and the game calls it with its own numbers.
What a particular character looks like (`figure.rs`, `eyes.rs`, `blood.rs` in `src/`) is game too, as it needs both.
If you still can't tell, ask. Don't pick one silently.

### Where they are now

The folders don't match the four parts yet. That is being worked on, one move at a time. **Don't start a move as part of another job.**

- `crates/sdfengine-core/` is the engine core, but still has the characters in it:
  - `props.rs` (ragdolls), `boot.rs`, `rig.rs`, `blood.rs`, `blood/`
  - in `rapier/`: `strides.rs`, `enemies.rs`, `pose.rs`, `spider.rs`, `spider/`, `arms.rs`, `parts.rs`, `figure.rs`, `lab.rs`, `jelly_man.rs`
  - in `World`, in `physics.rs`: `limbs`, `rig_parts`, `bones`, `severed`, `buried`, `on_feet`
- `src/` has the engine drawing and the game side by side. Engine drawing is mainly:
  - `render.rs`, `surfaces.rs`, `facades.rs`, `ground.rs`, `lamps.rs`, `attached.rs`, `debris.rs`, `effects.rs`
  - `water_view.rs`, `fires.rs`, `soot.rs`, `snow.rs`, `jelly.rs`, and the shaders that these use
- `assets/scenes/` and `assets/settings.txt` are the game's levels and saved settings.
- `docs/blender-naming.md` is the contract between Blender and the engine core. SDFify writes those names and properties,
  and `names.rs` and `properties.rs` read them. Change all of them together, or none.

Fixing bugs in misplaced files is fine. Just don't make it worse: no new characters in the engine core, no engine code
that starts to depend on them, and no weapons or characters in the drawing files.

## Rules

- **Do what was asked, and no more.** Don't restructure, rename or move files between the parts unless that is the job.
- **Don't add fields to `World` for the game.** It holds far too much already. Keep state in a struct of your own,
  and pass `&mut World` to it, as `Blood` in `blood.rs` does.
- Small modules with one subject, each starting with a `//!` comment that says what it is for. Comments explain
  why, in plain words. Numbers somebody may want to tune are named constants at the top, with their unit.
- **Substance** means how a thing behaves, **material** only how it looks. Don't mix up the words.
- Metres, seconds, y up. A mass of 1 is a cubic metre of concrete.
- Use `crate::collections` for hash maps in the engine, never `std`'s: their fixed order makes collapses repeatable.
- WebGPU only. Don't add WebGL fallbacks.
- A new setting is one entry in `src/settings.rs`. A new key also goes into `src/shortcuts.rs`.
- When you add, move or remove a file, update the tables in the README.
- There is no licence yet, on purpose. Don't add one.

## Traps

- **Two solvers.** The game moves everything with Rapier (`world.use_rapier()`). Without that call, a `World` uses our
  older solver, which is on its way out. Many older tests still do. New tests must call `use_rapier()`.
- **`cargo test -p sdfengine-core` needs `--features rapier`.** Without it, the tests don't compile.
- **Collapses are chaotic.** One run proves nothing about how well buildings fall. Compare a sweep of about a dozen cuts.
  Never loosen a test's numbers just to make it pass.
- **A refactor must change nothing.** Compare the positions of all bodies, second by second, before and after. They should be identical.
- Ids stay, indices don't: `World::bodies` is reordered whenever something breaks. Whatever refers to a body must be handed on when it
  splits, as the `pass_on_...` functions in `World::replace` do.
- `Body::version` has to go up when a shape changes, or the old shape stays on screen and in Rapier.
- Never change a Bevy material every frame, as that makes new buffers each time. Write into a shared buffer, like
  `Mirrors` in `src/render.rs`.
- The files in `assets/scenes/` may have been edited by hand in Blender. The `tools/make_*.py` scripts only made the first
  version. Don't run them with `--replace`, and don't commit changed scenes, unless asked.
- Uncommitted changes you didn't make belong to somebody. Leave them alone.

## Checking and delivering

```
cargo fmt --all
cargo test -p sdfengine-core --features rapier    # the engine, without compiling Bevy
cargo test --locked                               # everything, as GitHub does
```

The addons have tests too: `pip install bpy`, then `python tools/test_sdfify.py` or `python tools/test_dungeon_builder.py`.

Once the checks pass, push straight to `main`, without a pull request. Pull first, as others push there too. Each push to `main`
publishes the game, so never push something that fails. Look whether the build on GitHub succeeds.
