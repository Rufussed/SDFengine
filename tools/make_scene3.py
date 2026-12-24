"""Makes assets/scenes/scene3.glb, a simplified skyscraper with a concrete core.

Every part is a carvable cuboid, named as in docs/blender-naming.md. Parts that touch are joined.
Needs Blender's Python module: pip install bpy, then python tools/make_scene3.py
"""

from pathlib import Path

import bpy
from mathutils import Vector

OUTPUT = Path(__file__).resolve().parent.parent / "assets/scenes/scene3.glb"

# All in metres.
CORE_WIDTH = 30
CORE_HEIGHT = 350
CORE_WALL = 2
FLOOR_WIDTH = 100
FLOOR_THICKNESS = 1
FLOOR_SPACING = 5
GLASS_THICKNESS = 1


def material(name, color, roughness):
    """A plain colour. The numbers are linear, as in Blender's own colour fields."""
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    shader = made.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    shader.inputs["Roughness"].default_value = roughness
    return made


def cuboid(name, x, y, bottom, size, look):
    """A box whose underside is at the given height."""
    bpy.ops.mesh.primitive_cube_add(size=1, location=(x, y, bottom + size[2] / 2))
    made = bpy.context.object
    made.name = name
    made.scale = size
    made.data.materials.append(look)


bpy.ops.wm.read_factory_settings(use_empty=True)

# In Blender z is up, and y points away from where the game's camera starts.
bpy.ops.mesh.primitive_plane_add(size=4000)
ground = bpy.context.object
ground.name = "ground-colvis"
ground.data.materials.append(material("ground", (0.214, 0.274, 0.196), 1.0))

# The game draws any carvable shape with "concrete" in its material's name as concrete.
concrete = material("concrete", (0.42, 0.41, 0.39), 0.9)
glass = material("glass", (0.42, 0.66, 0.80), 0.1)

# The core, hollowed out by a second cuboid that leaves 2 m on every side.
cuboid("core-cuboid-sdf", 0, 0, 0, (CORE_WIDTH, CORE_WIDTH, CORE_HEIGHT), concrete)
inside = CORE_WIDTH - 2 * CORE_WALL
cuboid(
    "core-inside-cuboid-sdf-sub", 0, 0, CORE_WALL,
    (inside, inside, CORE_HEIGHT - 2 * CORE_WALL), concrete,
)

# One floor every 5 m. The last one rests on top of the core, and is the roof.
for level in range(0, CORE_HEIGHT, FLOOR_SPACING):
    cuboid(f"floor-{level // FLOOR_SPACING}-cuboid-sdf", 0, 0, level,
           (FLOOR_WIDTH, FLOOR_WIDTH, FLOOR_THICKNESS), concrete)
cuboid("roof-cuboid-sdf", 0, 0, CORE_HEIGHT, (FLOOR_WIDTH, FLOOR_WIDTH, FLOOR_THICKNESS), concrete)

# Glass against the edges of the floors, from the ground to the top of the roof.
height = CORE_HEIGHT + FLOOR_THICKNESS
middle = (FLOOR_WIDTH + GLASS_THICKNESS) / 2
long = FLOOR_WIDTH + 2 * GLASS_THICKNESS
for side, name in ((-1, "front"), (1, "back")):
    cuboid(f"glass-{name}-cuboid-sdf", 0, side * middle, 0, (long, GLASS_THICKNESS, height), glass)
for side, name in ((-1, "left"), (1, "right")):
    cuboid(f"glass-{name}-cuboid-sdf", side * middle, 0, 0, (GLASS_THICKNESS, FLOOR_WIDTH, height), glass)

# Where the player starts: off one corner, looking at the middle of the tower.
bpy.ops.object.camera_add(location=(-190, -300, 70))
camera = bpy.context.object
camera.name = "start"
camera.rotation_euler = (Vector((0, 0, 150)) - camera.location).to_track_quat("-Z", "Y").to_euler()

bpy.ops.export_scene.gltf(filepath=str(OUTPUT), export_format="GLB", export_cameras=True)
