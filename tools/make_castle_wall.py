"""Makes assets/scenes/scene03-castle-wall.glb: a square castle wall of dry-stacked stone blocks.

The game's wall comes from assets/blender/scene03-castle-wall.blend now, and nothing runs
this script by itself. It is here for making a wall of another size without Blender: change the numbers
below, then run python3 tools/make_castle_wall.py --replace. That replaces the wall that was exported from Blender.

Nothing joins the blocks but their weight and FRICTION. Shoot at them with the trebuchet.
"""

import random

from building import add_ground, add_materials
from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres.
# ---------------------------------------------------------------------------------------------

BLOCK_LENGTH = 4
BLOCK_HEIGHT = 2
BLOCK_DEPTH = 2             # Also how thick the wall is. Half of BLOCK_LENGTH makes neat corners.
BLOCKS_WIDE = 10            # Along each of the four sides.
BLOCKS_HIGH = 10
FRICTION = 0.6              # 0.6 is rough stone. 0.2 slides like ice, and 1 hardly moves.
CELL_SIZE = 0.2             # Smaller cells give sharper cracks, but cost more.

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene03-castle-wall.glb")

scene = Scene()
looks = add_materials(scene)
add_ground(scene, looks)
# Every block gets one of these shades. The game draws "stone" as blocks with worn edges.
shades = [
    scene.material(f"stone-{n}", tuple(c * (0.84 + 0.06 * n) for c in (0.43, 0.39, 0.32)), 0.9)
    for n in range(6)
]

width = BLOCKS_WIDE * BLOCK_LENGTH
middle = (width - BLOCK_DEPTH) / 2
pick = random.Random(9)
count = 0
for layer in range(BLOCKS_HIGH):
    y = (layer + 0.5) * BLOCK_HEIGHT
    # Two sides run all the way to the corners, and the other two fit in between. They take turns, so
    # that every block lies across the gap between two blocks below.
    for along_x in (True, False):
        reaches_corners = along_x == (layer % 2 == 0)
        blocks = BLOCKS_WIDE if reaches_corners else BLOCKS_WIDE - 1
        for side in (-middle, middle):
            for n in range(blocks):
                at = (n - (blocks - 1) / 2) * BLOCK_LENGTH
                size = (BLOCK_LENGTH, BLOCK_HEIGHT, BLOCK_DEPTH)
                x, z = (at, side) if along_x else (side, at)
                size = size if along_x else (size[2], size[1], size[0])
                scene.box(f"block-{count}-cuboid-sdf", size, (x, y, z), pick.choice(shades),
                          friction=FRICTION, cell_size=CELL_SIZE)
                count += 1

scene.camera("start", (18, 14, 62), (0, 8, 10))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 75)
print(f"{OUTPUT.name}: {count} blocks")
