"""Tests the substances of the SDFify addon in Blender's Python module, installed from a zip as a user would.

pip install bpy, then python tools/test_substances.py [level to write, for a look at it in the game]
"""

import json
import os
import struct
import sys
import tempfile
from pathlib import Path

FOLDER = Path(tempfile.mkdtemp())
os.environ["BLENDER_USER_RESOURCES"] = str(FOLDER / "blender")

import bpy  # noqa: E402  It reads the line above when it starts.

from pack_addons import TOOLS, pack  # noqa: E402

# Test what is in the zip, not in this folder.
sys.path = [path for path in sys.path if Path(path or ".").resolve() != TOOLS]
pack("sdfify", FOLDER / "sdfify.zip")
bpy.ops.preferences.addon_install(filepath=str(FOLDER / "sdfify.zip"))
bpy.ops.preferences.addon_enable(module="sdfify")

from sdfify import checks, materials, settings, substances  # noqa: E402

LEVEL = sys.argv[1] if len(sys.argv) > 1 else str(FOLDER / "level.glb")


def contents(path):
    data = Path(path).read_bytes()
    return json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])


def told(path):
    """What the game gets to know: the substances, and the custom properties, inside and outside of each object."""
    file = contents(path)
    name = [one["name"] for one in file.get("materials", ())]
    extras = file["scenes"][0].get("extras", {})
    assert not any(key.startswith("sdfengine") for key in extras), extras
    return extras.get("substances"), {node["name"]: (
        node.get("extras"),
        node.get("extensions", {}).get("SDFENGINE_inside", {}).get("material") is not None
        and name[node["extensions"]["SDFENGINE_inside"]["material"]],
        [name[part["material"]] if "material" in part else None
         for part in file["meshes"][node["mesh"]]["primitives"]]) for node in file["nodes"] if "mesh" in node}


def select(*things):
    for thing in bpy.context.view_layer.objects:
        thing.select_set(thing in things)
    bpy.context.view_layer.objects.active = things[0]


def cube(name, size, x, material=None):
    bpy.ops.mesh.primitive_cube_add(size=size, location=(x, 0, size / 2))
    made = bpy.context.object
    made.name = name
    if material:
        made.data.materials.append(material)
    return made


def value(thing, name):
    return settings.setting(settings.modifier(thing), name).value


def plain(name, color):
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    materials.shader_of(made).inputs["Base Color"].default_value = (*color, 1)
    return made


def start_again():
    bpy.ops.wm.read_factory_settings()
    bpy.ops.preferences.addon_enable(module="sdfify")
    for thing in list(bpy.context.scene.objects):
        bpy.data.objects.remove(thing)
    return bpy.context.scene


def is_near(a, b):
    return abs(a - b) < 1e-3


scene = start_again()

# From an object: nothing changes for it.
pudding = cube("pudding", 4, 0, plain("Vanilla", (0.9, 0.8, 0.4)))
bpy.ops.object.sdfify()
one = settings.modifier(pudding)
jam = plain("jam", (0.7, 0.0, 0.1))
settings.setting(one, "Own Strength").value, settings.setting(one, "Strength").value = True, 90.0
settings.setting(one, "Outside Surface").value = "Faceted"
settings.setting(one, "Inside Surface").value = "Chiselled"
settings.setting(one, "Inside Material").value = jam
bpy.ops.scene.sdfify_new_substance(like="object")
vanilla = substances.of(pudding, scene)
assert vanilla.name == "Vanilla" == pudding["substance"]
assert (vanilla.strength, vanilla.inside, vanilla.outside.name) == (90, jam, "Vanilla")
assert (vanilla.outside_surface, vanilla.inside_surface) == ("faceted", "chiselled")
assert is_near(vanilla.crumble, 0.4) and vanilla.breaks_like == "concrete" and not vanilla.loose
# From now on the object itself says none of that.
assert not any(key in pudding for key in settings.BEHAVIOUR), dict(pudding)
assert settings.styles(one) == ("faceted", "chiselled") and value(pudding, "Inside Material") == jam

# Many objects at once, also some that weren't carvable yet. Changes reach all of them.
second, third = cube("second", 4, 10), cube("third", 4, 20)
select(second, third)
bpy.ops.object.sdfify_give_substance(substance="Vanilla")
assert second.name == "second-mesh-sdf" and second.active_material == vanilla.outside
assert len(substances.users(scene, vanilla)) == 3
vanilla.inside_surface, vanilla.strength, vanilla.density = "jagged", 250, 1.1
assert all(settings.styles(settings.modifier(thing)) == ("faceted", "jagged") for thing in (pudding, second, third))
known = scene["substances"].to_dict()
assert known["Vanilla"]["strength"] == 250 and is_near(known["Vanilla"]["density"], 1.1)
vanilla.name = "Custard"
assert third["substance"] == "Custard" and list(scene["substances"].keys()) == ["Custard"]

# From one of the game's, and a copy to change.
bpy.ops.scene.sdfify_new_substance(like="glass")
bpy.ops.scene.sdfify_copy_substance()
assert [one.name for one in substances.of_scene(scene)] == ["Custard", "Glass", "Glass.001"]
candy = substances.of_scene(scene)[2]
candy.name = "custard"
assert candy.name == "custard.001", "names should differ in more than capitals"
candy.name = "Candy"
candy.breaks_like, candy.loose, candy.friction = "wood", True, 0.2
assert candy.outside == materials.get("glass") and candy.inside == materials.get("glass", inside=True)
assert is_near(candy.crumble, 0.7) and candy.strength == 350

# Objects that share a mesh can differ, and share it in the file as long as they don't.
twins = [third.copy() for _ in range(3)]
for n, twin in enumerate(twins):
    twin.name, twin.location.x = f"twin{n}-mesh-sdf", 30 + 10 * n
    scene.collection.objects.link(twin)
select(*twins[:2])
bpy.ops.object.sdfify_give_substance(substance="Candy")
assert third.active_material.name == "Vanilla" and twins[0].active_material == candy.outside
bpy.ops.export_scene.sdfengine(filepath=LEVEL)
file = contents(LEVEL)
mesh = {node["name"]: node["mesh"] for node in file["nodes"] if "mesh" in node}
assert mesh["twin0-mesh-sdf"] == mesh["twin1-mesh-sdf"] != mesh["twin2-mesh-sdf"]
known, things = told(LEVEL)
assert set(known) == {"Custard", "Glass", "Candy"}
assert is_near(known["Candy"]["friction"], 0.2) and "friction" not in known["Glass"]
assert things["twin0-mesh-sdf"][0]["substance"] == "Candy" and "strength" not in things["twin0-mesh-sdf"][0]
assert [things[f"twin{n}-mesh-sdf"][1:] for n in (0, 2)] == [
    (candy.inside.name, ["glass"]), ("jam", ["Vanilla"])], things
print("exported", known)

# The list goes to the substance of an object on request.
select(second)
bpy.ops.object.sdfify_show_substance()
assert scene.sdfengine_substance_index == 0

# None: up to the material.
select(third)
bpy.ops.object.sdfify_give_substance(substance="")
assert "substance" not in third and settings.styles(settings.modifier(third)) == ("smooth", "smooth") and "surface" not in third
settings.write(third)
assert not any(key in third for key in settings.BEHAVIOUR)

# A substance that is gone, or one that isn't defined.
index = [one.name for one in substances.of_scene(scene)].index("Candy")
scene.sdfengine_substance_index = index
bpy.ops.scene.sdfify_remove_substance()
assert "substance" not in twins[0] and "Candy" not in scene["substances"]
twins[1]["substance"] = "cheese"
assert any("cheese" in line for bad, line in checks.check(twins[1], bpy.context) if bad)

# A mesh with nodes that have to be baked: the file says the name of what is in it.
spotted = plain("spotted", (0.5, 0.5, 0.5))
noise = spotted.node_tree.nodes.new("ShaderNodeTexNoise")
spotted.node_tree.links.new(noise.outputs[1], materials.shader_of(spotted).inputs["Base Color"])
custard = substances.named(scene, "Custard")
custard.inside = spotted
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "baked.glb"), image_size="256")
known, things = told(FOLDER / "baked.glb")
assert things["second-mesh-sdf"][1] == known["Custard"]["inside_material"], (things, known)
assert custard.inside == spotted and scene["substances"]["Custard"]["inside_material"] == "spotted"

# They are still there after the file is saved and opened.
bpy.ops.wm.save_as_mainfile(filepath=str(FOLDER / "test.blend"))
bpy.ops.wm.open_mainfile(filepath=str(FOLDER / "test.blend"))
assert substances.named(bpy.context.scene, "Custard").inside.name == "spotted"

# Opening a level brings its substances, and exports them the same, also what only the game knows of.
scene = start_again()
bpy.ops.import_scene.sdfengine(filepath=LEVEL)
back = scene.objects["twin0-mesh-sdf"]
assert substances.of(back, scene).name == "Candy" and value(back, "Inside Material").name == "glass inside"
assert materials.pattern_node(bpy.data.materials["glass inside"])
assert substances.named(scene, "Candy").outside == back.active_material
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "again.glb"))
assert told(FOLDER / "again.glb") == told(LEVEL), (told(FOLDER / "again.glb"), told(LEVEL))

# Into a scene that has another Candy.
candy = substances.named(scene, "Candy")
candy.strength = 5
bpy.ops.import_scene.sdfengine(filepath=LEVEL)
newer = scene.objects["twin0-mesh-sdf.001"]
assert newer["substance"] != "Candy" and substances.of(newer, scene).strength == 350
assert substances.of(back, scene).strength == 5 and scene["substances"]["Candy"]["strength"] == 5

# Settings that somebody wrote by hand stay.
hand = scene.objects["second-mesh-sdf"]
hand["strength"] = 33.0
settings.write(hand)
assert hand["strength"] == 33 and any("strength" in line for _, line in checks.check(hand, bpy.context))
one = substances.add(scene, "by hand", {"breaks_like": "iron", "texture_size": 3.0})
assert one.strength == 100000 and substances.describe(one)["texture_size"] == 3

# The same again uses the one that is there. With other settings, it gets a number.
count = len(substances.of_scene(scene))
glass = {"breaks_like": "glass"}
# Looked up again and read once, as adding others can move it in memory.
candy = substances.named(scene, "Candy")
looks_of_candy = candy.outside, candy.inside
pane, again = (substances.ensure(scene, "Pane", glass, *looks_of_candy).name for _ in range(2))
assert pane == again == "Pane" and "strength" not in substances.describe(substances.named(scene, pane))
other = [substances.ensure(scene, "Pane", {**glass, "strength": 9}, *looks_of_candy).name for _ in "ab"]
assert other == ["Pane.001"] * 2 and len(substances.of_scene(scene)) == count + 2

# A door on a hinge can have one too, without becoming carvable.
door = cube("door-colvis", 2, 60)
door["hinge"] = "left"
select(door)
bpy.ops.object.sdfify_give_substance(substance="Pane")
assert door.name == "door-colvis" and not settings.modifier(door) and door.active_material == looks_of_candy[0]

# Materials that were picked for an object count for more than those of its substance, outside and inside apart.
scene = start_again()
for kind in ("stone", "glass"):
    bpy.ops.scene.sdfify_new_substance(like=kind)
stone, pane = substances.of_scene(scene)
basalt, lava = plain("basalt", (0.1, 0.1, 0.1)), plain("lava", (1, 0.2, 0))
both, outer, inner, neither = (cube(name, 4, 10 * n, basalt if n < 2 else None) for n, name in enumerate(
    ("both", "outer", "inner", "neither")))
everything = both, outer, inner, neither
select(both, inner)
bpy.ops.object.sdfify()
for thing in (both, inner):
    settings.setting(settings.modifier(thing), "Inside Material").value = lava


def looks():
    bpy.context.view_layer.update()
    return [(thing.active_material, value(thing, "Inside Material")) for thing in everything]


def expected(one):
    return [(basalt, lava), (basalt, one.inside), (one.outside, lava), (one.outside, one.inside)]


select(*everything)
bpy.ops.object.sdfify_give_substance(substance="Stone")
assert looks() == expected(stone), looks()
assert [thing.get("inside_material") for thing in everything] == ["lava", None, "lava", None]
assert settings.styles(settings.modifier(both)) == (stone.outside_surface, stone.inside_surface)
assert not any("counts for more" in line for _, line in checks.check(both, bpy.context))
# What came from one substance makes room for that of the next, and follows when that changes.
bpy.ops.object.sdfify_give_substance(substance="Glass")
assert looks() == expected(pane), looks()
pane.outside, pane.inside = plain("ice", (0.5, 0.8, 1)), plain("snow", (1, 1, 1))
assert looks() == expected(pane), looks()
# The game gets to know, and so does Blender when it opens the level or the file.
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "own.glb"))
known, things = told(FOLDER / "own.glb")
assert known["Glass"]["inside_material"] == "snow"
assert [things[thing.name][1:] for thing in everything] == [
    ("lava", ["basalt"]), ("snow", ["basalt"]), ("lava", ["ice"]), ("snow", ["ice"])], things
assert [things[thing.name][0].get("inside_material") for thing in everything] == ["lava", None, "lava", None]
called = [thing.name for thing in everything]
bpy.ops.wm.save_as_mainfile(filepath=str(FOLDER / "own.blend"))
start_again()
bpy.ops.import_scene.sdfengine(filepath=str(FOLDER / "own.glb"))
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "own again.glb"))
again = told(FOLDER / "own again.glb")
assert (again[0]["Glass"], again[1]) == (known["Glass"], things), again
bpy.ops.wm.open_mainfile(filepath=str(FOLDER / "own.blend"))
scene = bpy.context.scene
both, outer, inner, neither = everything = [scene.objects[name] for name in called]
basalt, lava, pane = bpy.data.materials["basalt"], bpy.data.materials["lava"], substances.named(scene, "Glass")
assert looks() == expected(pane), looks()
# As in a file from before SDFify 1.15, where objects don't know what they got.
for thing in everything:
    setattr(thing, settings.GIVEN_OUTSIDE, None)
    setattr(thing, settings.GIVEN_INSIDE, None)
substances.bring_up_to_date(scene)
pane.outside, pane.inside = plain("fog", (0.6, 0.6, 0.6)), plain("mist", (0.7, 0.7, 0.7))
assert looks() == expected(pane), looks()
# One that is picked later counts too, and so does taking it away again.
neither.active_material = basalt
settings.setting(settings.modifier(neither), "Inside Material").value = lava
neither.update_tag()
assert looks()[3] == (basalt, lava) and neither["inside_material"] == "lava"
neither.active_material = None
settings.setting(settings.modifier(neither), "Inside Material").value = None
neither.update_tag()
assert looks()[3] == (pane.outside, pane.inside) and "inside_material" not in neither
# A substance that is made from an object has the materials of that.
select(both)
bpy.ops.scene.sdfify_new_substance(like="object")
mine = substances.of(both, scene)
assert (mine.name, mine.outside, mine.inside) == ("Glass.001", basalt, lava) and mine.breaks_like == "glass"
pane = substances.named(scene, "Glass")
bpy.ops.object.sdfify_give_substance(substance="Glass")
assert looks()[0] == (pane.outside, pane.inside)
# The arrows go back to the substance, one side at a time.
select(outer, inner)
bpy.ops.object.sdfify_follow_substance(inside=False)
assert looks()[1:3] == [(pane.outside, pane.inside), (pane.outside, lava)]
bpy.ops.object.sdfify_follow_substance(inside=True)
assert looks()[2] == (pane.outside, pane.inside) and "inside_material" not in inner
# Without a substance, only what was picked stays on the inside.
settings.setting(settings.modifier(inner), "Inside Material").value = lava
inner.update_tag()
bpy.ops.object.sdfify_give_substance(substance="")
assert looks()[1][1] is None and looks()[2][1] == lava and inner["inside_material"] == "lava"

bpy.ops.preferences.addon_disable(module="sdfify")
print("Substances work")
