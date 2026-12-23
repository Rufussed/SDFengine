# Naming objects in Blender

**Status: draft.** The game does not load GLB files yet. This is the contract the loader will follow.

Put a marker such as `cuboid-sdf` anywhere in an object's name to make it carvable. The marker tells the game which shape it is. Its size, position and rotation come from the model, so they never go in the name.

| Marker | Example name | Shape | Make it in Blender with |
| --- | --- | --- | --- |
| `cuboid-sdf` | `tower-cuboid-sdf` | Box, any proportions | Add > Mesh > Cube |
| `cylinder-sdf` | `column-cylinder-sdf` | Round column | Add > Mesh > Cylinder, 12 or more vertices |
| `cone-sdf` | `spire-cone-sdf` | Cone, pointed or with a flat top | Add > Mesh > Cone, 12 or more vertices |
| `prism-sdf` | `roof-prism-sdf` | Straight-sided block with 3 to 8 sides, such as a wedge or a hexagon | Add > Mesh > Cylinder, with Vertices set to the number of sides |

Anything without `sdf` in its name is an ordinary mesh: drawn as modelled, never carved.

## Rules for names

- Name the **object** (orange icon in the Outliner), not the mesh data inside it (green icon). In a GLB made by another tool, this is the *node* name.
- The rest of the name is yours, and optional: `cuboid-sdf`, `tower-cuboid-sdf` and `cuboid-sdf-north-tower` all work.
- The shape word comes directly before `sdf`, so `cone-hill-cuboid-sdf` is a cuboid. Use one marker per object.
- Copies need no renaming. Blender's `.001` endings are ignored, so `tower-cuboid-sdf.001` is another cuboid.
- Capitals don't matter, and a space, `.` or `_` works in place of `-`.
- The shape word must be one of the four above, spelled in full.

## How the shape is measured

- **Units:** 1 Blender unit is 1 metre. The exporter's default "+Y Up" setting handles the change of axes.
- **Size:** the bounds of the mesh, times the object's scale. It makes no difference whether you apply scale.
- **Axis:** cylinders, cones and prisms run along the object's own Z axis, as Blender creates them. To lay one on its side, rotate the object.
- **Rotation:** rotate in Object Mode, and **don't apply the rotation**. Once applied, it is baked into the mesh and the game can no longer tell which way the shape was turned.
- **Origin:** can be anywhere. The shape is found from the mesh, not from the origin.
- **Cones:** the radius at each end is read from the mesh. Either end can be the wide one.
- **Prisms:** the outline is read from the mesh. It must be convex (no inward corners) and the same all the way along.
- **Detail:** the carving grid has a point every 0.5 m, so cuboid sizes round to the nearest 0.5 m. Avoid parts thinner than 1 m.
- **Modifiers** are left out of the export unless you apply them or tick "Apply Modifiers".

## When an object doesn't fit

A wrong object is never dropped silently. It loads as an ordinary mesh, and the game reports its name and the reason. That happens when:

- the shape word before `sdf` is missing or unknown, such as `cilinder-sdf`, or there are two markers
- the mesh volume is more than 10% away from the shape it claims to be. This catches applied rotations, and shapes that were edited too far
- a cylinder or cone is scaled unevenly across its width, making it oval
- a prism has more than 8 sides or an inward corner
- a parent's uneven scale skews the object

The game also reports how many carvable objects and ordinary meshes it found, which shows up a misspelt `sdf`.

## Kept free for later

- **Compound objects:** parenting one object to another in Blender will mean "these are one body", for example an iron pyramid parented to `column-cylinder-sdf`. The names above won't need to change.
- **More shapes:** `sphere-sdf` and `pyramid-sdf` are reserved.
- **Material, weight and strength** will come from the Blender material or custom properties, not from the name.
