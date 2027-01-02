"""Work with a Blender subtree without flattening it or changing its local transforms."""

from contextlib import contextmanager

import bpy

from . import checks, names, scene_settings, settings


def descendants(context, roots):
    # Object.children traverses all objects each time. Build the index once.
    children = {}
    for obj in context.view_layer.objects:
        children.setdefault(obj.parent, []).append(obj)
    pending = list(roots)
    seen = set()
    while pending:
        obj = pending.pop()
        if obj in seen:
            continue
        seen.add(obj)
        yield obj
        pending.extend(children.get(obj, ()))


@contextmanager
def include_children(context, enabled):
    """The baker and glTF must see the same selection, even on a failed export."""
    added = []
    try:
        if enabled:
            for obj in descendants(context, context.selected_objects):
                if not obj.select_get() and obj.visible_get() and not obj.hide_select:
                    obj.select_set(True)
                    added.append(obj)
        yield
    finally:
        for obj in added:
            obj.select_set(False)


class SDFIFY_OT_hierarchy(bpy.types.Operator):
    """Make closed meshes under the active object carvable. Leave open surfaces such as leaf cards visual"""
    bl_idname = "object.sdfify_hierarchy"
    bl_label = "SDFify Hierarchy"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT" and context.object is not None

    def execute(self, context):
        prepared = []
        visual = 0
        # Inspect first so the dependency graph needn't rebuild a new preview per object.
        for obj in descendants(context, [context.object]):
            if (obj.type != "MESH" or obj.library or not obj.visible_get() or
                    settings.modifier(obj) or settings.is_carvable(obj) or names.is_solid(obj.name)
                    or names.water_role(obj.name) or names.is_string(obj.name)):
                continue
            mesh = checks.original(obj, context)
            try:
                if not mesh.faces or not all(edge.is_manifold for edge in mesh.edges):
                    visual += 1
                    continue
                low, high = checks.bounds(mesh)
                cell = min(checks.nice_cell_size(high - low), scene_settings.value(context.scene, "cell_size"))
                prepared.append((obj, cell))
            finally:
                mesh.free()
        for obj, cell in prepared:
            obj.name = names.carvable(obj.name, "mesh")
            settings.add_modifier(obj, cell_size=cell, preview=False)
            settings.write(obj)
        self.report({"INFO"}, f"Made {len(prepared)} meshes carvable, left {visual} open meshes visual")
        return {"FINISHED"}
