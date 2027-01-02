"""SDFify: prepares objects in Blender to be carved and broken in SDFengine.

- nodes.py: the modifier, which previews an object as the game will see it
- settings.py: copies the modifier's settings into the custom properties that the game reads
- scene_settings.py: settings of the whole scene, such as which debris fades
- ready_made.py: the types of substances, numbers to compare with, and substances to start from
- substances.py: named substances that say how objects behave, and which materials they have
- substance_panel.py: the part of the sidebar for those
- strings.py: threads, ropes and webs made of edges, and how they look in Blender
- string_panel.py: the part of the sidebar for those
- holes.py: objects that are cut out of others, or set into them
- components.py: the parts of a building, and the instances that it consists of
- names.py: the endings that the game looks for in the names of objects
- materials.py: concrete, glass, stone and wood that look as in the game
- bake.py, baking/: turns materials that a GLB can't carry into images during the export. baking/ is a
  link to the folder of the addon GLB Baker
- opening.py: makes the levels that Blender imports from GLB files ready to edit
- checks.py: finds gaps, thin parts and grids that are too big
- skyscraper.py: works out the parts of a skyscraper, without needing Blender
- castle.py: the same for a castle
- add_skyscraper.py, add_castle.py: the buttons that add one to the scene
- scenery.py: what those two share, such as ground and a camera
- water.py: spaces full of water, sources and removers
- panel.py: the other buttons, in the sidebar of the 3D view (press N) under "SDFengine"

This file ties them to Blender and to its glTF exporter.
"""

bl_info = {
    "name": "SDFify",
    "description": "Prepare objects to be carved and broken in SDFengine",
    "author": "SDFengine",
    "version": (2, 0, 0),
    # The modifier needs the SDF nodes, and the way that settings of modifiers are read since 5.2.
    "blender": (5, 2, 0),
    "location": "3D View > Sidebar > SDFengine",
    "doc_url": "https://github.com/Rufussed/SDFengine/blob/main/tools/sdfify/README.md",
    "category": "Object",
}

import bpy
from bpy.app.handlers import persistent

from . import (
    add_castle, add_skyscraper, components, names, nodes, opening, panel, scene_settings, settings, string_panel, strings,
    substance_panel, substances, water)
# Blender's glTF exporter and importer look for these here.
from .materials import glTF2ExportUserExtension  # noqa: F401
from .opening import glTF2ImportUserExtension  # noqa: F401

# Modifiers that were hidden for an export.
_hidden = []


@persistent
def keep_up(scene, depsgraph):
    """Runs whenever something changes, and copies the settings of objects that did."""
    for update in depsgraph.updates:
        thing = update.id.original
        if isinstance(thing, bpy.types.Object):
            substances.keep_up(thing, scene)
            settings.write(thing)
            if names.is_string(thing.name):
                strings.show(thing, substances.of(thing, scene))
        elif isinstance(thing, bpy.types.Scene):
            # Its custom properties can be edited without the panel.
            settings.follow_all(thing)


@persistent
def bring_up_to_date(*_):
    """Runs when a file is opened, which can be from an older version. Also before an export, in case the
    addon got a new version while the file was open."""
    if nodes.is_outdated():
        nodes.group()
    strings.bring_up_to_date()
    for scene in bpy.data.scenes:
        substances.bring_up_to_date(scene)


def _show_again():
    components.back_again()
    while _hidden:
        thing, name = _hidden.pop()
        one = thing.modifiers.get(name)
        if one:
            one.show_viewport = True


def glTF2_pre_export_callback(export_settings):
    """Blender's glTF exporter calls this first. The game needs the original mesh, not the preview."""
    _show_again()  # In case the last export failed.
    bring_up_to_date()
    if any(scene_settings.is_set(bpy.context.scene, key) for key in scene_settings.SETTINGS):
        export_settings["gltf_extras"] = True
    if substances.of_scene(bpy.context.scene) or scene_settings.SUBSTANCES in bpy.context.scene:
        export_settings["gltf_extras"] = True
        substances.write(bpy.context.scene)
    settings.follow_all(bpy.context.scene)
    components.to_origin(bpy.context.scene)
    strings.include_edges(export_settings)
    for thing in bpy.data.objects:
        one = settings.modifier(thing) or strings.modifier(thing)
        if not one:
            continue
        settings.write(thing)
        # Without custom properties the game would miss all settings.
        export_settings["gltf_extras"] = True
        if one.show_viewport and not thing.library:
            _hidden.append((thing, one.name))
            one.show_viewport = False
    bpy.context.view_layer.update()


def glTF2_post_export_callback(_export_settings):
    _show_again()


def register():
    add_skyscraper.register()
    add_castle.register()
    scene_settings.register()
    settings.register()
    substances.register()
    opening.register()
    panel.register()
    substance_panel.register()
    string_panel.register()
    water.register()
    bpy.app.handlers.depsgraph_update_post.append(keep_up)
    bpy.app.handlers.load_post.append(bring_up_to_date)


def unregister():
    bpy.app.handlers.load_post.remove(bring_up_to_date)
    bpy.app.handlers.depsgraph_update_post.remove(keep_up)
    water.unregister()
    string_panel.unregister()
    substance_panel.unregister()
    panel.unregister()
    opening.unregister()
    substances.unregister()
    settings.unregister()
    scene_settings.unregister()
    add_castle.unregister()
    add_skyscraper.unregister()
