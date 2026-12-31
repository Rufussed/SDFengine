"""Makes assets/scenes/scene05-water-chambers.glb: a basin with three chambers, to try out water pressure.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_water_chambers.py --replace
That loses whatever was changed in Blender. It needs only Python.

The first chamber is full of water and the others are empty. Shoot a hole in the concrete between
two of them, below the water, and the water rises on the other side until both stand equally high.
The outside of the basin can't be broken.
"""

from building import add_ground, add_materials
from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres. Water is simulated in cells of 1 m, so whole numbers work best.
# ---------------------------------------------------------------------------------------------

CHAMBERS = [16, 12, 12]     # Widths, from left to right. The first one is full.
DEPTH = 16                  # Front to back, inside.
HEIGHT = 18                 # From the ground to the rim.
DIVIDER = 2                 # Thickness of the concrete between the chambers.
OUTSIDE = 2                 # Thickness of the outer walls.
WATER_GAP = 1               # From the rim down to the water.

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene05-water-chambers.glb")

scene = Scene()
looks = add_materials(scene)
looks["basin"] = scene.material("basin", (0.10, 0.12, 0.15), 0.6)
add_ground(scene, looks)

inside = sum(CHAMBERS) + DIVIDER * (len(CHAMBERS) - 1)
left = -inside / 2


def wall(name, size, x, z):
    scene.box(f"{name}-colvis", size, (x, HEIGHT / 2, z), looks["basin"])


# The front and back cover the edges of the sides.
for name, side in [("left", -1), ("right", 1)]:
    wall(name, (OUTSIDE, HEIGHT, DEPTH), side * (inside + OUTSIDE) / 2, 0)
for name, side in [("back", -1), ("front", 1)]:
    wall(name, (inside + 2 * OUTSIDE, HEIGHT, OUTSIDE), 0, side * (DEPTH + OUTSIDE) / 2)

x = left
for number, width in enumerate(CHAMBERS):
    if number > 0:
        size = (DIVIDER, HEIGHT, DEPTH)
        scene.box(f"divider-{number}-cuboid-sdf", size, (x + DIVIDER / 2, HEIGHT / 2, 0), looks["concrete"])
        x += DIVIDER
    if number == 0:
        full = HEIGHT - WATER_GAP
        scene.box("full-water-complex", (width, full, DEPTH), (x + width / 2, full / 2, 0), looks["water"])
    x += width

# Out of sight in the ground. The dividers are joined to it, or the water would push them over.
scene.box("footing-cuboid-sdf", (inside, 1, DEPTH), (0, -0.5, 0), looks["concrete"])

# Looks along the basin from the empty end, so that it fits on a phone held upright.
scene.camera("start", (44, 62, 12), (2, 8, 0))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 34, turn=30)
print(f"{OUTPUT.name}: {len(CHAMBERS)} chambers")
