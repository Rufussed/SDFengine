"""Makes assets/scenes/scene16-spider-room.glb: a concrete room that is open to one side, where the spiderCreature
walks about on the floor, the walls and the ceiling.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_spider_room.py --replace
That loses whatever was changed in Blender. She comes straight from DungeonBuilder, so this needs Blender's module:
pip install bpy
"""

import tempfile
from pathlib import Path

from glb import Scene
from hexagon import put_on_platform
from merge import put_into
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. The room is open towards +z, where the player starts.
# ---------------------------------------------------------------------------------------------

ROOM = (20.0, 9.0, 15.0)    # Inside.
THICK = 2.5                 # So that she can walk around the end of a wall.
CELL_SIZE = 0.5
NECK_PIECES = 12            # Enough for a U under the ceiling,
NECK_LENGTH = 1.5           # which has to go around the front of her body.
SHE_STARTS = (1.0, 0.0, 1.0)

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene16-spider-room.glb")


def make_her(path):
    """Has DungeonBuilder make her, with the settings above."""
    import bpy
    for thing in list(bpy.data.objects):
        bpy.data.objects.remove(thing)
    import dungeon_builder
    dungeon_builder.register()
    assert bpy.ops.dungeon.enemy() == {"FINISHED"}
    root = dungeon_builder.enemy_root(bpy.context.object)
    root.dungeon_enemy.neck_pieces = NECK_PIECES
    root.dungeon_enemy.neck = NECK_LENGTH
    dungeon_builder.update_enemies()
    assert bpy.ops.dungeon.export_enemy(filepath=str(path)) == {"FINISHED"}


scene = Scene()
ground = scene.material("ground", (0.20, 0.17, 0.16), 1.0)
concrete = scene.material("concrete", (0.42, 0.38, 0.34), 0.95)
dark = scene.material("concrete dark", (0.24, 0.20, 0.21), 0.95)
scene.box("ground-colvis", (600, 1, 600), (0, -0.5, 0), ground)

wide, high, deep = ROOM


def block(name, size, centre, look=concrete):
    scene.box(f"{name}-cuboid-sdf", size, centre, look, cell_size=CELL_SIZE)


block("wall-back", (wide + 2 * THICK, high, THICK), (0, high / 2, -(deep + THICK) / 2))
block("wall-left", (THICK, high, deep), (-(wide + THICK) / 2, high / 2, 0))
block("ceiling", (wide + 2 * THICK, THICK, deep + THICK), (0, high + THICK / 2, -THICK / 2), dark)
block("pillar", (THICK, high, 4), ((wide + THICK) / 2, high / 2, deep / 2 - 2))
# Something to climb over.
block("step-low", (4, 0.5, 4), (-5, 0.25, -2), dark)
block("step-high", (3, 1.5, 3), (6, 0.75, -3), dark)

scene.camera("start", (8.0, 3.2, 17.0), (0, 3.8, -2))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 32)
with tempfile.TemporaryDirectory() as folder:
    her = Path(folder) / "her.glb"
    make_her(her)
    put_into(OUTPUT, her, SHE_STARTS)
print(f"wrote {OUTPUT}")
