"""Makes assets/scenes/scene18-web.glb: spider webs to throw things into, walk into, shoot and slice.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_web.py --replace
That loses whatever was changed in Blender. It needs only Python.

A web is an object of edges without faces, whose name ends in -string. The ends that touch something solid are held by
that. The game puts the player and the crates in it, see `furnish_web` in lab.rs of the characters.
"""

import math
import random

from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. `elastic` is how hard it is to stretch, in kilopascals, and
# `tears_at` how many times its length it can be stretched to.
# ---------------------------------------------------------------------------------------------

SILK = {"elastic": 4000, "tears_at": 3.0}
# How thick the threads are: the ones from the middle outwards, and those that go around.
SPOKE, RING = 0.045, 0.028
# The rings of the upright one are sticky: how hard something has to be pulled to come off a metre of them, in newtons.
STICKINESS = 10000
# The upright web: how many threads from the middle, how many around, and the middle of it.
SPOKES, RINGS = 14, 9
MIDDLE = (0.0, 3.3)
# It hangs between two pillars that can be broken: how far apart they are, their width and height.
PILLARS = (7.0, 0.9, 7.5)
# The one that lies flat in a square frame: where, how wide that is on the inside, its height, and how thick it is.
FLAT = (6.7, 0.0)
FRAME = (4.6, 2.6, 0.35)
FLAT_SPOKES, FLAT_RINGS = 12, 6

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene18-web.glb")
random.seed(8)


def web(reach, spokes, rings, hub):
    """A web around (0, 0), as (spokes, rings): lists of edges between places (u, v). `reach` tells how far away the
    frame is in a direction. `hub` is the radius of the smallest ring."""
    angles = [math.tau * (n + random.uniform(-0.2, 0.2)) / spokes for n in range(spokes)]
    far = [reach(math.cos(a), math.sin(a)) for a in angles]
    # Rings sag towards the middle between two spokes anyway, as they are straight there.
    shares = [(hub + (0.84 - hub) * (k / (rings - 1)) ** 0.9) for k in range(rings)]
    nearest = min(far)

    def at(n, k):
        # Further out, the rings follow the shape of the frame more.
        share = shares[k] * (1 + random.uniform(-0.02, 0.02))
        radius = share * (nearest + (far[n] - nearest) * shares[k])
        return (round(radius * math.cos(angles[n]), 4), round(radius * math.sin(angles[n]), 4))

    places = [[at(n, k) for k in range(rings)] for n in range(spokes)]
    lines, around = [], []
    for n in range(spokes):
        end = (far[n] * math.cos(angles[n]), far[n] * math.sin(angles[n]))
        way = [(0.0, 0.0), *places[n], (round(end[0], 4), round(end[1], 4))]
        lines += zip(way, way[1:])
        around += [(places[n][k], places[(n + 1) % spokes][k]) for k in range(rings)]
    return lines, around


def in_box(left, right, low, high):
    """How far it is from (0, 0) to the sides of a rectangle around it."""
    def reach(x, y):
        across = (right if x > 0 else -left) / abs(x) if abs(x) > 1e-9 else math.inf
        up = (high if y > 0 else -low) / abs(y) if abs(y) > 1e-9 else math.inf
        return min(across, up)
    return reach


scene = Scene()
ground = scene.material("ground", (0.30, 0.29, 0.33), 1.0)
scene.box("ground-colvis", (1000, 1, 1000), (0, -0.5, 0), ground)
silk = scene.material("silk", (0.86, 0.88, 0.92), 0.35)
stone = scene.material("dark stone", (0.17, 0.15, 0.19), 0.9)
beam = scene.material("frame", (0.13, 0.10, 0.12), 0.8)

# The upright one, between two pillars that are planted in the ground, and the ground itself. Its upper threads go to the
# pillars too, as there is nothing above it.
apart, wide, high = PILLARS
for side, name in ((-1, "left"), (1, "right")):
    scene.box(f"pillar-{name}-cuboid-sdf", (wide, high + 1, wide), (side * (apart + wide) / 2, (high - 1) / 2, 0), stone,
              cell_size=0.15, strength=900, crumble=0.5)
x, y = MIDDLE
half = apart / 2
box = in_box(-half, half, -y, high - 0.5 - y)
# The top of the web is a thread from pillar to pillar, which the spokes end on.
bridge_at = high - 0.5 - y
spokes, rings = web(box, SPOKES, RINGS, 0.07)
tops = sorted({end for _, end in spokes if abs(end[1] - bridge_at) < 1e-3})
bridge = [(-half, bridge_at), *tops, (half, bridge_at)]
bridge = list(zip(bridge, bridge[1:]))


def upright(edges):
    return [tuple((round(x + u, 4), round(y + v, 4), 0.0) for u, v in edge) for edge in edges]


scene.strings("web-spokes-string", upright(spokes + bridge), silk, string_diameter=SPOKE, **SILK)
scene.strings("web-rings-string", upright(rings), silk, string_diameter=RING, stickiness=STICKINESS, **SILK)

# The one that lies flat.
inside, up, thick = FRAME
x, z = FLAT
for n, (dx, dz) in enumerate(((-1, 0), (1, 0), (0, -1), (0, 1))):
    off = (inside + thick) / 2
    size = (thick, thick, inside + 2 * thick) if dx else (inside, thick, thick)
    scene.box(f"frame-{n}-colvis", size, (x + dx * off, up, z + dz * off), beam)
for n, (dx, dz) in enumerate(((-1, -1), (1, -1), (1, 1), (-1, 1))):
    off = (inside + thick) / 2
    tall = up - thick / 2
    scene.box(f"leg-{n}-colvis", (thick, tall, thick), (x + dx * off, tall / 2, z + dz * off), beam)
half = inside / 2
spokes, rings = web(in_box(-half, half, -half, half), FLAT_SPOKES, FLAT_RINGS, 0.14)
level = [tuple((round(x + u, 4), up, round(z + v, 4)) for u, v in edge) for edge in spokes]
scene.strings("net-spokes-string", level, silk, string_diameter=SPOKE, **SILK)
level = [tuple((round(x + u, 4), up, round(z + v, 4)) for u, v in edge) for edge in rings]
scene.strings("net-rings-string", level, silk, string_diameter=RING, **SILK)

scene.camera("start", (0, 2.8, 12.0), (1.0, 2.6, 0))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 28)
print(f"wrote {OUTPUT}")
