"""Makes assets/scenes/scene5.glb: a basin with three chambers, to try out water pressure.
Also scene6.glb, which is the same but with really simulated water, to compare the two.

Change the numbers below, then run: python3 tools/make_scene5.py
It needs only Python. On a phone, edit this file on github.com and commit it to main: the website
runs this script every time it is published.

The first chamber is full of water and the others are empty. Shoot a hole in the concrete between
two of them, below the water, and the water rises on the other side until both stand equally high.
The outside of the basin can't be broken.
"""

from pathlib import Path

from building import add_ground, add_materials
from glb import Scene

# ---------------------------------------------------------------------------------------------
# Sizes are in metres. Water moves in cells of 1 m, so whole numbers work best.
# ---------------------------------------------------------------------------------------------

CHAMBERS = [16, 12, 12]     # Widths, from left to right. The first one is full.
DEPTH = 16                  # Front to back, inside.
HEIGHT = 18                 # From the ground to the rim.
DIVIDER = 2                 # Thickness of the concrete between the chambers.
OUTSIDE = 2                 # Thickness of the outer walls.
WATER_GAP = 1               # From the rim down to the water.

# ---------------------------------------------------------------------------------------------

OUTPUT = Path(__file__).resolve().parent.parent / "assets/scenes"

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
        water = scene.box("full-water", (width, full, DEPTH), (x + width / 2, full / 2, 0), looks["water"])
    x += width

# Out of sight in the ground. The dividers are joined to it, or the water would push them over.
scene.box("footing-cuboid-sdf", (inside, 1, DEPTH), (0, -0.5, 0), looks["concrete"])

# Looks along the basin from the empty end, so that it fits on a phone held upright.
scene.camera("start", (44, 62, 12), (2, 8, 0))
scene.save(OUTPUT / "scene5.glb")
water["extras"] = {"simulated": True}
scene.save(OUTPUT / "scene6.glb")
print(f"scene5.glb and scene6.glb: {len(CHAMBERS)} chambers")
