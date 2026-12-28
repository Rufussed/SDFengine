"""Tests GLB Baker in Blender's Python module, installed from a zip as a user would.

pip install bpy, then python tools/test_glb_baker.py [zip to write]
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
import numpy as np  # noqa: E402

from pack_addons import TOOLS, pack  # noqa: E402

# Test what is in the zip, not in this folder.
sys.path = [path for path in sys.path if Path(path or ".").resolve() != TOOLS]


pack("glb_baker", FOLDER / "glb_baker.zip")
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.preferences.addon_install(filepath=str(FOLDER / "glb_baker.zip"))
bpy.ops.preferences.addon_enable(module="glb_baker")
from glb_baker.baking import models, portable, tiles  # noqa: E402

rng = np.random.default_rng(1)


# Helpers.

class Glb:
    """What is in a file."""

    def __init__(self, path):
        data = Path(path).read_bytes()
        length = struct.unpack_from("<I", data, 12)[0]
        self.doc = json.loads(data[20:20 + length])
        self.binary = data[28 + length:]
        self.size = len(data)

    def node(self, name):
        return next(node for node in self.doc["nodes"] if node["name"] == name)

    def primitives(self, name):
        return self.doc["meshes"][self.node(name)["mesh"]]["primitives"]

    def material(self, name, slot=0):
        return self.doc["materials"][self.primitives(name)[slot]["material"]]

    def pixels(self, info):
        """The numbers in the file for a texture, and what kind of file it is."""
        image = self.doc["images"][self.doc["textures"][info["index"]]["source"]]
        view = self.doc["bufferViews"][image["bufferView"]]
        start = view.get("byteOffset", 0)
        path = FOLDER / f"look.{image['mimeType'].split('/')[1]}"
        path.write_bytes(self.binary[start:start + view["byteLength"]])
        found = bpy.data.images.load(str(path))
        found.colorspace_settings.name = "Non-Color"
        numbers = np.empty(len(found.pixels), np.float32)
        found.pixels.foreach_get(numbers)
        numbers = numbers.reshape(found.size[1], found.size[0], 4)
        bpy.data.images.remove(found)
        return numbers, image["mimeType"]


def material(name, **inputs):
    made = bpy.data.materials.new(name)
    shader = made.node_tree.nodes["Principled BSDF"]
    for key, value in inputs.items():
        shader.inputs[key.replace("_", " ")].default_value = value
    return made, made.node_tree, shader


def node(tree, kind, inputs=None, **settings):
    made = tree.nodes.new(kind)
    for key, value in settings.items():
        setattr(made, key, value)
    for key, value in (inputs or {}).items():
        if isinstance(value, bpy.types.NodeSocket):
            tree.links.new(value, made.inputs[key])
        else:
            made.inputs[key].default_value = value
    return made


def cube(name, *materials, size=2.0, at=(0, 0, 0)):
    bpy.ops.mesh.primitive_cube_add(size=size, location=at)
    made = bpy.context.object
    made.name = name
    for one in materials:
        made.data.materials.append(one)
    return made


def clear():
    for thing in list(bpy.data.objects):
        bpy.data.objects.remove(thing)


def everything():
    """All that is in the file, to see that nothing is left behind."""
    return {kind: sorted(one.name for one in getattr(bpy.data, kind)) for kind in (
        "objects", "meshes", "materials", "images", "node_groups", "scenes", "collections")}


def export(name, **settings):
    path = FOLDER / name
    before = everything()
    assert bpy.ops.export_scene.glb_baked(filepath=str(path), **settings) == {"FINISHED"}
    after = everything()
    assert after == before, {kind: (before[kind], after[kind]) for kind in after if before[kind] != after[kind]}
    return Glb(path)


# Which materials need baking.
plain, tree, shader = material("plain", Metallic=0.5)
assert portable.trouble(plain) is None and portable.trouble(None) is None

picture = bpy.data.images.new("picture", 8, 8)
picture.pixels.foreach_set(rng.random(256, np.float32))
picture.pack()
simple, tree, shader = material("simple")
image = node(tree, "ShaderNodeTexImage", image=picture)
tree.links.new(image.outputs["Color"], shader.inputs["Base Color"])
assert portable.trouble(simple) is None
tree.links.new(image.outputs["Color"], shader.inputs["Roughness"])
assert "colour space" in portable.trouble(simple)
tree.links.remove(shader.inputs["Roughness"].links[0])

noisy, tree, shader = material("noisy", Metallic=0.25)
noise = node(tree, "ShaderNodeTexNoise", {"Scale": 3.0})
tree.links.new(noise.outputs["Color"], shader.inputs["Base Color"])
tree.links.new(noise.outputs[0], shader.inputs["Roughness"])
bump = node(tree, "ShaderNodeBump", {"Height": noise.outputs[0], "Distance": 0.2})
tree.links.new(bump.outputs[0], shader.inputs["Normal"])
assert portable.trouble(noisy)

# An export with one that needs it, one that doesn't, and an object with both.
both = cube("both", noisy, simple)
for face in both.data.polygons[:3]:
    face.material_index = 1
cube("noise", noisy, at=(4, 0, 0))
cube("easy", simple, at=(8, 0, 0))
file = export("a.glb")
found = file.material("noise")
print(json.dumps(found), file.size)
assert found["name"] == "noisy"
surface = found["pbrMetallicRoughness"]
color, kind = file.pixels(surface["baseColorTexture"])
assert kind == "image/jpeg" and color.shape == (1024, 1024, 4) and color[..., :3].std() > 0.03
rough, kind = file.pixels(surface["metallicRoughnessTexture"])
assert kind == "image/png" and rough[..., 1].std() > 0.03 and np.allclose(rough[..., 2], 1)
assert abs(surface["metallicFactor"] - 0.25) < 1e-6 and "roughnessFactor" not in surface
assert file.pixels(found["normalTexture"])[0][..., 0].std() > 0.02
assert "alphaMode" not in found
# Some programs, Godot too, only look at the first texture mapping.
assert "texCoord" not in json.dumps(found)
assert "baseColorTexture" in file.material("easy")["pbrMetallicRoughness"]
names = {file.material("both", slot)["name"]: slot for slot in range(2)}
print(names, [list(p["attributes"]) for p in file.primitives("both")])
assert set(names) == {"noisy.001", "simple"} or set(names) == {"noisy", "simple"}
assert "baseColorTexture" in file.material("both", names["simple"])["pbrMetallicRoughness"]

# Channels: a mix of shaders, one of them in a group and one that goes into it, checked in numbers.
clear()
group = bpy.data.node_groups.new("layers", "ShaderNodeTree")
group.interface.new_socket("Under", in_out="INPUT", socket_type="NodeSocketShader")
group.interface.new_socket("Result", in_out="OUTPUT", socket_type="NodeSocketShader")
start, end = group.nodes.new("NodeGroupInput"), group.nodes.new("NodeGroupOutput")
gold = node(group, "ShaderNodeBsdfAnisotropic", {"Color": (1.0, 0.5, 0.0, 1), "Roughness": 0.2})
half = node(group, "ShaderNodeMixShader", {0: 0.25, 1: start.outputs[0], 2: gold.outputs[0]})
group.links.new(half.outputs[0], end.inputs[0])


def layered(name, under):
    """`under` makes the shader below the gold."""
    made, tree, shader = material(name)
    tree.nodes.remove(shader)
    outer = node(tree, "ShaderNodeGroup", node_tree=group)
    tree.links.new(under(tree).outputs[0], outer.inputs[0])
    tree.links.new(outer.outputs[0], tree.nodes["Material Output"].inputs["Surface"])
    return made


flat = layered("flat", lambda tree: node(tree, "ShaderNodeBsdfDiffuse", {"Color": (0.2, 0.2, 0.2, 1)}))
cube("layers", flat)
file = export("b.glb")
surface = file.material("layers")["pbrMetallicRoughness"]
print(surface)
# The same everywhere, so numbers will do.
assert np.allclose(surface["baseColorFactor"], (0.4, 0.275, 0.15, 1), atol=1e-3)
assert abs(surface["metallicFactor"] - 0.25) < 1e-3 and abs(surface["roughnessFactor"] - 0.8) < 1e-3
assert "images" not in file.doc
assert group.users == 1 and len(group.interface.items_tree) == 2


def checkered(tree):
    checks = node(tree, "ShaderNodeTexChecker", {"Color1": (0.8, 0, 0, 1), "Color2": (0, 0, 0.8, 1), "Scale": 2.0})
    return node(tree, "ShaderNodeBsdfDiffuse", {"Color": checks.outputs[0]})


clear()
cube("layers", layered("checked", checkered))
file = export("c.glb", storage="EXACT", size="256")
seen, _ = file.pixels(file.material("layers")["pbrMetallicRoughness"]["baseColorTexture"])
seen = seen[..., :3].reshape(-1, 3)


def encoded(linear):
    return 1.055 * np.array(linear) ** (1 / 2.4) - 0.055


for wanted in ((0.85, 0.125, 0.0), (0.25, 0.125, 0.6)):
    wanted = np.maximum(encoded(wanted), 0)
    share = (np.abs(seen - wanted).max(axis=1) < 0.01).mean()
    print(wanted, share)
    assert share > 0.2

# Holes, glow, and glass.
clear()
leaf, tree, shader = material("leaf")
checks = node(tree, "ShaderNodeTexChecker", {"Scale": 4.0})
tree.links.new(checks.outputs[1], shader.inputs["Alpha"])
cube("leaf", leaf)
veil, tree, shader = material("veil")
fog = node(tree, "ShaderNodeTexNoise", {"Scale": 1.0})
blend = node(tree, "ShaderNodeMixShader", {0: fog.outputs[0], 1: node(tree, "ShaderNodeBsdfTransparent").outputs[0],
                                         2: shader.outputs[0]})
shader.inputs["Base Color"].default_value = (0.1, 0.6, 0.2, 1)
tree.links.new(blend.outputs[0], tree.nodes["Material Output"].inputs["Surface"])
cube("veil", veil, at=(4, 0, 0))
lava, tree, shader = material("lava", Emission_Strength=20.0)
glow = node(tree, "ShaderNodeTexNoise", {"Scale": 2.0})
tree.links.new(glow.outputs["Color"], shader.inputs["Emission Color"])
cube("lava", lava, at=(8, 0, 0))
glass, tree, shader = material("window")
pane = node(tree, "ShaderNodeBsdfGlass", {"Color": (0.9, 1, 0.9, 1), "Roughness": 0.1})
tree.links.new(pane.outputs[0], tree.nodes["Material Output"].inputs["Surface"])
cube("window", glass, at=(12, 0, 0))
file = export("d.glb", size="256")
found = {name: file.material(name) for name in ("leaf", "veil", "lava", "window")}
print(json.dumps(found, indent=1))
assert found["leaf"]["alphaMode"] == "MASK" and found["veil"]["alphaMode"] == "BLEND"
alpha, kind = file.pixels(found["veil"]["pbrMetallicRoughness"]["baseColorTexture"])
assert kind == "image/png" and alpha[..., 3].std() > 0.03
alpha = alpha[alpha[..., 3] > 0.1]
assert np.abs(alpha[:, :3] - encoded((0.1, 0.6, 0.2))).max() < 0.01
assert found["lava"]["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"] > 10
assert found["window"]["extensions"]["KHR_materials_transmission"]["transmissionFactor"] == 1

# Modifiers, materials that belong to the object, shared meshes, and patterns that differ by object.
clear()
first = cube("first", noisy)
second = bpy.data.objects.new("second", first.data)
bpy.context.collection.objects.link(second)
second.location.x = 4
rounded = cube("rounded", None, at=(8, 0, 0))
rounded.modifiers.new("smooth", "SUBSURF").levels = 2
rounded.material_slots[0].link = "OBJECT"
rounded.material_slots[0].material = noisy
bent = cube("bent", noisy, at=(12, 0, 0))
bent.shape_key_add(name="Basis")
bent.shape_key_add(name="Wide").data[0].co.x = -3
file = export("e.glb", size="256")
assert file.node("first")["mesh"] == file.node("second")["mesh"]
count = file.doc["accessors"][file.primitives("rounded")[0]["attributes"]["POSITION"]]["count"]
assert count > 90 and "baseColorTexture" in file.material("rounded")["pbrMetallicRoughness"]
assert "targets" in file.primitives("bent")[0]
assert rounded.material_slots[0].link == "OBJECT" and rounded.material_slots[0].material == noisy
assert rounded.modifiers[0].show_viewport and first.data == second.data and len(first.data.uv_layers) == 1
random, tree, shader = material("random")
tree.links.new(node(tree, "ShaderNodeObjectInfo").outputs["Random"], shader.inputs["Base Color"])
first.data.materials[0] = random
results, notes = models.bake([first, second], size=64)
colors = [one.mesh.materials[0].node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value[0]
          for one in results]
print(colors, notes)
assert abs(colors[0] - colors[1]) > 1e-3
models.discard(results)

# UV maps are kept if they are good, and replaced if parts of them overlap.
clear()
good = cube("good", noisy)
bad = cube("bad", noisy, at=(4, 0, 0))
for loop in bad.data.uv_layers[0].uv:
    loop.vector = (loop.vector.x * 0.5, loop.vector.y) if loop.vector.x < 0.5 else (0.2, 0.2)
results, _ = models.bake([good, bad], size=64)
layers = {one.thing.name: [layer.name for layer in one.mesh.uv_layers] for one in results}
print(layers)
assert layers == {"good": ["UVMap"], "bad": ["Baked"]}
models.discard(results)

# Copies.
for thing in (good, bad):
    thing.select_set(True)
assert bpy.ops.object.glb_bake_copies(size="256") == {"FINISHED"}
made = bpy.data.collections["Baked"].objects
assert {thing.name for thing in made} == {"good baked", "bad baked"}
assert all(portable.trouble(slot.material) is None for thing in made for slot in thing.material_slots)
assert good.active_material == noisy


# Tiles.
def jump(pixels):
    """How much bigger the steps over the edges are than those inside."""
    found = []
    for axis in (0, 1):
        inside = np.abs(np.diff(pixels, axis=axis)).mean()
        found.append(np.abs(np.take(pixels, 0, axis) - np.take(pixels, -1, axis)).mean() / inside)
    return max(found)


clear()
rock, tree, shader = material("rock")
where = node(tree, "ShaderNodeTexCoord")
noise = node(tree, "ShaderNodeTexNoise", {"Vector": where.outputs["Object"], "Scale": 1.5})
tree.links.new(noise.outputs["Color"], shader.inputs["Base Color"])
wall = cube("wall", rock, size=1)
wall.scale = (10, 0.5, 6)
bpy.context.view_layer.update()
before = everything()
made = tiles.bake(rock, wall, size=4, pixels=256, storage="EXACT")
assert everything()["meshes"] == before["meshes"] and everything()["scenes"] == before["scenes"]
picture = next(one.image for one in made.node_tree.nodes if one.type == "TEX_IMAGE")
pixels = np.empty(256 * 256 * 4, np.float32)
picture.pixels.foreach_get(pixels)
pixels = pixels.reshape(256, 256, 4)[..., :3]
print("rock", list(made["tile_size"]), jump(pixels), pixels.std())
assert jump(pixels) < 1.5
# As strong at the blended side as elsewhere.
assert 0.75 < pixels[:, :40].std() / pixels[:, 120:].std() < 1.35

bricks, tree, shader = material("bricks")
where = node(tree, "ShaderNodeTexCoord")
turned = node(tree, "ShaderNodeMapping", {"Vector": where.outputs["Object"], "Rotation": (-np.pi / 2, 0, 0),
                                       "Scale": (10, 0.5, 6)})
brick = node(tree, "ShaderNodeTexBrick", {
    "Vector": turned.outputs[0], "Scale": 1.0, "Brick Width": 0.7, "Row Height": 0.3, "Mortar Size": 0.03,
    "Color1": (0.5, 0.1, 0.05, 1), "Color2": (0.5, 0.1, 0.05, 1), "Mortar": (0.8, 0.8, 0.8, 1)})
tree.links.new(brick.outputs["Color"], shader.inputs["Base Color"])
# The mapping undoes the stretching of the object, so that bricks are 0.7 x 0.3 m.
wall.data.materials[0] = bricks
made = tiles.bake(bricks, wall, size=4, pixels=512, storage="EXACT", facing="FRONT")
across, up = made["tile_size"]
print("bricks", across, up)
# Six bricks across and 14 rows, which is the nearest to 4 m where the pattern comes round.
assert abs(across - 6 * 0.7) < 0.01 and abs(up - 14 * 0.3) < 0.01
for one in (made, bpy.data.materials["rock tile"]):
    assert portable.trouble(one) is None
clear()
assert not any("(baking)" in name or "baking" == name for names in everything().values() for name in names)

if len(sys.argv) > 1:
    pack("glb_baker", sys.argv[1])
print("All good")
