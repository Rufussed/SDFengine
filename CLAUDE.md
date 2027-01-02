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
The game is also a demo, and a resource for building other games. So keep things such as how the player is animated, how they are
controlled and how the camera moves in files of their own, which other games could take over, and only call them from the rest.
What a particular character looks like (`figure.rs`, `eyes.rs`, `blood.rs` in `src/`) is game too, as it needs both.
If you still can't tell, ask. Don't pick one silently.

### Where they are

- `crates/sdfengine-core/` is the engine core.
- `crates/sdfengine-characters/` is the characters. The core knows no ragdoll, no enemy and no spider. It only offers general hooks:
  - `links.rs`: links between bodies, and `World::members`, which says of a body what kind of thing it is a part of, and which part
  - `Body::prop` for small things: how big holes in them are, and what becomes of their scraps
  - `snow.rs`: any shape of sole can leave prints
  - `Level::from_glb_with`: a level hands out the parts of those kinds of creatures that it is asked for, as `CREATURES` lists them
- `crates/sdfengine-bevy/` is the engine drawing. It knows no weapon, no character and no menu. What a game gives it:
  - `SceneLook::own`: what things look like that are in no level, such as ragdolls. `add_looks` in `src/figure.rs` fills it
  - `SkyImage`: an image of the sky, for mirrors and soft light. `src/sky_map.rs` draws it
  - `Draws`: whatever opens scenes or moves the camera comes before that
  - `WaterReport`: what the water has to say comes back as a message. Nothing in there writes on the page by itself
- `src/` is the game.
- `assets/scenes/` has the game's levels, and beside them what was saved from the panel: `<level>-overrides.txt` for one
  level, `global-overrides.txt` for all. `assets/settings.txt` is where that was before; `src/saved/old.rs` empties it.
- `docs/blender-naming.md` is the contract between Blender and the engine core. SDFify writes those names and properties,
  and `names.rs` and `properties.rs` read them. Change all of them together, or none.

If a file seems to be in the wrong part, say so. **Don't move it as part of another job.**

## Rules

- **Do what was asked, and no more.** Don't restructure, rename or move files between the parts unless that is the job.
- **Don't add fields to `World` for the game.** It holds far too much already. Keep state in a struct of your own,
  and pass `&mut World` to it, as `Blood` of the characters does.
- Small modules with one subject, each starting with a `//!` comment that says what it is for. Comments explain
  why, in plain words. Numbers somebody may want to tune are named constants at the top, with their unit.
- **Substance** means how a thing behaves, **material** only how it looks. Don't mix up the words.
- Metres, seconds, y up. A mass of 1 is a cubic metre of concrete.
- **The same input gives the same result**, to the last bit, on every computer and in the browser. The core, the characters and
  whatever in `src/` decides what happens have to keep to this, so that only the players' input needs to be sent some day:
  - `maths::sin(x)` and not `x.sin()`, and the same for `powf`, `exp`, `atan2` and the like. Systems round those in their own way.
    Square roots are fine. `tests/repeatable.rs` of the core looks for this.
  - `crate::collections` for hash maps in the engine, never `std`'s or Bevy's. Theirs have another order on other computers.
  - Time is the number of steps. No clocks, no frame times, and nothing that depends on how long something took.
  - Random numbers come from a `Random` that starts afresh with the scene, and not from one that is also used for looks.
  - In the game, a system that decides what happens gets its turn in `src/turns.rs`, and reads what a player does from their `PlayerInput`
    (`src/input.rs`), never from keys, the mouse or the camera. Key O and `?check` show whether it can be played again.
  - `vendor/glamx` is a copy with one mistake put right, as the README says. Check when updating Rapier whether it is still needed.
- There can be two players. Each is one entity, which is also their camera (`src/players.rs`), and everything that is theirs is a
  component on it, never a resource. Systems go through all of them, sorted by `Player` if the order matters. Only the one with
  `HasKeys` has the keyboard, the mouse, the touches and the panel.
- WebGPU only. Don't add WebGL fallbacks.
- A new setting is one entry in `src/settings.rs`. A new key also goes into `src/shortcuts.rs`.
- When you add, move or remove a file, update the tables in the README.
- There is no licence yet, on purpose. Don't add one.

## Traps

- **Collapses are chaotic.** One run proves nothing about how well buildings fall. Compare a sweep of about a dozen cuts.
  Never loosen a test's numbers just to make it pass.
- **A refactor must change nothing.** Compare the positions of all bodies, second by second, before and after. They should be identical.
- Ids stay, indices don't: `World::bodies` is reordered whenever something breaks. Whatever refers to a body must be handed on when it
  splits, as the `pass_on_...` functions in `World::replace` do.
- `Body::version` has to go up when a shape changes, or the old shape stays on screen and in Rapier.
- Never change a Bevy material every frame, as that makes new buffers each time. Write into a shared buffer, like
  `Mirrors` in `crates/sdfengine-bevy/src/render.rs`.
- The files in `assets/scenes/` may have been edited by hand in Blender. The `tools/make_*.py` scripts only made the first
  version. Don't run them with `--replace`, and don't commit changed scenes, unless asked.
- Uncommitted changes you didn't make belong to somebody. Leave them alone.

## Checking and delivering

```
cargo fmt --all
cargo test -p sdfengine-core -p sdfengine-characters    # without compiling Bevy
cargo test --locked                               # everything, as GitHub does. Needs `apt-get install libudev-dev`
```

After changes to how things move, see whether native and WebAssembly still agree: `examples/same_everywhere.rs` of the characters
says how.

The addons have tests too: `pip install bpy`, then `python tools/test_sdfify.py` or `python tools/test_dungeon_builder.py`.

Once the checks pass, push straight to `main`, without a pull request. Pull first, as others push there too. Each push to `main`
publishes the game, so never push something that fails. Look whether the build on GitHub succeeds.
