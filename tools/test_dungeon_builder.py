"""Tests the DungeonBuilder addon in Blender's Python module, together with SDFify.

pip install bpy, then python tools/test_dungeon_builder.py [level to write, for a look at it in the game]
"""

import json
import math
import os
import struct
import sys
import tempfile
from pathlib import Path

FOLDER = Path(tempfile.mkdtemp())
os.environ["BLENDER_USER_RESOURCES"] = str(FOLDER / "blender")

import bpy  # noqa: E402  It reads the line above when it starts.

from pack_addons import TOOLS, pack  # noqa: E402

pack("sdfify", FOLDER / "sdfify.zip")
sys.path = [path for path in sys.path if Path(path or ".").resolve() != TOOLS]
for path in (FOLDER / "sdfify.zip", TOOLS / "dungeon_builder.py"):
    bpy.ops.preferences.addon_install(filepath=str(path))
    bpy.ops.preferences.addon_enable(module=path.stem)

import dungeon_builder  # noqa: E402
from sdfify import settings  # noqa: E402

LEVEL = sys.argv[1] if len(sys.argv) > 1 else str(FOLDER / "level.glb")

for thing in list(bpy.context.scene.objects):
    bpy.data.objects.remove(thing)
scene = bpy.context.scene
s = scene.dungeon_builder
s.live, s.span, s.rooms, s.radius, s.high, s.ground = False, 45, 3, 5, 39.33, False


def build():
    assert bpy.ops.dungeon.build() == {"FINISHED"}
    bpy.context.view_layer.update()
    return {tuple(one["dungeon_cell"]): one.location.copy() for one in s.copies.objects}


def corners(thing):
    return [tuple(corner.co) for corner in thing.data.vertices]


def off_grid(numbers, cell):
    return max(abs(number/cell - round(number/cell)) for number in numbers)


def tones():
    """What the pavers take for the middle of the tile, at each corner of each. It has to be the same for all of one."""
    node = s.floor.data.materials[0].node_tree.nodes["Half-cell units"]
    scale = node.inputs[1].default_value if node.operation == "MULTIPLY" else [node.inputs["Scale"].default_value] * 3
    local = s.floor.data.attributes["tile_xy"].data
    middles = [[co[axis]*scale[axis] - local[n].vector[axis] for axis in (0, 1)]
               for n, co in enumerate(corners(s.floor))]
    return max(max(abs(a - b) for a, b in zip(middle, middles[n - n % 12]))
               for n, middle in enumerate(middles))


# Without fitting, everything is as it was in version 1.1.
regular = build()
assert len(regular) > 20
assert all(math.isclose(y, r*3*math.sqrt(3)/2, abs_tol=1e-4) and math.isclose(x, 3*(q + r/2), abs_tol=1e-4)
           for (q, r), (x, y, _) in regular.items())
assert math.isclose(max(z for *_, z in corners(s.rocks)), 39.33, abs_tol=1e-4)
assert "cell_size" not in s.rocks
rim = tones()  # The rim of the floor is inset, which shifts it a little.

# A pillar that somebody deleted, and the SDFify modifier.
gone = next(iter(regular))
bpy.data.objects.remove(next(one for one in s.copies.objects if tuple(one["dungeon_cell"]) == gone))
s.fit = True
fit = build()
assert fit.keys() == regular.keys() - {gone}, "fitting should not change the maze"
assert math.isclose(s.rocks["cell_size"], .3, abs_tol=1e-5)
pillar = corners(s.rocks)
assert off_grid([number for corner in pillar for number in corner], .3) < 1e-3, pillar
assert [round(max(axis), 4) for axis in zip(*pillar)] == [1.5, 1.8, 39.3], pillar
# Neighbours touch: they share the corners between them.
flat = [(x, y) for x, y, z in pillar if z == 0]
place = {cell: {(round(spot.x + x, 3), round(spot.y + y, 3)) for x, y in flat} for cell, spot in fit.items()}
pairs = [(cell, (cell[0]+a, cell[1]+b)) for cell in fit for a, b in ((1, 0), (0, 1), (1, -1))
         if (cell[0]+a, cell[1]+b) in fit]


def shared(one, other):
    return sum(any(math.dist(p, q) < 3e-3 for q in place[other]) for p in place[one])


assert pairs and all(shared(*pair) == 2 for pair in pairs)
# The tops stay as high as they were, but for whole cells.
assert all(math.isclose(fit[cell].z + 39.3, regular[cell].z + 39.33, abs_tol=.1501) for cell in fit)
assert off_grid([spot.z for spot in fit.values()], .3) < 1e-3
# The floor lies under them, and its pavers know their tiles.
assert math.isclose(max(y for _, y, _ in corners(s.floor)) / max(p.y for p in map(fit.get, fit)), 1, abs_tol=.2)
assert tones() < rim + .02, (tones(), rim)

# SDFify takes the cell size over, and keeps it when the pillar is built again with another.
master = s.rocks
bpy.context.view_layer.update()
one = settings.add_modifier(master)
assert math.isclose(settings.setting(one, "Cell Size").value, .3, abs_tol=1e-5)
s.grid_cell = 3/14
build()
assert math.isclose(settings.setting(one, "Cell Size").value, 3/14, abs_tol=1e-5)
assert off_grid([number for corner in corners(s.rocks) for number in corner], 3/14) < 1e-3
assert dungeon_builder.irregular(s) < .01

# Back to regular hexagons.
s.fit = False
back = build()
assert all((back[cell] - regular[cell]).length < 1e-4 for cell in fit) and back.keys() == fit.keys()
assert abs(tones() - rim) < 1e-3

# Pillars that somebody moved up or down stay so with Live Update, but not if the terrain changes.
moved = s.copies.objects[0]
cell = tuple(moved["dungeon_cell"])
moved.location.z += 2
for on in (True, False):
    s.fit = on
    bpy.ops.dungeon.build(incremental=True)
    top = moved.location.z + max(z for *_, z in corners(s.rocks))
    assert math.isclose(top, regular[cell].z + 39.33 + 2, abs_tol=.31), (on, top)
    assert not on or off_grid([top], s.grid_cell) < 1e-3
s.scale = 20
bpy.ops.dungeon.build(incremental=True)
rolled = moved.location.z
assert math.isclose(build()[cell].z, rolled, abs_tol=1e-4), "new terrain should reset it"
s.scale = 18

# A saved layout remembers it.
s.fit = True
s.grid_cell = .3
build()
assert bpy.ops.dungeon.layout(action="SAVE", title="kept") == {"FINISHED"}
assert scene.dungeon_layouts[0].settings.fit and math.isclose(scene.dungeon_layouts[0].settings.grid_cell, .3, abs_tol=1e-5)

# A solid floor: one hexagon that the game takes for ground, with its rim inside the outermost pillars.
s.low, s.high = .3, 20.1
s.ground = True
stand = build()
assert "-colvis" in s.floor.name and len(s.floor.data.vertices) == 12
long = max(z for *_, z in corners(s.rocks))
assert math.isclose(long, 21.3, abs_tol=1e-4)
tops = [spot.z + long for spot in stand.values()]
assert math.isclose(min(tops), .3, abs_tol=.31) and max(tops) < 20.11 and off_grid(tops, .3) < 1e-3
assert max(spot.z for spot in stand.values()) < -1, "all should be sunk into the floor"
assert min(z for *_, z in corners(s.floor)) <= min(spot.z for spot in stand.values()) + 1e-3, "and not come out below"
field = [spot for spot in dungeon_builder.fitted(list(dungeon_builder.cells(s)), s)]
ends = [(x, y) for x, y, z in corners(s.floor) if z == 0]
for (ax, ay), (bx, by) in zip(ends, ends[1:] + ends[:1]):
    out = [((x-ax)*(by-ay) - (y-ay)*(bx-ax)) / math.hypot(bx-ax, by-ay) for x, y in field]
    # The rim goes through the last pillar of every row, a quarter of a cell from the middle or from the face.
    assert .2*s.width < max(out) < .3*s.width, max(out)
for side in s.floor.data.polygons:
    assert s.floor.data.materials[side.material_index] == s.rocks.data.materials[0]
scene["kept"] = s.floor.name
build()
assert s.floor.name == scene["kept"]
s.ground = False
build()
assert "colvis" not in s.floor.name and len(s.floor.data.vertices) > 100 and tones() < rim + .02
s.ground = True
build()

master.name = "Pillar-mesh-sdf"
settings.setting(one, "Outside Surface").value = "Flat Shaded"
settings.write(master)
bpy.ops.export_scene.sdfengine(filepath=LEVEL)
# The pillar has no texture mapping, and its baked material shouldn't ask for one that isn't there.
data = Path(LEVEL).read_bytes()
file = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])
assert file["textures"] and '"texCoord": -1' not in json.dumps(file["materials"]), file["materials"]
print("DungeonBuilder works. Its level:", LEVEL)
