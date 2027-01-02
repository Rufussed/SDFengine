# SDFify

An addon for Blender 5.2 or newer that prepares any object to be carved and broken in SDFengine.

## Install

1. Get `sdfify.zip`. To make it yourself, run `python tools/pack_addons.py`.
2. In Blender, go to Edit > Preferences > Add-ons, open the menu at the top right, and choose Install from Disk.
3. Tick SDFify in the list. Its buttons are in the sidebar of the 3D view: press **N** and pick the **SDFengine** tab.

## Use

1. Select one or more objects and press **SDFify**. That adds the SDFify modifier, guesses a cell size, and ends the name in `-mesh-sdf`. Plain boxes and upright cylinders whose material has `concrete`, `stone` or `glass` in its name become `-cuboid-sdf` and `-cylinder-sdf`, which look best for those.
2. You now see the object as the game will. Change **Cell Size** until it has the detail you want.
3. Read the box at the top of the tab. It tells how many cells there are and warns about gaps and thin parts, and says if the material will be baked. **Check** looks again after you changed something.
4. **Export for SDFengine** saves the scene as a GLB with the right options. It takes your [lights](../../docs/blender-naming.md#lights) along. Blender's own glTF export works too, if you tick Punctual Lights. Both leave out the preview and save the original shape, which the game converts itself.

## Parent and child objects

Select the root of a tree or a single branch and use **SDFify Hierarchy**. It walks the active object and its visible descendants. Closed meshes become carvable, with a cell size chosen per part and Preview off. Open meshes such as leaf cards stay visual. Existing SDF settings, ordinary colliders, water and collection instances are left alone. Check for accidental openings if a branch stays visual.

Parent each leaf cluster to the branch that carries it. **Export for SDFengine** keeps these links in the GLB. With **Selected Objects Only**, **Include Children of Selected Objects** includes visible, selectable descendants during baking and export. Turn it off to export only the selection. How a leaf follows a cut is up to the engine.

## Opening a level

**Open SDFengine Level** adds what is in a GLB file to the scene, ready to edit and to export again. The game's own scenes are in [assets/scenes](../../assets/scenes). Blender's own glTF import and dropping the file on the window do the same, but only the button clears away the cube, camera and light that Blender starts with.

- **Carvable objects** get the SDFify modifier with the settings they were exported with, and holes are cut out in the preview.
- **Settings without a button,** such as `texture_size` and `hinge`, are under Custom Properties of the object. They are exported again too.
- **Concrete, glass, stone, wood, iron and noise** get the game's patterns back, as the file only has their colour. Materials for the inside come along as well.
- **The start** is the camera of the level. If a scene has several cameras, the game starts at the active one.
- **What a GLB can't hold** is gone: modifiers of your own, faces with more than three sides, and collections. So keep your .blend file as the original of what you make yourself.

## Skyscrapers

**Generate > Skyscraper**, also under Add > Mesh, adds a whole tower at the 3D cursor: a hollow concrete core, floors, a roof, glass walls and pillars, with their names, materials and cell sizes set. Fill in the width, depth and height, and press Add. The other settings start at those of the game's own skyscraper, scene 2.

- **To change it right after**, open Adjust Last Operation at the bottom left of the 3D view, or press **F9**. Later on, delete it and add another.
- **To see all of it**, press **.** on the number pad, or View > Frame Selected. The whole tower is selected when it is made.
- **To move or turn it**, use the arrows at its foot, called `skyscraper`. Everything else is parented to them.
- **Sizes** are rounded to half metres, which is the size of the game's cells, and the height to whole storeys. The glass is added outside the width and depth.
- **Core** is a share of the width and depth, but never less than its walls and a shaft of 2 m.
- **Substances:** the core, floors, roof and pillars are made of `Skyscraper Concrete`, and the walls of `Skyscraper Glass`. They have the game's concrete and glass outside and inside. Change one, and all parts made of it change. See [Substances](#substances).
- **Components:** all floors but the lowest are instances of one component, and so are the pillars, and the panes that face each other. See [Components](#components).
- **Ground and Camera** adds ground if there is none under the tower, and a camera if the scene has none. A camera inside the tower is moved outside, because the player starts there.
- **From a script:** `bpy.ops.mesh.sdfify_skyscraper(width=50, depth=50, height=80)`. Move the 3D cursor first to choose the place.

## Castles

**Generate > Castle** adds a castle of loose stone blocks at the 3D cursor, some 930 of them, in about 5 seconds: four walls in two rows, round towers at the corners, and a gate in the front (-Y).

- **Walls:** the outer row has battlements, cubes and upright blocks in turn. The top of the inner row is a walkway. By default it is as high as the outer row, so the battlements are the cover for whoever walks there.
- **Towers:** their blocks are bent, about as long as the others, so that a whole number of them goes around. The number is always a multiple of four, so that one faces along each wall. A room has a stone floor level with the walkways, a doorway 3 m high and 2 m wide to each of the two, and arrow slits in the two directions that face out. Windows are higher up. Another round floor is at the very top. It lies on the last ring and is set into the feet of the battlements, which it holds together.
- **Gate:** a pointed arch in a frame that is a single piece of stone, and two iron doors that open inwards. They are colliders (`-colvis`), so nothing breaks them, but several stones from the trebuchet push them open. **Door Friction** sets how hard that is. If the frame is smashed, they fall.
- **Bevel** cuts that many cells straight off all edges of the blocks. One cell is the least that shows. If you change the cell size, the size of a block has to be a whole number of cells.
- **Same blocks, same component:** every block is an instance of one of some 190 components. See [Components](#components).
- **Substances:** the blocks are made of `Castle Stone 1` to `6`, one for each shade, frames and floors of `Castle Frame`, and the doors of `Castle Iron`. To change how all blocks behave, change all six, or set Friction when you add the castle. See [Substances](#substances).
- **Openings are Holes and Insets**, so you can move them, or copy an arrow slit to somewhere else. Then press **Check**, and **Show in Copies** if it asks for that. What falls because of that only falls in the game.
- **To move or turn all of it**, use the arrows in its middle, called `castle`.
- **From a script:** `bpy.ops.mesh.sdfify_castle(size=40, courses=8, inner_courses=8, tower_diameter=10)`. `add_castle.py` lists all settings.

## Components

Everything that stands in a generated castle or skyscraper is an instance. The collection **Components**, inside that of the building, has one of each distinct part. It is switched off, and what is in it doesn't get into the game. Only the instances do.

- **Select an instance**, and the SDFify panel shows the settings of its component and how many instances that has. Whatever you change there changes all of them: cell size, substance, materials, bonds.
- **Edit Component** switches the collection on and selects the component, which stands beside the building. Change its shape in Edit Mode, and all instances follow. **Hide Components** switches the collection off again.
- **Make Separate** turns the selected instances into objects of their own, with settings of their own. They still share their mesh with the component. To change that too, use Object > Relations > Make Single User > Object & Data.
- **Blocks with a hole** are components of their own, so that they can show it. They share their mesh with those without. So a new shape reaches both, but a new cell size only the ones that you changed.
- **Opening the GLB again** gives ordinary objects that share their meshes, as a GLB has no collections. Keep your .blend file.

## Doors

There is no button for these yet. Add the custom property `hinge` to an object, with the text `left` or `right`, and `hinge_friction` if it should be hard to turn: [Doors](../../docs/blender-naming.md#doors).

## Materials

The game draws most materials as the Principled BSDF says: colour, roughness, metalness, transparency, glow, and images for all of these and for normals. [Naming objects in Blender](../../docs/blender-naming.md#materials) says what it takes and how big images turn out. Concrete, glass, stone and wood without an image are different, because the game has patterns of its own for them.

`materials.py` makes concrete, glass, stone and wood that look nearly the same in Blender as in the game: joints and stains in concrete, framed panes you can see through, worn edges on stone, and planks with iron bands. Each has a second material for the inside, such as `concrete inside`. A tower and a castle come with them.

- **To see them**, switch the 3D view to Material Preview, the third of the four round buttons at the top right. Solid view has no patterns, but its glass is see-through.
- **To change a colour**, open the material's Base Color and set the Color in it. That is all the game takes from one of these besides its name. It draws the patterns itself, so changes to other nodes only show in Blender.
- **Inside Material doesn't show in Blender**, because nothing is broken there yet.

## Your own materials

The export takes any material, also with noise, mixed shaders and other nodes that a GLB can't carry. Those are baked into images while it saves, and your own materials stay as they are. That takes a second or two for each material. Switch off **Bake Materials** in the export's options to skip it.

- **Carvable objects** have no texture mapping in the game, so their materials become tiles that repeat without seams, also the Inside Material. **Tile Size** in the export's options is how many metres one tile covers. It moves a little to fit bricks and other regular patterns. To give one material its own size, add a custom property `tile_size` to it, in metres.
- **What a tile can't show** is anything that happens once on the object, like moss only at its foot.
- **Other objects** get images on their own UV map, one set for the whole object. On something as big as the ground that looks blurred, so give it a tile from [GLB Baker](../glb_baker/README.md) instead.
- **For Godot and other programs**, use the addon [GLB Baker](../glb_baker/README.md), which bakes every object to its own UV map.

## Settings

They are in the sidebar and in the modifier. The modifier shows some of them greyed out, because they don't change the preview; they still count, and the sidebar shows them normally. SDFify copies them to the object's custom properties, which is where the game reads them. Change them here, because anything typed into the custom properties directly is replaced.

| Setting | What it does |
| --- | --- |
| Cell Size | Size of the grid's cells. Half the size takes 8 times the memory. Grey means that it follows the Cell Size in the [scene settings](#scene-settings). Change it to give the object its own, and use the arrow beside it to follow the scene again. The arrow works on all selected objects. |
| Preview | The shape as the game will see it. Edges get rounded off by up to a cell, unless they run along the grid or around a side that lies flat on it, such as a top at a whole number of cells: see **Snap Corners to Cells**. Switch it off to see the original. |
| Show Cells | Shows the box that the grid fills, and its cells, unless there are more than 150 along a side. |
| Outside Material | Blender's own material slot, the same as in the Material tab. Grey means that it comes from the [substance](#substances). Pick another to give the object its own, and use the arrow beside it to go back. |
| Inside Material | What shows where the object is cut or broken. It can have images too. SDFify puts it in the GLB, although no face uses it. Grey means the same as above. |
| Outside Surface | Smooth, Flat Shaded or Faceted: [how smooth or faceted](../../docs/blender-naming.md#smooth-or-faceted) it looks. The preview shows it. |
| Inside Surface | The same where it is cut or broken, and also Chiselled or Jagged. It only shows in the game. |
| Substance | What it is made of: a named set of the settings below and of materials. See [Substances](#substances). |
| Strength, Crumble | How much it carries, and into how many pieces it breaks. Unticked, that is up to the outside material. |
| Loose Block | Not joined to what it touches, like a stone in a dry wall. Friction says how much it takes to slide it. |
| Bonds | The sides that are joined to what they touch. Laid out as an unfolded cube, in the object's own directions: Front is what Blender's front view shows if the object isn't turned. |

[Naming objects in Blender](../../docs/blender-naming.md) says more about each of them.

## Substances

A material is what something looks like. A substance is how it behaves, and it comes with materials too. They work like materials in Blender: define one, give it to many objects, and a change to it changes all of them. The game follows without being rebuilt.

The quick way is to select objects and pick one under **Substance** in the SDFify panel. That menu has what the scene has already, and ready-made ones below. Picking one SDFifies the objects too, if they aren't yet.

To make your own:

1. Open **Substances** in the SDFengine tab and press **New Substance**. **From Active Object** takes over the settings and materials that the object has now. The others are ready-made ones to start from.
2. Double-click its name in the list to change it.
3. Choose its **Type**. Only what matters for that shows below. The grey numbers under each setting are for comparison.
4. Select objects and press **Give to Selected**.

| Type | For | Ready-made |
| --- | --- | --- |
| Rigid | What keeps its shape until it is cut or breaks | Concrete, Stone, Glass, Wood, Iron, Snow, Sand, Straw, Ice |
| Soft | What [stretches and wobbles](../../docs/blender-naming.md#elastic-objects) | Jelly, Rubber |
| String | [Objects made of edges only](#strings) | Silk, Sticky Silk, Rope, Chain |

| Property | Type | What it does |
| --- | --- | --- |
| Breaks Like | Rigid | The shape of cuts, and whether it can carry a building. |
| Strength, Crumble | Rigid | How much it carries, and into how many pieces it breaks. |
| Density | all | How many times heavier than water it is. Under 1 it floats. |
| Flammable | Rigid | How fast it [burns](../../docs/blender-naming.md#fire), where wood has 1. At 0 it never does. |
| Surface Friction | Rigid | How well things and feet hold on to it. [Ice](../../docs/blender-naming.md#ice) has 0.05, and most things 0.6. |
| Imprintability | Rigid | How well feet and whatever falls on it leave [prints](../../docs/blender-naming.md#prints). Snow has 1, sand 0.3, and everything else 0. |
| Loose Blocks, Friction | Rigid | Objects made of it lie on each other without being joined. |
| Flex | Soft | How far a blow can bend it: 0 is rigid, and 1 floppy. |
| Elastic | Soft, String | How hard it is to stretch, in kilopascals. Small things need less to wobble as much. |
| Tears At | Soft, String | It tears where it is stretched to this many times its length. |
| Stickiness | String | How hard something has to be pulled to come off a metre of thread, in newtons. At 0 nothing sticks to it. |
| Diameter, Slack, Bends Every | String | See [Strings](#strings). |
| Outside Surface | Rigid | Smooth, Flat Shaded or Faceted. |
| Inside Surface | Rigid | These, Chiselled or Jagged, where it is cut or broken. |
| Outside, Inside | Rigid | Its materials, for objects that have none of their own. |
| Material | Soft, String | The same. The game only takes the colour and roughness of it. |

- **Materials that you pick for an object** count for more than those of its substance, whether you pick them before or after you give it one. Outside and inside are apart: an object with only an outside of its own gets the inside of the substance. The arrow beside a material in the SDFify panel goes back to that of the substance, on all selected objects.
- **The material called `Material`** that Blender's first cube comes with counts as picked too. Use the arrow to get rid of it.
- **Strength and surfaces** are always those of the substance, so changing the surfaces in the SDFify panel changes everything made of it. To make one that differs, copy the substance with the button beside the list. Cell Size and Bonds still belong to the object.
- **Numbers that are as usual** for what it breaks like aren't exported, because the game knows them.
- **None** makes an object behave as the name of its material says, as before.
- **Opening a level** brings its substances. If the scene already has another one of the same name, the new one gets a number.
- **A material that no object shows**, because none has the substance or all have their own, isn't in the GLB. Opening that again leaves its place in the substance empty.

## Strings

Ropes, chains, clotheslines and spider webs are objects made of edges without faces. Each edge is a thread, and where edges meet, they are bound together.

1. Press **Generate > String**, also under Add > Mesh, for one at the 3D cursor. Or select any object of your own that has only edges and press **SDFify**. Its name then ends in `-string`.
2. In Edit Mode, move the ends to what should hold them, to within 5 cm of its surface or into it. Extrude an end for more threads. Two points are enough for each, as the game puts in those that it bends at.
3. Pick Silk, Rope, Chain or a String of your own under **Substance**.
4. Press **Check**, which says if nothing holds it.

The modifier shows how thick the threads are and about how they will hang. The game gets only the edges.

| Setting | What it does |
| --- | --- |
| Diameter | How thick the threads are. Thicker ones carry more. |
| Slack | How much longer a thread is than the way between its ends. 0.1 is a tenth longer, and hangs in an arc. Below 0 it is pulled tight. |
| Bends Every | Distance between the points that a thread bends at. |

- **Grey** means that the number is that of the substance. Change it to give the object its own, and use the arrow beside it to go back.
- **Slack between three points:** pull a point in the middle down, and the thread hangs from there as well, as both halves are longer than the gap.
- **Only strings can have a String,** and they can't have any other substance.
- **A chain** looks like a plain string for now. Links that you model yourself can't be repeated along it yet.

## Scene settings

**Scene Settings** in the SDFengine tab are for the whole scene. Grey numbers are defaults. Click one to change it, and use the arrow beside it to go back.

| Setting | Default | What it does |
| --- | --- | --- |
| Cell Size | 0.5 m | Size of the grid's cells in every carvable object that doesn't have its own. |
| Water Cell Size | 0.1 m | Size of the cells that water is simulated in, in scenes with a water source. |
| Fade Below | 2 m³ | Loose bits that broke off something and have less material than this shrink away. 0 keeps them all. |
| Fade Time | 6 s | How long that takes. |
| Patch Radius | 3 m | A patch of the patchGun gets at most twice this wide, across the hole. |
| Patch Depth | 2.2 m | How deep it gets at most, along the hole, with the part that bulges out. |

Only what you change is exported, as custom properties of the scene. So a scene that the game has its own number for keeps that, such as the castles with 8 m³. A new skyscraper or castle sets Fade Below to 12 m³ or half a block, unless you have already set it.

When you SDFify something, it follows the scene's Cell Size. Only if you haven't chosen one, and the object is too small for cells of 0.5 m, does it get a finer one of its own. Objects from before version 1.7 and the blocks of a castle have their own too. Fluids don't follow it.

## Holes and windows

The three buttons under the box say what an object does to the carvable objects that it overlaps:

- **Solid** is an ordinary carvable object.
- **Hole** leaves its space empty in all of them, and isn't there itself. In Blender you see it as wires. Its name ends in `-sub`.
- **Inset** cuts its shape out of them and fills the hole itself. Its name ends in `-inset`.

A window as thick as the wall only takes an Inset. For a thin pane, make two objects: a Hole that goes all the way through the wall, and the pane as an Inset in it, a little bigger than the hole or just as big. Holes don't cut Insets, and where two Insets overlap, the smaller one is set into the bigger one, like glass into a frame.

The preview shows the hole in every object that has the SDFify modifier, and follows when you move something. A few things differ from the game:

- **Copies of a collection**, such as the [components](#components) of a castle, all look the same. If all are cut in the same way, they show it, and **Check** brings that up to date after you move something. Otherwise none can show a hole of its own. The game cuts them anyway. To see it in Blender too, select the hole and press **Show in Copies**. That turns the ones it overlaps into separate objects, which still share their mesh but no longer follow the settings of the original. Press it again if you move the hole.
- **Edges** of the hole look rounder than in the game, by up to a cell. With Preview off they are exact, and sharper than in the game.
- **An Inset in another Inset** doesn't show its hole.
- **What falls** because of a hole only falls in the game.

SDFify keeps these objects in the collection "SDFify Holes" as well. Leave it there, because the preview needs it. If you rename an object by hand, press **Check** to bring the preview up to date.

## Fixing a shape by hand

- **Apply to Edit by Hand** turns the preview into the real mesh: even squares about the size of a cell. Edit it as you like. It stays carvable and keeps its settings. Press SDFify again for a new preview.
- **Snap Corners to Cells** moves every corner of the mesh to the nearest point of the grid. In Edit Mode it moves only what is selected. Sides and edges on the grid come out exact, so it suits blocky shapes. On detailed ones it crushes whatever is smaller than a cell.
- **Undo SDFify** makes it an ordinary object again.

## Water

These buttons are under **Water** in the SDFengine tab.

**Water Source** lets water come out of the selected objects all the time. SDFify an object first if it should be solid: it stays carvable, and the water stops when it is destroyed. Objects that aren't carvable or colliders get the ending `-water-source` and are only there as a place where water comes from. Afterwards, change these below the buttons:

- **Litres per Minute:** 1000 is a small spring. The panel says so if the flow is so low that it would only drip.
- **Speed:** in metres per second. 1 is a spring, and 5 a fountain more than a metre high.
- **Flows From:** the whole surface, along its normals, or one side only, straight out. Pick a side for a fountain or a spout. It turns with the object, so rotate that to aim.

**Water Remover** turns objects into places where water vanishes, such as a plane or a filled circle below a waterfall. They can have any shape. It isn't seen in the game.

**Water Cell Size** in the scene settings is how fine the water is. The default of 0.1 m suits scenes up to about 13 x 10 x 10 m. [Naming objects in Blender](../../docs/blender-naming.md#water-sources-and-removers) has tips for streams that look good.

**Undo Water** takes all of this off an object again.

**Fill with Fluid** names an object as a space full of water, oil, honey or lava, and adds the custom properties for it. The game doesn't use thickness and weight yet, so all of them still flow like water.

## For developers

`tools/test_sdfify.py` tests all this with Blender's Python module, `tools/test_substances.py` the substances, and `tools/test_strings.py` their types and the strings.

`ready_made.py` has the types of substances, the ready-made ones and the numbers for comparison, all as tables.

`castle.py` decides which parts a castle is made of, and doesn't need Blender either. `scenery.py` has what the generators share, for the next one.

`skyscraper.py` decides which boxes a skyscraper is made of. It doesn't need Blender, and `tools/make_skyscraper.py` uses it too, so a change to it changes what that makes as well. The game's scenes stay as they are.
