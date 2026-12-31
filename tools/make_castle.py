"""Makes assets/scenes/scene04-castle.glb: the castle that the SDFify addon generates, with its usual settings.

Needs Blender's Python module: pip install bpy, then python tools/make_castle.py --replace
To change it, pass other settings to `sdfify_castle` below. tools/sdfify/add_castle.py lists them.
"""

import sys
from pathlib import Path

import bpy
import addon_utils  # Comes with bpy, so it has to be after it.
from mathutils import Vector

from hexagon import put_on_platform
from output import scene_file

TOOLS = Path(__file__).resolve().parent
OUTPUT = scene_file("scene04-castle.glb")

sys.path.insert(0, str(TOOLS))
bpy.ops.wm.read_factory_settings(use_empty=True)
# As an addon, because the exporter asks only those for the colours of its materials.
addon_utils.enable("sdfify", default_set=True)
bpy.ops.mesh.sdfify_castle()

# Closer than the generator puts it, to see into the gate.
camera = bpy.context.scene.camera
camera.location = (13, -52, 14)
camera.rotation_mode = "QUATERNION"
camera.rotation_quaternion = (Vector((0, 0, 9)) - camera.location).to_track_quat("-Z", "Y")
bpy.ops.export_scene.sdfengine(filepath=str(OUTPUT))
put_on_platform(OUTPUT, 75)
