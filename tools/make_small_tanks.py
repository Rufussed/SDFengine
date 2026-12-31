"""Makes assets/scenes/scene06-small-tanks.glb: small tanks of water, standing on small blocks.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_small_tanks.py --replace
That loses whatever was changed in Blender. It needs only Python.

Everything here is much smaller than the buildings, so it gets finer grids: CELL_SIZE for what can be
carved, and WATER_CELL_SIZE for the water.
"""

from building import add_ground, add_materials
from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres. Keep them to whole water cells, so that the tanks don't leak.
# ---------------------------------------------------------------------------------------------

# x and z of each tank, the width and height of the block under it, and what that is made of. Blocks
# that are less than 4 m wide, or lower than they are wide, can't carry anything.
STANDS = [
    (0, 0, 4, 9, "concrete"),
    (-9, 2, 4, 6, "blue"),
    (9, 2, 4, 6, "concrete"),
    (-4, 9, 4, 4, "concrete"),
    (5, 10, 4, 4, "blue"),
]
WIDTH = 6                   # Of a tank, outside.
HEIGHT = 5
WALL = 0.5                  # Thickness of its sides and its bottom.
WATER_GAP = 0.5             # From the rim down to the water.
CELL_SIZE = 0.25
STRENGTH = 300              # Of the blocks. They give way once most of one is carved out.
WATER_CELL_SIZE = 0.5

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene06-small-tanks.glb")

scene = Scene()
looks = add_materials(scene)
looks["blue"] = scene.material("blue", (0.20, 0.42, 0.80), 0.1)
add_ground(scene, looks)

for number, (x, z, width, height, look) in enumerate(STANDS):
    def box(name, size, bottom, look, **properties):
        """A box whose underside is at the given height."""
        centre = (x, bottom + size[1] / 2, z)
        scene.box(f"{name}-{number}", size, centre, looks[look], **properties)

    inside = WIDTH - 2 * WALL
    floor = height + WALL
    box("stand-cuboid-sdf", (width, height, width), 0, look,
        cell_size=CELL_SIZE, strength=STRENGTH)
    box("tank-cuboid-sdf", (WIDTH, HEIGHT, WIDTH), height, "concrete", cell_size=CELL_SIZE)
    # Reaches past the rim, so that the tank is open at the top.
    box("inside-cuboid-sdf-sub", (inside, HEIGHT, inside), floor, "concrete")
    box("water-complex", (inside, HEIGHT - WALL - WATER_GAP, inside), floor, "water",
        cell_size=WATER_CELL_SIZE)

scene.camera("start", (0, 19, 37), (0, 6, 3))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 26, middle=(0, 5))
print(f"{OUTPUT.name}: {len(STANDS)} tanks")
