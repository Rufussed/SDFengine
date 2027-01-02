# SDFengine

An experiment to create destructible environments using signed distance fields in Rust with Bevy, displayed on the web.

Play it at https://rufussed.github.io/SDFengine/ (phones, laptops and desktops).

It needs a browser with [WebGPU](https://caniuse.com/webgpu): Chrome on most Android phones and computers, or Safari on iOS 26, macOS 26 or newer. Elsewhere the page says so.

On a phone:

- **Drag** to look around.
- **Tap** to fire towards the point you tapped.
- **Hold the arrow buttons** to fly. Forward goes wherever you look, up to 400 m high. Towers and the ground block you, but you fit through the holes.
- **Jump**, between the arrows, is for when you walk. The button at the top of the **Controls** panel starts that.

On a laptop or desktop, click the game to take control:

- **Move the mouse** to look around, and **click** to fire at the crosshair.
- **WASD** or the **arrow keys** fly. **R** goes straight up and **F** straight down, wherever you look.
- **1** to **9** go straight to that scene, and **0** to the tenth. The number of the scene you are in starts it afresh, and so does **Enter**.
- **+** and **-** go to the next scene and the one before. They also reach the scenes after the tenth, and go round at both ends.
- **Tab** swaps weapons.
- **C** opens and closes the panel with all keys and settings.
- **Esc** lets go of the mouse.

With a game controller, in the browser or the Linux app:

- The **left stick** walks or flies, and the **right stick** looks around.
- The **right trigger** fires at the crosshair. Hold it for the laserBeam.
- The **d-pad** crouches with down, and stands up with up. **Right** goes to the next scene, and **left** to the one before.
- Hold the **right bumper** to grasp what is in reach. Then the left stick pushes and pulls it.
- **A** jumps, and **Y** goes from flying to walking and back.
- **B** swaps weapons. **X** goes back to the one you used before, and pressed again to this one. Those you only passed on the way don't count.

Browsers only tell the page about a controller once one of its buttons is pressed.

The Linux app has the same controls. Start it with `cargo run --release`. Building it needs `libudev`, for the controllers: that is `libudev-dev` on Ubuntu, and already there on Arch. Its buttons on the screen are the one for the panel, the one with the weapon and Next. The others are part of the web page.

Two can play together: in the Linux app, "Spawn Player 2" in the panel opens a second window, which can be put on another monitor. Each
player has a controller of their own. If there is only one, player 2 has that, and player 1 the keyboard and the mouse. Player 2 is
red. Closing their window takes them out of the game again, and so does the button. In the browser, both share the page: side by side, or one
above the other if it is higher than wide.

### Changing things while you play

The **Controls** button at the top left, or **C**, opens a panel with all keys, a grid of weapons to pick from, everything about the weapon in hand
right below that, and then sliders for the scene, the sky, the player and the enemies. Numbers can be typed too. Whatever you change counts at
once, for what is fired from then on, and stays until the page or the app is closed. Those of the scene go back to
the scene's own when another one opens.

In the Linux app, each section can be saved with the two buttons below it:

- **per scene** saves it for the scene that is showing, and **global** for all scenes that have nothing saved of their
  own. The button has a green border while what is saved there is what you see.
- The first writes into a file beside the level in `assets/scenes/`, with the same name and `-overrides`, such as
  `scene16-spider-room-overrides.txt`. The second writes into `global-overrides.txt` there. Both belong to the project
  like the scenes do: commit and push them, and the web page has the same settings after the next build. They are plain
  text and can be changed by hand. Without them, everything is as the level's file and the game's own numbers say.
- What was saved in `assets/settings.txt`, where all of it was before, moves into these files when the app starts.
- **Reset** goes back to what is saved. **Forget**, next to the two buttons, takes a section out of its file again.
- What is saved counts more than the settings in a scene's file from Blender. If a level gets
  another name, give its `-overrides` file the same one.

In the Linux app, a **right-click** on an object opens what its substance is like: what it breaks like, its strength,
crumbliness, density, flammability and surface friction (0.05 is ice), and its flex, from rigid at 0 to floppy as wet cloth at 1.

- A change is about every object of the same kind: those with the same `substance` from Blender, or else the same
  material. Numbers at the end of names don't count, so all stones of a castle change together.
- **Substance** swaps all of it for concrete, stone, glass, wood, iron, straw, ice, jelly or rubber, and its look goes along.
  **as it was** takes that back. They are in `crates/sdfengine-core/src/ready.rs`, with the numbers of SDFify's ready-made ones.
- Crates and scoops that you throw are kinds too, and turn into something else on the spot. The panel (C) has the same about them
  below the weapon that throws them, on the web page as well. Scoops can't be soft, as they stick to things.
- Most changes work at once, and a building that gets too weak for its own weight comes down. Another **Substance** or **Breaks like**, and
  going from rigid to soft or back, starts the scene again.
- **per scene**, **global**, **Reset** and **Forget** do the same as in the panel. What isn't saved is gone when another scene
  opens.
- Soft things take a lot of work, so at most the 12 nearest objects of a kind become soft, and the others stay what they were.

A right-click on a **player** swaps that player for anything in the same list, and sets how flammable they are. Who isn't of
flesh doesn't bleed, whoever is flammable burns, and a soft one wobbles and has no hit points, but dies without a leg. Below that
is everything that the panel has about players, such as hit points and what costs how many of them. That is for both.

Some things to know:

- A new **grid cell size** starts the scene again, since the pieces of a building have to share the same cells. You
  stay where you are, but the damage is gone. Objects with cells of their own size keep their proportion to the
  others. Half the size means eight times as many cells, so cuts take longer. An object that would need too much memory gets
  the smallest cells it can have.
- **Weight** follows the size of a ball or crate, as if it were made of the same stuff, unless you change it after that. One
  that is made of another substance has the density of that instead.
- What flies in an arc (scoops, stones, crates and ragdolls) has a **launch force**, which pushes it over 10 m. So a stone that weighs four times as
  much leaves half as fast. The panel says how fast that is, and it is never more than 200 m/s. What flies straight has a **launch speed**.
- The **crack pattern** of the trebuchet can be wider, higher or deeper than usual: see `Pattern` in `crates/sdfengine-core/src/impact.rs`. Loose blocks, such
  as those of the castle, always crack right through. Above 1, those around the hit crack too.

The button at the bottom right with a weapon's name on it swaps weapons:

- **singularityLauncher** launches a black ball with white swirls that flies 1000 m and cuts through everything on the way.
- **autoRifle** fires one round, which stops 2 m into what it hits and leaves a small hole.
- **icecreamLobber** lobs a white scoop, 2 m across, that flies in an arc and sticks to what it hits. Aimed up at 45 degrees it gets 50 m higher than you are. Scoops stick to each other too, so they pile up.
- **trebuchet** throws a 2 m ball along the same arc, twice as heavy as stone of that size. It hands its momentum to what it hits, and bounces back a little. In glass and concrete it leaves the pattern of a bullet in thick glass: two planes that cross on the line of the shot, 10 m wide, and a ring of 4 m radius, all 5 m deep. Anything thinner is knocked out within the ring, and anything thicker only cracks at first: the next hit on the same spot leaves a crater. Made for the castle of the seventh scene.
- **patchGun** repairs holes. It fires a small white cube, lined up with the axes of the world, that stays where it hits something and grows from there until it fills the hole, up to 6 m across and 2.2 m deep. Bigger holes take several shots, and a scene from Blender can have [its own limits](docs/blender-naming.md). It only grows where there is something solid on two opposite sides, so it stops at the face of a wall and never grows into the sky. There it bulges out by 10%, as far as that depth allows. Aimed right through a hole, it stops halfway through the wall. The patch is stone: it holds up what is above it, and can be broken again. If there is nothing solid on two opposite sides of where it hits, as on open ground or a bare wall, the cube pops.

- **fireball** fires a ball of flames that you can see through. It breaks nothing, but sets fire to whatever burns where it lands, see [Fire](#fire). Water puts it out.
- **waterStrike** throws a ball of water, 1.5 m across, which flies slowly and straight on, as nothing pulls it down until it hits something. Just before that it slows down, so that the splash stays small. There it turns into real, simulated water, in any scene: it splashes out to the sides, shoves what isn't too heavy, runs down walls and puts out fires. It dries up after 8 seconds, and what falls into the water of the scene stays there.

**Next**, below it, goes to the next scene. Adding `?scene=7` to the address opens scene 7 at once. To make your own in Blender, see [Naming objects in Blender](docs/blender-naming.md).

To play a GLB file of your own, drop it on the page, or start the Linux app with it: `cargo run --release -- my-level.glb`. The Linux app loads the file again whenever it is saved, and leaves you where you are. So with the game and Blender side by side, exporting is all it takes to see a change. Nothing is compiled.

The ball cuts one cylinder, of at least its own radius, out of every tower it passes through. What the tower is made of decides the edges: concrete breaks away in rough lumps, glass in jagged teeth. Undercut a tower and it topples.

## Walking around

In every scene, **P** or the button at the top of the panel drops somebody to walk around as from where the camera is. The
skyscraper scene (2) starts out with them, and has crates and ragdolls to play with. So does scene 9, a garden under 20 cm of soft
snow (add `?scene=9` to the address). Everybody there leaves footprints, and whoever falls over leaves their shape. Scene 11 has three
flights of stairs, 20, 26 and 40 cm high, to walk up and down (`?scene=11`). `tools/make_stairs.py` made it.
Scene 15 has a cube of jelly to push, climb and cut up (`?scene=15`), and in scene 17 you are a gingerbread man made of it.
In scene 18 you can walk into a spider web (`?scene=18`), and in scene 19 the spiderCreature walks about on a huge one (`?scene=19`).

The camera rests while they stay within a metre of where they were, so that they can be seen wobbling, for example in a web. Once they go further, it glides after them. Turning it is immediate. Shots still go straight out from them, so they can land as far beside the crosshair as the player is beside the middle of the picture. "Camera rests within" and "Camera catches up in" in the panel change that, and 0 for both keeps it right behind them.

- P, or V, goes from walking to flying and back. WASD walks, and holding Shift runs, twice as fast. Space jumps 2 m high, after a short dip of the body whose time is in the panel (C), and 3 m further each time it is pressed in the air.
- X crouches, and X again stands up. Whoever crouches is 42 cm lower and fits under things from 1.65 m up, and doesn't stand up
  while there is no room above them. They shuffle in any direction at a third of their walking speed, with small
  steps in which neither foot passes the other. Shift makes no difference then.
- Holding the mouse wheel down, or the right bumper, grasps what is in front: each hand goes to the surface closest to its shoulder, as far
  as the arm reaches. The palm lies flat on it, or only the finger tips touch what is further away. They bend down for something low, such as a crate. W then pushes, leaning
  forward, and S pulls, leaning back with the head upright. The force is level, and 10 times what they push with by walking into something. Both are in the panel (C). What they
  hold goes at up to 2.5 m/s, or 1.5 if they pull it, and if it is too heavy, only their feet do. Jelly, webs and leaves
  can't be grasped, and the blocks of a wall don't come out of it while it stands. With the lightsaber in hand, only the left one grasps.
- The feet carry the walker: each one is lifted 30 cm, swings ahead and comes down until it meets something, and only
  then the body rises to that height. The body stays between the feet. So speeds are only the most they do: of
  7 m/s, a step of 1.1 m leaves about 5.5. The feet look for edges ahead, so stairs work by themselves, up to 55 cm for
  one step: one at a time walking, two running. Good ones are 20 to 26 cm high and 30 cm deep. To the side, the hips
  turn by up to 45 degrees and the torso doesn't. The panel (C) has the stride, the step height and the lean.
  Only the torso, from 60 cm above the ground, is a capsule that walls stop.
  Ragdolls that run away walk in the same way. It's all in `crates/sdfengine-characters/src/strides.rs`.
- Nothing goes through anything else: loose things, ragdolls, enemies and the player's own arms and legs all collide by the
  shape that you see, however fast they fly (`rapier/dispatch.rs` and `LEAPS` in `rapier.rs` in the engine, and `parts.rs` of the characters). Limbs in a heap or a squeeze may
  still sink in by a few centimetres for a moment. Exceptions are both sides of a
  joint, which overlap when it bends, leaves that still hang on a tree, and what was joined or overlapped when the level started.
- Tab goes through the weapons. After the usual ones come a `crateThrower`, a `ragdollThrower` and a
  `lightsaber`. That one swings from below to above with I, from above to below with K, from left to right with
  L and back with J, or another way with each tap. H holds it straight ahead at the height of the shoulders, and
  lowers it again. It cuts whatever it touches, all the time, and gives off sparks there. The cut is 10 cm wide,
  or as wide as a cell where the grid of what it cuts is coarser than that, and only 5 cm in ragdolls.
- After that comes the `laserBeam`: the same in bright green and 20 m long. It is only there, and only cuts, while
  the mouse button is held down, or a finger after a long press, and points at the crosshair. It works while flying
  too. The panel changes the length and thickness of both.
- To fire anything else, the walker reaches out with both arms first, and the shot leaves at the height of
  their chest, or higher up if it would be in the floor. It starts 1 m plus its own radius in front of them, so 4 m for the usual ball of the singularityLauncher. It flies where they face, wherever the camera is.
- Arms never get into walls: hands slide along them, and elbows bend to where there is room. The player pushes
  with 2000 N, which the panel can change, with their body and arms together: enough for ragdolls and for things up to about 340 kg on the
  ground. A crate of solid wood, at 480 kg, takes 2800 N and stays where it is,
  unless they run into it: then it gets all of their momentum.
- The player weighs 80 kg and always balances, but isn't nailed down. Landing and jumping off push what is below with all of their momentum, so jelly gives way further and a raft dips. What they stand on takes them along, such as a sliding slab or the
  back of the spiderCreature, and a jump keeps that speed. They need a moment to stop, and steer less in the air. What hits
  them pushes them. Each foot holds 0.7 times their weight, like hers, and friction does the rest. Past that they slide, and only
  if they slide faster than 5 m/s they fall over. That goes for everything: legs, crates, falling walls and a floor that jerks away.
  Then they tumble as a ragdoll with tense muscles, and once they lie still
  they get up with their arms: they roll onto their belly, fold in the elbows, push up the chest, put one foot in front and stand up from that knee. It's in `footing.rs`, `fallen.rs` and `rising.rs` of the characters, and the panel has the numbers.
  On [ice](docs/blender-naming.md#ice) their feet hold much less, so they hardly get going, and glide on after they stop.
- Players have ten hit points, which a bar over each head shows. An impact costs one, and so does being knocked over, and a cut. A cut
  in the head or the chest brings them to their knees, and they die like the enemies, and so they do without any hit points
  left. An arm that is cut off is gone, and without the right one there is no lightsaber and no laserBeam. Without a leg they lie there
  and die a little later. The dead are back after 5 seconds, or sooner with a jump. Whoever falls off the level dies in the sea: the camera
  stays 50 m above that, and 2 seconds later they start again. Nobody is hurt by their own blade, nor by their own
  shots close to where those start. The numbers are in the panel, group Player.
- Crates and ragdolls are carved like everything else. Ragdolls have a grid of 2.5 cm, and what is shot off
  them comes off. The autoRifle makes holes of 12 cm in them, and of 30 cm in crates.
- Ragdolls are the enemies. The ragdollThrower fires them in random sizes from 2 to 5 m, and the big ones run faster
  and jump higher in proportion. Three seconds after one hits the ground it gets up and runs straight away from the
  player, or from the camera while that flies, until it is 30 m away. One of 2 m runs 1.5 times as fast as the player
  walks. Every 3 seconds it looks back over its shoulder, also when it is stuck. Walls and corners stop it: after 4 seconds it jumps as
  high as the player does, or dashes off in a random direction for 2 seconds. A heavy blow or a long fall knocks it
  over, and it gets up again.
- Any cut in an enemy's head or chest brings it to its knees, where it sways for 5 seconds before it drops dead. It
  runs on without an arm, but without a leg it lies there and dies after 10 seconds. The dead fade after 30 seconds,
  with everything that was cut off them and their blood.
- All of these numbers are in `src/enemies.rs`, and three of them also in the panel (C). How enemies move is in
  `enemies.rs` and `pose.rs` in `crates/sdfengine-characters/src/`.
- Ragdolls are red and white inside, and every surface that a cut lays open gives off 1.5 litres of blood over 15
  seconds. It drips, runs down whatever it lands on and makes puddles about 4 mm deep. How much and how fast can be
  changed in the panel, under ragdollThrower. There are never more than 12 litres; the oldest dries up first.

### The physics engine

[Rapier](https://rapier.rs) moves the pieces. It collides with the carved grids themselves, not with simpler
shapes. Carving, cracking and what holds what are our own.

- In scene 2, B shoots the foot of the building away, the same way each time, to compare before and after a change.
- The title bar of the Linux app tells how long the steps take. On the page, `?timings` in the address shows
  that and a button for B.

The code is in `crates/sdfengine-core/src/rapier.rs` and `rapier/`, in `crates/sdfengine-characters/src/`, and in
`src/lab.rs`, `src/figure.rs`, `src/arms.rs`, `src/aim.rs`, `src/cast.rs`, `src/saber.rs`, `src/beam.rs` and `src/glow.rs`. Crates and the cuts of the lightsaber are in the
engine's `props.rs` and `saber.rs`, and ragdolls in the characters' `ragdoll.rs`. `cargo run --release -p sdfengine-characters --example measure -- skyscraper`
plays a collapse without drawing it and measures it.
`--example blade -- assets/scenes/scene04-castle.glb` measures what it costs that the lightsaber cuts all the time.

## Fire

Wood and leaves burn. A fire spreads over the surface cell by cell, then eats its way inwards until nothing is left. What loses its hold on the way breaks off and falls, still burning. Scene 10 has a wooden hut, a fence and a tree to set fire to, and a tank of water to put it out (press 0, or add `?scene=10` to the address). `tools/make_wooden_hut.py` made it.

Each cell goes through these stages:

| Stage | What it looks like |
| --- | --- |
| 0 | Not burning. |
| 1 | Black, with a little smoke. |
| 2 | Smouldering: orange cracks and more smoke. |
| 3 | Burning. From here on, the cells next to it on the surface catch fire. |
| 4 | Bigger flames. |
| 5 | As 3. |
| 6 | As 2: the flames die down. |
| 7 | Grey ash. |
| 8 | Gone. The cells behind it catch fire. |

How fast depends on `flammable`, which is 1 for wood, 0.5 for leaves and 0 for concrete, glass and iron. Any object or substance [can have its own](docs/blender-naming.md#fire). Water that touches a burning cell is used up, and the cell stops burning but stays black. It can catch fire again. The panel (C) has a slider that makes all fires faster or slower.

A thin leaf goes through the same stages as a whole, instead of cell by cell. Its grid is never cut by fire, so thousands can burn at once: they go on sharing a few meshes, and the shader makes each of them char, burn and crumble in its own way. Leaves that hang on a branch don't get in the way of anything. Once they come loose, they do.

Whatever a fireball hits turns black there, also if its `flammable` is 0. Then that is all that happens: it doesn't burn, and is as strong as before.

Flames stop at whatever is above them, except for leaves, and lick around its edges. Smoke still goes through.

The numbers are at the top of `crates/sdfengine-core/src/fire.rs` and `foliage.rs`.

## Playing it again

The same input, step by step, gives the same game on every computer, to the last bit. To see that, press O: the scene starts again and records what you do. Press O once more, and it plays that back and tells whether the same happened. Leave the panel alone in between, as that isn't recorded.

To compare computers, add `?check` to the address, or start the Linux app with `cargo run --release -- --check`. Then all scenes play by themselves, and each gets a code, and how long its steps took. Computers with the same version of the game have to show the same codes. In a local copy, changed scenes and saved settings count too.

While it records, plays back or checks, the processor moves all water. On the graphics chip, water goes a little differently each time.

## If it is slow

Adding `?timings` to the address, or `&timings` after `?scene=2`, shows how long each part of a frame takes: the processor's work, and what the graphics chip does for solid things, glass and water, shadows and the movement of the water. The last line counts what the game asks of the browser per frame. New buffers and bind groups should stay low however much breaks, as they can take the browser longer than the drawing itself, and no other line shows that.

On the web, the game draws fewer pixels when the graphics chip can't keep up, and more again when it can. On very sharp screens it goes down to 60% along each side, and on others to 75%. `?sharpness=1` always draws all of them, and `?sharpness=0.7` always 70%. The limits are in `src/sharpness.rs`.

To see what costs the time when much is going on, start the Linux app with `cargo run --release -- --busy`, or add `?busy` to the address. Made-up players then fight their way through scenes 2, 4 and 8, first one alone and then two, and set fire to what burns. In the end a table tells how long each part of the game took, per frame and in the slowest frames, and how much there was of everything second by second. The Linux app also times the graphics chip, writes it all to `target/busy.txt` and quits. `--busy 8,10 15`, or `?busy=8,10+15`, plays scenes 8 and 10 for 15 seconds each. To measure something new, open a `timing::span` in it.

## How it works

Which code belongs where, and the rules for changing it, are in [CLAUDE.md](CLAUDE.md). The code is in four crates. The engine, `sdfengine-core`, does the carving, the physics, the water and the reading of scenes from Blender. It draws nothing and doesn't use Bevy, so other game engines could use it too. `crates/sdfengine-core/src/lib.rs` shows how to start with it. `sdfengine-characters` is everything alive: how it walks, climbs, falls over and bleeds. It doesn't use Bevy either. `sdfengine-bevy` draws the engine's worlds with Bevy. The game on top of all three has the scenes, weapons, sky, camera and controls.

The engine, in `crates/sdfengine-core`:

| File | What it does |
| --- | --- |
| `src/piece.rs` | A solid chunk of tower: an exact box, plus a grid of distances to the holes cut in it. Handles carving, and splitting into separate chunks. |
| `src/substance.rs` | How strong concrete and glass are, how much they crumble, and what they do to the shape of a cut. |
| `src/own_substances.rs` | Substances that a level defines itself, in Blender. |
| `src/ready.rs` | Ready-made substances that an object can be swapped to, with their numbers and their look. |
| `src/behaviour.rs` | What objects are like as substances, by kind, and changing that while the game runs. |
| `src/surface_style.rs` | The five ways a surface can look, from smooth to faceted. |
| `src/chisel.rs` | Cuts with big flat sides, or jagged as in glass, for objects that ask for them. |
| `src/physics.rs` | Rigid bodies that collide using those same grids, and the shots that cut them. |
| `src/level.rs`, `src/names.rs`, `src/properties.rs` | Reading a scene from a GLB file, and what the names and custom properties in it mean. |
| `src/mesh.rs` | Turns any closed mesh into a grid of distances, so that it can be carved. |
| `src/attached.rs` | Ordinary meshes that are parented to something carvable, and go wherever that goes. |
| `src/structure.rs` | Buildings made of several pieces: what holds up what, and how they come apart. |
| `src/frame.rs` | Whether the columns and walls left in a damaged building can still carry it. |
| `src/strain.rs`, `src/blocks.rs` | Breaks whatever is too thin for what it carries, in any direction, standing or fallen. Works on a coarse version of each piece. |
| `src/bonds.rs` | Which sides of an object are fused to its neighbours. |
| `src/fade.rs` | The fade rule: which debris shrinks away, and how fast. |
| `src/spawned.rs` | Counts what is thrown in during play, and lets the oldest of it fade when there is too much. |
| `src/fire.rs` | Fire: the stages, how it spreads from cell to cell and between things, how water puts it out, and what a fireball hits. |
| `src/foliage.rs` | Carvable leaves, which burn as a whole. |
| `src/soot.rs` | The soot that fireballs leave on what can't be carved. |
| `src/refine.rs` | Finer grids for small pieces that a blade cuts. |
| `src/rubble.rs` | The lumps that crushed columns leave. |
| `src/impact.rs` | What a trebuchet stone breaks in anything but those walls: the sizes of the pattern are at the top. |
| `src/touch.rs` | Where exactly a trebuchet stone touches a cut or odd shape. |
| `src/masonry.rs` | Dry-stacked walls: cracks that end at the edge of a block, blocks that are pushed out, and whether the rest still stands. |
| `src/support.rs` | Wakes sleeping things that nothing carries any more. |
| `src/glazing.rs` | Glass cut out of a building, which peels off and falls. |
| `src/fluid.rs` | The fluids that scenes can ask for, and how thick and heavy they are. Only read so far. |
| `src/water_simple.rs`, `src/water_simple/` | Simple water: how it flows, falls and comes to rest, its jets, and how connected waters push each other up until they are level. |
| `src/springs.rs` | Water sources: where water comes out of them, and how fast. `src/flip/sources.rs` adds it to the simulation. |
| `src/flip.rs`, `src/flip/` | Complex water: a simulation with particles and a grid (FLIP). |
| `src/splashes.rs`, `src/flip/pool.rs` | The waterStrike's balls: how they fly, and the small simulation that each turns into where it bursts. The processor does those. |
| `src/flip/gpu.rs`, `src/flip/gpu/`, `src/flip/water.wgsl` | That simulation on the graphics chip, with wgpu. Only built with the `gpu` feature, which the game switches on. |
| `src/water_jets.rs` | The mesh of water that flies through the air. |
| `src/water_surface.rs` | Turning the water into a mesh. |
| `src/hinges.rs` | Doors: what they hang on, how far they open, and when they are torn off. |
| `src/movers.rs` | Lets joined pieces move as one. |
| `src/solid.rs` | Indestructible colliders, which can be any convex mesh. |
| `src/balls.rs` | What scoops and stones have in common: their size, weight and launch speed. |
| `src/bullets.rs` | The rounds of the autoRifle, and the holes they bore. |
| `src/scoops.rs` | The scoops of the icecreamLobber: how they fly, stick and hang on. |
| `src/trebuchet.rs` | The stones of the trebuchet: how they fly and land. |
| `src/patch_gun.rs` | The cubes of the patchGun: how they fly, find out where a hole ends, and fill it. The numbers are at the top. |
| `src/snow.rs` | Soft layers of snow and sand, in tiles of about a metre that only get a grid once something is in them, and how boots and bodies are subtracted from it. |
| `src/snow/slump.rs` | How prints round out in a layer of sand. |
| `src/imprint.rs` | Prints of feet and dents in solid things that take them, such as blocks of snow and sand. |
| `src/elastic.rs`, `src/elastic/` | Elastic things: how they stretch, wobble, tear, get cut and push others. The top of the first one explains how. |
| `src/strings.rs`, `src/strings/` | Nets of stretchy threads, such as spider webs: how they hang, stretch and carry others (`motion.rs`), what sticks to them (`glue.rs`), how they are cut and snap (`cuts.rs`), whoever climbs on them (`climbers.rs`), and their shape (`skin.rs`). |
| `src/links.rs` | What belongs together without being one piece: links between bodies, and which part of what each one is. |
| `src/props.rs` | Crates, and what small things have in common: how big the holes in them are, and what is left as scrap. |
| `src/saber.rs` | What a blade cuts as it moves. |
| `src/rapier.rs`, `src/rapier/` | Collisions and joints, by the Rapier engine. |
| `src/rig.rs` | Which objects of a level are parts of a creature, by their names. |
| `src/nets.rs` | Turns distances on a grid into a mesh, for the snow and the boots. |
| `src/particles.rs` | How dust, spray and sparks move. |
| `src/chunks.rs` | Loose chunks that fly off what breaks: how many, their shape and how they move. |
| `src/timing.rs` | Notes what takes how long while somebody measures, see `src/busy.rs` of the game. |
| `src/collections.rs` | Hash maps that keep the simulation repeatable, on every computer. |
| `src/maths.rs` | Sines, powers and the like that come out the same on every computer. |
| `src/fingerprint.rs` | A short number for the whole state of a world, to compare two of them. |

Everything alive, in `crates/sdfengine-characters`:

| File | What it does |
| --- | --- |
| `src/ragdoll.rs` | Ragdolls: the limbs of a human, their sizes, and how they hang together. |
| `src/boot.rs` | The shape of the boots that the player and ragdolls have, and that leaves the prints. |
| `src/blood.rs`, `src/blood/` | What ragdolls give off where they are cut: finding the wounds, drops that fly, flow and spread, and the fine grid of distances (1 cm) that they are drawn from. |
| `src/strides.rs`, `src/figure.rs` | How two legs walk and run, and where that puts the rest of the body. |
| `src/crouch.rs`, `src/leap.rs`, `src/heave.rs` | What a crouch, a jump, and pushing or pulling something do to that: how low and how far bent, and the dip before a jump. They know no keys. |
| `src/grasp.rs` | What the player's hands hold on to, and how they push and pull that. |
| `src/enemies.rs`, `src/pose.rs` | Ragdolls that get up and run away, and how they are pulled into a pose. |
| `src/lab.rs`, `src/arms.rs`, `src/parts.rs` | The player who walks, their arms, and what keeps their body out of everything else. |
| `src/flesh.rs`, `src/lab/life.rs` | The player's limbs, which weapons can find and cut, and how much they can take: hit points, and how they die and come back. |
| `src/footing.rs`, `src/fallen.rs` | What the player stands on and how well their feet hold, and how they tumble and lie there. |
| `src/rising.rs` | How somebody gets up with the help of their arms, as poses and nothing else. |
| `src/thud.rs` | How hard the player presses on what is below when they land or jump off. |
| `src/hanging.rs` | How the player swings in a web that they are stuck in, to get out of it. |
| `src/jelly_man.rs`, `src/jelly_man/` | The bones of a soft character, such as the gingerbread man, and how they follow a walker. Where its joints are is read from an armature in the level (`build.rs`), and the usual figure can become one too (`figure.rs`). |
| `src/spider.rs`, `src/spider/` | How the spiderCreature walks: her steps (`gait.rs`), her legs (`rig.rs`), her neck and head (`neck.rs`), and what keeps her parts out of each other (`limbs.rs`, `shape.rs`). What her feet hold (`grip.rs`), and what becomes of her when that isn't enough (`loose.rs`, `motion.rs`). How she hangs on a web (`web.rs`). |
| `examples/same_everywhere.rs` | Plays levels with made-up input and prints the state, to compare computers. `tools/run_wasi.mjs` runs it in WebAssembly. |

`vendor/glamx` is a library that Rapier uses, with one mistake put right. `Cargo.toml` says which.

The engine's drawing with Bevy, in `crates/sdfengine-bevy`:

| File | What it does |
| --- | --- |
| `src/simulation.rs` | Running the physics, and when everything else has its turn. |
| `src/views.rs` | Several cameras at once, each for its own player, and what only one of them sees. |
| `src/scene_look.rs`, `src/visuals.rs` | Turns a level into a world and what that looks like, and into meshes for what is drawn as it was modelled. |
| `src/pieces.rs` | Keeping the carvable pieces on screen in step with the physics. |
| `src/render.rs`, `src/piece.wesl` | Uploads each grid as a 3D texture and raymarches it inside a box mesh, including shadows. |
| `src/facades.rs` | Which side of a pane faces out of its building. |
| `src/attached.rs` | Drawing what is parented to something carvable. |
| `src/water_view.rs`, `src/water.wesl` | Running the water, and drawing it. |
| `src/snow.rs`, `src/snow.wesl` | Drawing layers of snow and sand. |
| `src/jelly.rs`, `src/jelly.wesl` | Drawing what is elastic. |
| `src/strings.rs` | Drawing the threads of webs. |
| `src/fires.rs` | Hands the stages of burning cells to the shader of the pieces, and lets water put them out. |
| `src/soot.rs`, `src/soot.wesl` | Draws the soot of fireballs on what can't be carved. |
| `src/noise.wesl` | Random patterns that several shaders use. |
| `src/ground.rs`, `src/ground.wesl` | A quick way to draw the ground and other matte things of one colour. |
| `src/surfaces.rs`, `src/surface.wesl` | The materials and images from GLB files. |
| `src/lamps.rs`, `src/light.wesl` | The sun, and the [lights from Blender](docs/blender-naming.md#lights). |
| `src/effects.rs`, `src/particle.wesl` | Draws dust, spray and sparks as one mesh. |
| `src/debris.rs` | Draws the loose chunks. |
| `src/growing.rs` | Lets patches grow out of the cubes of the patchGun. |
| `src/rehearsal.rs` | Gets the graphics card ready for what a scene doesn't show at first. |
| `src/sky_image.rs`, `src/sky.wesl`, `src/haze.wesl` | How materials look up the image of the sky that a game gives them, and the haze while the camera is under water. |

The game, at the top of the repository:

| File | What it does |
| --- | --- |
| `src/scenes.rs` | Finding the scenes, and going to the next, the one before or one by its number key. |
| `web/webgpu-check.html` | A page that shows whether a phone can run the water on its graphics chip, and how fast. |
| `src/files.rs` | Reading the GLB files while the game runs: from the disk in the Linux app, and by download on the web. |
| `src/blood.rs`, `src/blood.wesl` | Drawing the blood. |
| `src/gingerbread.rs` | Soft characters such as the gingerbread men of scene 17: who is the player, how the others go round in circles, and the icing. |
| `src/weapons.rs` | Which weapon a tap fires. |
| `src/weapon_tag.rs` | The name of each player's weapon at the bottom right of their window in the Linux app, and the button for the next scene. |
| `src/shots.rs`, `src/singularity.wesl` | The singularityLauncher and its swirling black balls. |
| `src/rifle.rs` | The autoRifle: firing and drawing its rounds. |
| `src/lobber.rs` | The icecreamLobber: firing and drawing its scoops. |
| `src/trebuchet.rs` | The trebuchet: firing and drawing its stones. |
| `src/launch.rs` | How fast things leave that are thrown with a force. |
| `src/patches.rs` | The patchGun: firing and drawing its cubes. |
| `src/fireball.rs`, `src/fireball.wesl` | The fireball: firing it, and drawing its flames. |
| `src/water_strike.rs` | The waterStrike: firing its balls and drawing them in the air. |
| `src/chase.rs` | The camera behind somebody, whoever that is: it rests while they wobble about near it, glides after them once they go further, and stays out of walls. |
| `src/camera.rs` | The flying camera, and the touches, keys, mouse and game controller that steer it. |
| `src/input.rs` | What each player does in each step, gathered from all of those. Everything that decides what happens reads only this. |
| `src/turns.rs` | Everything that decides what happens, in the order of its turns in each step. |
| `src/busy.rs` | Measures what takes how long while one or two made-up players are busy, for `--busy` and `?busy`. |
| `src/replay.rs` | Records that input and plays it again, and the check with `?check`. See [Playing it again](#playing-it-again). |
| `src/aim.rs` | Where the player aims, by their own eyes and not by where the picture is taken from. |
| `src/players.rs` | Who plays. Each player is one entity, which is also their camera. Everything that is theirs is a component on it. |
| `src/on_foot.rs` | How a player's controls move their body, and how the camera follows that. |
| `src/second_player.rs` | The second player and their window: how they come and go. |
| `src/split_screen.rs` | Which part of the window each player has if they share one, as in the browser. |
| `src/gamepad.rs` | What each stick and button of a game controller does, and which player has which controller. |
| `src/sharpness.rs` | Draws fewer pixels on the web when the graphics chip can't keep up. |
| `web/gamepads.js` | Puts the buttons of controllers that the browser doesn't know in the usual order. |
| `web/timings.js` | Shows where the time of each frame goes, for `?timings`. |
| `src/mouse.rs` | Capturing the mouse in the desktop app, and its crosshair. |
| `src/heavens.rs`, `src/heavens.wesl` | The orbits, eclipses and halos of the sky, the wind, and the shader that draws it and the ocean. |
| `src/respawn.rs` | When weapons can find the players, and when the dead come back. |
| `src/health_bar.rs` | The bar over each player's head. |
| `src/spawned.rs` | How many crates, ragdolls, stones and scoops that were thrown can stay: 20 altogether, unless the panel says otherwise. |
| `src/ripples.rs` | What falls into the sea vanishes there and leaves ripples. |
| `src/sky_settings.rs` | What can be changed about the sky: each orbit, the clock and the clouds, with their usual numbers. |
| `src/clouds.wesl`, `src/now.wesl` | The painted clouds, and what the shaders of the sky know about the moment. |
| `src/soft_clouds.wesl`, `src/cloud_image.wesl` | The soft clouds, which are drawn into an image, and how that is looked up. |
| `src/sky.rs`, `src/background.wesl` | Moves the sky on and lights the scene from it, and draws it behind everything. |
| `src/sky_map.rs`, `src/sky_map.wesl` | Images of the sky for mirrors, water and matte surfaces. |
| `src/main.rs` | Puts the parts together. |
| `src/settings.rs` | Everything that can be changed while the game runs, with its limits. A new setting is one entry there. |
| `src/saved.rs`, `assets/scenes/*-overrides.txt` | What was saved from the panel, for one scene or for all of them, and which of it counts. |
| `src/saved/old.rs`, `assets/settings.txt` | Moves what was saved in the old file into the new ones. |
| `src/made_of.rs` | Players who are of something else than flesh: gives them the body for that, and its look. |
| `src/substances.rs`, `src/substance_editor.rs` | What was changed about substances, and the window for that. The engine's part is `behaviour.rs`. |
| `src/weapon_substance.rs` | The same about what the weapon in hand throws, for the panel of the web page. |
| `src/shortcuts.rs` | The list of keys that the panel shows. |
| `src/panel.rs`, `web/panel.js`, `web/panel.css` | That panel, in the Linux app and on the web page. |
| `src/controls.rs`, `index.html` | The on-screen buttons and capturing the mouse, which are up to the web page. |

The outside of a tower is glass in 1 m by 2 m panels. It lets through what is behind it, less so the thicker it is, so the walls of a skyscraper are clear and a tower of solid glass is a mirror. The panes of a building mirror more seen from outside (`MIRROR_OUTSIDE` in `crates/sdfengine-bevy/src/piece.wesl`) than from inside. Glass reflects the sky, the ground and the other towers, which appear in reflections as plain boxes without their holes. Where glass is cut or broken, its edge is dark green with a dull metallic sheen. Nothing shows through that and it mirrors only the sky, which is cheap to draw. Concrete is coarse there. The simple towers of the first, second and fourth scene are different: their glass is only on the outside, and inside they are coarse grey noise.

Every tower has its own grid, with a node every 0.5 m. An object from Blender can ask for a finer one with the custom property `cell_size`, which can also be set for a substance or a whole scene. A small piece gets a finer one when the lightsaber cuts it, so that both halves stay, see [Which cell size counts](docs/blender-naming.md#which-cell-size-counts). Rendering and collision both read it, so what you see is what things bump into.

Holes from the autoRifle are 0.7 m wide, not much more than the gap between nodes, so they come out uneven.

A scoop of ice cream is white stone, as strong and as heavy as the blocks of the castle. While it flies, about 250 points spread through it are tested against everything near, and once 30% of them are inside something it stops there and becomes a carvable sphere, welded to what it hit. It then moves along with that, and drops when its hold is shot away. Scoops never hold anything up. A trebuchet stone, a hard landing (from 10 m/s) or something heavy that falls on it breaks a scoop into up to four pieces (up to eight if it crumbles easily, two if it hardly does), which are ordinary rubble and don't stick any more. The engine allows 300 of them, and the game lets the oldest fade long before that (see below).

After each cut to a standing tower, every horizontal cross-section is checked. If the weight above hangs out past the edge of what is left, or there is too little left to carry it, the tower breaks there. A piece that has been cut off completely falls on its own.

Anything else that is too thin for what it carries breaks as well, whichever way it points: a side arm on a narrow neck, a beam that leans on something, or a slab that lies across rubble. For that, everything joined together is divided into blocks of about 4 m, and swept from all sides. Whatever is ahead of the sweep hangs on the joints that it cuts through, so what those bear follows from weight and leverage. A section breaks if that is too much and it is narrow compared to what hangs on it. Buildings are checked after they are carved, at most four times a second, and loose pieces when they are hit or come to rest. A landing counts as extra weight, so a tumbling piece can snap at its neck. What is falling freely carries nothing and isn't checked. A bridge that is held at both ends counts as carried by both, so it is a little too strong.

Two numbers decide how things break, and objects can have their own (see [custom properties](docs/blender-naming.md#custom-properties)). `strength` is how much they carry. `crumble` is how many pieces they leave: at 0 one clean break, at 1 up to six more cracks around it. Concrete has 0.4 and glass 0.7. Breaks less than about 2 m wide are always clean, and nothing crumbles further once there are 60 loose things.

**The fade rule** clears up small debris. A loose bit that broke off something shrinks to nothing within 6 seconds if it is small enough. Its grid and its physics go with it, and whatever rests on it sinks to the ground. While it shrinks it gives off a little dust in its own colour, which the `CRUMBS_` numbers in `crates/sdfengine-core/src/particles.rs` control. Things that were never broken stay, however small. What counts as small depends on the scene:

| Scenes | Fades if it is under |
| --- | --- |
| Skyscrapers (1 and 2) | 12 cubic metres |
| Castles (3 and 4) | 8 cubic metres, which is half a block |
| All others | 2 cubic metres, as much as 1 x 1 x 2 m |

The first two are `SKYSCRAPERS` and `CASTLES` in `src/scenes.rs`, and the last is `FadeRule::USUAL` in `crates/sdfengine-core/src/fade.rs`. A scene from Blender can have [its own limit](docs/blender-naming.md#settings-of-the-whole-scene), which counts for more. To try others without building anything, add them to the address of the page: `?scene=3&fade=4,6` makes debris under 4 cubic metres fade in 6 seconds, and `?scene=3&fade=2,4,6` debris under 2 x 2 x 4 m.

**Thrown things** have a limit: 20 crates, ragdolls, trebuchet stones and scoops altogether, from all players. With one more, the oldest fades as debris does, with everything that broke off it, even if it is an enemy who still runs about. A soft crate just goes, as elastic things can't shrink. What a scene came with doesn't count, and patches don't either. The panel (C) has a slider for the number, under Scene, and `MOST` in `src/spawned.rs` is where it starts.

Every scene is a GLB file in `assets/scenes`, and the game shows those as they are. Each is called `scene`, its number and a name, such as `scene02-skyscraper.glb`. The number decides the order, and a new one with the next number joins in by itself. The name is optional, and what the code does specially for a scene goes by it, so scenes can get other numbers without a change to the code. To change one, open it in Blender with [SDFify](tools/sdfify/README.md) and export it to the same file. `tools` has the scripts that first made them. Nothing runs those by itself, and they only replace a scene when told to with `--replace`.

**Platforms.** Nearly every scene stands on a hexagonal platform that floats in the air. Whatever goes over the edge falls and is gone: rubble, ragdolls, enemies and water. A player who falls is back where they started a few seconds later. [`tools/hexagon.py`](tools/hexagon.py) puts any scene on one, in place of its `ground-colvis`: `python3 tools/hexagon.py my-level.glb --radius 60`.

**1, glass towers.** This scene has eight simple skyscrapers of mirror glass, each a single box. `tools/make_glass_towers.py` made it.

**2, skyscraper.** A skyscraper of 50 x 50 x 80 m with a hollow concrete core, 3 m wide pillars at the corners, 16 floors, a roof and glass walls 0.5 m thick: about 35 pieces, each with a grid of its own. `tools/make_skyscraper.py` made it. Points where two of them touch are remembered. After any damage, whatever no longer hangs on the part of the core that stands on the ground falls, and the core snaps where it can't carry the weight above. How strong each substance is stands in `crates/sdfengine-core/src/substance.rs`. Glass that is cut out of a wall all the way round peels off and falls, down to pieces of about 1 m². Smaller bits burst into shards. Glass that is squeezed between a falling building and what is under it bursts out of the wall as loose panes. When a collapse is too much for a phone, it plays in slow motion.

**3, castle wall.** A square castle wall of 40 x 40 m and 20 m high, made of 380 stone blocks of 4 x 2 x 2 m. They are dry-stacked: only weight and friction hold them. A stone from the trebuchet cracks the block that it lands on along two planes, which cross on the line of the shot at a random angle, so the block falls into up to four wedges. The cracks end at its edges. The stone's momentum goes to whatever is right behind the hit. That slides through the wall until friction, under the weight of everything above, has used up its energy, or until it falls out. So blocks near the top fly off at once, and those near the bottom take several hits. Hitting a bit of a cracked block again cracks only that bit. If it is too small for that, it jumps out, and the block behind it cracks.

Its source is `assets/blender/scene03-castle-wall.blend`, made with Blender 5.3. Every block is an instance of one block, so a change to that one changes them all. `Read me` in Blender's text editor says how to edit it. Then choose File > Export > SDFengine, from the [SDFify addon](tools/sdfify/README.md), and save it as `assets/scenes/scene03-castle-wall.glb`.

After each change, the forces between the blocks nearby are worked out from scratch: they can push on each other but never pull, and friction limits how much they hold sideways. Whatever those forces can't hold up comes loose, which may leave the next ones without support. Blocks that nothing has disturbed cost no time. The sizes and the friction are at the top of `tools/make_castle_wall.py`.

**4, castle.** A castle that SDFify generates: some 930 loose blocks with cut edges, laid without mortar, in two rows with battlements and a walkway. The round corner towers have wedge-shaped blocks, a room with a stone floor and doorways to the walkways, and another floor at the top. The gate has a pointed stone arch and two iron doors that nothing can break. Their hinges are so stiff that it takes several stones from the trebuchet to push them open. Blocks of the same shape share one grid until something breaks them, so all of it takes about as much memory as a single tower of scene 1. `tools/make_castle.py` makes it.

**5, water chambers.** A basin with three chambers. The first is full of water and the others are empty. Shoot through the concrete between them, below the water, and the levels even out. `tools/make_water_chambers.py` made it.

**6, small tanks.** Five small concrete tanks of water on small blocks. Everything in it is about ten times smaller than the skyscrapers, so the grids are finer: 0.25 m for what can be carved and 0.5 m for the water. The water pushes on whatever it touches, and moving things push on the water, so a full tank is heavier, a tank that tips over spills, and a flood shoves loose pieces along. Carve out most of a block on one side and its tank tilts. `tools/make_small_tanks.py` made it.

**7, water island.** An island in the sky with water that never stops. A spring feeds a stream that falls into a pool with a fountain, and what runs over falls off the edge, where an invisible remover takes it away. `tools/make_water_island.py` made it. Break the spring or the nozzle of the fountain, and its water stops. [How to add sources and removers in Blender](docs/blender-naming.md#water-sources-and-removers).

**8, quiver tree.** A quiver tree with some 2,200 leaves, in a hexagonal dungeon of 1,333 basalt pillars with rooms and corridors between them. Rufus made both in Blender, the dungeon with [DungeonBuilder](tools/dungeon_builder.py), an addon whose layouts are in `assets/blender/hexadungeon.blend`. The pillars can be carved, and the floor can't. All pillars share one grid until something breaks them.

**9, snow garden.** A walled garden under soft snow, to leave footprints in. `tools/make_snow_garden.py` made it.

**10, wooden hut.** A hut, a fence, a tree and a water tank, to set on fire and to put out. `tools/make_wooden_hut.py` made it.

**11, stairs.** Three flights of stairs to walk up and down. `tools/make_stairs.py` made it.

**12, odd shapes.** Odd shapes made in Blender: a monkey's head, a ring, a chess pawn, a boulder and a drop of glass. Any closed mesh can be carved if its name has `mesh-sdf` in it. When the scene loads, its box is filled with distances to its surface, and from then on nothing knows that it was a mesh. Lines through the grid along all three axes tell inside from outside, and they vote, which mends small gaps. Each piece remembers its first grid as its skin. That is how the shader tells the original outside from what a cut laid open, which can have a material of its own. `tools/make_odd_shapes.py` makes this scene with Blender's Python module. To do the same with your own models, use [SDFify](tools/sdfify/README.md), an addon for Blender.

**Copy on write.** Objects of the same shape share one grid, one set of contact points and one mesh, whether they are instances in Blender or just look the same. As long as nothing has cut a `mesh-sdf`, the game draws the mesh from Blender instead of looking for the surface in the grid, and the graphics card draws all its copies at once. Physics uses the shared grid from the start. The first cut gives that one object a grid of its own (`Arc::make_mut` in `piece.rs`), and with that `Piece::model` has nothing to draw any more, so the grid takes over. The mesh is lit by the grid's normals, so the swap hardly shows. The programs that the graphics card needs for cut pieces, chunks and dust are made while the scene loads (`crates/sdfengine-bevy/src/rehearsal.rs`), so the first cut doesn't have to wait for them. Meshes may be pushed into each other, like leaves into a twig: as long as they are joined nobody sees that, so both stay as they are. Only when they come apart is the smaller one cut to make room (`overlaps.rs`), or they would be stuck in each other. Meshes that overlap a box or a cylinder or are cut by a `-sub`, that lie more than half inside of another mesh or share a visible side with it, that overlap glass, that have gaps, or that are split up for their size are drawn from their grids from the start. `cargo run --release -p sdfengine-core --example sharing -- level.glb` tells how much a level shares.

**13, materials.** Materials that come straight from Blender, on things to break: brick with rubble inside, wood, painted metal with gold inside, a mirror ball, a ball of rock that is molten inside, and jelly to look through. The photographs are from [Poly Haven](https://polyhaven.com) (CC0). `tools/make_materials.py` makes it.

**14, naming sample.** A small sample of the names in [Naming objects in Blender](docs/blender-naming.md). `tools/make_naming_sample.py` made it.

**15, jelly.** A cube of jelly with crates on it, a block of rubber that is seven times as stiff, and a strip that hangs from a beam. All three stretch and spring back, and can be shot, sliced and torn. `tools/make_jelly.py` made it. Any carvable object can be like that, with the custom property [`elastic`](docs/blender-naming.md#elastic-objects).

Their fine grid never changes its shape: it says what there is at rest. A coarse lattice around it, with springy cells of about 20 cm, carries it along as it bends. A cut takes nodes out of the fine grid, wherever the lattice has carried them, and then each lattice cell is split into as many as there are loose parts in it. So the sides of the thinnest cut come apart. However hard something hits, no cell can be squeezed flat or turned inside out, and no part gets further out of shape than the object's `flex` allows, so the blow moves all of it instead (`elastic/limits.rs`). The mesh is made from the fine grid, only after a cut, and its corners move with the lattice. Water, snow, fire and the patchGun don't know about elastic things yet. `cargo run --release -p sdfengine-core --example jelly` measures how long a step takes: about 2 ms for a cube of 2 m with a crate on it, natively or in WebAssembly, 6 ms while the two halves of a sliced one lie on each other, and nothing once it lies still.

**16, spider room.** A concrete room that is open to one side, where the spiderCreature walks about on the floor, the walls and the ceiling. `tools/make_spider_room.py` makes it, with Blender's Python module, as she comes straight from DungeonBuilder. Her neck is half as long again as usual there, as the head of a shorter one can't hang upright under a ceiling without going into her body.

Nothing about her walk is an animation. She steps like real spiders do, on two sets of four legs that take turns: the first and third on one side go with the second and fourth on the other. Within a set they follow each other from the back to the front, like a wave. To go faster, she takes quicker steps and not longer ones. A foot whose turn it is reaches up and out in an arc with its last joint straight, and curls in as it comes down, and the first surface that it touches there is its new footing, whatever that is. If there is nothing where it should stand, it curls in deeper until there is. That makes a shorter step, and the next round is another try. A foot in the air that runs into something slows down and feels its way on from there. A foot that finds nothing by the end of its arc is pulled back up to where the arc is highest, and waits there for its next turn. With fewer than six feet on something she walks more slowly, so that the others have time to find a hold. Wedged in somewhere, she backs out. On flat ground the last section of a leg points 5 degrees further out than the one above it. The body is as high above its feet as when she stands, and tilted like the surface between them. Its last joint curls in as far as it takes to grip whatever it is on, also the far side of an edge, so she walks around the corner between two walls and over the top of one. So if the feet on one side stand higher, that side goes up, and in a corner she turns onto the wall by herself. Feet follow what they stand on if that moves, and look for something else if it is gone. With fewer than three on anything, she falls. The neck bends from wherever the body is to upright, which makes a U under a ceiling, while the head slides from side to side. Her face turns and tilts to wherever the player is, or the camera while that flies, and the neck leans along. Every 14 seconds she looks around to both sides, with her head level. No part of her goes through another. Before anything moves, the distance between its new place and every part near it is read from their SDF grids, and a movement that would bring two closer than 3 cm doesn't happen. A leg that is blocked tries to go around, curls down to whatever footing it can get, or is held up until its next turn. Her legs don't go through walls and blocks either: the grids of those are read in the same way, for the whole leg but the last bit of a foot that holds on to something. She doesn't step to where her leg would be in a corner, a foot that stands around one curls another way or lets go as she moves on, and her body waits for a leg that is in the way. If that takes too long it pushes on, so a leg can still be in a block by some centimetres for a moment. A neck that is caught on a leg wriggles free, and until then her head may tilt. All of this is a pose, and her parts are ordinary bodies on joints that are pulled there. They can be shot and cut. Each part hangs on one other, in the same order as her bones: when that is gone, the part comes off with everything that hangs on it, and when it is cut in two, the part stays with the piece that it touches. She walks on until she has fewer than four legs. Then she drops. Any level that has her in it gets one that walks. She watches the player, but does nothing to them yet. How fast she is and how far she strays is in `src/enemies.rs`.

Her feet don't hold on for ever. Whatever hits or pushes her is shared out among those that stand on something, together with her weight, and a foot that has to bear too much is torn off, which leaves more to the others. So a hit works best in the middle of a step, or when she has lost legs. One thrown crate can be enough. Her own weight alone never tears a foot off. On [ice](docs/blender-naming.md#ice) her feet hold next to nothing. On a floor she slides first: her feet stay on the ground, where friction and their grip brake her, and only if she slides faster than the speed at which the player trips, or if something lifts her off, does she lose her footing. Then she falls and tumbles like any loose thing, and can be hit, pushed and rolled about, while her legs wave in search of a hold. As soon as three feet have found one, she pulls herself up. On her back they find nothing, so she rocks from side to side, more and more, until she tips over. She also lets go when something gets too deep into her body, such as a wall that she was driven into: then she is a loose thing that the physics pushes out of there. Small overlaps don't matter. `grip`, `gets_up` and `overlaps` of `SPIDER` in `src/enemies.rs` say how much a foot holds, how long she lies there and how deep that is, and the Controls panel can change them. Unhurt parts of her survive any fall, and those that were shot or cut may break.

**17, gingerbread.** Two gingerbread men of jelly. You walk with one, and the other goes round in a circle by himself, walking, running and jumping at random. Each is a single mesh, like a big cutout, and elastic like the jelly in scene 15. Inside are the 13 bones of a human, which go wherever those of the usual walker go. What a bone runs through follows it exactly, and everything else hangs on that and wobbles (`elastic/bones.rs`). Bones stop short of the joints, so the jelly between them bends into a knee or an elbow. `flex` is measured from the nearest bones here, and not from the shape of the whole thing. Cut a hand off the other one and it lies there as a lump of jelly while he walks on. Without a leg or his head, he collapses. Your own blades go past your own body, but shots do not. How thick the bones are and how he goes round is at the top of `src/gingerbread.rs`, and how soft the jelly is, in the scene: `elastic` and `flex`. `tools/make_gingerbread.py` made it. `cargo run --release -p sdfengine-characters --example gingerbread` measures both: about 4 ms a step together. Scene 17 has no armature, so the bones go where the usual ones are.

**Your own humanoids.** The `Humanoids` menu of [DungeonBuilder](tools/dungeon_builder.py) adds the same man to any level, with an armature, or only the armature for a mesh of your own. The game finds the joints by the names of the bones, so you can move them to fit another shape. The first humanoid in a level is the player, and the others go round in circles. [What they need](docs/blender-naming.md#humanoids).

**18, web.** Two spider webs. One stands between two pillars, which can be shot away, and the other lies flat in a frame, where two crates drop into it. They sag, swing and spring back, hold up who walks or falls into them, and can be shot, sliced and torn, thread by thread. The rings of the upright one are sticky: crates hang in them, and you get caught, until you pull hard enough or cut yourself out. With your feet on something, just walk away from it: it stretches, and then you tear loose. The slider "Tears loose from a web at" says how hard it has to pull back for that. Stuck with nothing under your feet, press forward to fold your body to a V and back to arch it. Each gives you a small push, and in the rhythm of the web, about once a second each way, they add up as on a swing. Hard swinging wears off the glue, and after a few strokes you slip out. Jumping hardly helps until then, which the slider "Jumping in a web" can change. Its threads from the middle outwards are dry, and so is all of the flat one. `tools/make_web.py` made it. Any object of edges without faces can be like that if its name ends in [`-string`](docs/blender-naming.md#strings-and-webs).

A thread is a single line of points, about 25 cm apart, and looks round because a smooth tube is drawn around that. Where threads cross they share a point. Between two points are two springs side by side, and one of them gives way after a moment, which is what makes a web swallow a blow instead of throwing it back. A web of some 800 such sections takes about half a millisecond of a step natively while it moves, and nothing once it hangs still.

**19, hoop web.** A black hoop stands in the ground, 30 m wide and 2 m thick, with a web stretched across it, and the spiderCreature walks about on that. It is built like the webs of garden spiders: its middle is above that of the hoop, the threads outwards are closer together below, and the thread that goes around is one long spiral. Above, its gaps grow towards the edge, from half a metre to 1.2 m, and below they are all alike. The hoop can be carved, shot and brought down. `tools/make_hoop_web.py` made it, with Blender's Python module.

On a web, each of her feet holds on to a single thread. It reaches over in the same arc as for a wall, and takes the thread that the arc passes closest to, if that is less than 75 cm off. So gaps can be about one and a half metres wide. From then on the foot stays on the thread wherever that goes. Her weight of about two tonnes hangs on those threads, shared out over her feet, and as her body is above the web, the upper feet pull at it and the lower ones push. So it sags and sways under her, and she goes along with it. Cut the threads and she falls. She climbs onto a web from the ground by herself, like up a wall. While she holds on to one, her legs don't bump into its threads. Once she has come loose, they catch her like anything else. That is in `spider/web.rs` and the engine's `strings/climbers.rs`.

**20, snow and sand.** A field of snow on one side and a strip of beach on the other, with solid blocks of both behind them, and a sandcastle. Footprints stay crisp in the snow and round out in the sand. How well anything takes prints is its *imprintability*, from 0 to 1, which you can change with a right click in the Linux app, or [in Blender](docs/blender-naming.md#prints). `tools/make_snow_and_sand.py` made it.

**The spiderCreature.** The first enemy, a black widow with a long human neck, a face with eight eyes, red lips and white fangs. The `Enemies` menu of [DungeonBuilder](tools/dungeon_builder.py) generates it, in a level or on its own, and exports it as a GLB file. It has 61 rigid parts with balls in sockets between the sections of its legs and neck, each with a grid of its own. `assets/blender/spider creature.blend` has it, and `assets/blender/spiderCreature.glb` is an export. It comes with an armature: 47 bones that follow the sliders, one for each part that turns at a joint, while eyes, lips and teeth sit on the head's. Nothing is skinned, so the parts stay rigid and carvable. Their names end in `.L` and `.R`, so Blender can mirror a pose. The .blend file is from before there were bones: `Add Armature` in the panel gives it some. `Export as GLB` saves the pose it is in, and any animation. In the game she walks by herself, see scene 16, and animations aren't played yet.

There are two kinds of water, and each scene has one of them. `water-simple` follows a few rules and is cheap enough for tanks on skyscrapers. No scene of the game has it at the moment, but [your own can](docs/blender-naming.md). All that have water use `water-complex`, which is a simulation.

**Simple water** is made of cells of 1 m, each more or less full. Only cells that can change are worked on, 30 times a second: water falls if there is room below, or else spreads into emptier cells beside it. Only pressure pushes it up: a few times a second, moving water is followed to all the full cells it is connected to, and where that has several surfaces, water goes from the higher ones to the lower ones, as fast as the narrowest part on the way lets it through. The surface is drawn as a smooth mesh around the cells. Water that bursts out of a hole under pressure leaves the grid as drops with a speed of their own, so it makes a jet, longer the deeper the hole is. Where drops land, their water goes back into the grid. Cells with nowhere to go sleep until the water next to them moves or something near them breaks, so a full tank costs nothing. Deeper water pours out faster. When there is too much moving water to handle, it slows down instead of the game. Falling tanks hold their water, and spill it over the rim when they tilt. Other moving pieces don't push it, and its weight doesn't count. Thin puddles dry up, and floods drain away about 45 m past the buildings.

**Complex water** is simulated with a method called FLIP: particles carry the water and its momentum, and a grid works out the pressure that keeps it from being squeezed. Jets, waves and levelling follow from that without any rules. It comes to rest and then costs nothing. Only the parts of the grid close to water are worked on, including the walls there, so a scene costs as much as the water in it and not as its size. That grid can have 1.3 million cells. Floods run off a little past the buildings.

The graphics chip does the work, on the same WebGPU device that draws the game: the walls go over whenever something breaks or moves, and the shape of the water and its pressure come back a few frames later. The next steps don't wait for that, or the water would play in slow motion. If the chip can't do it, the processor does, and the game says so on screen. `crates/sdfengine-core/src/flip/water.wgsl` repeats the steps in `crates/sdfengine-core/src/flip.rs` one by one, so change both together. The line at the top of the screen tells how much of the processor's time each step takes, and how many steps it manages per second. It should be 30, which leaves 33 ms for each. It also names the graphics chip, in case a computer has two and the browser picked the slow one. When there is too much water for the processor, the water slows down, and not everything else.

Every scene is on platforms over an ocean planet, with a sun, a planet with rings and two moons in the sky. Each of those is a sphere (and the rings a disc) on an orbit of its own, and goes all the way around: a day takes 7 minutes. They cover each other and throw shadows on each other, and so does the planet we are on, whose shadow is between the ringed planet and the moons in size. The usual numbers for all that are in `src/sky_settings.rs`, and the panel can change them: the size, period, orbit angle, offset and phase of each body, how long 24 hours take, the hour at which a scene starts, and the clouds. Phases count from 00:00 on the first day. Of those there are two types, painted ones and soft ones, each with a size, a number and a height range.

Whatever falls off a platform vanishes in the ocean, 210 m below, and leaves a few rings of ripples there.

None of it is a mesh. A shader works out for each pixel what its ray hits, only where nothing hides the sky. The same shader keeps a small picture of the whole sky up to date, a sixteenth per frame, for mirrors and water, with the soft light for matte surfaces in its last rows. The sun is the light that throws shadows. It takes its colour from the hour, and so does its halo, which turns from blue to red while it goes down from 15 degrees to the horizon. It fades in an eclipse, and at night the brightest planet or moon takes over. A scene with [a sun from Blender](docs/blender-naming.md#lights) is lit by that instead, though the sky moves on behind it.

Hard impacts crack pieces too. When something hits at more than 10 m/s in one spot, the piece snaps along a jagged plane that runs from the hit along the contact normal, as squarely as it can across the piece's long side. Hits spread along most of its length need 25 m/s. The constants are at the top of `crates/sdfengine-core/src/physics.rs`.

The physics keeps a list of things worth showing: glass broken by a ball, cracks and heavy landings. Each becomes a puff of dust, moved on the CPU. Dust stays out of the same grids as everything else. Bursts of loose chunks fly off as well.

**Loose chunks** are small solids with six uneven sides that tumble, bounce, come to rest and shrink away after 4 to 7 seconds. They look like the inside of what broke: its colour or material, images included. Its substance decides their shape, so glass gives flat shards, wood gives splinters, and concrete and stone give lumps. Its inside surface decides the edges: smooth ones are rounded, jagged ones are pointed, and all others are sharp. A hit makes one for each square metre of surface that it lays open, but at least 5 and at most 20 for each object. The lightsaber and the laser beam make none. The physics doesn't feel them. The numbers are at the top of `crates/sdfengine-core/src/chunks.rs`.

What the panel changes starts out as in `Settings::default` in `src/settings.rs`. Other things worth tuning are constants at the top of each file, such as `MAX_DUST` in `crates/sdfengine-core/src/particles.rs` and `PIVOT_DISTANCE` in `src/camera.rs`. Setting `PIVOT_DISTANCE` above zero makes the camera orbit a point that far ahead instead of turning on the spot.

## Building

```
cargo test
trunk serve
```

`cargo test -p sdfengine-core -p sdfengine-characters` tests only the engine and the characters. That doesn't have to compile Bevy, so it is much quicker to start. Use `--features gpu` to also compare the water on the graphics chip with that on the processor, on any computer with a graphics driver.

`cargo run --release -p sdfengine-core --example collapse` brings down the skyscraper without drawing it, and times the physics. Run it before and after a change to the physics to see whether collapses still run smoothly and the rubble still comes to rest.

`cargo run --release -p sdfengine-core --example same -- one.glb other.glb` tells whether the game sees the same in two scenes, for example before and after a trip through Blender.

`cargo run --release -p sdfengine-core --example siege` does the same for the castle: it throws stones at it, and tells how many hits it takes to break through at each height. Add `-- 0.3` to try another friction.

### On Linux

The game also runs as a normal program, without a browser. It opens a Wayland window where the desktop uses Wayland, and an X11 window elsewhere:

```
cargo run --release
```

Building needs [Rust](https://rustup.rs) (on Arch, the package `rustup` or `rust`) and a C linker, but no Wayland or X11 packages. Running needs a Vulkan driver, and the Wayland libraries that a Wayland desktop already has. On Arch or Omarchy, this installs whatever is missing:

```
sudo pacman -S --needed base-devel wayland libxkbcommon vulkan-icd-loader
```

The driver itself comes with `nvidia-utils`, `vulkan-radeon` or `vulkan-intel`. To try X11 on a Wayland desktop, run `env -u WAYLAND_DISPLAY cargo run --release`.

GitHub Actions tests and builds every pull request, and publishes `main` to GitHub Pages. This needs Settings > Pages > Source set to "GitHub Actions".
