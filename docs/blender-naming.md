# Naming objects in Blender

An object's name says what the game does with it. Put one of these endings in the name:

| Name | Example | Seen | Solid | Carvable |
| --- | --- | --- | --- | --- |
| no ending | `tree` | yes | no | no |
| `-colvis` | `ground-colvis` | yes | yes | no |
| `-col` | `edge-col` | no | yes | no |
| `<shape>-sdf` | `tower-cuboid-sdf` | yes | yes | yes |
| `<shape>-sdf-col` | `tip-cone-sdf-col` | no | yes | yes |

`-colvis` and `-col` objects never move and can't be destroyed. Balls shatter on them. An `-sdf` object is always solid. Add `-col` to make it invisible. `-colvis` changes nothing, because it is seen anyway. It falls if nothing holds it up.

## Carvable shapes

| Ending | Shape | Make it in Blender with | Works now |
| --- | --- | --- | --- |
| `cuboid-sdf` | Box, any proportions | Add > Mesh > Cube | yes |
| `cylinder-sdf` | Round column | Add > Mesh > Cylinder, 12 or more vertices | not yet |
| `cone-sdf` | Cone, pointed or with a flat top | Add > Mesh > Cone, 12 or more vertices | not yet |
| `prism-sdf` | Straight-sided block with 3 to 8 sides, such as a wedge or a hexagon | Add > Mesh > Cylinder, with Vertices set to the number of sides | not yet |

Until a shape works, it is loaded as if it were `-colvis`, or `-col` if it has that ending too, and the game says so.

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
- **There is no ground unless you add one.** Whatever falls off the edge is gone.

## Colours

The game uses the Base Color, Metallic and Roughness of the object's Blender material. Image textures aren't supported yet. A carvable object is mirror glass, tinted with the Base Color.

## How a carvable shape is measured

- **Units:** 1 Blender unit is 1 metre. The exporter's default "+Y Up" setting handles the change of axes.
- **Size:** the bounds of the mesh, times the object's scale. It makes no difference whether you apply scale.
- **Axis:** cylinders, cones and prisms run along the object's own Z axis, as Blender creates them. To lay one on its side, rotate the object.
- **Rotation:** rotate in Object Mode, and **don't apply the rotation**. Once applied, it is baked into the mesh and the game can no longer tell which way the shape was turned.
- **Origin:** can be anywhere. The shape is found from the mesh, not from the origin.
- **Cones:** the radius at each end is read from the mesh. Either end can be the wide one.
- **Prisms:** the outline is read from the mesh. It must be convex (no inward corners) and the same all the way along.
- **Detail:** the carving grid has a point every 0.5 m, so cuboid sizes round to the nearest 0.5 m. Avoid parts thinner than 1 m. The longest side can be 127 m.
- **Modifiers** are left out of the export unless you apply them or tick "Apply Modifiers".

## When an object doesn't fit

Nothing is dropped silently. The game lists the object's name and the reason at the top of the screen. A carvable object that can't be carved is loaded as a plain `-colvis` or `-col`, and a collider that can't be solid is only drawn. The usual causes:

- the shape word before `sdf` is missing or misspelt, such as `cilinder-sdf`
- the mesh isn't the shape it claims to be, which the game checks by comparing volumes. Applied rotations end up here
- a parent's uneven scale skews the object
- a collider has a dent in it, is open, or has its normals pointing inwards

## Kept free for later

- **Compound objects:** parenting one object to another in Blender will mean "these are one body", for example an iron pyramid parented to `column-cylinder-sdf`. The names above won't need to change.
- **More shapes:** `sphere-sdf` and `pyramid-sdf` are reserved.
- **Material, weight and strength** will come from the Blender material or custom properties, not from the name.

## Adding a scene to the game

Export with File > Export > glTF 2.0, in the GLB format, to `assets/scenes`. Then add the file to `SCENES` in `src/scenes.rs`. `tools/make_scene2.py` makes the sample scene with Blender's Python module.
