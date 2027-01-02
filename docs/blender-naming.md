# Naming objects in Blender

An object's name says what the game does with it. Put one of these endings in the name:

| Name | Example | Seen | Solid | Carvable |
| --- | --- | --- | --- | --- |
| no ending | `tree` | yes | no | no |
| `-colvis` | `ground-colvis` | yes | yes | no |
| `-col` | `edge-col` | no | yes | no |
| `<shape>-sdf` | `tower-cuboid-sdf` | yes | yes | yes |
| `-water-simple` | `tank-water-simple` | as water | no | no |
| `-water-complex` | `tank-water-complex` | as water | no | no |
| `-water-source` | `spring-water-source` | only its water | no | no |
| `-water-remover` | `pit-water-remover` | no | no | no |
| `-fluid-simple`, `-fluid-complex` | `honey-fluid-complex` | as water, for now | no | no |
| `-snow`, `-sand` | `garden-snow`, `beach-sand` | as snow or sand | no | by feet and bodies |
| `-string` | `web-spokes-string` | as threads | as threads | yes |
| `<shape>-sdf-col` | `tip-cone-sdf-col` | no | yes | yes |

`-colvis` and `-col` objects never move, except for [doors](#doors) and `-colvis` objects that are [parented to something carvable](#parented-objects), and can't be destroyed. Balls shatter on them. An `-sdf` object is always solid. Add `-col` to make it invisible. `-colvis` changes nothing, because it is seen anyway. It falls if nothing holds it up.

## Buildings

Carvable objects that touch are joined, and hold each other up. `tools/make_skyscraper.py` builds a skyscraper this way, and the [SDFify addon](../tools/sdfify/README.md#skyscrapers) adds one to a scene in Blender.

- **Columns** are concrete objects at least as tall as they are wide. They carry the building, together with the glass.
- **Slabs** are flatter concrete objects, such as floors. They tie the columns together.
- **Glass** is any carvable object that isn't concrete. It carries a little too: a building whose columns are all cut through can hang on its glass near the top, but not lower down. If it is at least 4 m thick every way, it is a solid tower instead, and carries things like a column.

All of them act as one structure until carving separates them. Whatever is cut off falls, as one piece until it lands. The building also gives way once too little is left at some height to carry what is above it. Where two objects overlap, columns go before anything flatter, and otherwise the bigger one takes up the space.

To keep two touching objects apart, switch off a side of either with the [custom properties](#custom-properties) `bond_left`, `bond_right`, `bond_front`, `bond_back`, `bond_top` and `bond_bottom`:

- **They still touch.** One rests on the other, and can slide or topple off.
- **Sides belong to the object** and turn with it: left and right are its own -X and +X, front and back its -Y and +Y, bottom and top its -Z and +Z. Those are the sides that Blender's views show if the object isn't rotated.
- **One side is enough.** There is no bond if either of the two has the side that faces the other switched off.
- **An object that goes right through another**, such as a pillar through a floor, touches it with all sides that the other sticks out of. Switch all of those off to part them.
- **Every other object stays joined.** A wall without a bond to the wall beside it can still be held by the floor.
- **Weight on a side that isn't joined isn't counted** when the game works out whether the building below can still stand.

## Parented objects

Parent an object to a carvable one (Ctrl+P > Object), and it stays attached to that. It moves along when that falls, topples or swings. This works for two kinds:

- **Ordinary objects** (no ending), such as leaves on a branch. They are only drawn, so they need no closed mesh.
- **`-colvis` objects**, such as a lamp on a wall. They stay solid and can't be destroyed. The mesh has to be closed, or the game says so and only draws it.

Some details:

- **If the carvable object breaks,** each child stays with the fragment that it touches, or the nearest one if it touches none. One child is never split, so make a separate object of whatever should be able to go another way, such as the leaves of each twig.
- **If the material right there is shot away,** an ordinary child disappears with it. A `-colvis` comes loose and falls.
- **The nearest carvable parent counts,** with any ordinary objects or empties between the two.
- **`-col` children stay where they are,** and so does anything whose parents aren't carvable.
- **Carvable children** aren't affected: they are joined to what they touch, whatever they are parented to. See [Buildings](#buildings).
- **A `-colvis` holds up nothing** and stops shots. It has weight, that of concrete unless its material or `density` says otherwise. If it's thin, give it a small `cell_size` so that its collider has the right shape.

## Planted in the ground

Sink a carvable object more than half a metre into the ground, and it is planted there like a post. It needs no neighbours for that. It stays until it is cut or broken off, and then the stump stays.

- **Any shape**, `mesh-sdf` too, and any indestructible object (`-col` or `-colvis`), not just the ground. What counts is how deep its material goes, so a round bottom has to be sunk a bit further than a flat one.
- **To leave it loose**, switch off the side that faces the ground, usually `bond_bottom`. In a building, that object then doesn't hold the others up either.
- **An object that only stands on the ground** can still be knocked over, unless it is joined to others.

## Dry-stacked walls

Give carvable objects the custom property `friction`, and they are blocks that lie on each other without being joined. Only weight and friction hold them. Lay them so that their flat sides touch, and each across the gap between two blocks below. What isn't held up falls when the scene starts. The blocks don't have to be boxes: wedge-shaped ones make round towers. The [SDFify addon](../tools/sdfify/README.md#castles) builds a whole castle. `assets/blender/scene03-castle-wall.blend` is a castle built this way, from instances of one block.

## Doors

Give a carvable object, or a collider (`-colvis` or `-col`), the custom property `hinge`, and it is a door. The value is the side it hangs by, `left` or `right`, as Blender's front view shows it if the object isn't turned.

- **It hangs on what is next to that side**, up to half a metre away: another carvable object, or an indestructible one. If there is nothing, it is an ordinary object and falls.
- **It opens towards its own back** (+Y), up to 110 degrees, and never towards the front. Leave room there.
- **Keep it off the ground** and off other things, by about 0.1 m, or it rubs.
- **It isn't joined to anything else**, whatever it touches. In an opening made with `sub`, make it an `inset`, or it is cut away as well.
- **If it breaks**, the bits on the side of the hinge still hang. A hard blow tears it off.
- **A collider can't be broken** or torn off, only pushed, and it falls if what it hangs on is gone. It has to be a closed mesh. The material says how heavy it is: one with `iron` in its name is ten times as heavy as wood.
- **`hinge_friction` makes it hard to turn.** It is the push it takes 1 m from the hinge, as a multiple of the door's weight. 0.02 if left out, and 30 for the iron doors of the castle, which take about five stones from the trebuchet to open.

## Holes and windows

Add `sub` to the name of a carvable object, such as `shaft-cuboid-sdf-sub` or `arch-mesh-sdf-sub`, to subtract it: its space is left empty in every carvable object that it overlaps. It isn't drawn itself. This is how to make something hollow.

Add `inset` instead, such as `window-cuboid-sdf-inset`, to set an object into others: its shape is cut out of everything carvable that it overlaps, whatever the sizes, and it fills the hole itself.

- **`sub` doesn't cut an `inset`.** So a thin pane can be set into a hole that goes through a thick wall. Make it just as big as the hole or a little bigger, so that it touches the wall.
- **Two insets that overlap:** the smaller one is set into the bigger one, like glass into a frame.
- **It is joined to what it is set into**, like everything else that touches. In a wall of loose blocks with `friction`, it becomes one of the blocks, with the same friction, unless it has its own.
- **Loose blocks above a hole** fall when the scene starts, if nothing holds them up any more.

## Water

An object with `water` in its name is a space that is full of water when the scene starts. The mesh can be any convex shape. Water only fills what is left open, so let it reach a little into the walls around it. Put it in something, or it runs off at once. Walls at least one of its cells thick, on whole cells, hold it best.

There are two kinds:

| | `water-simple` | `water-complex` |
| --- | --- | --- |
| How it moves | by a few rules, from cell to cell | as a real simulation, with weight and momentum |
| Pushes on things, and is pushed by them | no | yes |
| Cells | always 1 m | 1 m, or as the custom property `cell_size` says |
| Good for | big scenes, up to 12 million cells | small scenes, up to 1.3 million cells |
| Runs on | the processor | the graphics chip, if the browser has WebGPU |
| Example | `crates/sdfengine-core/tests/data/roof-tanks.glb` | `tools/make_small_tanks.py` |

Those cells have to hold the water and everything carvable around it. `water` alone means `water-complex`. A scene can have one kind: if objects ask for both, the first counts and the game says so.

## Water sources and removers

A **source** keeps pouring water into the scene, for springs, streams and fountains. Any object can be one: give it the custom property `water_source`, in litres per minute. It stays what it is otherwise. If it should be only a place where water comes from, end its name in `-water-source`. Then it isn't there itself, and gives 1000 litres per minute unless `water_source` says otherwise.

- **Water comes out all over the surface**, along its normals. The object can have any shape, also a flat one. Where something is in the way, such as the ground below it, more comes out elsewhere.
- **For a jet or a spout**, set `water_side` to one side: `top`, `bottom`, `left`, `right`, `front` or `back`. Then all the water leaves straight from there. Sides are in the object's own directions, so turn it to aim.
- **`water_speed`** is how fast it comes out, in metres per second. Upwards, 3 m/s gets it about half a metre high, and 6 m/s nearly 2 m. If the surface is too small for that much water at that speed, it comes out faster.
- **A carvable source can be destroyed.** Where its surface is cut away, no more water comes. If the object falls, its water goes along.

A **remover** takes away all water that touches its surface. End the name in `-water-remover`. It can have any shape, also a flat or an open one. It isn't seen and never moves. Put one wherever the water should end, such as far below a waterfall. Without one, water collects until there are 150000 more particles than at the start, and then the sources wait. Water that gets too far from everything vanishes as well.

- **Only with complex water.** Both do nothing in a scene with `water-simple`.
- **Small cells matter.** A particle of water is an eighth of a cell, so 1000 litres per minute are 133 particles a second in cells of 0.1 m, but only one in cells of 0.5 m, which drips. In a scene with a source, cells are 0.1 m unless `water_cell_size` of the scene or `cell_size` of an object with water in its name says otherwise.
- **Small cells don't reach far.** 1.3 million of them are about 13 x 10 x 10 m at 0.1 m. In a bigger scene, the water is simulated as far around the sources and removers as that goes.
- **Thin water looks lumpy.** Let streams run in a channel, so that they are at least about one cell deep. Its walls should be at least one cell thick, better two.
- **Example:** `tools/make_water_island.py`.

## Snow and sand

A box with `snow` or `sand` in its name is a soft layer of that. Everything goes right through it to what is below, and leaves its shape in it: boots one print for each step, with a rim, and anything else that moves, such as a fallen ragdoll or rubble, the space it takes up. A thin layer of packed snow stays at the bottom.

- **Prints round out in sand:** steep sides slide down and edges get round within a few seconds, until only a dent is left. How much is up to [`imprint`](#prints), which is 1 for snow and 0.3 for sand if left out.
- **Lay it on something solid**, such as the ground. It doesn't hold anything up and doesn't fall.
- **It has to be a plain box**, but it can be turned, and lie on a slope. For stairs, put one on each step.
- **The colour** is the Base Color of its material. Its other settings don't count.
- **`cell_size`** is 0.025 m if left out, and doesn't follow that of the scene. Prints get blurry above 0.03. Snow that nobody touched takes next to no memory. All of it trodden down, 20 x 20 m that is 0.2 m deep takes about 40 MB.
- **Shots and the lightsaber** do nothing to it, and it never fills up again.
- **Solid blocks** of snow and sand are carvable objects with that [substance](#prints), and not layers.
- **Examples:** `tools/make_snow_garden.py` and `tools/make_snow_and_sand.py`.

## Other fluids

`fluid` in a name means exactly the same as `water`, also with `-simple` and `-complex`. What the space is full of is up to the custom property `fluid`:

| `fluid` | `viscosity` | `density` |
| --- | --- | --- |
| `water` | 1 | 1 |
| `oil` | 100 | 0.9 |
| `honey` | 5000 | 1.4 |
| `lava` | 100000 | 2.7 |

- **`viscosity`** is how many times thicker than water the fluid is. Water is about 1 mPa·s, so numbers in mPa·s from a table can be used as they are.
- **`density`** is how many times heavier than water it is. Heavier fluids will push harder on walls.
- **To make your own**, start from the closest name and add `viscosity` or `density`. They replace the numbers in the table. Without a name, they start from water.
- **One fluid per scene.** If objects ask for different ones, the first counts and the game says so. Objects that ask for none get the same fluid.

**Not working yet:** the game reads and checks these three, but every fluid still flows, weighs and looks like water. It says so when a scene asks for another one.

## Custom properties

Names say what an object is. Custom properties say how it behaves. Add them in Blender under Object Properties (orange square) > Custom Properties > New, then click the cog to set the type and name. Tick Custom Properties under Include when you export.

| Property | On | Type | Means |
| --- | --- | --- | --- |
| `cell_size` | carvable objects | Float | Distance between the points of its carving grid, in metres. If left out, see [the order below](#which-cell-size-counts). |
| `cell_size` | strings | Float | Distance between the points that a thread bends at, in metres. 0.25 if left out. |
| `cell_size` | snow and sand | Float | Distance between the points of its grid, in metres. 0.025 if left out. |
| `cell_size` | complex water | Float | Size of the cells it is simulated in, in metres. 1 if left out. |
| `strength` | carvable objects | Float | How much it can carry before it breaks, in any direction, as the height in metres of a pillar that would crush its own base. 14000 for concrete and 350 for glass if left out. Small things need much less to break nicely, such as 300. |
| `crumble` | carvable objects | Float | How it breaks, from 0 to 1. At 0 it is one clean break into big pieces, and at 1 it falls apart into many small ones. 0.4 for concrete and 0.7 for glass if left out. More pieces take more time to compute. |
| `elastic` | carvable objects | Float | Makes it stretch and wobble like jelly, and says how hard that is, in kilopascals, from 5 to 5000. See [Elastic objects](#elastic-objects). |
| `tears_at` | elastic objects, strings | Float | It tears where it is stretched to this many times its length, from 1.1 to 10. 2.2 if left out, and 3 for strings. |
| `string_diameter` | strings | Float | How thick the threads are, in metres, from 0.002 to 1. 0.03 if left out. |
| `string_slack` | strings | Float | How much longer a thread is than the way between its ends, as a share of that, from -0.5 to 3. Below 0 it is pulled tight. -0.06 if left out. |
| `stickiness` | strings | Float | How hard something has to be pulled to come off a metre of thread, in newtons, from 0 to 100000. 0 if left out, which is not sticky. |
| `flex` | elastic objects | Float | From rigid to floppy, 0 to 1: how far any part can be knocked from where it would be if the object were rigid, as a share of its longest side. 0.3 if left out. |
| `flammable` | carvable objects, visual objects parented to them | Float | How fast it [burns](#fire), from 0 to 20. 1 for wood and 0 for everything else if left out, and 0 never burns. |
| `density` | carvable objects | Float | How many times heavier than water it is. 2.38 for concrete and glass, 0.71 for wood, 7.62 for iron, 0.4 for snow and 1.79 for sand if left out. |
| `breaks_like` | carvable objects | String | What it breaks like and is made of, whatever its material is called: `concrete`, `stone` (the same), `glass`, `wood`, `iron`, `snow` or `sand`. |
| `substance` | carvable objects, strings | String | The name of a [substance](#substances), which has all of these at once. |
| `friction` | carvable objects | Float | Makes it a loose block of a [dry-stacked wall](#dry-stacked-walls), from 0 to 5: the push it takes to slide it, as a share of the weight on it. 0.6 is rough stone and 0.2 is slippery. If left out, it is joined to what it touches. |
| `surface_friction` | carvable objects | Float | How well things and feet hold on to its surface, from 0 to 5. 0.6 if left out, and 0.05 for [ice](#ice). It doesn't make it a loose block. Loose blocks have `friction` instead. |
| `imprint` | carvable objects, snow and sand | Float | How well feet and whatever falls on it leave [prints](#prints), from 0 for none to 1 for crisp ones. 1 for snow, 0.3 for sand and 0 for everything else if left out. |
| `hinge` | carvable objects, colliders | String | Makes it a [door](#doors) that hangs by its `left` or `right` side. |
| `hinge_friction` | doors | Float | How hard it is to turn, from 0 to 1000. 0.02 if left out. See [Doors](#doors). |
| `surface` | carvable objects | String | [How smooth or faceted](#smooth-or-faceted) it looks: `smooth`, `flat` or `faceted`. `smooth` if left out. |
| `inside_surface` | carvable objects | String | The same where it is cut or broken, which can also be `chiselled` or `jagged`. Like `surface` if left out. |
| `inside_material` | carvable objects | String | The name of the material [on the inside](#the-inside), such as `concrete`. |
| `inside_color` | carvable objects | Float Array, 3 long, or a colour | Its Base Color. Grey if left out. |
| `bond_left`, `bond_right`, `bond_front`, `bond_back`, `bond_top`, `bond_bottom` | carvable objects | Boolean | Whether that side is joined to what it touches. On if left out. See [Buildings](#buildings). No effect on blocks with `friction`. |
| `water_source` | any object | Float | Makes it a [water source](#water-sources-and-removers) of this many litres per minute. |
| `water_speed` | water sources | Float | How fast the water comes out, from 0.1 to 30 metres per second. As slowly as it can, but at least 0.5, if left out. |
| `water_side` | water sources | String | Where it comes out: `all` for the whole surface, along the normals, or one side: `top`, `bottom`, `left`, `right`, `front` or `back`. `all` if left out. |
| `fluid` | water | String | What it is: `water`, `oil`, `honey` or `lava`. Water if left out. No effect yet. |
| `viscosity` | water | Float | How many times thicker than water. That of the `fluid` if left out. No effect yet. |
| `density` | water | Float | How many times heavier than water. That of the `fluid` if left out. No effect yet. |

- **Smaller cells** show finer edges, make smaller holes come out rounder, and let smaller bits break off. Half the size takes 8 times the memory. An object that asks for too much gets the smallest cells that fit, and the game says so.
- **Rough estimate:** a cell size of about 1/20 of the object's shortest side looks good.
- **Something like steel:** a `strength` of 200000 and a `crumble` of 0.
- **Water:** all the complex water of a scene gets the same cells, those of the last object that names a size.
- **On the object:** add properties to the object itself, not to its mesh or material.

### Elastic objects

With an `elastic` above 0, an object is not rigid: it sags, wobbles, bulges under a crate, and springs back. It can be shot and sliced like everything else, and tears where it is stretched too far.

- **How stiff:** 60 is a wobbly jelly for a cube of 2 m, and 400 is like soft rubber. Smaller things need less to wobble as much: half the size takes half the number.
- **From rigid to floppy:** `flex` limits how far a hard blow can bend it. At 0 it keeps its shape, at 0.1 it only quivers, at 0.3 a stone from the trebuchet leaves a deep dent for a moment, and at 1 it is thrown about like a wet cloth. Small wobbles are the same with any but the lowest. What hangs from something unbreakable isn't limited by this.
- **How far it stretches:** `tears_at` is a multiple of its length. At 1.3 it comes apart easily, and at 3 it is hard to tear.
- **What holds it:** any part of it that is inside something unbreakable (`-col` or `-colvis`) stays there. That is how to hang something up. It isn't joined to anything else.
- **Weight:** as heavy as water if `density` is left out.
- **Cell size:** `cell_size` sets how fine the cuts are, and 1/40 of its size is good. It gets coarser cells if that would make more than 150,000 of them.
- **Carvable leaves** burn as a whole too, if their material has one of those names for leaves and they are at most 2 cells thick. That is much faster than cell by cell. As long as they hang on something, nothing bumps into them.
- **On a substance** it works like the other properties: `{"jelly": {"elastic": 60, "tears_at": 2.2, "cell_size": 0.05}}`.
- **Not yet:** water, snow, fire and the patchGun do nothing to it, and `strength`, `crumble`, `friction` and `hinge` have no effect. It looks like jelly in the Base Color of its material, whatever else that has. Each one of 1,000 lattice cells takes about 2 ms of a step while it moves, so about four can wobble at a time. Those that lie still cost nothing.

### Strings and webs

An object whose name ends in `-string` is made of stretchy threads: each of its edges is one. Model it from vertices and edges, without faces. The game puts more points into each edge, so two vertices are enough for a thread that hangs in an arc.

- **Exporting:** with [SDFify](../tools/sdfify/README.md#strings) the edges are in the file, whichever export you use. Without it, tick Loose Edges under Data > Mesh in Blender's own glTF export, or they are left out.
- **On a substance** it works like the other properties. `tears_at` only counts together with `elastic`: `{"rope": {"string_diameter": 0.05, "string_slack": 0.1, "elastic": 5000, "tears_at": 1.5}}`.
- **Where threads meet** at a vertex, they are bound together. That goes for two objects as well, if their vertices are in the same place. So a web can have thick threads outwards in one object, and thin ones around in another. Threads that just cross go past each other.
- **What holds them:** whatever a vertex touches or is inside of, within 5 cm: `-col`, `-colvis`, the ground, or something carvable. If that breaks off, falls or is shot away there, the thread goes along or comes loose.
- **How they hang:** with a `string_slack` of 0.1 a thread is a tenth longer than it needs to be and sags like a clothesline. At -0.06 it is tight, and springs back when it is cut.
- **How strong they are:** `elastic` is how hard they are to stretch, in kilopascals, up to 5000. 4000 if left out. They snap at `tears_at`, thread by thread. Thicker ones carry more.
- **Stickiness:** with a `stickiness` above 0, whatever touches a thread hangs on to it: crates, debris, ragdolls, the ground, and whoever walks. It is the force that pulls something off a metre of thread, in newtons. Only the edge of what sticks holds at any time, so it has to be far more than what hangs there weighs: at 10000 a web catches a crate of 0.8 m, which weighs 2400 N, and at 4000 that peels off again. Where the threads are so far apart that only one or two touch somebody, as in scene 19, they need about 80000. People who walk come off at 0.3 of that, so they can struggle out, and spiders never stick. Real webs are sticky around and dry from the middle outwards, for which those have to be two objects.
- **Cutting:** blades and shots cut them in two, and what takes a wide bite out of something takes that much of the thread. What holds on to nothing any more falls.
- **Not yet:** threads don't bump into each other. Water, fire, the fireball and the patchGun do nothing to them, and the gingerbread men walk through them.

### Fire

Fireballs set fire to anything with a `flammable` above 0, and only blacken everything else. It spreads over the surface, then inwards, until nothing is left.

- **Wood** has 1. An object at 2 burns twice as fast, and one at 0.5 half as fast.
- **Leaves** that are [parented to something carvable](#parented-objects) burn as a whole, together with what they hang on or by themselves. If `flammable` is left out, the name of their material decides: 0.5 for `leaf`, `leaves`, `foliage` and `needles`, 1 for `wood` and `bark`.
- **On a substance** it works like the other properties: `{"straw": {"breaks_like": "wood", "flammable": 4}}`.
- **Unbreakable things** never burn.
- **Smaller cells** each burn away sooner, but there are more of them, so the whole object takes longer.

### Prints

`imprint` says how well something takes prints of feet, and dents from what falls on it or is thrown at it. Carvable objects made of `snow` or `sand` have it from the start, and any other can get it: `{"clay": {"strength": 400, "imprint": 0.6}}`.

- **From 0 to 1:** nothing shows at 0. At 1, as in snow, prints are deep and crisp and stay as they are. In between they are rounder, and below 0.33 also shallower. In layers they round out as time goes by, and on solid objects they are round at once.
- **Nothing digs itself in:** a foot goes 5 cm deep at most, however often it comes down on the same spot. Dents are up to 12 cm deep, for fast and heavy things.
- **Finer cells:** the game gives such objects cells of 3.5 cm by itself, as coarser ones can't show a print. Above 2.5 cubic metres they get coarser again, so prints get blurry on big blocks. For a big field, use a [layer](#snow-and-sand), or several blocks.
- **Not yet:** nothing is pushed up around prints on solid objects, and elastic things take none.
- **Example:** `tools/make_snow_and_sand.py`.

### Ice

Give a carvable object the custom property `surface_friction` with a low number, and things slide on it. SDFify has a ready-made substance Ice with 0.05.

- **Of two things that touch, the more slippery one counts.** So a crate slides on ice, and so does a block of ice on concrete. At 0 there is no friction at all.
- **Feet** lose both their friction and their grip there, by the same share. Somebody who starts to run on ice hardly gets anywhere at first, and glides on for a long way after they stop. A push sends them further too.
- **On a substance** it works like the other properties: `{"ice": {"breaks_like": "glass", "density": 0.92, "surface_friction": 0.05}}`.
- **More than 0.6** makes no difference to feet, and only to things that touch something else with as much.
- **The spiderCreature** slips like that too. Pushed on an icy floor she slides far, and on icy walls and ceilings the slightest push tears her off.
- **Not yet:** the enemies walk on it as on anything else. Colliders (`-col`) and elastic things have no `surface_friction`.

### Which cell size counts

For a carvable object, the first of these that is set:

1. `cell_size` of the object itself.
2. `cell_size` of its [substance](#substances).
3. `cell_size` of [the scene](#settings-of-the-whole-scene).
4. 0.5 m.

**Small pieces get finer cells when a blade cuts them,** whatever their cell size is. The lightsaber and the laser beam can't cut a slot narrower than a cell, and tiny bits turn to dust. So a piece that is less than 8 cells across at its thinnest first gets cells of 1/2, 1/4 or 1/8 the size. They never get smaller than 0.025 m that way, and pieces that would need more than 12,000 grid points stay as they are.

### Substances

A **material** is what something looks like. A **substance** is how it behaves: how strong and heavy it is, how it breaks, and which materials it has outside and inside. Without one, an object behaves as the [name of its material](#concrete-stone-wood-iron-and-glass) says.

You can define as many as you like, and many objects can share one. [SDFify](../tools/sdfify/README.md#substances) has buttons for all this. In the file, it looks like this:

- **The scene** has a custom property `substances`, with a name for each and its properties:

      {"toffee": {"breaks_like": "glass", "strength": 900, "crumble": 0.2, "density": 1.3,
                  "inside_surface": "jagged", "inside_material": "caramel", "inside_color": [0.5, 0.2, 0.05]}}

- **An object** has a custom property `substance` with one of those names. Capitals don't matter.
- **Any custom property of carvable objects** can be in a substance. The usual ones are `breaks_like`, `strength`, `crumble`, `density`, `flammable`, `friction`, `surface_friction`, `imprint`, `cell_size`, `surface`, `inside_surface`, `inside_material` and `inside_color`.
- **What an object says itself** counts for more than its substance.
- **`breaks_like` decides what no number does:** the shape of cuts, and whether it can carry a building. Glass can't, unless it is very thick. It also fills in the numbers you leave out. If it is left out, the name of the material decides.
- **`material`** is the name of the material outside. The game takes that from the object's faces, so this is only a note for SDFify.
- **`concrete`, `stone`, `glass`, `wood`, `iron`, `snow` and `sand`** are there without being defined.
- **`strength` is relative to weight,** because it is the height of a pillar. Something twice as heavy with the same `strength` holds up just as high a tower of itself.
- **Fluids** can't have one yet.

### Smooth or faceted

`surface` decides what a carvable object looks like where its surface isn't a plain side of a box or cylinder, such as on a mesh. `inside_surface` does the same for holes and breaks. So a ball can be `smooth` outside and shatter `jagged`.

| Value | Looks like | Changes |
| --- | --- | --- |
| `smooth` | Light rolls over it. Good for round and worn things. Breaks have the shape that comes with the material. | |
| `flat` | Each cell of the grid is lit as if it were flat. Outlines stay smooth. | only the light |
| `faceted` | Made of flat triangles about the size of a cell. Outlines and shadows have corners too. | the drawing |
| `chiselled` | Cuts and cracks have big flat sides that meet in edges, whatever the material. | the shape of cuts, and so what they knock loose |
| `jagged` | Cuts and cracks have pointed teeth, whatever the material. | the same |

- **`chiselled` and `jagged` are for the inside.** If `surface` is one of these, it counts for the inside, and the outside is smooth.
- **Glass** breaks jagged anyway, unless its inside is `chiselled`.
- **Where the two meet,** one fades into the other over half a cell.
- **Size of the facets:** `flat` and `faceted` follow the `cell_size`. Bigger cells give bigger facets. Those of `chiselled` are about 2 m, in holes of 3 m in radius.
- **Small holes,** such as those of the autoRifle, stay round with `chiselled` and `jagged`. The grid can't show their sides.

`tools/make_small_tanks.py` uses the first three, and `assets/blender/scene03-castle-wall.blend` uses `friction`.

## Settings of the whole scene

Some settings belong to the scene itself and not to an object. The [SDFify addon](../tools/sdfify/README.md#scene-settings) has them under Scene Settings. Without it, add them as custom properties: Scene Properties (cone and spheres) > Custom Properties > New. Tick Custom Properties under Include when you export.

| Property | Type | Means |
| --- | --- | --- |
| `cell_size` | Float | Distance between the points of the carving grid, in metres, for every carvable object that has no `cell_size` of its own or from its [substance](#which-cell-size-counts). From 0.01 to 2, and 0.5 if left out. Water doesn't use it. |
| `fade_volume` | Float | Loose bits that broke off something and have less material than this shrink to nothing, in cubic metres. 2 if left out, and 0 keeps them all. |
| `fade_seconds` | Float | How long that takes, from 0.1 to 3600. 6 if left out. |
| `patch_radius` | Float | How far a patch of the patchGun spreads across a hole, in metres, from 0.5 to 20. 3 if left out, so patches are at most 6 m wide. Bigger holes take several shots. |
| `patch_depth` | Float | How deep a patch goes into a hole at most, in metres, from 0.5 to 20. This includes what sticks out of the wall. 2.2 if left out, which suits walls of 2 m. |

The game has a bigger `fade_volume` of its own for its castles and skyscrapers. Those count for as long as a scene doesn't set one.

## Lights

Blender's lights shine in the game too, with the same colour and strength. They need no ending in their names. SDFify's **Export for SDFengine** takes them along. With Blender's own glTF export, tick Punctual Lights under Include.

| Blender | In the game |
| --- | --- |
| Sun | Takes the place of the game's own sun: colour, strength and direction. Only its rotation counts, not where it is. A scene can have one. |
| Point | A lamp that shines in all directions |
| Spot | A lamp that shines in a cone, with its size and blend |
| Area | Doesn't work. A GLB can't hold it, so use a point or a spot instead |

- **A scene without a sun** keeps the game's own, which has a strength of about 2.7 in Blender's numbers. For a night, add a sun with a strength of 0.
- **The sky stays as it is,** and so does the soft light that comes from it. Blender's World settings aren't in the GLB.
- **Shadows** cost a lot, above all those of point lights. So only the four strongest lamps throw any, and the light of all others goes through walls. The custom property `shadows` on a light decides otherwise: tick it to have them, untick it to have none.
- **How far a lamp reaches** follows from its strength. Set a Custom Distance to make it stop sooner, which saves time.
- **Glass** doesn't mirror lamps.
- **A lamp stays where it is,** also if it is parented to something that falls.
- **Something that glows** (Emission) doesn't light up anything. Put a light beside it for that.

## Where the player starts

If the scene has a camera, the player starts there, looking the same way. Tick Cameras under Include when you export. If a file has several, the first one counts, which SDFify makes the active one.

## Carvable shapes

| Ending | Shape | Make it in Blender with | Works now |
| --- | --- | --- | --- |
| `cuboid-sdf` | Box, any proportions | Add > Mesh > Cube | yes |
| `cylinder-sdf` | Round column | Add > Mesh > Cylinder, 12 or more vertices | yes, if round and not oval |
| `mesh-sdf` | Anything else: a rock, a statue, a premade asset | anything that makes a closed mesh | yes |
| `cone-sdf`, `prism-sdf` | Cones, wedges, hexagons | Add > Mesh > Cone or Cylinder | yes, in the same way as `mesh-sdf` |

Use `cuboid-sdf` and `cylinder-sdf` where they fit. They keep perfectly sharp edges and get panes of glass or panels of concrete.

## Any mesh

`rock-mesh-sdf` is put in a box of cells, and each corner of a cell gets its distance to the surface. From then on it is carved, breaks and falls like everything else. The [SDFify addon](../tools/sdfify/README.md) sets all of this up in Blender, with a preview. `tools/make_odd_shapes.py` makes a scene of such objects.

- **Close the mesh.** Small gaps are mended, overlapping parts become one, and it doesn't matter if all normals point inwards. If there are many gaps, the game says so, and parts may be missing or filled in.
- **Avoid thin parts.** Anything thinner than two cells may break up or vanish. Leaves, railings and cloth won't work.
- **Edges and small features soften** by up to a cell. The outermost flat sides stay sharp if they are snapped to the cells.
- **The cells follow the object**, counted from its origin and turned along with it. So corners that you snap to a grid of the same size in Blender are kept exactly.
- **Set `cell_size`** to about 1/40 of the object's size. Half the size takes 8 times the memory, and the whole box around the object counts.
- **One material on the outside.** If there are several, the one that covers most of it is used.
- **It gives way to simple shapes** where they overlap, so sink a statue a little into its plinth to join the two.

## Rules for names

- Name the **object** (orange icon in the Outliner), not the mesh data inside it (green icon). In a GLB made by another tool, this is the *node* name.
- The rest of the name is yours. The endings also work in the middle or on their own: `cuboid-sdf`, `tower-cuboid-sdf` and `cuboid-sdf-north-tower` are all cuboids.
- Endings are whole words, so `column` is not a `-col`.
- The shape word comes directly before `sdf`, so `cone-hill-cuboid-sdf` is a cuboid. Use one `sdf` per object.
- Copies need no renaming. Blender's `.001` endings are ignored, so `tower-cuboid-sdf.001` is another cuboid.
- Capitals don't matter, and a space, `.` or `_` works in place of `-`.

## Colliders

- **Shape:** any mesh without dents or holes (convex), such as a box, ramp, pyramid or cylinder. Split anything else into convex parts, or put a few simple `-col` objects around an unmarked mesh.
- **Flat meshes** such as a ground plane are solid on the side they face, and count as 4 m thick behind it. Use a box for a thin platform that things can go under.
- **There is no ground unless you add one.** Whatever falls off the edge is gone, and a player who does comes back to where they started. The scenes of the game stand on hexagonal platforms, as thick as a quarter of their radius. `python3 tools/hexagon.py my-level.glb --radius 60` puts one in place of the object `ground-colvis` in an exported file.

## Materials

The game draws the materials that Blender puts in the GLB, on every object. It reads these inputs of the **Principled BSDF**, each as a number or as an image:

| Input | Notes |
| --- | --- |
| Base Color | |
| Metallic and Roughness | Smooth metal mirrors the sky and other buildings |
| Normal | Through a Normal Map node, with its strength |
| Emission | It glows, but doesn't light up other things. [Lights](#lights) do |
| Alpha | Makes the object see-through. On ordinary objects, it can also cut holes in leaves and fences |
| Transmission | Counts as see-through too, and as glass |

- **Nodes don't export.** Blender's exporter stores plain numbers and images. Patterns made of nodes, such as Noise Texture, have to be baked into images. [SDFify](../tools/sdfify/README.md)'s export does that by itself.
- **Images** have to be PNG or JPEG, inside the GLB. More than 1024 x 1024 pixels is shrunk to that, so save the download the trouble.

### Images on carvable objects

Something that can be cut open has no texture mapping, so images are laid on from three sides, and go on through the inside. Up stays up on walls.

- **Use images that repeat** without a seam, such as bricks, wood or rock. An image that was painted to fit one model, such as a face, won't line up.
- **Their size** follows the UV map: the game measures how many metres the image covers there on average. To set it yourself, give the object the custom property `texture_size`, the metres that one image covers. A material can say it too, with `tile_size`, a width and a height in metres. Without a UV map, it is 2 m.

Ordinary objects keep their own UV map.

### Concrete, stone, wood, iron and glass

If the name of the material contains one of these words, that is what a carvable object is made of, unless it has a [substance](#substances). It decides how heavy and strong it is, and how it breaks. Anything else is as strong as concrete.

If such a material has no images, the game also draws its own version, starting from the Base Color. Concrete is cast in panels, and stone is cut into blocks with dark gaps between them. Wood is upright planks with iron bands. Iron is plates with riveted straps. For iron, the word has to stand by itself, as in `old iron`. Glass has panes, is see-through where it is thin, and a mirror where it is many metres thick.

### Snow and sand as materials

A carvable object whose material is called `snow` or `sand`, as a word of its own, [behaves like that](#prints), and gets a pattern for it: lumps and glitter, or thin layers and grains.

### Coarse noise

A material with the word `noise` in its name, such as `coarse noise`, gets coarse spots from nearly black to pale, around its Base Color. The word has to stand by itself. It is meant for the inside of things, and is as strong as concrete on the outside. The towers in `tools/make_glass_towers.py` have it.

### The inside

Where something is cut or broken, its inside shows. That can be another material, on any carvable object. SDFify's Inside Material does all of this:

- `inside_material` is the custom property with the name of the material. If the GLB has a material of that name, that is what shows, images included. Blender only exports materials that some face uses, which SDFify takes care of.
- `inside_color` is its Base Color as three numbers, in case the material isn't in the file.

Glass with another inside isn't see-through: it is a pane in front of that. If both are left out, the inside is up to the outside: for glass a dark edge with a dull metallic sheen, a paler or rougher version of stone and concrete, and the same images.

## How a carvable shape is measured

- **Units:** 1 Blender unit is 1 metre. The exporter's default "+Y Up" setting handles the change of axes.
- **Size:** the bounds of the mesh, times the object's scale. It makes no difference whether you apply scale.
- **Axis:** cylinders run along the object's own Z axis, as Blender creates them. To lay one on its side, rotate the object.
- **Rotation:** rotate in Object Mode, and **don't apply the rotation** of cuboids and cylinders. Once applied, it is baked into the mesh and the game can no longer tell which way the shape was turned. For a `mesh-sdf` it only decides which way the cells run.
- **Origin:** can be anywhere. The shape is found from the mesh, not from the origin.
- **Detail:** the carving grid has a point every 0.5 m, or as `cell_size` says, and sizes round to whole cells. Avoid parts thinner than two cells. The longest side can be 500 m. Sides over 254 cells are built from several segments, which doesn't show.
- **Modifiers** are left out of the export unless you apply them or tick "Apply Modifiers".

## The spiderCreature

The enemy that DungeonBuilder makes walks by herself in any level. The game knows her parts by their names, such as `spider-body-mesh-sdf` or `spider-femur-L1-mesh-sdf`, and which belong together by the object called `spiderCreature` that they hang on. So keep those names, and the origins at the joints. Put her with all her feet on the ground, in her standing pose. She can also start on a [web](#strings-and-webs): turn her to stand on it, with her feet about 10 cm off the threads. She may be turned and scaled evenly. Give her about twelve neck pieces and a neck of 1.5 if she is to walk under ceilings, as it makes a U there that has to go around the front of her body.

## Humanoids

Somebody with human bones inside a soft body walks by themselves in any level. **Humanoids** in [DungeonBuilder](../tools/dungeon_builder.py) adds one at the 3D cursor, as a gingerbread man or as an armature for a mesh of your own.

- **Who is who:** the first humanoid of a level is the player. All others go round in circles of 4 m, which start behind them, and walk, run and jump at random.
- **The object that all of it hangs on** is called `humanoidCreature`. It may be moved, turned about Z and scaled evenly.
- **The bones** go by their names, which are those of Mixamo: `Hips`, `Spine2`, `Head`, and with `Left` or `Right` in front `Arm`, `ForeArm`, `Hand`, `UpLeg`, `Leg` and `Foot`. Only the place where a bone starts counts. The armature also has `LeftShoulder` and `RightShoulder`, between the chest and the arms, which the game does without. Others are ignored, and so is `mixamorig:` in front of a name.
- **To fit them to your mesh,** move the joints in the armature's Edit Mode. Those on the other side move along. All of them have to be well inside of the mesh. Poses and animations do nothing in the game, which makes every step by itself.
- **The body** is one `mesh-sdf` that is parented to the armature, plainly or with Armature Deform, and is [elastic](#elastic-objects). The gingerbread man has an `elastic` of 15, `tears_at` 6, `flex` 0.1 and a `cell_size` of 0.025. Model it standing, with its arms away from its sides and its legs apart, as whatever touches grows together.
- **Proportions:** the steps are made for somebody who is 2 m tall. Arms and legs of other lengths work, but with much shorter legs the feet don't reach the ground in long steps.
- **Gingerbread:** with that word in the name of the body, it gets eyes, a smile, buttons and icing. They sit where they would on a gingerbread man of the usual shape.

If something is missing, the game says so at the top of the screen, and the body lies down.

## When an object doesn't fit

Nothing is dropped silently. The game lists the object's name and the reason at the top of the screen. A carvable object that can't be carved is loaded as a plain `-colvis` or `-col`, and a collider that can't be solid is only drawn. The usual causes:

- a `mesh-sdf` is thinner than its cells everywhere, or is only a surface without an inside
- the shape word before `sdf` is missing or misspelt, such as `cilinder-sdf`
- the mesh isn't the shape it claims to be, which the game checks by comparing volumes. Applied rotations end up here
- a parent's uneven scale skews the object
- a collider has a dent in it, is open, or has its normals pointing inwards

## Kept free for later

- **Compound objects:** parenting one object to another in Blender will mean "these are one body", for example an iron pyramid parented to `column-cylinder-sdf`. The names above won't need to change.
- **More shapes:** `sphere-sdf` and `pyramid-sdf` are reserved.

## Seeing it in the game

Export with File > Export > SDFengine or glTF 2.0, in the GLB format, to any folder. Then start the Linux app with that file, from the folder of the repository:

    cargo run --release -- ~/levels/my-level.glb

Leave it running. Each time you export to the same file, the game loads it again within a second, and leaves you where you are. **Enter** starts the scene afresh, from its camera. If a new version can't be read, the old one stays and the terminal says why. This works for the scenes of the game too, such as `assets/scenes/scene03-castle-wall.glb`. Under X11 you can also drop a file on the window, but not under Wayland, where the window library of the game (winit 0.30) lacks it.

On the web page, drop the file on the game. To see a new version, drop it again.

## Adding a scene to the game

Export to `assets/scenes`. A new version of a scene that is already in the game needs nothing else. For a new scene, call the file `scene`, the next number, and if you like a dash and a name: `scene15-my-tower.glb`, or just `scene15.glb`. **+**, **-** and the Next button then reach it by themselves, and pass over numbers that are missing. The Linux app finds it at once, even while it runs, and the web page has it after the next publish. No script changes the files there by itself. `tools/make_naming_sample.py` made the sample scene with Blender's Python module.
