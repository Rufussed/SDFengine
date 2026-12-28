# SDFify

An addon for Blender 5.2 or newer that prepares any object to be carved and broken in SDFengine.

## Install

1. Get `sdfify.zip`. To make it yourself, run `cd tools && zip -r sdfify.zip sdfify -x '*__pycache__*'`.
2. In Blender, go to Edit > Preferences > Add-ons, open the menu at the top right, and choose Install from Disk.
3. Tick SDFify in the list. Its buttons are in the sidebar of the 3D view: press **N** and pick the **SDFengine** tab.

## Use

1. Select one or more objects and press **SDFify**. That adds the SDFify modifier, guesses a cell size, and ends the name in `-mesh-sdf`. Plain boxes and upright cylinders whose material has `concrete`, `stone` or `glass` in its name become `-cuboid-sdf` and `-cylinder-sdf`, which look best for those.
2. You now see the object as the game will. Change **Cell Size** until it has the detail you want.
3. Read the box at the top of the tab. It tells how many cells there are and warns about gaps, thin parts and image textures. **Check** looks again after you changed something.
4. **Export for SDFengine** saves the scene as a GLB with the right options. Blender's own glTF export works too. Both leave out the preview and save the original shape, which the game converts itself.

## Settings

They are in the sidebar and in the modifier. The modifier shows some of them greyed out, because they don't change the preview; they still count, and the sidebar shows them normally. SDFify copies them to the object's custom properties, which is where the game reads them. Change them here, because anything typed into the custom properties directly is replaced.

| Setting | What it does |
| --- | --- |
| Cell Size | Size of the grid's cells. Half the size takes 8 times the memory. |
| Preview | Switch it off to see the original. |
| Show Cells | Shows the box that the grid fills, and its cells, unless there are more than 150 along a side. |
| Inside Material | What shows where the object is cut or broken. |
| Strength, Crumble | How much it carries, and into how many pieces it breaks. Unticked, that is up to the outside material. |
| Loose Block | Not joined to what it touches, like a stone in a dry wall. Friction says how much it takes to slide it. |
| Bonds | The sides that are joined to what they touch. Laid out as an unfolded cube, in the object's own directions: Front is what Blender's front view shows if the object isn't turned. |

[Naming objects in Blender](../../docs/blender-naming.md) says more about each of them.

## Fixing a shape by hand

- **Apply to Edit by Hand** turns the preview into the real mesh: even squares about the size of a cell. Edit it as you like. It stays carvable and keeps its settings. Press SDFify again for a new preview.
- **Snap Corners to Cells** moves every corner of the mesh to the nearest point of the grid. In Edit Mode it moves only what is selected. Sides and edges on the grid come out exact, so it suits blocky shapes. On detailed ones it crushes whatever is smaller than a cell.
- **Undo SDFify** makes it an ordinary object again.

## Fluids

**Fill with Fluid** names an object as a space full of water, oil, honey or lava, and adds the custom properties for it. The game doesn't use thickness and weight yet, so all of them still flow like water.

## For developers

`tools/test_sdfify.py` tests all this with Blender's Python module.
