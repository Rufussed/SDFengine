"""Makes assets/scenes/scene20-snow-and-sand.glb: a field of snow beside a strip of beach, with solid blocks of both.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_snow_and_sand.py --replace
That loses whatever was changed in Blender. It needs only Python.

The game puts the player and a few crates in it, see `furnish_beach` in lab.rs of the characters.
docs/blender-naming.md tells about `-snow`, `-sand` and `imprint`.
"""

from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. The player starts at +z, between the two fields.
# ---------------------------------------------------------------------------------------------

FIELD = (8, 16)             # Of each of the two, along x and z.
GAP = 1.0                   # Between them.
SNOW = 0.2                  # How deep they are.
SAND = 0.12
SLABS = (2.6, 0.24)         # Low steps of solid snow and sand: how wide and high.
CUBE = 1.2
CASTLE = (1.9, 0.55)        # The width and height of its walls.
TOWER = (0.62, 0.95)

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene20-snow-and-sand.glb")

scene = Scene()
ground = scene.material("rock", (0.20, 0.19, 0.19), 1.0)
LOOKS = {
    "snow": scene.material("snow", (0.80, 0.88, 1.0), 1.0),
    "sand": scene.material("sand", (0.50, 0.36, 0.20), 1.0),
}

scene.box("ground-colvis", (1000, 1, 1000), (0, -0.5, 0), ground)
for side, name, deep in ((-1, "snow", SNOW), (1, "sand", SAND)):
    x = side * (GAP + FIELD[0]) / 2
    scene.box(f"field-{name}", (FIELD[0], deep, FIELD[1]), (x, deep / 2, 0), LOOKS[name])
    wide, high = SLABS
    back = -FIELD[1] / 2 - 1
    for n in range(2):
        # The second one lies on the first.
        scene.box(f"slab-{n}-{name}-cuboid-sdf", (wide - n, high, wide), (x - side * 1.6, high * (n + 0.5), back - 1.3 - n * 0.2),
                  LOOKS[name], substance=name)
    scene.box(f"cube-{name}-cuboid-sdf", (CUBE, CUBE, CUBE), (x + side * 2.2, CUBE / 2, back - 1), LOOKS[name], substance=name)

# A sandcastle on the bare rock at the far end.
wide, high = CASTLE
middle = (0, -FIELD[1] / 2 - 6)
scene.box("keep-cuboid-sdf", (wide, high, wide), (middle[0], high / 2, middle[1]), LOOKS["sand"], substance="sand")
across, tall = TOWER
for n, (x, z) in enumerate(((1, 1), (1, -1), (-1, -1), (-1, 1))):
    at = (middle[0] + x * wide / 2, tall / 2, middle[1] + z * wide / 2)
    scene.cylinder(f"tower-{n}-cylinder-sdf", (across, tall, across), at, LOOKS["sand"], substance="sand")

scene.camera("start", (0, 4.5, 13.5), (0, 0, -1))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 24)
print(f"wrote {OUTPUT}")
