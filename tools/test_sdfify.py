"""Tests the SDFify addon in Blender's Python module, installed from a zip as a user would.

pip install bpy, then python tools/test_sdfify.py
"""

import json
import os
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

FOLDER = Path(tempfile.mkdtemp())
SCENES = Path(__file__).resolve().parent.parent / "assets/scenes"
os.environ["BLENDER_USER_RESOURCES"] = str(FOLDER / "blender")

import bpy  # noqa: E402  It reads the line above when it starts.
import bmesh  # noqa: E402

from pack_addons import TOOLS, pack  # noqa: E402

# Test what is in the zip, not in this folder.
sys.path = [path for path in sys.path if Path(path or ".").resolve() != TOOLS]


def contents(path):
    data = Path(path).read_bytes()
    length = struct.unpack_from("<I", data, 12)[0]
    return json.loads(data[20:20 + length])


def nodes_in(path):
    file = contents(path)
    for node in file["nodes"]:
        if "mesh" in node:
            first = file["meshes"][node["mesh"]]["primitives"][0]
            node["corners"] = file["accessors"][first["attributes"]["POSITION"]]["count"]
    return {node["name"]: node for node in file["nodes"]}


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


pack("sdfify", FOLDER / "sdfify.zip")
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.preferences.addon_install(filepath=str(FOLDER / "sdfify.zip"))
bpy.ops.preferences.addon_enable(module="sdfify")
import sdfify  # noqa: E402
from sdfify import (  # noqa: E402
    checks, components, holes, materials, names, nodes, opening, panel, settings, substance_panel, substances, water)

assert "sdfify" in bpy.context.preferences.addons

# Names.
assert names.carvable("Rock.001", "mesh") == "Rock-mesh-sdf"
assert names.carvable("mesh-sdf", "mesh") == "object-mesh-sdf"
assert names.without_markers("old tower-cuboid-sdf.012") == "old tower"
assert names.without_markers("tank-water-simple") == "tank"
assert names.carvable_shape("cone-hill-cuboid-sdf.001") == "cuboid"
assert names.carvable_shape("sdfish") is None
assert names.carvable("window-cuboid-sdf-inset.002", "mesh", "hole") == "window-mesh-sdf-sub"
assert names.without_markers("window-mesh-sdf-sub.001") == "window"
assert names.without_markers("sub-tank") == "sub-tank"
assert [names.use(n) for n in ("a-mesh-sdf", "a-mesh-sdf-sub", "a-mesh-sdf-inset", "a-sub")] == [
    "solid", "hole", "inset", None]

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
print("cell", settings.setting(one, "Cell Size").value, panel._found[monkey.name])
# It is big enough for the scene's cell size, so it follows that and doesn't have its own.
assert settings.setting(one, "Cell Size").value == 0.5 and "cell_size" not in monkey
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

# The surface: only what isn't smooth is written, and the preview is lit accordingly.
assert settings.styles(one) == ("smooth", "smooth")
assert "surface" not in monkey and "inside_surface" not in monkey
for outside, label, is_smooth, _ in nodes.OUTSIDE_STYLES:
    settings.setting(one, "Outside Surface").value = label
    for inside, label, *_ in nodes.INSIDE_STYLES:
        settings.setting(one, "Inside Surface").value = label
        monkey.update_tag()
        assert {face.use_smooth for face in seen(monkey).polygons} == {is_smooth}, label
        assert monkey.get("surface", "smooth") == outside
        assert monkey.get("inside_surface") == (inside if inside != outside else None)
        assert settings.read_styles(monkey) == (outside, inside)
# What files say that only have one choice.
assert settings.read_styles({"surface": "Jagged"}) == ("smooth", "jagged")
assert settings.read_styles({"surface": "flat"}) == ("flat", "flat")
settings.setting(one, "Outside Surface").value = "Faceted"
settings.setting(one, "Inside Surface").value = "Jagged"
monkey.update_tag()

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

    def separator(self):
        pass

    def prop(self, data, name, text=None, toggle=False, icon="NONE", expand=False):
        assert name.startswith('["') or name in data.bl_rna.properties, name
        assert icon in ICONS
        if text is None:  # Then Blender shows the name of the property.
            text = name if name.startswith("[") else data.bl_rna.properties[name].name
        self.drawn.append(text)

    def operator(self, name, icon="NONE", text="", depress=False):
        group, short = name.split(".")
        getattr(getattr(bpy.ops, group), short).get_rna_type()
        assert icon in ICONS, icon
        self.drawn.append(name)
        return type("Properties", (), {})()

    split = _inner

    def menu(self, name, text="", icon="NONE"):
        assert hasattr(bpy.types, name) and icon in ICONS
        self.drawn.append(text)

    def operator_menu_enum(self, name, _key, icon="NONE"):
        self.operator(name, icon)

    def template_list(self, _kind, _name, data, key, *_rest, **_options):
        self.drawn += [one.name for one in getattr(data, key)]

    def label(self, text="", icon="NONE"):
        assert icon in ICONS, icon
        self.drawn.append(text)


def draw(thing):
    select(thing)
    layout = Layout()
    for one in panel.CLASSES + substance_panel.CLASSES + water.CLASSES:
        if issubclass(one, bpy.types.Panel) and getattr(one, "poll", lambda _: True)(bpy.context):
            stand_in = type("Panel", (), {"layout": layout, **{
                name: one.__dict__[name] for name in one.__dict__ if not name.startswith("__")}})
            if one is panel.SDFIFY_PT_bonds:
                stand_in.LAYOUT = one.LAYOUT
            stand_in().draw(bpy.context)
    return layout.drawn


print(draw(monkey))
assert {"Cell Size", "Left", "Friction", "object.sdfify_apply"} <= set(draw(monkey))

# With a substance, the panel leaves its settings to that. The materials and surfaces are always there.
LOOK = {"Outside Material", "Inside Material", "Outside Surface", "Inside Surface"}
assert LOOK <= set(draw(monkey))
bpy.ops.mesh.primitive_cube_add(size=2, location=(90, 0, 0))
block = bpy.context.object
bpy.ops.scene.sdfify_new_substance(like="glass")
bpy.ops.object.sdfify_give_substance(substance="Glass")
with_substance = draw(block)
assert {"Glass", "Up to its substance", "1 object made of it"} <= set(with_substance), with_substance
# The panels after this one have the list of substances, with all their settings.
first = with_substance[:with_substance.index("Up to its substance")]
assert LOOK <= set(first) and "Strength" not in first, first
# A material of its own comes with an arrow, to go back to that of the substance.
back = "object.sdfify_follow_substance"
assert back not in with_substance
own = bpy.data.materials.new("own")
block.active_material = own
settings.setting(settings.modifier(block), "Inside Material").value = own
assert draw(block).count(back) == 2
bpy.ops.object.sdfify_follow_substance(inside=False)
bpy.ops.object.sdfify_follow_substance(inside=True)
assert back not in draw(block) and block.active_material.name == "glass"
bpy.data.objects.remove(block)
bpy.ops.scene.sdfify_remove_substance()

# A fluid.
bpy.ops.mesh.primitive_cube_add(size=2, location=(80, 0, 0))
pool = bpy.context.object
pool.name = "Pool"
bpy.ops.object.sdfify_fluid(fluid="honey")
assert pool.name == "Pool-fluid-complex" and pool["viscosity"] == 5000
assert "Viscosity" in draw(pool) and "object.sdfify" in draw(pool)

# Water sources and removers.
assert [names.water_role(name) for name in ("a-water-source.001", "b-water-remover", "c-water", "light-source", "x-cuboid-sdf-water")] \
    == ["source", "remover", "fluid", None, None]
bpy.data.objects.remove(pool)
bpy.ops.mesh.primitive_circle_add(radius=1, fill_type="NGON", location=(80, 0, 5))
spring = bpy.context.object
spring.name = "Spring"
bpy.ops.object.sdfify_water_source(flow=2000, speed=2.5, side="bottom")
assert spring.name == "Spring-water-source" and spring.display_type == "WIRE"
assert (spring["water_source"], spring["water_speed"], spring["water_side"]) == (2000, 2.5, "bottom")
shown = draw(spring)
assert "Litres per Minute" in shown and "Water cells: 0.1 m" in shown, shown
spring["water_source"] = 100.0
assert "Will only drip with 0.1 m cells" in draw(spring)
spring["water_source"] = 2000.0
spring.sdfengine_water_side = "front"
assert spring["water_side"] == "front"
# A carvable one stays carvable, and keeps its own cell size, which isn't that of the water.
bpy.ops.mesh.primitive_cube_add(size=1, location=(84, 0, 0))
rock = bpy.context.object
rock.name = "Rock"
bpy.ops.object.sdfify()
bpy.ops.object.sdfify_water_source(flow=1000)
assert rock.name == "Rock-mesh-sdf" and rock["water_source"] == 1000 and rock["water_side"] == "all"
assert water.cell_size(bpy.context.scene) == 0.1
bpy.ops.mesh.primitive_plane_add(size=4, location=(80, 0, -5))
pit = bpy.context.object
pit.name = "Pit"
bpy.ops.object.sdfify_water_remover()
assert pit.name == "Pit-water-remover" and "Takes away water that touches it" in draw(pit)
bpy.context.scene["water_cell_size"] = 0.2
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "water.glb"))
file, found = contents(FOLDER / "water.glb"), nodes_in(FOLDER / "water.glb")
assert file["scenes"][0]["extras"]["water_cell_size"] == 0.2
assert found["Spring-water-source"]["extras"] == {"water_source": 2000, "water_speed": 2.5, "water_side": "front"}
assert found["Rock-mesh-sdf"]["extras"]["water_source"] == 1000 and "Pit-water-remover" in found
del bpy.context.scene["water_cell_size"]
select(spring, rock, pit)
bpy.ops.object.sdfify_no_water()
assert spring.name == "Spring" and pit.name == "Pit" and "water_source" not in rock and rock.name == "Rock-mesh-sdf"
for thing in (spring, rock, pit):
    bpy.data.objects.remove(thing)

# Exports. Blender's own exporter must get the settings and the original mesh too.
lamp = bpy.data.objects.new("Lamp", bpy.data.lights.new("Lamp", "POINT"))
bpy.context.collection.objects.link(lamp)
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "a.glb"))
assert contents(FOLDER / "a.glb")["extensions"]["KHR_lights_punctual"]["lights"][0]["type"] == "point"
bpy.data.objects.remove(lamp)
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
# The whole material of the inside is in the file, although no face has it.
for file in ("a.glb", "b.glb"):
    assert "red flesh" in [m["name"] for m in contents(FOLDER / file)["materials"]]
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
assert settings.styles(one) == ("faceted", "jagged") and monkey["inside_surface"] == "jagged"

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

# The preview keeps the edges of what lies flat in the sides of the box, as the game does. Here that is the top of
# a pillar with six sides, unless it is between two layers of the grid.
def six_sided(height):
    ring = [(0, -1.8), (1.5, -.9), (1.5, .9), (0, 1.8), (-1.5, .9), (-1.5, -.9)]
    mesh = bpy.data.meshes.new("six")
    mesh.from_pydata([(x, y, z) for z in (0, height) for x, y in ring], [], [
        (5, 4, 3, 2, 1, 0), (6, 7, 8, 9, 10, 11), *((n, (n+1) % 6, (n+1) % 6 + 6, n + 6) for n in range(6))])
    made = bpy.data.objects.new("six", mesh)
    bpy.context.scene.collection.objects.link(made)
    made.location = (0, 300, 0)
    bpy.context.view_layer.update()
    select(made)
    bpy.ops.object.sdfify()
    settings.setting(settings.modifier(made), "Cell Size").value = .3
    made.update_tag()
    bpy.context.view_layer.update()
    seen = made.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
    corners = [tuple(corner.co) for corner in seen.vertices]
    edges = {}
    for face in seen.polygons:
        for edge in face.edge_keys:
            edges[edge] = edges.get(edge, 0) + 1
    assert set(edges.values()) == {2}, "the preview should be closed"
    bpy.data.objects.remove(made)
    return [min(sum((a - b)**2 for a, b in zip((x, y, height), corner))**.5 for corner in corners) for x, y in ring]


assert max(six_sided(6.0)) < .02, "a top on the grid should be sharp"
assert min(six_sided(6.13)) > .03, "a top between the layers gets rounded off in the game too"

# Holes. A wall with the grid's preview, one without, a window through both, and a round hole.
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)


def add_box(name, size, at):
    bpy.ops.mesh.primitive_cube_add(size=1, location=at)
    made = bpy.context.object
    made.name, made.scale = name, size
    bpy.context.view_layer.update()
    return made


def volume(thing):
    import bmesh
    mesh = bmesh.new()
    mesh.from_mesh(seen(thing))
    found = abs(mesh.calc_volume(signed=True)) * abs(thing.matrix_world.determinant())
    mesh.free()
    return found


walls = [add_box("wall", (10, 1, 8), (0, y, 4)) for y in (0, 5)]
walls[1].rotation_euler.z = 0.3
far = add_box("far", (10, 1, 8), (0, 50, 4))
select(*walls, far)
bpy.ops.object.sdfify()
settings.setting(settings.modifier(walls[1]), "Preview").value = False
whole = [volume(wall) for wall in walls]
for wall in walls:
    wall.data.materials.append(bpy.data.materials.new("plain grey"))
window = add_box("window", (2, 1, 2), (0, 0, 4))
window.data.materials.append(bpy.data.materials.new("window blue"))
bpy.ops.object.sdfify_use(use="inset")
assert window.name == "window-mesh-sdf-inset"
assert window.name in bpy.data.collections[holes.COLLECTION].objects
bpy.ops.mesh.primitive_cylinder_add(radius=1, depth=30, location=(-3, 0, 4), rotation=(1.5708, 0, 0))
tunnel = bpy.context.object
bpy.ops.object.sdfify_use(use="hole")
assert names.use(tunnel.name) == "hole" and tunnel.display_type == "WIRE", tunnel.name
print(tunnel.name, panel._found[tunnel.name], panel._found[window.name])
drawn = draw(window)
assert "object.sdfify_separate" in drawn and drawn.count("object.sdfify_use") == 3
tunnel.data.materials.append(window.data.materials[0])
tunnel.update_tag()
for wall in walls:
    mesh = seen(wall)
    assert {mesh.materials[f.material_index].name for f in mesh.polygons} == {wall.data.materials[0].name}
gone = [before - volume(wall) for before, wall in zip(whole, walls)]
print("cut out", gone)
# The preview rounds the edges off a little.
assert abs(gone[0] - 4 - 3.14) < 0.6 and abs(gone[1] - 3.14 / 0.955) < 0.2, gone
assert abs(volume(window) - 4) < 0.2 and abs(volume(far) - 80) < 1
# The preview follows when it moves, and when it is deleted.
tunnel.location.x = 30
window.location.x = 2
assert abs(whole[0] - volume(walls[0]) - 4) < 0.5
select(window)
bpy.ops.object.delete()
assert abs(whole[0] - volume(walls[0])) < 0.1
# The hole isn't in what is exported, because the game cuts it. Nor does applying keep it.
tunnel.location.x = 0
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "holes.glb"))
out = nodes_in(FOLDER / "holes.glb")
assert out[walls[0].name]["corners"] == 24 and tunnel.name in out
select(walls[0])
bpy.ops.object.sdfify_apply()
assert abs(whole[0] - volume(walls[0])) < 0.1
select(tunnel)
bpy.ops.object.sdfify_remove()
assert tunnel.display_type == "TEXTURED" and not bpy.data.collections[holes.COLLECTION].objects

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

# Copies can't show a hole of their own, until they are separate objects. The first of these two goes
# through a copy, and the second one through the original as well.
block.modifiers.remove(block.modifiers["Bevel"])
for x, cut in ((4, 1), (0, 2)):
    door = add_box("door", (1, 4, 1), (x, 0, 0))
    bpy.ops.object.sdfify_use(use="hole")
    print(panel._found[door.name])
    assert any("copies" in line for _, line in panel._found[door.name])
    places = lambda: sorted(round(i.matrix_world.translation.x, 3)
                            for i in bpy.context.evaluated_depsgraph_get().object_instances
                            if "Cube" in i.object.name)
    before = places()
    bpy.ops.object.sdfify_separate()
    bpy.context.view_layer.update()
    assert places() == before, (places(), before)
    own = [t for t in bpy.context.scene.objects if t.name.startswith("Cube") and volume(t) < 7]
    assert len(own) == cut and all(abs(volume(t) - 6) < 0.01 for t in own), [volume(t) for t in own]
    assert [problem for problem, _ in panel._found[door.name]] == [False], panel._found[door.name]

# A skyscraper has the same parts as the one that tools/make_skyscraper.py makes without Blender.
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)
scripted = FOLDER / "skyscraper.glb"
subprocess.run([sys.executable, str(TOOLS / "make_skyscraper.py"), str(scripted)], check=True)
assert bpy.ops.mesh.sdfify_skyscraper(width=50, depth=50, height=80) == {"FINISHED"}
foot = bpy.context.object
assert foot.name == "skyscraper" and "mesh.sdfify_skyscraper" in draw(foot)
tower = FOLDER / "skyscraper.glb"
bpy.ops.export_scene.sdfengine(filepath=str(tower))


def boxes_in(path):
    """The middle, size, material and custom properties of all boxes, by name."""
    data = Path(path).read_bytes()
    document = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])
    nodes, found = document["nodes"], {}

    def walk(node, x, y, z, above=""):
        x, y, z = (a + b for a, b in zip((x, y, z), node.get("translation", (0, 0, 0))))
        if "mesh" in node:
            first = document["meshes"][node["mesh"]]["primitives"][0]
            ends = document["accessors"][first["attributes"]["POSITION"]]
            size = [(b - a) * s for a, b, s in zip(ends["min"], ends["max"], node.get("scale", (1, 1, 1)))]
            name = document["materials"][first["material"]]["name"]
            cell = node.get("extras", {}).get("cell_size", 0.5)
            # An instance has the name that tells which one it is, and the component below it has the ending.
            found[names.without_markers(above or node["name"]).removeprefix("skyscraper-")] = ((x, y, z), size, name, cell)
        for child in node.get("children", ()):
            walk(nodes[child], x, y, z, node["name"])

    for n in document["scenes"][0]["nodes"]:
        walk(nodes[n], 0, 0, 0)
    return found


ours, theirs = boxes_in(tower), boxes_in(scripted)
assert ours.keys() == theirs.keys(), ours.keys() ^ theirs.keys()
for name, (middle, size, finish, cell) in theirs.items():
    assert near(ours[name][0], middle, 1e-3) and near(ours[name][1], size, 1e-3), (name, ours[name])
    assert ours[name][2:] == (finish, cell), (name, ours[name])

# Its materials have the game's patterns, which the file can't hold, so it gets their plain colours. So
# does Blender's own exporter.
bpy.ops.export_scene.gltf(filepath=str(FOLDER / "own.glb"))
for file in (tower, FOLDER / "own.glb"):
    data = file.read_bytes()
    document = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])
    colors = {m["name"]: m["pbrMetallicRoughness"]["baseColorFactor"] for m in document["materials"]}
    for kind in ("concrete", "glass"):
        assert near(colors[kind], (*materials.KINDS[kind].color, 1), 1e-4), colors
    extras = {node["name"]: node.get("extras", {}) for node in document["nodes"]}
    for name, inside in (("glass-front-cuboid-sdf", "glass"), ("floor-cuboid-sdf", "concrete")):
        assert extras[f"skyscraper-{name}"]["substance"] == f"Skyscraper {inside.title()}"
        found = document["scenes"][0]["extras"]["substances"][f"Skyscraper {inside.title()}"]
        assert (found["material"], found["inside_material"]) == (inside, f"{inside} inside")
        assert (found["surface"], found["inside_surface"]) == (
            "smooth", "jagged" if inside == "glass" else "smooth"), found
        # The game knows these better.
        assert not {"strength", "crumble", "density"} & set(found), found
        assert near(found["inside_color"], materials.KINDS[inside].color, 1e-4), found
    assert not {"substance", "inside_material"} & set(extras["skyscraper-core-inside-cuboid-sdf-sub"])
    made_of = {name.split("-")[1]: e.get("substance") for name, e in extras.items()
               if name.startswith("skyscraper-") and "-sdf" in name and not name.endswith("-sub")}
    assert made_of == {"glass": "Skyscraper Glass", **dict.fromkeys(
        ("core", "floor", "pillar"), "Skyscraper Concrete")}, made_of
wall = components.behind(next(t for t in foot.children if "glass-front" in t.name))
assert not any(problem for problem, _ in checks.check(wall, bpy.context)), checks.check(wall, bpy.context)

# Everything in it is an instance of a component, and those are in a collection that is switched off.
scene = bpy.context.scene
home = components.homes(scene)[0]
assert home.name == "Components" and not components.are_shown(bpy.context, home)
assert all(components.is_instance(t) and components.behind(t) in components.of_scene(scene) for t in foot.children)
assert not any(t.visible_get() for t in components.of_scene(scene))
count = {t.name: len(components.instances(scene, t)) for t in home.all_objects}
assert sorted(count.values()) == [1, 1, 2, 2, 2, 4, 15] and len(foot.children) == 27, count
storey = next(t for t in foot.children if "-floor-3" in t.name)
floor = components.behind(storey)
assert len(components.instances(scene, floor)) == 15
# The shaft goes through all of these floors in the same way, so they show it. The lowest is above its floor.
bpy.context.view_layer.update()
assert abs(volume(floor) - (50 * 50 - 6 * 6)) < 1, volume(floor)
drawn = draw(storey)
assert {floor.name, "Changes reach 15 instances", "object.sdfify_component", "object.sdfify_own"} <= set(drawn), drawn
assert LOOK <= set(drawn)
shaft = next(t for t in foot.children if "core-inside" in t.name)
assert "object.sdfify_separate" in draw(shaft)
bpy.ops.object.sdfify_check()
assert not any(problem for problem, _ in panel._found[components.behind(shaft).name]), panel._found

# A change to one, by way of any of its instances, reaches all of them in the game.
select(storey)
settings.setting(settings.modifier(floor), "Bond Left").value = False
floor.data.vertices[0].co.x -= 1
bpy.ops.scene.sdfify_new_substance(like="wood")
bpy.ops.object.sdfify_give_substance(substance="Wood")
assert floor["substance"] == "Wood" and "substance" not in storey and floor.active_material.name == "wood"
assert "15 objects made of it" in draw(storey)
places = [t.location.copy() for t in home.all_objects]
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "changed.glb"))
data = (FOLDER / "changed.glb").read_bytes()
document = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])
changed = [n["extras"] for n in document["nodes"] if n.get("extras", {}).get("substance") == "Wood"]
assert len(changed) == 15 and all(one["bond_left"] is False for one in changed), changed
# The components themselves aren't in it, and are back in their places.
assert len([n for n in document["nodes"] if "mesh" in n]) == 27 + 1
assert places == [t.location for t in home.all_objects] and len({tuple(p) for p in places}) == len(places)
# Only what is selected, on request.
select(storey)
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "one.glb"), selected=True)
assert [n for n in nodes_in(FOLDER / "one.glb") if "sdf" in n] == [floor.name]

# The button shows the component for editing, and hides it again.
select(storey)
bpy.ops.object.sdfify_component()
assert bpy.context.object == floor and floor.visible_get() and components.are_shown(bpy.context, home)
assert "Changes reach 15 instances" in draw(floor)
bpy.ops.object.sdfify_component()
assert components.is_instance(bpy.context.object) and not floor.visible_get()
# One of them on its own. It stays where it is, and the others stay instances.
where = storey.matrix_world.copy()
select(storey)
bpy.ops.object.sdfify_own()
alone = bpy.context.object
bpy.context.view_layer.update()
assert alone.type == "MESH" and alone.data == floor.data and near(alone.matrix_world.translation, where.translation)
assert alone.parent == foot and len(components.instances(scene, floor)) == 14
assert abs(volume(alone) - volume(floor)) < 1 and not components.home_of(scene, alone)
# A shaft that moves cuts all of them in its new place. If it is turned out of one, they can't show it.
shaft.location.x += 5
bpy.context.view_layer.update()
holes.sync()
bpy.context.view_layer.update()
cut = settings.setting(settings.modifier(floor), "Holes").value
assert near([cut.objects[0].matrix_world.translation.x - floor.matrix_world.translation.x], [5], 1e-3)
shaft.location.z += 20
bpy.context.view_layer.update()
holes.sync()
assert settings.setting(settings.modifier(floor), "Holes").value is None
assert any("copies" in line for _, line in checks.check(components.behind(shaft), bpy.context))

# Plain ones from an older SDFify get the patterns too, but one that somebody changed stays.
for name, color in (("stone", materials.KINDS["stone"].color), ("stone mine", (0.1, 0.2, 0.3))):
    material(name, color) if name not in bpy.data.materials else None
bpy.data.materials["stone"].node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (
    *materials.KINDS["stone"].color, 1)
assert materials.pattern_node(materials.get("stone"))
assert not materials.pattern_node(materials.get("stone", name="stone mine"))
blue = materials.get("stone", name="stone blue", color=(0.1, 0.2, 0.5))
assert near(materials.base_color(blue), (0.1, 0.2, 0.5), 1e-4)
assert materials.pattern_node(blue).node_tree == materials.pattern_node(materials.get("stone")).node_tree

# The ground is there now, and the camera is outside. A second one elsewhere needs neither.
bpy.context.scene.cursor.location = (100, 0, 0)
bpy.ops.mesh.sdfify_skyscraper(width=33.3, depth=20, height=31)
count = [t.name.split(".")[0] for t in bpy.context.scene.objects]
assert count.count("ground-colvis") == 1 and count.count("start") == 1 and count.count("skyscraper") == 2
other = bpy.context.object
assert near(other.matrix_world.translation, (100, 0, 0)) and near(bpy.context.scene.cursor.location, (100, 0, 0))
floor = components.behind(next(t for t in other.children if "-floor-0" in t.name))
assert near(floor.dimensions, (33.5, 20, 1)) and len(other.children) == 1 + 1 + 4 + 6 + 1 + 4
# A camera inside the building moves out.
camera = bpy.context.scene.camera
camera.location = (7, -7, 5)
bpy.context.scene.cursor.location = (0, 0, 0)
bpy.ops.mesh.sdfify_skyscraper()
assert camera.location.length > 100
# They all share their substances.
known = [one.name for one in substances.of_scene(bpy.context.scene) if one.name.startswith("Skyscraper")]
assert known == ["Skyscraper Concrete", "Skyscraper Glass"], known
# Sizes that can't work say so and add nothing.
before = len(bpy.data.objects)
try:
    bpy.ops.mesh.sdfify_skyscraper(width=10, depth=10)
    raise SystemExit("It made a building without room for its core")
except RuntimeError as error:
    assert "no room" in str(error), error
assert len(bpy.data.objects) == before

# A castle. Its blocks share their meshes, and all of those are closed and have the volume they should.
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)
bpy.data.orphans_purge()
assert bpy.ops.mesh.sdfify_castle() == {"FINISHED"}
foot = bpy.context.object
assert foot.name == "castle" and "mesh.sdfify_castle" in draw(foot)
assert all(components.is_instance(t) for t in foot.children)
standing = {t: components.behind(t) for t in foot.children}
stones = [t for t in foot.children if names.use(standing[t].name) == "solid"]
assert len(stones) > 700 and len({standing[t].data for t in stones}) < 100
assert len(set(standing.values())) == len(foot.users_collection[0].children[0].all_objects) < 200
for thing in set(standing.values()):
    one = substances.of(thing, bpy.context.scene)
    if names.use(thing.name) == "hole":
        assert one is None, thing.name
        continue
    kind = "Iron" if "hinge" in thing else "Frame" if thing.name.split(".")[0].endswith("-inset") else "Stone "
    assert one.name.startswith(f"Castle {kind}"), (thing.name, one.name)
    # What is seen in Blender is what the substance says.
    assert thing.active_material == one.outside and one.inside, thing.name
    assert (one.outside_surface, one.inside_surface) == ("smooth", "smooth")
    assert "hinge" in thing or one.loose and abs(one.friction - 0.6) < 1e-4
    assert "friction" not in thing
assert len({standing[t]["substance"] for t in stones}) == 6
# All blocks show their holes, as those with others are components of their own.
bpy.context.view_layer.update()
for cutter in {t for t in foot.children if names.use(standing[t].name) in ("hole", "inset")}:
    found = checks.check(standing[cutter], bpy.context)
    assert not any("copies" in line or "overlap" in line for _, line in found), (standing[cutter].name, found)
for mesh in {t.data for t in standing.values()}:
    shape = bmesh.new()
    shape.from_mesh(mesh)
    assert all(edge.is_manifold for edge in shape.edges) and shape.calc_volume(signed=True) > 0.1, mesh.name
    shape.free()
block = standing[next(t for t in stones if t.name.startswith("castle-wall-2-0-0-0"))]
# 4 x 2 x 2 m, with the edges cut off by one cell of 0.2 m. Every corner loses a bit less than its edges do.
assert near(block.dimensions, (4, 2, 2), 1e-4) and 15.2 < abs(volume(block)) < 15.5, volume(block)
doors = [t for t in set(standing.values()) if "hinge" in t]
assert sorted(t["hinge"] for t in doors) == ["left", "right"]
door = next(t for t in foot.children if "gate-door-left" in t.name)
assert {"Castle Iron", "Outside Material", "Inside Material"} <= set(draw(door)), draw(door)
assert "object.sdfify" not in draw(door)
walk = 8 * 2
tops = [t for t in foot.children if t.name.endswith("-top")]
assert len(tops) == 4 and all(abs(t.location.z - 0.5 - 12 * 2) < 1e-5 for t in tops)
floors = [t for t in foot.children if t.name.endswith("-floor")]
frames = [t for t in foot.children if "-doorway-" in t.name and "-frame" in t.name]
assert len(floors) == 4 and len(frames) == 8 and len({standing[t] for t in frames}) == 1
assert all(abs(t.location.z + 0.5 - walk) < 1e-5 for t in floors)
assert all(near(standing[t].dimensions, (2, 2, 3), 1e-4) and abs(t.location.z - walk) < 1e-5 for t in frames)
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "castle.glb"))
out = nodes_in(FOLDER / "castle.glb")
stone, iron = out[standing[stones[0]].name]["extras"], out[doors[0].name]["extras"]
made_of = json.loads(json.dumps(bpy.context.scene["substances"].to_dict()))
assert made_of[stone["substance"]]["inside_material"].startswith("stone-")
assert made_of[stone["substance"]]["material"].startswith("stone-")
assert made_of[iron["substance"]]["breaks_like"] == "iron"
assert doors[0].name.endswith("-colvis") and near([iron["hinge_friction"], iron["cell_size"]], (30, 0.1), 1e-4)
assert materials.pattern_node(materials.get("wood")) and materials.pattern_node(materials.get("iron"))
assert out[doors[0].name]["extras"]["hinge"] == doors[0]["hinge"]
before = len(bpy.data.objects)
try:
    bpy.ops.mesh.sdfify_castle(gate_height=16)
    raise SystemExit("It made a gate higher than the wall")
except RuntimeError as error:
    assert "too high" in str(error), error
assert len(bpy.data.objects) == before
# Other sizes, without some of it.
for settings_ in (dict(size=60, courses=12, inner_courses=0, tower_diameter=14, gate_height=10),
                  dict(gate=False, battlements=False, windows=False, bevel=0, tower_extra=2)):
    assert bpy.ops.mesh.sdfify_castle(**settings_) == {"FINISHED"}

# Materials with nodes are baked during the export: tiles for carvable objects, also for the inside, and
# images on their own mapping for others. Afterwards all is as before.
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)


def noisy(name, color):
    made = material(name, color)
    tree = made.node_tree
    noise = tree.nodes.new("ShaderNodeTexNoise")
    tree.links.new(noise.outputs["Color"], tree.nodes["Principled BSDF"].inputs["Base Color"])
    return made


def all_names():
    return {kind: sorted(one.name for one in getattr(bpy.data, kind)) for kind in (
        "objects", "meshes", "materials", "images", "scenes")}


rough, core = noisy("mossy boulder", (0.3, 0.3, 0.3)), noisy("crystal", (0.9, 0.2, 0.5))
rock = add_box("Rock", (8, 8, 8), (0, 0, 4))
rock.data.materials.append(rough)
select(rock)
bpy.ops.object.sdfify()
one = settings.modifier(rock)
settings.setting(one, "Inside Material").value = core
settings.write(rock)
floor = add_box("floor-colvis", (30, 30, 1), (0, 0, -0.5))
floor.data.materials.append(rough)
post = add_box("Post", (4, 4, 8), (10, 0, 4))
post.data.materials.append(materials.get("concrete"))
select(post)
bpy.ops.object.sdfify()
before = all_names()
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "baked.glb"), image_size="256", tile_size=3)
assert all_names() == before
assert rock.active_material == rough and floor.active_material == rough
assert settings.setting(one, "Inside Material").value == core and rock["inside_material"] == "crystal"
data = (FOLDER / "baked.glb").read_bytes()
document = json.loads(data[20:20 + struct.unpack_from("<I", data, 12)[0]])
node = next(node for node in document["nodes"] if node["name"] == rock.name)
assert node["extras"]["inside_material"] == "crystal"
made = {}
for one in document["materials"]:
    made.setdefault(one["name"], []).append(one)
print(made)
tile = document["materials"][document["meshes"][node["mesh"]]["primitives"][0]["material"]]
assert tile["name"] == "mossy boulder" and all(2 < length < 4 for length in tile["extras"]["tile_size"])
assert "baseColorTexture" in tile["pbrMetallicRoughness"]
assert "baseColorTexture" not in made["concrete"][0]["pbrMetallicRoughness"]
other = next(node for node in document["nodes"] if node["name"] == "floor-colvis")
other = document["materials"][document["meshes"][other["mesh"]]["primitives"][0]["material"]]
assert "baseColorTexture" in other["pbrMetallicRoughness"] and "tile_size" not in other.get("extras", {})
inside = document["materials"][node["extensions"]["SDFENGINE_inside"]["material"]]
assert inside["name"] == "crystal" and "baseColorTexture" in inside["pbrMetallicRoughness"]

# Scene settings show their defaults, but only what was changed is written and exported.
from sdfify import scene_settings  # noqa: E402

scene = bpy.context.scene
for key in scene_settings.SETTINGS:
    if key in scene:
        del scene[key]


def exported_settings(export, **options):
    export(filepath=str(FOLDER / "settings.glb"), **options)
    return contents(FOLDER / "settings.glb")["scenes"][0].get("extras", {})


assert near([scene.sdfengine_fade_volume, scene.sdfengine_fade_seconds, scene.sdfengine_patch_radius, scene.sdfengine_patch_depth],
            (2, 6, 3, 2.2), 1e-6)
assert not set(scene_settings.SETTINGS) & set(exported_settings(bpy.ops.export_scene.sdfengine))
scene.sdfengine_fade_volume = 5.5
scene.sdfengine_patch_radius = 99  # More than is allowed.
assert abs(scene["fade_volume"] - 5.5) < 1e-6 and scene["patch_radius"] == 20
for export in (bpy.ops.export_scene.sdfengine, bpy.ops.export_scene.gltf):
    found = exported_settings(export)
    assert found["fade_volume"] == 5.5 and found["patch_radius"] == 20 and "fade_seconds" not in found, found
# A number that was typed in by hand shows up too.
scene["fade_seconds"] = 9
assert scene.sdfengine_fade_seconds == 9
bpy.ops.scene.sdfify_reset_setting(key="fade_seconds")
assert "fade_seconds" not in scene and scene.sdfengine_fade_seconds == 6

# Objects follow the cell size of the scene until they get their own.
def cube(name, size, x):
    bpy.ops.mesh.primitive_cube_add(size=size, location=(x, 0, 500))
    bpy.context.object.name = name
    bpy.ops.object.sdfify()
    return bpy.context.object


def cells(*things):
    return [round(settings.setting(settings.modifier(thing), "Cell Size").value, 5) for thing in things]


def exported_cells(*things):
    found = exported_settings(bpy.ops.export_scene.sdfengine)
    extras = {node["name"]: node.get("extras", {}) for node in contents(FOLDER / "settings.glb")["nodes"]}
    return [found.get("cell_size"), *(extras[thing.name].get("cell_size") for thing in things)]


wall, own, small = cube("wall", 20, 0), cube("own", 20, 50), cube("small", 1, 100)
settings.setting(settings.modifier(own), "Cell Size").value = 0.4
own.update_tag()
bpy.context.view_layer.update()
# Small things still get small cells by themselves, as long as nobody chose a size for the scene.
assert cells(wall, own, small) == [0.5, 0.4, 0.025]
assert exported_cells(wall, own, small) == [None, None, 0.4, 0.025]
scene.sdfengine_cell_size = 0.25
assert cells(wall, own, small) == [0.25, 0.4, 0.025]
assert exported_cells(wall, own, small) == [0.25, None, 0.4, 0.025]
# Then it is for new things too, and for copies of what follows it.
tiny, twin = cube("tiny", 1, 150), wall.copy()
scene.collection.objects.link(twin)
assert cells(tiny, twin) == [0.25, 0.25]
# Typed in by hand, without the panel.
scene["cell_size"] = 0.2
scene.update_tag()
bpy.context.view_layer.update()
assert cells(wall, own, small, tiny, twin) == [0.2, 0.4, 0.025, 0.2, 0.2]
# The arrow lets objects follow again, all that are selected.
for thing in (own, small):
    thing.select_set(True)
bpy.ops.object.sdfify_follow()
assert cells(own, small) == [0.2, 0.2] and "cell_size" not in own
# One that was changed and then set to the same number by hand has its own.
for size in (0.3, 0.2):
    settings.setting(settings.modifier(wall), "Cell Size").value = size
    wall.update_tag()
    bpy.context.view_layer.update()
assert wall["cell_size"] == 0.2
# It is still so after the file is opened again.
bpy.ops.wm.save_as_mainfile(filepath=str(FOLDER / "test.blend"))
bpy.ops.wm.open_mainfile(filepath=str(FOLDER / "test.blend"))
scene = bpy.context.scene
wall, own = (next(thing for thing in scene.objects if thing.name.startswith(name)) for name in ("wall", "own"))
bpy.ops.scene.sdfify_reset_setting(key="cell_size")
assert cells(wall, own) == [0.2, 0.5]
assert exported_cells(wall, own) == [None, 0.2, None]

# Generators suggest a limit, but never replace one.
bpy.ops.mesh.sdfify_skyscraper()
assert scene["fade_volume"] == 5.5
del scene["fade_volume"]
bpy.ops.mesh.sdfify_castle()
assert abs(scene["fade_volume"] - 8) < 1e-6

# A level that was exported can be opened again with all its settings, and exported as the same.


def start_again():
    """The scene that Blender starts with."""
    bpy.ops.wm.read_factory_settings()
    bpy.ops.preferences.addon_enable(module="sdfify")


start_again()
for thing in list(bpy.context.scene.objects):
    bpy.data.objects.remove(thing)
bpy.context.scene["fade_volume"] = 3.0
bpy.context.scene["cell_size"] = 0.4
lump = cube("lump", 4, 0)
lump.data.materials.append(materials.get("stone"))
bpy.ops.object.sdfify()
lump.name = "lump-mesh-sdf"
one = settings.modifier(lump)
settings.setting(one, "Inside Material").value = material("jam", (0.7, 0.0, 0.2))
settings.setting(one, "Own Strength").value, settings.setting(one, "Strength").value = True, 77.0
settings.setting(one, "Bond Left").value = False
settings.setting(one, "Cell Size").value = 0.25
lump["texture_size"] = 3.0
pane = cube("pane", 2, 2)
pane.data.materials.append(materials.get("glass"))
bpy.ops.object.sdfify_use(use="inset")
settings.setting(settings.modifier(pane), "Inside Material").value = materials.get("glass", inside=True)
cube("gap", 1, -2)
bpy.ops.object.sdfify_use(use="hole")
first, second, third = (str(FOLDER / f"{name}.glb") for name in ("first", "second", "third"))
bpy.ops.export_scene.sdfengine(filepath=first)


def told(path):
    """What a file says to the game about each object."""
    file = contents(path)
    inside = {node["name"]: file["materials"][node["extensions"]["SDFENGINE_inside"]["material"]]["name"]
              for node in file["nodes"] if "SDFENGINE_inside" in node.get("extensions", {})}
    return ({node["name"]: node.get("extras") for node in file["nodes"]}, inside,
            {made["name"]: made["pbrMetallicRoughness"] for made in file["materials"]},
            file["scenes"][0]["extras"])


start_again()
bpy.ops.import_scene.sdfengine(filepath=first)
scene = bpy.context.scene
assert {thing.name for thing in scene.objects} == set(told(first)[0]), "Blender's own cube should make way"
lump = next(thing for thing in scene.objects if thing.name.startswith("lump"))
one = settings.modifier(lump)
value = {name: settings.setting(one, name).value for name in ("Cell Size", "Strength", "Bond Left", "Own Strength")}
assert value == {"Cell Size": 0.25, "Strength": 77.0, "Bond Left": False, "Own Strength": True}, value
assert settings.setting(one, "Inside Material").value.name == "jam"
assert settings.setting(one, "Preview").value and len(lump.data.vertices) == 8, "its corners should be welded"
assert materials.pattern_node(bpy.data.materials["stone"]).node_tree.name.endswith("stone")
assert materials.pattern_node(bpy.data.materials["glass inside"]).node_tree.name.endswith("glass inside")
assert volume(lump) < 4 ** 3 - 1, "the hole and the pane should be cut out"
gap = next(thing for thing in scene.objects if thing.name.startswith("gap"))
assert gap.display_type == "WIRE" and settings.follows(gap, settings.modifier(gap))
bpy.ops.export_scene.sdfengine(filepath=second)
assert told(second) == told(first), (told(first), told(second))

# With Blender's own importer, into a scene that has things of the same names. Its own camera stays, but the
# game starts at that of the level.
scene.camera = bpy.data.objects.new("a", bpy.data.cameras.new("a"))
scene.collection.objects.link(scene.camera)
bpy.ops.import_scene.gltf(filepath=first)
again = bpy.data.objects[f"{lump.name}.001"]
assert settings.setting(settings.modifier(again), "Inside Material").value.name == "jam.001"
assert again["inside_material"] == "jam.001"
view = bpy.data.objects.new("z", bpy.data.cameras.new("z"))
scene.collection.objects.link(view)
scene.camera = view
bpy.ops.export_scene.sdfengine(filepath=third)
file = contents(third)
order = [file["nodes"][index] for index in file["scenes"][0]["nodes"]]
assert next(node["name"] for node in order if "camera" in node) == "z"

# Files from before SDFify 1.5 say no more of the inside than a name and a colour.
old = opening.colored_material("old jam", (0.1, 0.2, 0.3))
assert near(materials.base_color(old), (0.1, 0.2, 0.3)) and opening.colored_material("old jam", (0.1, 0.2, 0.3)) == old
assert opening.colored_material("old jam", (0.3, 0.2, 0.3)) != old

# The names of materials mean what they do in the game.
assert [materials.kind_of(name) for name in ("Cast iron", "environment", "Stone.002", "green glass", "iron_wood", "coarse noise")] == [
    "iron", None, "stone", "glass", "iron", "noise"]

# Objects that share a mesh and have holes made Blender crash after an export.
if (SCENES / "scene06-small-tanks.glb").exists():
    start_again()
    bpy.ops.import_scene.sdfengine(filepath=str(SCENES / "scene06-small-tanks.glb"))
    bpy.ops.export_scene.sdfengine(filepath=third)
    assert set(nodes_in(third)) == {node["name"] for node in contents(SCENES / "scene06-small-tanks.glb")["nodes"]}

# Selecting a root exports the hierarchy, including visual cards, without selecting siblings.
start_again()
scene = bpy.context.scene
scene["cell_size"] = 0.5
bpy.ops.object.empty_add(location=(4, 5, 6))
root = bpy.context.object
root.name = "Tree"
bpy.ops.mesh.primitive_cube_add(size=2)
trunk = bpy.context.object
trunk.parent = root
trunk.name = "Trunk"
bpy.ops.mesh.primitive_cube_add(size=0.4, location=(0, 0, 1))
branch = bpy.context.object
branch.name = "Branch"
branch.parent = trunk
branch.rotation_euler.y = 0.45
bpy.ops.mesh.primitive_plane_add(size=0.2, location=(0, 0, 0.2))
leaf = bpy.context.object
leaf.name = "Leaves"
leaf.parent = branch
bpy.context.view_layer.update()
spot = leaf.matrix_world.translation.copy()
assert "object.sdfify_hierarchy" in draw(root)
bpy.ops.object.sdfify_hierarchy()
assert cells(trunk, branch) == [0.05, 0.01]
assert not settings.modifier(leaf) and leaf.name == "Leaves"
assert leaf.parent == branch and branch.parent == trunk and trunk.parent == root
assert "Parent: " + branch.name in draw(leaf)
select(root)
path = str(FOLDER / "tree.glb")
bpy.ops.export_scene.sdfengine(filepath=path, selected=True)
assert bpy.context.selected_objects == [root] and bpy.context.object == root
tree = contents(path)["nodes"]
assert len(tree) == 4
assert {(p["name"], tree[i]["name"]) for p in tree for i in p.get("children", [])} == {
    (root.name, trunk.name), (trunk.name, branch.name), (branch.name, leaf.name)}
select(trunk)
bpy.ops.export_scene.sdfengine(filepath=str(FOLDER / "trunk.glb"), selected=True, children=False)
assert "Leaves" not in nodes_in(FOLDER / "trunk.glb")
start_again()
bpy.ops.import_scene.gltf(filepath=path)
leaf = bpy.data.objects["Leaves"]
assert leaf.parent.parent.parent.name == "Tree" and not settings.modifier(leaf)
assert settings.modifier(leaf.parent) and settings.modifier(leaf.parent.parent)
assert near(leaf.matrix_world.translation, spot, 0.0001)

# Blender exports an instance's children beside its master. Each visual must
# instead attach to the corresponding copy of the solid, keeping its local pose.
start_again()
scene = bpy.context.scene
home = components.new_home(scene.collection)
branch = cube("twig", 1, 0)
branch.location = (0, 0, 0)
own = components.add(home, branch)
for collection in list(branch.users_collection):
    if collection != own:
        collection.objects.unlink(branch)
components.show(bpy.context, home, False)
for i in range(2):
    placement = components.instance(f"joint {i}", own)
    scene.collection.objects.link(placement)
    placement.location.x = i * 2
    bpy.ops.mesh.primitive_plane_add(size=0.2)
    leaf = bpy.context.object
    leaf.name = f"cluster {i}"
    leaf.parent = placement
    leaf.location.z = 0.5
path = str(FOLDER / "twigs.glb")
bpy.ops.export_scene.sdfengine(filepath=path, bake=False)
tree = contents(path)["nodes"]
for i in range(2):
    joint = next(node for node in tree if node["name"] == f"joint {i}")
    solid, = [tree[n] for n in joint["children"]]
    assert solid["name"] == branch.name
    cluster, = [tree[n] for n in solid["children"]]
    assert cluster["name"] == f"cluster {i}" and near(cluster["translation"], (0, 0.5, 0))

bpy.ops.preferences.addon_disable(module="sdfify")
if len(sys.argv) > 1:
    pack("sdfify", sys.argv[1])
print("SDFify works. Its exports:", copy, tower)
