"""GLB Baker: exports Blender objects as GLB with any material, for Godot and other programs.

GLB only knows simple materials. Noise, mixed shaders and other nodes are left out by Blender's own
exporter. This bakes them into images first, and leaves everything in the scene as it was.

- baking/: the baking itself
- panel.py: the buttons, in the sidebar of the 3D view (press N) under "GLB Baker"
"""

bl_info = {
    "name": "GLB Baker",
    "description": "Export GLB files with any material, by baking those that GLB doesn't know",
    "author": "SDFengine",
    "version": (1, 0, 0),
    "blender": (5, 2, 0),
    "location": "File > Export > GLB with Baked Materials, and 3D View > Sidebar > GLB Baker",
    "doc_url": "https://github.com/Rufussed/SDFengine/blob/main/tools/glb_baker/README.md",
    "category": "Import-Export",
}

from . import panel


def register():
    panel.register()


def unregister():
    panel.unregister()
