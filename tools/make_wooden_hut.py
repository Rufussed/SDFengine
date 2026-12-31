"""Makes assets/scenes/scene10-wooden-hut.glb: a wooden hut, a fence, a tree and a water tank, to set on fire and to put out.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_wooden_hut.py --replace
That loses whatever was changed in Blender. It needs only Python.

Everything whose material is called wood, bark or leaves burns, see "Fire" in docs/blender-naming.md.
"""

import math

from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up.
# ---------------------------------------------------------------------------------------------

CELL_SIZE = 0.1             # Of the hut and the fence.
HUT = (4.0, 2.6, 3.6)       # From post to post, and the height of those.
POST = 0.3
BOARD = 0.2
TANK = (3.0, 1.8, 3.0)      # Outside.
TANK_AT = (-1.0, 4.6, -5.2) # The middle of its underside. It stands behind the hut and above it.
TANK_WALL = 0.3
WATER_CELL_SIZE = 0.25
TREE = (7.2, -1.2)
TRUNK = 3.6

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene10-wooden-hut.glb")

scene = Scene()
ground = scene.material("grass", (0.16, 0.22, 0.09), 1.0)
wood = scene.material("wood", (0.40, 0.23, 0.10), 0.9)
dark = scene.material("dark wood", (0.22, 0.12, 0.06), 0.9)
bark = scene.material("bark", (0.16, 0.10, 0.06), 1.0)
leaves = scene.material("leaves", (0.10, 0.26, 0.05), 1.0)
stone = scene.material("stone", (0.36, 0.35, 0.33), 0.9)
water = scene.material("water", (0.1, 0.3, 0.4), 0.1)

scene.box("ground-colvis", (600, 1, 600), (0, -0.5, 0), ground)


def beam(name, size, centre, look=wood, **more):
    return scene.box(f"{name}-cuboid-sdf", size, centre, look, cell_size=CELL_SIZE, **more)


# The hut: posts, walls on three sides, beams on top and a flat roof of boards.
wide, high, deep = HUT
x, z = wide / 2, deep / 2
for n, (sx, sz) in enumerate(((1, 1), (1, -1), (-1, -1), (-1, 1))):
    beam(f"post-{n}", (POST, high, POST), (sx * x, high / 2, sz * z), dark)
beam("wall-back", (wide - POST, high - 0.2, BOARD), (0, high / 2, -z))
for side in (-1, 1):
    beam(f"wall-{side}", (BOARD, high - 0.8, deep - POST), (side * x, (high - 0.8) / 2, 0))
    beam(f"plate-{side}", (POST, POST, deep + 0.9), (side * x, high + POST / 2, 0), dark)
for n in range(5):
    beam(f"roof-{n}", (wide + 1.0, BOARD, 0.9), (0, high + POST + BOARD / 2, (n - 2) * 0.9))

# A table inside.
beam("table", (1.4, 0.2, 0.8), (0.4, 0.9, -0.5))
for side in (-0.5, 0.5):
    beam("table-leg", (0.2, 0.8, 0.6), (0.4 + side, 0.4, -0.5), dark)

# A fence from the hut to the tree.
for n in range(5):
    beam(f"stake-{n}", (0.2, 1.3, 0.2), (2.9 + n * 0.9, 0.65, -0.3 - n * 0.2), dark)
for n in range(4):
    for y in (0.5, 1.0):
        beam(f"rail-{n}", (0.9, 0.2, 0.2), (3.35 + n * 0.9, y, -0.4 - n * 0.2))
beam("rail-hut", (0.9, 0.2, 0.2), (2.45, 1.0, -0.3))

# The tree. The leaves are ordinary meshes that hang on its wood.
tx, tz = TREE
trunk = scene.cylinder("trunk-cylinder-sdf", (0.5, TRUNK, 0.5), (tx, TRUNK / 2, tz), bark, cell_size=0.08)


def tuft(on, centre, width):
    """Leaves around a point."""
    for k in range(3):
        a = k * 2.1 + centre[0] * 3 + centre[2]
        at = (centre[0] + 0.3 * width * math.cos(a), centre[1] + 0.12 * (k - 1), centre[2] + 0.3 * width * math.sin(a))
        size = width * (0.85 + 0.15 * k)
        scene.hang(scene.cone(f"leaves-{len(scene.nodes)}", (size, size * 0.9, size), at, leaves), on)


for n in range(6):
    a = n * math.pi / 3 + 0.3
    y = 2.0 + 0.26 * n
    long = 1.5 - 0.1 * n
    # Branches run along x or z, because what is turned can hold nothing in this file.
    along_x = abs(math.cos(a)) > abs(math.sin(a))
    sx, sz = (math.copysign(1, math.cos(a)), 0) if along_x else (0, math.copysign(1, math.sin(a)))
    size = (long, 0.16, 0.16) if along_x else (0.16, 0.16, long)
    limb = scene.box(f"branch-{n}-cuboid-sdf", size, (tx + sx * long / 2, y, tz + sz * long / 2), bark, cell_size=0.08)
    for share in (0.65, 1.0):
        tuft(limb, (tx + sx * long * share, y + 0.2, tz + sz * long * share), 0.95)
for y, width in ((3.3, 1.5), (3.9, 1.3)):
    tuft(trunk, (tx, y, tz), width)

# The tank, on two walls of stone. Shoot a hole in its front.
cx, low, cz = TANK_AT
tw, th, td = TANK
for side in (-1, 1):
    scene.box(f"stand-{side}-cuboid-sdf", (0.6, low, td), (cx + side * (tw / 2 - 0.3), low / 2, cz), stone, cell_size=0.2)
scene.box("tank-cuboid-sdf", TANK, (cx, low + th / 2, cz), stone, cell_size=0.15)
inside = (tw - 2 * TANK_WALL, th, td - 2 * TANK_WALL)
scene.box("inside-cuboid-sdf-sub", inside, (cx, low + TANK_WALL + th / 2, cz), stone)
depth = th - TANK_WALL - 0.3
scene.box("water-complex", (inside[0], depth, inside[2]), (cx, low + TANK_WALL + depth / 2, cz), water,
          cell_size=WATER_CELL_SIZE)

scene.camera("start", (4.5, 3.6, 11.5), (1.6, 1.9, 0))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 30)
print(f"wrote {OUTPUT}")
