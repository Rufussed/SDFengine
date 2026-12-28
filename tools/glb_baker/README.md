# GLB Baker

An addon for Blender 5.2 or newer that exports GLB files with any material, for Godot, SDFengine and other programs.

A GLB file only knows simple materials: a colour, roughness, metalness and so on, each a number or an image. Blender's own exporter leaves out noise, bricks, colour ramps, mixed shaders and most other nodes, so objects arrive white or grey. GLB Baker turns those materials into images first. Your objects and materials stay as they are.

## Install

1. Get `glb_baker.zip`. To make it yourself, run `python tools/pack_addons.py`.
2. In Blender, go to Edit > Preferences > Add-ons, open the menu at the top right, and choose Install from Disk.
3. Tick GLB Baker in the list.

## Use

**File > Export > GLB with Baked Materials** is all you need for most things. Blender doesn't respond while it bakes, which takes about 3 seconds for an object at the usual size, and 4 times as long at twice the size.

The other buttons are in the sidebar of the 3D view: press **N** and pick the **GLB Baker** tab. It also lists the materials of the active object, and says which need baking and why.

- **Bake to Copies** makes baked copies of the selected objects, in a collection called Baked. Use it to look at the result, or to save it with another exporter.
- **Make Seamless Tile** turns the active material into a new one with images that repeat without seams. Use it for big surfaces, which would need huge images otherwise, or for the same material on many objects. The new material goes on whatever UV map the object has. How many metres a tile covers is in its custom property `tile_size`. That moves a little from what you ask for, to where regular patterns such as bricks come round again.

| Setting | What it does |
| --- | --- |
| Image Size | Pixels for each object. Twice the size shows finer detail and makes files about 4 times as big. |
| Images | JPEG is small, PNG is exact. |
| Keep Good UV Maps | Bakes to the UV map that an object has, if no parts of it overlap or stick out. Otherwise a new one is made. |
| Samples | More gives less noise with Ambient Occlusion and Bevel nodes. |

## What it bakes

Colour, transparency, roughness, metalness, normals (with bumps and displacement), glow, transmission and coat. It follows mixed and added shaders, also inside node groups.

- **Lights and shadows** aren't baked in. The program that opens the file lights the object itself.
- **Anything that depends on where you look from**, such as Fresnel, is baked as seen from straight ahead.
- **Displacement** becomes part of the normals and doesn't move the surface.
- **Sheen, subsurface and other settings** keep their numbers, but patterns on them are lost.
- **Text and curves** have to be converted to meshes first. You get a message about them.
- **Objects with armatures or shape keys** keep them, along with their other modifiers.
- **Objects that share a mesh** share their images too, unless their materials make each look different.

## For developers

The baking is in `baking/`, without any buttons, so that other addons can use it. `tools/test_glb_baker.py` tests it with Blender's Python module.
