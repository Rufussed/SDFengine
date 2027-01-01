"""Makes assets/scenes/scene17-gingerbread.glb: two gingerbread men of jelly, cut out of one piece each.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_gingerbread.py --replace
That loses whatever was changed in Blender. It needs only Python.

The game puts bones into them: the player walks with the first one, and the second one goes round in a circle, see
src/gingerbread.rs. The bones have to fit the model, so its joints are where the engine's rapier/jelly_man.rs says.
"""

import math

from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. They face +z.
# ---------------------------------------------------------------------------------------------

# The outline: lines from one point to another that are this thick to either side, each on the right and the left.
PARTS = [
    ((0.0, 1.05), (0.0, 1.36), 0.225),  # belly and chest
    ((0.0, 1.79), (0.0, 1.79), 0.25),  # head
    ((0.20, 1.54), (0.84, 1.36), 0.115),  # arm
    ((0.17, 1.02), (0.30, 0.125), 0.125),  # leg
]
# How softly those run into each other, half the thickness of the dough, and how round its edges are.
BLEND = 0.05
HALF_THICK = 0.14
ROUND = 0.07
# Size of the triangles.
STEP = 0.04

# How hard it is to stretch in kilopascals, when it tears, how far it can be knocked out of shape, and the cells.
DOUGH = {"elastic": 15, "tears_at": 6.0, "flex": 0.1, "cell_size": 0.025}
# Name, where it stands, colour.
MEN = [
    ("gingerbread-player", (0, 0, 2.5), (0.42, 0.13, 0.025)),
    ("gingerbread-circler", (0, 0, -2.5), (0.50, 0.19, 0.04)),
]

# ---------------------------------------------------------------------------------------------


def line(p, a, b, radius):
    way = (b[0] - a[0], b[1] - a[1])
    off = (p[0] - a[0], p[1] - a[1])
    square = way[0] ** 2 + way[1] ** 2
    share = min(max((off[0] * way[0] + off[1] * way[1]) / square, 0), 1) if square else 0
    return math.hypot(off[0] - way[0] * share, off[1] - way[1] * share) - radius


def distance(x, y, z):
    """To the surface, negative inside."""
    flat = None
    for part in PARTS:
        far = line((abs(x), y), *part)
        if flat is None:
            flat = far
        else:
            mix = max(BLEND - abs(flat - far), 0) / BLEND
            flat = min(flat, far) - mix * mix * BLEND / 4
    across, along = flat + ROUND, abs(z) - HALF_THICK + ROUND
    return math.hypot(max(across, 0), max(along, 0)) + min(max(across, along), 0) - ROUND


def surface():
    """A closed mesh around it: one corner in each cell of a grid that the surface goes through."""
    lo, hi = (-1.04, -0.08, -0.24), (1.04, 2.16, 0.24)
    counts = [round((b - a) / STEP) + 1 for a, b in zip(lo, hi)]
    place = [[a + n * STEP for n in range(count)] for a, count in zip(lo, counts)]
    far = {(i, j, k): distance(x, y, z) for i, x in enumerate(place[0]) for j, y in enumerate(place[1])
           for k, z in enumerate(place[2])}

    def slope(p):
        small = 1e-3
        out = []
        for axis in range(3):
            up, down = list(p), list(p)
            up[axis] += small
            down[axis] -= small
            out.append(distance(*up) - distance(*down))
        size = math.hypot(*out) or 1.0
        return tuple(c / size for c in out)

    corners = {}

    def corner(cell):
        if cell not in corners:
            crossings = []
            for axis in range(3):
                for n in range(4):
                    a = list(cell)
                    a[(axis + 1) % 3] += n & 1
                    a[(axis + 2) % 3] += n >> 1
                    b = list(a)
                    b[axis] += 1
                    da, db = far[tuple(a)], far[tuple(b)]
                    if (da < 0) != (db < 0):
                        p = [place[i][a[i]] for i in range(3)]
                        p[axis] += STEP * da / (da - db)
                        crossings.append(p)
            p = [sum(c) / len(crossings) for c in zip(*crossings)]
            # Onto the surface.
            for _ in range(2):
                out, off = slope(p), distance(*p)
                p = [c - o * off for c, o in zip(p, out)]
            corners[cell] = tuple(p), slope(p)
        return corners[cell]

    positions, normals = [], []
    for node, here in far.items():
        for axis in range(3):
            other = list(node)
            other[axis] += 1
            there = far.get(tuple(other))
            if there is None or (here < 0) == (there < 0):
                continue
            around = []
            for u, v in ((0, 0), (-1, 0), (-1, -1), (0, -1)):
                cell = list(node)
                cell[(axis + 1) % 3] += u
                cell[(axis + 2) % 3] += v
                around.append(corner(tuple(cell)))
            if here >= 0:
                around.reverse()
            for n in (0, 1, 2, 0, 2, 3):
                positions.append(around[n][0])
                normals.append(around[n][1])
    return positions, normals


if __name__ == "__main__":
    output = scene_file("scene17-gingerbread.glb")
    scene = Scene()
    ground = scene.material("ground", (0.36, 0.40, 0.42), 1.0)
    scene.box("ground-colvis", (1000, 1, 1000), (0, -0.5, 0), ground)
    positions, normals = surface()
    low = min(p[1] for p in positions)
    for name, (x, y, z), colour in MEN:
        look = scene.material(name, colour, 0.4)
        shape = scene.mesh(positions, normals, look)
        scene.box(f"{name}-mesh-sdf", (1, 1, 1), (x, y - low, z), shape, **DOUGH)
    # A few steps to walk up.
    stone = scene.material("step", (0.5, 0.46, 0.42), 0.9)
    for n in range(4):
        height = 0.2 * (n + 1)
        scene.box(f"step-{n + 1}-colvis", (3.0, height, 0.5), (8.0, height / 2, 1.0 - 0.5 * n), stone)
    scene.box("landing-colvis", (3.0, 0.8, 3.0), (8.0, 0.4, -2.25), stone)
    scene.camera("start", (0, 2.4, 9.0), (0, 1.1, 0))
    scene.save(output)
    put_on_platform(output, 24)
    print(f"wrote {output}, {len(positions) // 3} triangles each")
