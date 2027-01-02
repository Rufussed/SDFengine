"""Tests the DungeonBuilder addon in Blender's Python module, together with SDFify.

pip install bpy, then python tools/test_dungeon_builder.py [level to write, for a look at it in the game] [humanoids.glb]
The second file is a level with two humanoids. The one in crates/sdfengine-core/tests/data was written like that.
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

import bmesh  # noqa: E402
from mathutils import Matrix, Vector  # noqa: E402
from mathutils.bvhtree import BVHTree  # noqa: E402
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

# An enemy: closed parts that the game can carve, hung on each other at their joints.
scene.cursor.location = (4, 5, 6)
assert bpy.ops.dungeon.enemy() == {"FINISHED"}
root = bpy.context.object
armature = dungeon_builder.enemy_armature(root)


def enemy_parts():
    return [part for part in root.children_recursive if "dungeon_enemy_part" in part]


def holder(part):
    """The part that another one hangs on, by the bones."""
    bone = armature.data.bones[part.parent_bone]
    own = {one.parent_bone: one for one in enemy_parts() if dungeon_builder.bone_name(
        one["dungeon_enemy_part"]) == one.parent_bone}
    return own[bone.name] if own[bone.name] != part else own[bone.parent.name]


assert root.dungeon_enemy.style == "FLOWING" and "neck-5" in {part["dungeon_enemy_part"] for part in enemy_parts()}


def deepest(one, other):
    """How far the corners and the middles of the edges of one part are inside another, in metres."""
    tree = BVHTree.FromPolygons([other.matrix_world @ v.co for v in other.data.vertices],
                                [tuple(face.vertices) for face in other.data.polygons])
    points = [one.matrix_world @ v.co for v in one.data.vertices]
    points += [(points[a] + points[b])/2 for a, b in (edge.vertices for edge in one.data.edges)]

    def is_inside(p, way):
        hits, at = 0, p
        while True:
            hit, *_ = tree.ray_cast(at, way)
            if hit is None:
                return hits % 2
            hits, at = hits + 1, hit + way*1e-5

    # A ray can slip through an edge, but hardly three of them.
    ways = [Vector(way).normalized() for way in ((.123, .456, .881), (-.7, .31, -.2), (.35, -.9, .13))]
    deep = 0
    for p in points:
        if all(is_inside(p, way) for way in ways):
            deep = max(deep, tree.find_nearest(p)[3])
    return deep


# Joints are balls in sockets, so that neighbours hardly overlap. The first piece of the neck stands in the body.
for style, facets in (("CARVED", True), ("FLOWING", True), ("FLOWING", False)):
    root.dungeon_enemy.style, root.dungeon_enemy.faceted_legs = style, facets
    dungeon_builder.update_enemies()
    bpy.context.view_layer.update()
    overlaps = {}
    for part in enemy_parts():
        key = part["dungeon_enemy_part"]
        if key.startswith(("femur", "tibia", "foot", "fang", "neck", "coxa", "jaw")) and key != "neck-1":
            overlaps[key] = max(deepest(part, holder(part)), deepest(holder(part), part))
    print("OVERLAPS mm", style, facets, sorted(((round(1000*deep, 1), key) for key, deep in overlaps.items()), reverse=True)[:12])
    assert max(overlaps.values()) < .03, overlaps
# A flowing joint bends by 50 degrees either way.
for key in ("tibia-L1", "foot-L1", "neck-4"):
    part = next(one for one in enemy_parts() if one["dungeon_enemy_part"] == key)
    bone = armature.pose.bones[part.parent_bone]
    for angle in (-50, 50):
        bone.matrix_basis = Matrix.Rotation(math.radians(angle), 4, "X")
        bpy.context.view_layer.update()
        deep = max(deepest(part, holder(part)), deepest(holder(part), part))
        print("BENT mm", key, angle, round(1000*deep, 1))
        assert deep < .03
    bone.matrix_basis = Matrix()
root.dungeon_enemy.faceted_legs = True
bpy.context.view_layer.update()
parts = {part["dungeon_enemy_part"]: part for part in enemy_parts()}
assert len(parts) == 61 and sum(key.startswith("eye") for key in parts) == 8
assert all("-mesh-sdf" in part.name and part["cell_size"] > 0 for part in parts.values())
# The upper lip wraps the tops of the fangs, which hang almost straight down in front of the lower lip and the chin.
assert all(holder(parts[key]) == parts["head"] for key in ("lip-upper", "lip-lower", "mouth-inset", "bite-L", "bite-R"))
fang = parts["bite-L"].copy()
fang.data = fang.data.copy()
shape = bmesh.new()
shape.from_mesh(fang.data)
top, tip = max(v.co.z for v in shape.verts), min(v.co.z for v in shape.verts)
assert max(abs(v.co.y) for v in shape.verts) < .2*(top - tip)
bmesh.ops.delete(shape, geom=[v for v in shape.verts if v.co.z > top - .4*(top - tip)], context="VERTS")
shape.to_mesh(fang.data)
shape.free()
print("BITE mm", *(round(1000*deepest(fang, parts[key]), 1) for key in ("lip-upper", "lip-lower", "head")))
# The game would cut the lower lip apart there.
touch = max(deepest(parts["bite-L"], parts["lip-lower"]), deepest(parts["lip-lower"], parts["bite-L"]))
print("LIP mm", round(1000*touch, 1))
assert touch < .006
assert deepest(fang, parts["head"]) == 0
bpy.data.objects.remove(fang)
assert holder(parts["foot-L1"]) == parts["tibia-L1"] and holder(parts["head"]) == parts["neck-5"]


def lowest():
    return min((part.matrix_world @ corner.co).z for part in parts.values() for corner in part.data.vertices)


assert math.isclose(lowest(), 6, abs_tol=.02), lowest()
for part in parts.values():
    shape = bmesh.new()
    shape.from_mesh(part.data)
    assert all(len(edge.link_faces) == 2 for edge in shape.edges) and shape.calc_volume() > 0, part.name
    shape.free()
# Every joint has a bone that starts there, and the names let Blender mirror poses.
bones = armature.data.bones
assert len(bones) == 47 and bones["foot3.R"].parent == bones["tibia3.R"] and bones["foot3.R"].use_connect
for key, part in parts.items():
    bone = bones[part.parent_bone]
    away = (part.matrix_world.translation - armature.matrix_world @ bone.head_local).length
    assert away < 1e-4 or key.startswith(dungeon_builder.SPIDER_FIXED), key
for bone in bones:
    twin = bones[bpy.utils.flip_name(bone.name)]
    assert all(math.isclose(a, b*way, abs_tol=1e-4) for a, b, way in zip(bone.y_axis, twin.y_axis, (-1, 1, 1))), bone.name
    assert all(math.isclose(a, b*way, abs_tol=1e-4) for a, b, way in zip(bone.x_axis, twin.x_axis, (1, -1, -1))), bone.name
# Turning one takes along all that hangs on it, and nothing else.
rest = {key: part.matrix_world.copy() for key, part in parts.items()}
armature.pose.bones["neck-3"].matrix_basis = Matrix.Rotation(.5, 4, "Z")
bpy.context.view_layer.update()
assert {key for key, part in parts.items() if (part.matrix_world.translation - rest[key].translation).length > 1e-4} == {
    key for key in parts if key in ("neck-4", "neck-5", "head") or key.startswith(("eye", "lip", "mouth", "bite"))}
armature.pose.bones["neck-3"].matrix_basis = Matrix()
# A pose, also of a hidden armature, and bones that somebody added are still there after a slider moved. So is pose mode.
bpy.context.view_layer.objects.active = armature
bpy.ops.object.mode_set(mode="EDIT")
armature.data.edit_bones.new("mine").tail = (0, 0, 1)
bpy.ops.object.mode_set(mode="POSE")
armature.pose.bones["femur2.L"].matrix_basis = Matrix.Rotation(.3, 4, "X")
root.dungeon_enemy.neck_pieces = 3
dungeon_builder.update_enemies()
assert bpy.context.mode == "POSE" and "mine" in bones and "neck-4" not in bones
bpy.ops.object.mode_set(mode="OBJECT")
armature.hide_set(True)
root.dungeon_enemy.neck_pieces = 5
dungeon_builder.update_enemies()
assert armature.hide_get() and len(bones) == 48 and bones["neck-4"].parent == bones["neck-3"]
assert math.isclose(armature.pose.bones["femur2.L"].matrix_basis.to_euler().x, .3, abs_tol=1e-4)
armature.hide_set(False)
armature.pose.bones["femur2.L"].matrix_basis = Matrix()
bpy.ops.object.mode_set(mode="EDIT")
armature.data.edit_bones.remove(armature.data.edit_bones["mine"])
bpy.ops.object.mode_set(mode="OBJECT")
bpy.context.view_layer.update()
parts = {part["dungeon_enemy_part"]: part for part in enemy_parts()}
assert all((part.matrix_world.translation - rest[key].translation).length < 1e-4 for key, part in parts.items())
# Live Update reshapes what is there, keeps its materials, and doesn't bring back what somebody deleted.
other = bpy.data.materials.new("other")
parts["head"].data.materials[0] = other
gone = parts.pop("fang-L")
bpy.data.objects.remove(gone)
wide = parts["abdomen"].dimensions.x
root.dungeon_enemy.size *= 2
dungeon_builder.update_enemies()
bpy.context.view_layer.update()
assert math.isclose(parts["abdomen"].dimensions.x, 2*wide, rel_tol=1e-3) and math.isclose(lowest(), 6, abs_tol=.04)
assert parts["head"].data.materials[0] == other and len(enemy_parts()) == 60
# The neck fades from the black of the body to the skin of the head, without a step from one part to the next.


def shades(part, share):
    """The colour a bit above the joint at the bottom of a part, or at the one at its top."""
    image = next(node.image for node in part.data.materials[0].node_tree.nodes
                 if node.type == "TEX_IMAGE" and not node.image.colorspace_settings.is_data)
    uvs = part.data.uv_layers[0].uv
    heights = {loop.vertex_index: uvs[loop.index].vector.y for loop in part.data.loops}
    assert 0 <= min(heights.values()) and max(heights.values()) <= 1, "it would repeat in the game"
    ring = 24
    n = (8 if share == 0 else 8 + 13) * ring
    at = sum(heights[i] for i in range(n, n + ring))/ring
    return image.pixels[int(at*image.size[1])*image.size[0]*4]


def neck_parts():
    return [part for part in enemy_parts() if part["dungeon_enemy_part"].startswith("neck")]


neck = [parts[f"neck-{n}"] for n in range(1, 6)]
assert len({part.data.materials[0].name for part in neck}) == 5
found = [shades(part, end) for part in neck for end in (0, 1)]
assert found[0] < .13 and found[-1] > .78 and all(b > a - .01 for a, b in zip(found, found[1:])), found
# There is half a ball between where one ends and the next starts.
assert all(abs(a - b) < .15 for a, b in zip(found[1::2], found[2::2])), found
# A segmented neck out of stone, and back. The head stays on it, and what was deleted stays away.
e = root.dungeon_enemy
e.style, e.neck_pieces, e.substance, e.faceted, e.head = "CARVED", 8, "STONE", True, 1.4
dungeon_builder.update_enemies()
bpy.context.view_layer.update()
assert len(neck_parts()) == 8 and holder(parts["head"])["dungeon_enemy_part"] == "neck-8"
assert len(enemy_parts()) == 63 and math.isclose(lowest(), 6, abs_tol=.04)
assert parts["abdomen"]["breaks_like"] == "stone" and "inside_material" not in parts["abdomen"]
assert parts["abdomen"].data.materials[0].name == "spider basalt" and parts["head"].data.materials[0] == other
for part in enemy_parts():
    shape = bmesh.new()
    shape.from_mesh(part.data)
    assert all(len(edge.link_faces) == 2 for edge in shape.edges) and shape.calc_volume() > 0, part.name
    shape.free()
e.style, e.neck_pieces, e.substance, e.faceted, e.head = "FLOWING", 5, "FLESH", False, 1
dungeon_builder.update_enemies()
bpy.context.view_layer.update()
assert len(neck_parts()) == 5 and len(enemy_parts()) == 60
assert holder(parts["head"])["dungeon_enemy_part"] == "neck-5" and parts["abdomen"]["density"] == 1
# On its own in a file, it stands at the origin and is an ordinary model.
alone = str(FOLDER / "enemy.glb")
# With its pose and its animation.
bone = armature.pose.bones["neck-3"]
for frame, angle in ((1, .4), (20, -.4)):
    bone.rotation_quaternion = Matrix.Rotation(angle, 3, "Z").to_quaternion()
    bone.keyframe_insert("rotation_quaternion", frame=frame)
scene.frame_set(1)
posed = parts["head"].matrix_world.translation - root.location
assert bpy.ops.dungeon.export_enemy(filepath=alone) == {"FINISHED"}
assert tuple(root.location) == (4, 5, 6) and "dungeon_enemy_kind" in root
before = set(bpy.data.objects)
bpy.ops.import_scene.gltf(filepath=alone)
new = set(bpy.data.objects) - before
# The import adds a ball that it draws bones with.
assert sum(thing.name.startswith("spider-") for thing in new) == 60 and len(bpy.data.actions) == 2 and not any("dungeon_enemy_part" in thing for thing in new)
assert all("cell_size" in thing for thing in new if thing.name.startswith("spider-"))
assert all(thing.location.length < 1e-4 for thing in new if thing.type == "EMPTY")
scene.frame_set(1)
found = next(thing for thing in new if thing.name.startswith("spider-head"))
assert (found.matrix_world.translation - posed).length < 1e-3
for thing in new | set(enemy_parts()) | {armature, root}:
    bpy.data.objects.remove(thing)

# Humans to walk with: bones with the names and places that the game knows, and a body of dough around them.
men = []
for place, turn, size in (((0, -2, 0), 0, 1), ((3, 1, 0), 90, 1.2)):
    assert bpy.ops.dungeon.humanoid() == {"FINISHED"}
    men.append(bpy.context.object)
    men[-1].location, men[-1].scale = place, [size]*3
    men[-1].rotation_euler.z = math.radians(turn)
bpy.context.view_layer.update()
man = men[0]
assert dungeon_builder.humanoid_root(man.children_recursive[1]) == man and not dungeon_builder.humanoid_problem(man)
skeleton = next(thing for thing in man.children if thing.type == "ARMATURE")
body = skeleton.children[0]
assert len(skeleton.data.bones) == 17
for side in ("Left", "Right"):
    chain = [skeleton.data.bones[side + part] for part in ("Shoulder", "Arm", "ForeArm", "Hand")]
    assert all(bone.parent == above for above, bone in zip([skeleton.data.bones["Spine2"], *chain], chain)), side
for bone in skeleton.data.bones:
    twin = skeleton.data.bones[bpy.utils.flip_name(bone.name)]
    assert (bone.head_local - Vector((-twin.head_local.x, *twin.head_local.yz))).length < 1e-6, bone.name
shape = bmesh.new()
shape.from_mesh(body.data)
assert all(len(edge.link_faces) == 2 and edge.is_contiguous for edge in shape.edges) and shape.calc_volume(signed=True) > .3
shape.free()
# Every bone lies inside of the dough.
tree = BVHTree.FromObject(body, bpy.context.evaluated_depsgraph_get())
for bone in skeleton.data.bones:
    near, normal, *_ = tree.find_nearest(bone.head_local)
    assert normal.dot(near - bone.head_local) > .04, bone.name
# A pose doesn't move the bones away from the body in the file.
skeleton.pose.bones["LeftArm"].matrix_basis = Matrix.Rotation(1, 4, "X")
two = str(FOLDER / "humanoid.glb")
assert bpy.ops.dungeon.export_enemy(filepath=two) == {"FINISHED"}
before = set(bpy.data.objects)
bpy.ops.import_scene.gltf(filepath=two)
new = set(bpy.data.objects) - before
copied = next(thing for thing in new if thing.type == "ARMATURE")
assert all((copied.data.bones[bone.name].head_local - bone.head_local).length < 1e-5 for bone in skeleton.data.bones)
assert any(thing.get("elastic") == 15 for thing in new)
for thing in new:
    bpy.data.objects.remove(thing)
skeleton.pose.bones["LeftArm"].matrix_basis = Matrix()
# And all of it in a level, by SDFify.
bpy.ops.mesh.primitive_cube_add(size=1, location=(0, 0, -.5))
ground = bpy.context.object
ground.name, ground.scale = "ground-colvis", (60, 60, 1)
HUMANOIDS = sys.argv[2] if len(sys.argv) > 2 else str(FOLDER / "humanoids.glb")
elsewhere = [thing for thing in scene.objects if thing != ground and dungeon_builder.humanoid_root(thing) not in men]
homes = {thing: list(thing.users_collection) for thing in elsewhere}
for thing in elsewhere:
    for home in homes[thing]:
        home.objects.unlink(thing)
bpy.ops.export_scene.sdfengine(filepath=HUMANOIDS)
for thing in elsewhere:
    for home in homes[thing]:
        home.objects.link(thing)
data = Path(HUMANOIDS).read_bytes()
nodes = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])["nodes"]
names = [node["name"] for node in nodes]
assert sum(name.startswith("humanoidCreature") for name in names) == 2 and names.count("LeftForeArm") == 2, names
for man in men:
    for thing in [man, *man.children_recursive]:
        bpy.data.objects.remove(thing)
bpy.data.objects.remove(ground)

master.name = "Pillar-mesh-sdf"
settings.setting(one, "Outside Surface").value = "Flat Shaded"
settings.write(master)
bpy.ops.export_scene.sdfengine(filepath=LEVEL)
# The pillar has no texture mapping, and its baked material shouldn't ask for one that isn't there.
data = Path(LEVEL).read_bytes()
file = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])
assert file["textures"] and '"texCoord": -1' not in json.dumps(file["materials"]), file["materials"]
print("DungeonBuilder works. Its level:", LEVEL)
