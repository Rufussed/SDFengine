"""Makes assets/scenes/scene14-naming-sample.glb, the sample of the names in docs/blender-naming.md.

Needs Blender's Python module: pip install bpy, then python tools/make_naming_sample.py --replace
"""

import bpy

from building import NOISE_INSIDE
from hexagon import put_on_platform
from output import scene_file

OUTPUT = scene_file("scene14-naming-sample.glb")


def material(name, color, roughness):
    """A plain colour. The numbers are linear, as in Blender's own colour fields."""
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    shader = made.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    shader.inputs["Roughness"].default_value = roughness
    return made


def add(name, look, turn=0.0):
    """Names the object that was just made, which is what the game goes by."""
    made = bpy.context.object
    made.name = name
    made.rotation_euler.z = turn
    made.data.materials.append(look)


def cuboid(name, x, y, size, look, turn):
    """A box standing on the ground."""
    bpy.ops.mesh.primitive_cube_add(size=1, location=(x, y, size[2] / 2))
    bpy.context.object.scale = size
    add(name, look, turn)


bpy.ops.wm.read_factory_settings(use_empty=True)

# In Blender z is up, and y points away from where the game's camera starts.
bpy.ops.mesh.primitive_plane_add(size=2000)
add("ground-colvis", material("ground", (0.214, 0.274, 0.196), 1.0))
cuboid("block-colvis", -16, 0, (16, 16, 26), material("black", (0.004, 0.004, 0.004), 0.5), 0.3)
cuboid("tower-cuboid-sdf", 14, 0, (14, 14, 56), material("green glass", (0.02, 0.45, 0.06), 0.2), -0.2)
for key, value in NOISE_INSIDE.items():
    bpy.context.object[key] = value

bpy.ops.export_scene.gltf(filepath=str(OUTPUT), export_format="GLB", export_extras=True)
put_on_platform(OUTPUT, 60)
