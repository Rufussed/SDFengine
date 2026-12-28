"""Tests the SDFify addon in Blender's Python module, installed from a zip as a user would.

pip install bpy, then python tools/test_sdfify.py
"""

import json
import os
import struct
import sys
import tempfile
import zipfile
from pathlib import Path

FOLDER = Path(tempfile.mkdtemp())
os.environ["BLENDER_USER_RESOURCES"] = str(FOLDER / "blender")

import bpy  # noqa: E402  It reads the line above when it starts.

ADDON = Path(__file__).resolve().parent / "sdfify"


def pack(target):
    """The zip that Blender installs."""
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as file:
        for path in sorted(ADDON.glob("*.*")):
            file.write(path, f"sdfify/{path.name}")


def nodes_in(path):
    data = Path(path).read_bytes()
    length = struct.unpack_from("<I", data, 12)[0]
    document = json.loads(data[20:20 + length])
    for node in document["nodes"]:
        if "mesh" in node:
            first = document["meshes"][node["mesh"]]["primitives"][0]
            node["corners"] = document["accessors"][first["attributes"]["POSITION"]]["count"]
    return {node["name"]: node for node in document["nodes"]}


def select(*things):
    for thing in bpy.context.view_layer.objects:
        thing.select_set(thing in things)
    bpy.context.view_layer.objects.active = things[0]


def material(name, color):
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    made.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (*color, 1)
    return made


def seen(thing):
    bpy.context.view_layer.update()
    return thing.evaluated_get(bpy.context.evaluated_depsgraph_get()).data


def near(a, b, off=0.03):
    return all(abs(x - y) <= off for x, y in zip(a, b))


pack(FOLDER / "sdfify.zip")
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.preferences.addon_install(filepath=str(FOLDER / "sdfify.zip"))
bpy.ops.preferences.addon_enable(module="sdfify")
import sdfify  # noqa: E402
from sdfify import checks, names, nodes, panel, settings  # noqa: E402

assert "sdfify" in bpy.context.preferences.addons

# Names.
assert names.carvable("Rock.001", "mesh") == "Rock-mesh-sdf"
assert names.carvable("mesh-sdf", "mesh") == "object-mesh-sdf"
assert names.without_markers("old tower-cuboid-sdf.012") == "old tower"
assert names.without_markers("tank-water-simple") == "tank"
assert names.carvable_shape("cone-hill-cuboid-sdf.001") == "cuboid"
assert names.carvable_shape("sdfish") is None

# A monkey, stretched, with a modifier of its own before SDFify.
stone, flesh = material("stone", (0.5, 0.4, 0.3)), material("red flesh", (0.6, 0.05, 0.02))
bpy.ops.mesh.primitive_monkey_add(size=10)
monkey = bpy.context.object
monkey.name = "Monkey.001"
monkey.scale = (2, 1, 1)
monkey.data.materials.append(stone)
monkey.modifiers.new("smooth", "SUBSURF").levels = 1
select(monkey)
assert bpy.ops.object.sdfify() == {"FINISHED"}
one = settings.modifier(monkey)
assert monkey.name == "Monkey-mesh-sdf" and one
print("cell", monkey["cell_size"], panel._found[monkey.name])
assert monkey["cell_size"] == 0.5
assert "strength" not in monkey and "bond_top" not in monkey
mesh = seen(monkey)
assert {mesh.materials[face.material_index].name for face in mesh.polygons} == {"stone"}
assert not mesh.attributes.get("sdfify_old")
low = [min(v.co[a] for v in mesh.vertices) for a in range(3)]
coarse = len(mesh.vertices)
high = [max(v.co[a] for v in mesh.vertices) for a in range(3)]
smooth = checks.original(monkey, bpy.context)
a, b = checks.bounds(smooth)
smooth.free()
print("preview", coarse, low, high, "original", a, b)
assert near([v * s for v, s in zip(low, (2, 1, 1))], a, 0.3)
assert near([v * s for v, s in zip(high, (2, 1, 1))], b, 0.3)

# Settings reach the custom properties by themselves.
settings.setting(one, "Cell Size").value = 0.25
settings.setting(one, "Own Strength").value = True
settings.setting(one, "Strength").value = 500
settings.setting(one, "Bond Left").value = False
settings.setting(one, "Inside Material").value = flesh
monkey.update_tag()
finer = len(seen(monkey).vertices)
assert finer > 3 * coarse
print({key: monkey.get(key) for key in settings.KEYS})
assert monkey["cell_size"] == 0.25 and monkey["strength"] == 500
assert monkey["bond_left"] is False and "bond_right" not in monkey
assert monkey["inside_material"] == "red flesh"

# The wires of the cells, on top of the preview.
settings.setting(one, "Show Cells").value = True
monkey.update_tag()
assert len(seen(monkey).vertices) > finer
settings.setting(one, "Show Cells").value = False

# A box of concrete, a plain one, and a cylinder that got its scale applied.
bpy.ops.mesh.primitive_cube_add(size=4, location=(20, 0, 0))
box = bpy.context.object
box.data.materials.append(material("Concrete", (0.4, 0.4, 0.4)))
bpy.ops.mesh.primitive_cube_add(size=4, location=(30, 0, 0))
plain = bpy.context.object
bpy.ops.mesh.primitive_cylinder_add(radius=2, depth=9, location=(40, 0, 0))
post = bpy.context.object
post.data.materials.append(box.data.materials[0])
bpy.ops.mesh.primitive_cone_add(radius1=2, depth=9, location=(50, 0, 0))
cone = bpy.context.object
cone.data.materials.append(box.data.materials[0])
select(box, plain, post, cone)
bpy.ops.object.sdfify()
shapes = [names.carvable_shape(thing.name) for thing in (box, plain, post, cone)]
print(shapes, [panel._found[t.name] for t in (box, plain, post, cone)])
assert shapes == ["cuboid", "mesh", "cylinder", "mesh"]

# Checks: a thin plate, and one with a hole in its mesh.
bpy.ops.mesh.primitive_cube_add(size=1, location=(60, 0, 0))
plate = bpy.context.object
plate.scale = (10, 10, 0.2)
select(plate)
bpy.ops.object.sdfify()
print(panel._found[plate.name])
assert any("thinner" in line for _, line in panel._found[plate.name])
bpy.ops.mesh.primitive_plane_add(size=5, location=(70, 0, 0))
sheet = bpy.context.object
bpy.ops.object.sdfify()
print(panel._found[sheet.name])
assert any("Not closed" in line for _, line in panel._found[sheet.name])

# The panels. There is no window here, so this stands in for the layout and checks what is drawn.
ICONS = {item.identifier for item in bpy.types.UILayout.bl_rna.functions["prop"].parameters["icon"].enum_items}


class Layout:
    def __init__(self):
        self.drawn = []

    def _inner(self, **_options):
        inner = Layout()
        inner.drawn = self.drawn
        return inner

    row = column = box = _inner

    def prop(self, data, name, text="", toggle=False, icon="NONE"):
        assert name.startswith('["') or name in data.bl_rna.properties, name
        assert icon in ICONS
        self.drawn.append(text)

    def operator(self, name, icon="NONE", text=""):
        group, short = name.split(".")
        getattr(getattr(bpy.ops, group), short).get_rna_type()
        assert icon in ICONS, icon
        self.drawn.append(name)

    def label(self, text="", icon="NONE"):
        assert icon in ICONS, icon
        self.drawn.append(text)


def draw(thing):
    select(thing)
    layout = Layout()
    for one in panel.CLASSES:
        if issubclass(one, bpy.types.Panel) and getattr(one, "poll", lambda _: True)(bpy.context):
            stand_in = type("Panel", (), {"layout": layout, **{
                name: one.__dict__[name] for name in one.__dict__ if not name.startswith("__")}})
            if one is panel.SDFIFY_PT_bonds:
                stand_in.LAYOUT = one.LAYOUT
            stand_in().draw(bpy.context)
    return layout.drawn


print(draw(monkey))
assert {"Cell Size", "Left", "Friction", "object.sdfify_apply"} <= set(draw(monkey))

# A fluid.
bpy.ops.mesh.primitive_cube_add(size=2, location=(80, 0, 0))
pool = bpy.context.object
pool.name = "Pool"
bpy.ops.object.sdfify_fluid(fluid="honey")
assert pool.name == "Pool-fluid-complex" and pool["viscosity"] == 5000
assert "Viscosity" in draw(pool) and "object.sdfify" in draw(pool)

# Exports. Blender's own exporter must get the settings and the original mesh too.
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "a.glb"))
bpy.ops.export_scene.gltf(filepath=str(FOLDER / "b.glb"), export_apply=True)
select(monkey)
for file in ("a.glb", "b.glb"):
    out = nodes_in(FOLDER / file)[monkey.name]
    print(file, out)
    assert out["extras"]["cell_size"] == 0.25 and out["extras"]["bond_left"] is False
    assert near(out["extras"]["inside_color"], (0.6, 0.05, 0.02), 1e-3)
    assert not any("sdfify" in key.lower() for key in out["extras"])
    # That of the subdivided monkey, not of the preview.
    assert 1900 < out["corners"] < 9000, out["corners"]
assert one.show_viewport
copy = FOLDER / "a.glb"

# Snapping, in the object's stretched space.
select(plain)
plain.scale = (1.03, 1, 1)
bpy.context.view_layer.update()
bpy.ops.object.sdfify_snap()
cell = plain["cell_size"]
for v in plain.data.vertices:
    for c, s in zip(v.co, plain.scale):
        assert abs(c * s / cell - round(c * s / cell)) < 1e-3

# Applying gives an even mesh, which is still carvable, and SDFify picks up where it was.
select(monkey)
bpy.ops.object.sdfify_apply()
assert list(monkey.data.materials) == [stone]
assert not monkey.modifiers and monkey["strength"] == 500
quads = sum(len(face.vertices) == 4 for face in monkey.data.polygons)
print("applied", len(monkey.data.vertices), quads / len(monkey.data.polygons))
assert quads == len(monkey.data.polygons)
bpy.ops.object.sdfify()
one = settings.modifier(monkey)
assert monkey.name == "Monkey-mesh-sdf"
assert settings.setting(one, "Strength").value == 500
assert settings.setting(one, "Bond Left").value is False
assert settings.setting(one, "Inside Material").value == flesh

# And back to an ordinary object.
bpy.ops.object.sdfify_remove()
assert monkey.name == "Monkey" and not monkey.modifiers
assert not any(key in monkey for key in settings.KEYS)

# Files keep the modifier, and it works after they are opened again.
bpy.ops.wm.save_as_mainfile(filepath=str(FOLDER / "test.blend"))
bpy.ops.wm.open_mainfile(filepath=str(FOLDER / "test.blend"))
plate = next(thing for thing in bpy.data.objects if settings.modifier(thing))
settings.setting(settings.modifier(plate), "Cell Size").value = 0.125
plate.update_tag()
bpy.context.view_layer.update()
assert plate["cell_size"] == 0.125
assert len([g for g in bpy.data.node_groups if "sdfify_version" in g]) == 1

# Instances share one mesh in the export, unless another modifier has to be applied.
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)
bpy.ops.mesh.primitive_cube_add()
block = bpy.context.object
block.data.materials.append(bpy.data.materials.new("stone wall"))
bpy.ops.object.sdfify()
assert block.name == "Cube-cuboid-sdf", block.name
home = bpy.data.collections.new("block")
bpy.context.scene.collection.children.link(home)
for other in block.users_collection:
    other.objects.unlink(block)
home.objects.link(block)
for n in range(3):
    spot = bpy.data.objects.new(f"spot-{n}", None)
    spot.instance_type = "COLLECTION"
    spot.instance_collection = home
    spot.location.x = 2 * n + 2
    bpy.context.scene.collection.objects.link(spot)
for bevel in (False, True):
    if bevel:
        block.modifiers.new("Bevel", "BEVEL")
    bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "wall.glb"))
    data = (FOLDER / "wall.glb").read_bytes()
    document = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])
    blocks = [node for node in document["nodes"] if "mesh" in node]
    assert len(blocks) == 4 and all(node["extras"] == {"cell_size": block["cell_size"]} for node in blocks)
    assert bevel or len(document["meshes"]) == 1
    corners = nodes_in(FOLDER / "wall.glb")[block.name]["corners"]
    assert corners > 24 if bevel else corners == 24, corners

bpy.ops.preferences.addon_disable(module="sdfify")
if len(sys.argv) > 1:
    pack(sys.argv[1])
print("SDFify works. Its export:", copy)
