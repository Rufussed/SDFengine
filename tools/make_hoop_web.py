"""Makes assets/scenes/scene19-hoop-web.glb: an enormous black hoop that stands in the ground, with a spider's web
stretched across it, and the spiderCreature on that.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_hoop_web.py --replace
That loses whatever was changed in Blender. She comes straight from DungeonBuilder, so this needs Blender's module:
pip install bpy

The web is built like those of garden spiders. Its middle is above that of the hoop, and the threads outwards are closer
together below. Above, the gaps between the threads that go around grow towards the edge, and below they are all
alike. Those threads are one long spiral. Around the small rings in the middle there is a zone without any.
See Zschokke 1993 and "Design features of the orb web of the spider, Araneus diadematus" (Behavioral Ecology).
"""

import math
import random
import tempfile
from pathlib import Path

from glb import Scene
from hexagon import put_on_platform
from merge import put_into
from output import scene_file
from spider import make_her

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. The hoop faces +z, where the player starts.
# ---------------------------------------------------------------------------------------------

HOOP = (30.0, 2.0, 2.0)     # How wide it is on the outside, how thick, and how deep.
SUNK = 0.6                  # With more than half a metre it is planted, and doesn't fall over.
SIDES = 96
CELL_SIZE = 0.25
# The threads outwards: how many, how far apart at the top and at the bottom compared to the sides, and how uneven.
SPOKES, WIDER_ABOVE, UNEVEN = 19, 0.25, 0.1
HUB_UP = 1.8                # How far the middle of the web is above that of the hoop.
HUB_RINGS = (0.25, 0.55, 0.9)
# The spiral: where it starts and ends, as a distance from the middle and as a share of the way to the hoop, how
# often it goes around, and how much wider its gaps are at the edge than halfway there, above the middle.
SPIRAL, TURNS, GROWS = (2.1, 0.95), 10, 0.4
# `elastic` is how hard the threads are to stretch, in kilopascals, and `tears_at` how many times their length they can
# be stretched to. She weighs about two tonnes, so they are thick.
SILK = {"elastic": 5000, "tears_at": 3.0, "string_slack": -0.3}
SPOKE, RING = 0.085, 0.055
# How many newtons it takes to pull something off a metre of the spiral. A lot, as it is so wide that whoever hangs in it
# touches only one or two of its threads.
STICKY = 80000
NECK_PIECES, NECK_LENGTH = 12, 1.5      # As in scene 16.
SHE_STARTS = (0.0, -0.3, 0.12)          # From the middle of the web. Her feet are not in the threads.

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene19-hoop-web.glb")
random.seed(3)

wide, thick, deep = HOOP
middle = wide / 2 - SUNK
inside = wide / 2 - thick
hub = middle + HUB_UP


def hoop():
    """The corners of its triangles, and the direction that each corner's side faces."""
    positions, normals = [], []

    def side(corners, facing):
        a, b, c, d = corners
        positions.extend((a, b, c, a, c, d))
        normals.extend([facing] * 6)

    rim = [(math.cos(math.tau * n / SIDES), math.sin(math.tau * n / SIDES)) for n in range(SIDES + 1)]
    for n, ((xa, ya), (xb, yb)) in enumerate(zip(rim, rim[1:])):
        x, y = (math.cos(math.tau * (n + 0.5) / SIDES), math.sin(math.tau * (n + 0.5) / SIDES))

        def at(radius, end, z):
            return ((xa, xb)[end] * radius, (ya, yb)[end] * radius, z * deep / 2)

        out, into = wide / 2, inside
        side((at(out, 0, 1), at(out, 0, -1), at(out, 1, -1), at(out, 1, 1)), (x, y, 0.0))
        side((at(into, 0, -1), at(into, 0, 1), at(into, 1, 1), at(into, 1, -1)), (-x, -y, 0.0))
        side((at(into, 0, 1), at(out, 0, 1), at(out, 1, 1), at(into, 1, 1)), (0.0, 0.0, 1.0))
        side((at(out, 0, -1), at(into, 0, -1), at(into, 1, -1), at(out, 1, -1)), (0.0, 0.0, -1.0))
    return positions, normals


def reach(angle):
    """How far it is from the middle of the web to the hoop."""
    up = HUB_UP * math.sin(angle)
    return math.sqrt(inside ** 2 - HUB_UP ** 2 + up ** 2) - up


def angles():
    """Which way the threads go, counted from straight down."""
    gaps = []
    for n in range(SPOKES):
        way = math.tau * (n + 0.5) / SPOKES - math.pi / 2
        gaps.append((1 + WIDER_ABOVE * math.sin(way)) * (1 + random.uniform(-UNEVEN, UNEVEN)))
    found, angle = [], -math.pi / 2 - gaps[0] / sum(gaps) * math.pi
    for gap in gaps:
        found.append(angle)
        angle += math.tau * gap / sum(gaps)
    return found


def place(angle, radius):
    return (round(radius * math.cos(angle), 4), round(hub + radius * math.sin(angle), 4), 0.0)


ways = angles()
on_spoke = [[0.0, *HUB_RINGS] for _ in ways]
rings, hub_rings = [], []
for radius in HUB_RINGS:
    spots = [place(angle, radius) for angle in ways]
    hub_rings += zip(spots, spots[1:] + spots[:1])
last = None
for step in range(TURNS * SPOKES + 1):
    n = step % SPOKES
    share = step / (TURNS * SPOKES)
    above = (1 + math.sin(ways[n])) / 2
    grown = share * (1 - above * GROWS * (1 - share))
    start, end = SPIRAL[0], SPIRAL[1] * reach(ways[n])
    radius = start + (end - start) * grown
    on_spoke[n].append(radius)
    spot = place(ways[n], radius)
    if last:
        rings.append((last, spot))
    last = spot
spokes = []
for angle, spots in zip(ways, on_spoke):
    # Just into the hoop, which is not quite round.
    way = [place(angle, radius) for radius in (*spots, reach(angle) + 0.03)]
    spokes += zip(way, way[1:])

scene = Scene()
ground = scene.material("ground", (0.23, 0.21, 0.25), 1.0)
scene.box("ground-colvis", (1000, 1, 1000), (0, -0.5, 0), ground)
black = scene.material("black", (0.012, 0.011, 0.014), 0.45)
silk = scene.material("silk", (0.86, 0.88, 0.92), 0.35)
scene.box("hoop-mesh-sdf", (1, 1, 1), (0, middle, 0), scene.mesh(*hoop(), black), cell_size=CELL_SIZE, density=1.0)
# Only the spiral is sticky, so whoever isn't a spider can climb on the other threads.
scene.strings("web-spokes-string", spokes, silk, string_diameter=SPOKE, **SILK)
scene.strings("web-hub-string", hub_rings, silk, string_diameter=RING, **SILK)
scene.strings("web-rings-string", rings, silk, string_diameter=RING, stickiness=STICKY, **SILK)
scene.camera("start", (13.0, 6.0, 30.0), (0, 13.0, 0))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 45)
with tempfile.TemporaryDirectory() as folder:
    her = Path(folder) / "her.glb"
    make_her(her, NECK_PIECES, NECK_LENGTH)
    x, y, z = SHE_STARTS
    # With her back to the player and her head down, as spiders sit in the middle of their webs.
    put_into(OUTPUT, her, (x, hub + y, z), (math.sqrt(0.5), 0.0, 0.0, math.sqrt(0.5)))
length = sum(math.dist(*edge) for edge in spokes + hub_rings + rings)
print(f"wrote {OUTPUT}, with {length:.0f} m of thread")
