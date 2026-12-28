"""Makes assets/scenes/scene9.glb: the castle that the SDFify addon generates, with its usual settings.

Needs Blender's Python module: pip install bpy, then python tools/make_scene9.py
To change it, pass other settings to `sdfify_castle` below. tools/sdfify/add_castle.py lists them.
"""

import sys
from pathlib import Path

import bpy
from mathutils import Vector

TOOLS = Path(__file__).resolve().parent
OUTPUT = TOOLS.parent / "assets/scenes/scene9.glb"

sys.path.insert(0, str(TOOLS))
import sdfify  # noqa: E402

bpy.ops.wm.read_factory_settings(use_empty=True)
sdfify.register()
bpy.ops.mesh.sdfify_castle()

# Closer than the generator puts it, to see into the gate.
camera = bpy.context.scene.camera
camera.location = (13, -52, 14)
camera.rotation_mode = "QUATERNION"
camera.rotation_quaternion = (Vector((0, 0, 9)) - camera.location).to_track_quat("-Z", "Y")
bpy.ops.export_scene.sdfengine(filepath=str(OUTPUT))
