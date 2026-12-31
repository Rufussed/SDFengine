"""Makes crates/sdfengine-core/tests/data/lights.glb, which the tests of lights.rs read: two suns, a point light, a
spot light and an area light, which a GLB can't hold. Run it with Blender's Python: python tools/make_lights_test.py
"""

from math import radians
from pathlib import Path

import bpy

OUTPUT = Path(__file__).parent.parent / "crates/sdfengine-core/tests/data/lights.glb"


def light(name, kind, strength, place=(0, 0, 0), turn=0, **settings):
    data = bpy.data.lights.new(name, kind)
    data.energy = strength
    for key, value in settings.items():
        setattr(data, key, value)
    thing = bpy.data.objects.new(name, data)
    thing.location = place
    thing.rotation_euler.x = radians(turn)
    bpy.context.collection.objects.link(thing)
    return thing


bpy.ops.wm.read_factory_settings(use_empty=True)
# A file with nothing but lights has no data in it, which the game takes for a mistake.
bpy.ops.mesh.primitive_plane_add(size=20)
light("First sun", "SUN", 2.7, turn=80, color=(1, 0.3, 0.4))
light("Second sun", "SUN", 1)
light("Point", "POINT", 1000, (1, 2, 3), use_custom_distance=True, cutoff_distance=7)["shadows"] = False
light("Spot", "SPOT", 500, (0, 0, 9), spot_size=1, spot_blend=0.3)
light("Area", "AREA", 100)
bpy.ops.export_scene.gltf(filepath=str(OUTPUT), export_format="GLB", export_extras=True, export_lights=True)
