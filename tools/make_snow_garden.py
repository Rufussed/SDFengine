"""Makes assets/scenes/scene09-snow-garden.glb: a walled garden under a layer of soft snow, to leave footprints in.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_snow_garden.py --replace
That loses whatever was changed in Blender. It needs only Python.

The game puts the player and two ragdolls in it, see `furnish_garden` in the engine's rapier/lab.rs.
docs/blender-naming.md tells about `-snow`.
"""

import math

from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. The player starts in the middle of the side at +z.
# ---------------------------------------------------------------------------------------------

GARDEN = 20                 # Both ways, inside the wall.
SNOW = 0.2                  # How deep it is.
SNOW_CELL_SIZE = 0.025
WALL = (0.6, 1.5)           # Thickness and height.
POST = (0.9, 1.9)
CELL_SIZE = 0.1             # Of what can be carved.
STRENGTH = 400

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene09-snow-garden.glb")

scene = Scene()
ground = scene.material("earth", (0.50, 0.56, 0.66), 1.0)
snow = scene.material("snow", (0.80, 0.88, 1.0), 1.0)
stone = scene.material("stone", (0.30, 0.29, 0.28), 0.9)
bark = scene.material("bark wood", (0.13, 0.08, 0.05), 1.0)
needles = scene.material("needles", (0.035, 0.11, 0.05), 1.0)

scene.box("ground-colvis", (1000, 1, 1000), (0, -0.5, 0), ground)
scene.box("garden-snow", (GARDEN, SNOW, GARDEN), (0, SNOW / 2, 0), snow, cell_size=SNOW_CELL_SIZE)


def carvable(name, size, centre, look, turn=0.0, **more):
    scene.box(f"{name}-cuboid-sdf", size, centre, look, turn, cell_size=CELL_SIZE, strength=STRENGTH, **more)


# The wall.
thick, high = WALL
middle = (GARDEN + thick) / 2
for n in range(4):
    turn = n * math.pi / 2
    x, z = round(math.sin(turn)) * middle, round(math.cos(turn)) * middle
    along = (GARDEN - POST[0] + thick, high, thick)
    size = along if n % 2 == 0 else (thick, high, along[0])
    carvable(f"wall-{n}", size, (x, high / 2, z), stone)
for n, (x, z) in enumerate(((1, 1), (1, -1), (-1, -1), (-1, 1))):
    carvable(f"post-{n}", (POST[0], POST[1], POST[0]), (x * middle, POST[1] / 2, z * middle), stone)

# Boulders and a bench.
for n, (x, z, width) in enumerate(((-6.2, -2.5, 1.3), (-5.2, -3.3, 0.8), (6.6, 3.6, 1.0))):
    carvable(f"boulder-{n}", (width, width * 0.75, width * 0.85), (x, width * 0.375, z), stone, 0.5 + n)
for side in (-0.8, 0.8):
    carvable("bench-leg", (0.3, 0.45, 0.5), (3 + side, 0.225, -8.6), stone)
carvable("bench-seat", (2.2, 0.15, 0.6), (3, 0.525, -8.6), stone)

# Firs: a trunk, and cones that get smaller.
for n, (x, z, height) in enumerate(((-7.2, -7.0, 5.4), (6.9, -5.6, 4.4), (-7.4, 4.4, 3.8))):
    trunk = height * 0.5
    scene.cylinder(f"trunk-{n}-cylinder-sdf", (0.36, trunk, 0.36), (x, trunk / 2, z), bark,
                   cell_size=0.06, strength=STRENGTH)
    for tier, (width, low, tall) in enumerate(((0.52, 0.20, 0.42), (0.42, 0.42, 0.34), (0.30, 0.62, 0.38))):
        scene.cone(f"tier-{n}-{tier}-cone-sdf", (width * height, tall * height, width * height),
                   (x, (low + tall / 2) * height, z), needles, cell_size=0.08, strength=STRENGTH)

scene.camera("start", (4.5, 5.5, 12.5), (-0.5, 0, -0.5))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 30)
print(f"wrote {OUTPUT}")
