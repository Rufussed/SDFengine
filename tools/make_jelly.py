"""Makes assets/scenes/scene15-jelly.glb: elastic things to shoot, slice, push and drop crates on.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_jelly.py --replace
That loses whatever was changed in Blender. It needs only Python.

The game puts the player and the crates in it, see `furnish_jelly` in the engine's rapier/lab.rs.
"""

from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. `elastic` is how hard it is to stretch, in kilopascals, and
# `tears_at` how many times its length it can be stretched to, and `softness` how far a blow can
# bend it, from 0 to 1.
# ---------------------------------------------------------------------------------------------

# Name, size, middle, colour, cell size, elastic, tears_at, softness.
THINGS = [
    ("jelly", (2, 2, 2), (0, 1, 0), (0.16, 0.62, 0.10), 0.05, 60, 2.2, 0.3),
    ("rubber", (1.2, 1.2, 1.2), (3.6, 0.6, 0.6), (0.85, 0.26, 0.03), 0.05, 400, 3.0, 0.2),
    # Its upper end is inside the beam, which holds it.
    ("strip", (0.6, 2.3, 0.3), (-3.8, 2.0, 0), (0.62, 0.05, 0.28), 0.05, 60, 2.2, 0.3),
]
# The frame that the strip hangs from: how far apart its posts are, their height and thickness.
FRAME = (2.2, 3.3, 0.3)

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene15-jelly.glb")

scene = Scene()
ground = scene.material("ground", (0.34, 0.33, 0.36), 1.0)
scene.box("ground-colvis", (1000, 1, 1000), (0, -0.5, 0), ground)

for name, size, middle, colour, cell, elastic, tears_at, softness in THINGS:
    look = scene.material(name, colour, 0.2)
    scene.box(f"{name}-cuboid-sdf", size, middle, look, cell_size=cell, elastic=elastic, tears_at=tears_at,
              softness=softness)

wide, high, thick = FRAME
x = THINGS[2][2][0]
wood = scene.material("frame", (0.16, 0.13, 0.15), 0.8)
for side, name in ((-1, "left"), (1, "right")):
    scene.box(f"post-{name}-colvis", (thick, high - thick, thick), (x + side * wide / 2, (high - thick) / 2, 0), wood)
scene.box("beam-colvis", (wide + thick, thick, thick * 1.4), (x, high - thick / 2, 0), wood)

scene.camera("start", (0, 2.6, 9.0), (0, 1.0, 0))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 24)
print(f"wrote {OUTPUT}")
