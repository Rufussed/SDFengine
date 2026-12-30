"""Makes assets/scenes/scene10.glb from Rufus's dungeon in assets/blender/hexadungeon.blend.

It does the same as opening that in Blender and exporting it with SDFify, but for two things. Hidden
objects stay out, and the player starts in the room in the middle if the file has no camera. The file
itself stays as it is. Needs Blender's Python module: pip install bpy, then
python tools/make_scene10.py --replace
"""

import math
import os
import sys
import tempfile
from pathlib import Path

FOLDER = Path(tempfile.mkdtemp())
os.environ["BLENDER_USER_RESOURCES"] = str(FOLDER / "blender")

import bpy  # noqa: E402  It reads the line above when it starts.

from output import scene_file  # noqa: E402
from pack_addons import TOOLS, pack  # noqa: E402

SOURCE = TOOLS.parent / "assets/blender/hexadungeon.blend"
OUTPUT = scene_file("scene10.glb")
# Where the player starts, in metres, and which way they look, in degrees from the X axis. From there
# they can see furthest.
START = (0, 0, 2.5)
TOWARDS = 310

pack("sdfify", FOLDER / "sdfify.zip")
sys.path = [path for path in sys.path if Path(path or ".").resolve() != TOOLS]
for path in (FOLDER / "sdfify.zip", TOOLS / "dungeon_builder.py"):
    bpy.ops.preferences.addon_install(filepath=str(path))
    bpy.ops.preferences.addon_enable(module=path.stem)

bpy.ops.wm.open_mainfile(filepath=str(SOURCE))
scene = bpy.context.scene
for thing in [thing for thing in scene.objects if thing.hide_get()]:
    print("Left out, because it is hidden:", thing.name)
    bpy.data.objects.remove(thing)
if not scene.camera:
    scene.camera = bpy.data.objects.new("Start", bpy.data.cameras.new("Start"))
    scene.camera.location = START
    scene.camera.rotation_euler = (math.radians(90), 0, math.radians(TOWARDS - 90))
    scene.collection.objects.link(scene.camera)
assert bpy.ops.export_scene.sdfengine(filepath=str(OUTPUT)) == {"FINISHED"}
