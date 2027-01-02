"""Tests the types of substances and the strings of the SDFify addon in Blender's Python module, installed from a zip as a
user would.

pip install bpy, then python tools/test_strings.py [level to write, for a look at it in the game]
"""

import json
import os
import struct
import sys
import tempfile
from pathlib import Path

FOLDER = Path(tempfile.mkdtemp())
SCENES = Path(__file__).resolve().parent.parent / "assets/scenes"
os.environ["BLENDER_USER_RESOURCES"] = str(FOLDER / "blender")

import bpy  # noqa: E402  It reads the line above when it starts.
import bmesh  # noqa: E402
from mathutils import Vector  # noqa: E402

from pack_addons import TOOLS, pack  # noqa: E402

# Test what is in the zip, not in this folder.
sys.path = [path for path in sys.path if Path(path or ".").resolve() != TOOLS]
pack("sdfify", FOLDER / "sdfify.zip")
bpy.ops.preferences.addon_install(filepath=str(FOLDER / "sdfify.zip"))
bpy.ops.preferences.addon_enable(module="sdfify")

from sdfify import checks, names, ready_made, settings, strings, substances  # noqa: E402

LEVEL = sys.argv[1] if len(sys.argv) > 1 else str(FOLDER / "level.glb")
LINES = 1


def contents(path):
    data = Path(path).read_bytes()
    return json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])


def objects_in(path):
    """For each object with a mesh: its custom properties, and the kinds and numbers of corners of its parts."""
    file = contents(path)
    return {node["name"]: (node.get("extras", {}), [
        (part.get("mode", 4), file["accessors"][part["indices"]]["count"] if "indices" in part else None,
         file["materials"][part["material"]]["name"] if "material" in part else None)
        for part in file["meshes"][node["mesh"]]["primitives"]]) for node in file["nodes"] if "mesh" in node}


def start_again():
    bpy.ops.wm.read_factory_settings()
    bpy.ops.preferences.addon_enable(module="sdfify")
    for thing in list(bpy.context.scene.objects):
        bpy.data.objects.remove(thing)
    return bpy.context.scene


def select(*things):
    bpy.context.view_layer.update()
    for thing in bpy.context.view_layer.objects:
        thing.select_set(thing in things)
    bpy.context.view_layer.objects.active = things[0]


def wires(name, corners, edges, at=(0, 0, 0)):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(corners, edges, [])
    made = bpy.data.objects.new(name, mesh)
    made.location = at
    bpy.context.collection.objects.link(made)
    return made


def block(name, at, size=1):
    bpy.ops.mesh.primitive_cube_add(size=size, location=at)
    made = bpy.context.object
    made.name = name
    return made


def seen(thing):
    """The corners of the preview in the scene, without those of the original."""
    bpy.context.view_layer.update()
    shown = thing.evaluated_get(bpy.context.evaluated_depsgraph_get())
    return [shown.matrix_world @ corner.co for corner in shown.data.vertices][len(thing.data.vertices):]


def is_near(a, b, off=1e-3):
    return abs(a - b) < off


def problems(thing):
    return [line for bad, line in checks.check(thing, bpy.context) if bad]


# Names.
assert names.is_string("web-string.001") and not names.is_string("stringy") and not names.is_string("string-cuboid-sdf")
assert names.without_markers("web-string.001") == "web" and names.string("web.002") == "web-string"
assert names.carvable("string quartet", "mesh") == "string quartet-mesh-sdf"

# The type decides which numbers the game gets. Those that are as usual follow when it changes.
scene = start_again()
for key, ready in ready_made.READY.items():
    bpy.ops.scene.sdfify_new_substance(like=key)
    one = substances.named(scene, key.title())
    told = scene["substances"][one.name].to_dict()
    assert one.type == ready.type == substances.type_of(told), (key, told)
    for name, number in ready.values.items():
        if not isinstance(number, str) and name in told:
            assert is_near(told[name], number), (key, told)
    assert one.outside and ("string_diameter" in told) == (ready.type == "string"), (key, told)
assert scene["substances"]["Wood"].to_dict().keys() == {
    "breaks_like", "surface", "inside_surface", "material", "inside_material", "inside_color"}
assert scene["substances"]["Straw"]["flammable"] == 4
# Snow and sand take prints as they are, which the game knows.
snow = substances.named(scene, "Snow")
assert is_near(snow.imprint, 1) and is_near(substances.named(scene, "Sand").imprint, 0.3)
assert "imprint" not in scene["substances"]["Snow"] and scene["substances"]["Sand"]["breaks_like"] == "sand"
snow.imprint = 0.5
assert is_near(scene["substances"]["Snow"]["imprint"], 0.5)
snow.imprint = 1
ice = substances.named(scene, "Ice")
assert is_near(scene["substances"]["Ice"]["surface_friction"], 0.05)
ice.loose = True  # Then it has the friction of a loose block instead.
assert "surface_friction" not in scene["substances"]["Ice"] and "friction" in scene["substances"]["Ice"]
ice.loose = False
bpy.ops.scene.sdfify_new_substance(like="concrete")
one = substances.named(scene, "Concrete.001")
one.type = "soft"
assert one.density == 1 and scene["substances"][one.name]["elastic"] == 30
one.elastic = 500
one.type = "string"
assert one.elastic == 500 and one.tears_at == 3 and one.stickiness == 0
assert "stickiness" not in scene["substances"][one.name]
one.stickiness = 500
assert scene["substances"][one.name]["stickiness"] == 500
one.type = "rigid"
assert is_near(one.density, 2.38) and "elastic" not in scene["substances"][one.name]
one.flammable = 2
assert scene["substances"][one.name]["flammable"] == 2

# As a file from before SDFify 2.0 has it, which only passed on what makes something soft.
was = {"elastic": 60, "flex": 0.1, "flammable": 0.5, "texture_size": 3}
one = substances.add(scene, "old", {"breaks_like": "concrete"})
one.others, one.known_type = json.dumps(was), ""
one.property_unset("type")
one.property_unset("flammable")
substances.bring_up_to_date(scene)
one = substances.named(scene, "old")
told = scene["substances"]["old"].to_dict()
assert one.type == "soft" and is_near(one.density, 1) and json.loads(one.others) == {"texture_size": 3}
assert "density" not in told and all(is_near(told[key], value) for key, value in was.items()), told

# References fit into the sidebar.
assert ready_made.reference_lines("elastic", 30) == ["gingerbread 15, jelly 30", "soft rubber 1000, web 4000"]
assert len(ready_made.reference_lines("elastic", 99)) == 1

# Strings: a rope between two posts, which hangs in an arc however it is turned and scaled.
scene = start_again()
rope = wires("rope", [(0, 0, 0), (0, 4, 0)], [(0, 1)], (0, 0, 3))
select(rope)
bpy.ops.object.sdfify()
assert rope.name == "rope-string" and strings.modifier(rope) and not settings.modifier(rope)
straight = seen(rope)
assert is_near(min(p.z for p in straight), 2.985) and is_near(max(p.z for p in straight), 3.015), straight
bpy.ops.object.sdfify_give_substance(ready="rope")
bpy.ops.object.sdfify_give_substance(ready="rope")
hemp, = substances.of_scene(scene)
assert rope["substance"] == "Rope" and rope.active_material.name == "rope"


def hangs(thing, slack):
    corners = seen(thing)
    lowest = strings.SAG * 4 * ((1 + slack) ** 2 - 1) ** 0.5
    assert is_near(min(p.z for p in corners), 3 - lowest - 0.025, 0.01), (min(p.z for p in corners), 3 - lowest)
    assert is_near(max(p.y for p in corners) - min(p.y for p in corners), 4, 0.05)
    return corners


shown = rope.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
assert shown.materials[0].name == "rope" and {face.material_index for face in shown.polygons} == {0}
count = len(hangs(rope, 0.1))
assert count == 8 * 21, count  # A ring of 8 corners around each point.
rope.rotation_euler, rope.scale = (1.5, 0.0, 0.0), (2.0, 2.0, 2.0)
bpy.context.view_layer.update()
for corner, spot in zip(rope.data.vertices, ((0, 0, 3), (0, 4, 3))):
    corner.co = rope.matrix_world.inverted() @ Vector(spot)
hangs(rope, 0.1)
# A change to the substance shows, and so does a number of its own, which the arrow takes away again.
hemp.string_slack = 0.3
hangs(rope, 0.3)
rope.sdfengine_string_slack = 0.2
assert is_near(rope["string_slack"], 0.2) and "string_diameter" not in rope
hangs(rope, 0.2)
bpy.ops.object.sdfify_follow_string(key="string_slack")
assert "string_slack" not in rope
hangs(rope, 0.3)

# What holds it, and what doesn't fit.
assert any("Nothing holds it" in line for line in problems(rope)), problems(rope)
block("post-colvis", (0, -0.52, 3))
assert not problems(rope)
assert any("1 of its 2" in line for _, line in checks.check(rope, bpy.context))
post = block("other", (0, 4.3, 3))
select(post, rope)
bpy.ops.object.sdfify_give_substance(ready="silk")
assert rope["substance"] == "Silk" and "substance" not in post and not settings.modifier(post)
bpy.ops.object.sdfify_give_substance(ready="wood")
assert rope["substance"] == "Silk" and post["substance"] == "Wood" and post.name == "other-mesh-sdf"
assert not any("loose ends" in line for _, line in checks.check(rope, bpy.context))
post["substance"] = "Silk"
assert any("is for strings" in line for line in problems(post))
post["substance"] = "Wood"

# The button, and a substance made from an object.
bpy.ops.mesh.sdfify_string(like="chain", length=3)
chain = bpy.context.object
assert chain.name == "chain-string" and substances.of(chain, scene).type == "string"
chain.sdfengine_string_diameter = 0.2
bpy.ops.scene.sdfify_new_substance(like="object")
assert is_near(substances.of(chain, scene).string_diameter, 0.2) and "string_diameter" not in chain

# The export has the edges of strings, and no others. Its look stays on in Blender.
frame = wires("just a frame", [(0, 0, 0), (1, 0, 0)], [(0, 1)])
fan = block("fan", (9, 9, 0))
both = bmesh.new()
both.from_mesh(fan.data)
both.edges.new((both.verts.new((3, 3, 3)), both.verts.new((4, 3, 3))))
both.to_mesh(fan.data)
bpy.ops.export_scene.sdfengine(filepath=LEVEL)
things = objects_in(LEVEL)
assert things["rope-string"] == ({"substance": "Silk"}, [(LINES, 2, "silk")]), things["rope-string"]
assert things["chain-string"][1] == [(LINES, 2, "chain")]
assert "just a frame" not in things and [part[0] for part in things["fan"][1]] == [4], things
assert strings.modifier(rope).show_viewport
# Blender's own exporter does the same, and keeps all edges if it is asked to.
bpy.ops.export_scene.gltf(filepath=str(FOLDER / "own.glb"))
assert objects_in(FOLDER / "own.glb")["rope-string"] == things["rope-string"]
assert "just a frame" not in objects_in(FOLDER / "own.glb")
bpy.ops.export_scene.gltf(filepath=str(FOLDER / "own.glb"), use_mesh_edges=True)
assert "just a frame" in objects_in(FOLDER / "own.glb")

# Saved and opened, and opened from the level.
bpy.ops.wm.save_as_mainfile(filepath=str(FOLDER / "test.blend"))
bpy.ops.wm.open_mainfile(filepath=str(FOLDER / "test.blend"))
assert substances.named(bpy.context.scene, "Silk").type == "string"
scene = start_again()
bpy.ops.import_scene.sdfengine(filepath=LEVEL)
rope = scene.objects["rope-string"]
assert strings.modifier(rope) and substances.of(rope, scene).name == "Silk" and len(seen(rope)) > 8 * 16
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "again.glb"))
assert objects_in(FOLDER / "again.glb") == things
# The file has no materials of substances that nothing is made of.
was, now = ({name: {key: value for key, value in one.items() if "material" not in key and key != "inside_color"}
             for name, one in contents(path)["scenes"][0]["extras"]["substances"].items()}
            for path in (LEVEL, FOLDER / "again.glb"))
assert was == now, (was, now)

# The game's webs, which have no substances, open and export as they are. Their threads are welded where they meet.
scene = start_again()
web = SCENES / "scene18-web.glb"
bpy.ops.import_scene.sdfengine(filepath=str(web))
spokes = scene.objects["web-spokes-string"]
assert is_near(spokes.sdfengine_string_diameter, 0.045) and spokes["elastic"] == 4000
assert len(spokes.data.vertices) < 2 * len(spokes.data.edges) and not problems(spokes), problems(spokes)
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "web.glb"))
before, after = objects_in(web), objects_in(FOLDER / "web.glb")
for name, (extras, parts) in before.items():
    if names.is_string(name):
        assert after[name][1] == [(LINES, 2 * len(scene.objects[name].data.edges), "silk")], (parts, after[name])
        assert all(is_near(after[name][0][key], value) for key, value in extras.items())

# Undone, it is only edges again.
select(spokes)
bpy.ops.object.sdfify_remove()
assert spokes.name == "web-spokes" and not spokes.modifiers and "elastic" not in spokes.keys()

bpy.ops.preferences.addon_disable(module="sdfify")
print("Strings work")
