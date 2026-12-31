"""Makes assets/scenes/scene13-materials.glb: things to break, with materials that come straight from Blender.

The photographs are from Poly Haven, which gives them away (CC0). Needs Blender's Python module and
Pillow: pip install bpy pillow, then python tools/make_materials.py --replace
"""

import sys
import tempfile
import urllib.request
from pathlib import Path

import bpy
import addon_utils  # Comes with bpy, so it has to be after it.
from mathutils import Vector
from PIL import Image

from hexagon import put_on_platform
from output import scene_file

HERE = Path(__file__).resolve().parent
OUTPUT = scene_file("scene13-materials.glb")
SOURCE = "https://dl.polyhaven.org/file/ph-assets/Textures/jpg/1k/{0}/{0}_{1}_1k.jpg"
# Pixels along each side. The scenes are part of the game's download.
SIDE = 512

sys.path.insert(0, str(HERE))
from sdfify import settings  # noqa: E402

downloads = Path(tempfile.mkdtemp())


def photo(name, kind):
    """An image of a material: "diff" for its colours, "nor_gl" for normals, and "arm" for the rest."""
    path = downloads / f"{name}_{kind}.jpg"
    request = urllib.request.Request(SOURCE.format(name, kind), headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(request) as answer, Image.open(answer) as image:
        image.convert("RGB").resize((SIDE, SIDE), Image.LANCZOS).save(path, quality=80)
    loaded = bpy.data.images.load(str(path))
    if kind != "diff":
        loaded.colorspace_settings.name = "Non-Color"
    return loaded


def material(name, color=(1, 1, 1), photos=None, **inputs):
    """A Principled BSDF with these inputs, or with photographs of a material from Poly Haven."""
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    nodes, links = made.node_tree.nodes, made.node_tree.links
    shader = nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    for key, value in inputs.items():
        shader.inputs[key.replace("_", " ")].default_value = value
    if photos:
        def image(kind):
            node = nodes.new("ShaderNodeTexImage")
            node.image = photo(photos, kind)
            return node.outputs["Color"]

        links.new(image("diff"), shader.inputs["Base Color"])
        rest = nodes.new("ShaderNodeSeparateColor")
        links.new(image("arm"), rest.inputs[0])
        links.new(rest.outputs["Green"], shader.inputs["Roughness"])
        links.new(rest.outputs["Blue"], shader.inputs["Metallic"])
        bump = nodes.new("ShaderNodeNormalMap")
        links.new(image("nor_gl"), bump.inputs["Color"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    return made


def finish(name, look, inside=None, cell_size=0.25, **properties):
    """Names the object that was just made, and gives it SDFify if it can be carved."""
    made = bpy.context.object
    made.name = name
    made.data.materials.clear()
    made.data.materials.append(look)
    for key, value in properties.items():
        made[key] = value
    if settings.is_carvable(made):
        one = settings.add_modifier(made, cell_size, preview=False)
        settings.setting(one, "Inside Material").value = inside
        settings.write(made)
    return made


def stand_on(made, z):
    """Moves an object up or down until its lowest point is at this height."""
    bpy.context.view_layer.update()
    made.location.z += z - min((made.matrix_world @ v.co).z for v in made.data.vertices)


def cube(name, size, middle, look, **settings_of_it):
    bpy.ops.mesh.primitive_cube_add(size=1, location=middle)
    bpy.context.object.scale = size
    return finish(name, look, **settings_of_it)


bpy.ops.wm.read_factory_settings(use_empty=True)
addon_utils.enable("sdfify", default_set=True)  # Only then does the exporter ask it for the insides.

brick = material("brick", photos="red_brick_03")
rubble = material("rubble", photos="rock_wall_10")
planks = material("planks", photos="brown_planks_03")
rust = material("rust", photos="green_metal_rust")
gold = material("gold", (0.95, 0.60, 0.15), Metallic=1.0, Roughness=0.15)
chrome = material("chrome", (0.75, 0.76, 0.78), Metallic=1.0, Roughness=0.05)
lava = material("lava", (0.05, 0.01, 0.01), Emission_Color=(1.0, 0.22, 0.02, 1.0), Emission_Strength=1.0)
basalt = material("basalt", (0.03, 0.03, 0.035), Roughness=0.35)
jelly = material("jelly", (0.75, 0.03, 0.10), Alpha=0.55, Roughness=0.1)

# Ordinary objects keep their own texture mapping: 250 paving patterns across.
bpy.ops.mesh.primitive_plane_add(size=1000)
ground = finish("ground-colvis", material("paving", photos="cobblestone_floor_08"))
for corner in ground.data.uv_layers[0].data:
    corner.uv *= 250

# A house front of brick, with rubble inside the wall and a window.
cube("wall-cuboid-sdf", (40, 2, 20), (0, 16, 10), brick, inside=rubble, texture_size=4.5)
cube("window-cuboid-sdf-sub", (6, 4, 8), (-10, 16, 11), brick)
cube("pane-cuboid-sdf-inset", (6, 0.5, 8), (-10, 16, 11), material("blue glass", (0.15, 0.35, 0.8)))

# A crate, wood all through.
crate = cube("crate-cuboid-sdf", (7, 7, 7), (-15, -4, 3.5), planks, texture_size=3.0)
crate.rotation_euler.z = 0.4

# Blender's monkey, of painted metal with gold inside.
bpy.ops.mesh.primitive_monkey_add(size=11)
monkey = finish("monkey-mesh-sdf", rust, inside=gold, texture_size=5.0)
monkey.modifiers.new("smooth", "SUBSURF").levels = 1
stand_on(monkey, 0)

# A mirror ball, and one of dark rock that is molten inside.
bpy.ops.mesh.primitive_uv_sphere_add(radius=4, segments=48, ring_count=24, location=(13, 1, 4))
bpy.ops.object.shade_smooth()
finish("ball-mesh-sdf", chrome, cell_size=0.2)
bpy.ops.mesh.primitive_uv_sphere_add(radius=3.5, segments=48, ring_count=24, location=(9, -9, 3.5))
finish("planet-mesh-sdf", basalt, inside=lava, cell_size=0.2)

# A golden cone that can't be broken.
bpy.ops.mesh.primitive_cone_add(vertices=48, radius1=2.5, depth=8, location=(-7, -13, 4))
bpy.ops.object.shade_auto_smooth()
finish("cone-colvis", gold)

cube("jelly-cuboid-sdf", (4, 4, 5), (19, -7, 2.5), jelly)

bpy.ops.object.camera_add(location=(-4, -40, 11))
camera = bpy.context.object
camera.rotation_euler = (Vector((0, 0, 6)) - camera.location).to_track_quat("-Z", "Y").to_euler()

bpy.ops.export_scene.sdfengine(filepath=str(OUTPUT))
put_on_platform(OUTPUT, 55, tile=4)
print(OUTPUT, OUTPUT.stat().st_size // 1024, "KB")
