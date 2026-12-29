"""Makes assets/scenes/scene1.glb, eight simple skyscrapers of mirror glass.

Change the numbers below, then run: python3 tools/make_scene1.py
It needs only Python. On a phone, edit this file on github.com and commit it to main: the website
runs this script every time it is published.
"""

import math
from pathlib import Path

from glb import Scene

# ---------------------------------------------------------------------------------------------
# The towers. Sizes are in metres, in steps of 0.5. Colours are red, green and blue from 0 to 1, as a
# colour picker shows them.
# ---------------------------------------------------------------------------------------------

TOWERS = [
    # name     x    z  width height depth  turn  tint of the glass
    ("silver",   0,   0, 14, 70, 14,  0.10, (0.84, 0.87, 0.90)),
    ("blue",   -30,  -8, 12, 52, 16, -0.20, (0.50, 0.68, 0.92)),
    ("gold",    28,  -6, 16, 58, 12,  0.25, (0.93, 0.76, 0.48)),
    ("teal",   -14, -42, 16, 84, 16,  0.00, (0.44, 0.80, 0.78)),
    ("rose",    18, -46, 12, 74, 14,  0.50, (0.92, 0.62, 0.66)),
    ("green",  -52, -40, 14, 64, 14,  0.30, (0.58, 0.82, 0.58)),
    ("violet",  54, -38, 14, 78, 14, -0.15, (0.72, 0.62, 0.92)),
    ("copper",   2, -84, 18, 96, 16,  0.20, (0.90, 0.62, 0.46)),
]

# What shows where a tower is cut or broken: coarse grey noise. The name says that it is noise, and the
# colour is that of its middle shade.
INSIDE = {"inside_material": "coarse noise", "inside_color": [0.415, 0.415, 0.415]}

START = (0, 32, 95)     # Where the player starts...
TILT = -0.05            # ...looking ahead and a little down, in radians.

# ---------------------------------------------------------------------------------------------

OUTPUT = Path(__file__).resolve().parent.parent / "assets/scenes/scene1.glb"


def linear(color):
    """GLB files have linear colours."""
    return [round(c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4, 4) for c in color]


scene = Scene()
ground = scene.material("ground", (0.214, 0.274, 0.196), 1.0)
scene.plane("ground-colvis", 20000, 20000, (0, 0, 0), ground)
for name, x, z, width, height, depth, turn, tint in TOWERS:
    # "glass" in the name makes it carve, break and look like glass.
    glass = scene.material(f"{name} glass", linear(tint), 0.1)
    scene.box(
        f"{name}-tower-cuboid-sdf", (width, height, depth), (x, height / 2, z), glass, turn=turn, **INSIDE)
x, y, z = START
scene.camera("start", START, (x, y + math.sin(TILT), z - math.cos(TILT)))
scene.save(OUTPUT)
print(f"{OUTPUT.name}: {len(TOWERS)} towers")
