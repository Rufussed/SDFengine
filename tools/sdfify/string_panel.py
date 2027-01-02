"""The settings of strings in the sidebar, and the button that adds one. See strings.py."""

import bpy
from bpy.props import EnumProperty, FloatProperty, StringProperty

from . import ready_made, strings, substances
from .panel import NeedsMesh, meshes


def field(key):
    """A number of an object that shows what counts for it. Changing it gives the object its own, as a custom property."""
    name, label, low, high = strings.SHAPE[key]
    of_substance = substances.SDFIFY_PG_substance.__annotations__[name].keywords

    def get(thing):
        return strings.number(thing, substances.of(thing, bpy.context.scene), key)

    def set_(thing, new):
        # Blender doesn't keep to the limits itself for fields like this.
        thing[key] = round(min(max(new, low), high), 5)
        strings.show(thing, substances.of(thing, bpy.context.scene))

    options = {option: of_substance[option] for option in ("description", "precision", "step", "unit")
               if option in of_substance}
    return FloatProperty(name=label, get=get, set=set_, min=low, max=high, **options)


class SDFIFY_OT_follow_string(NeedsMesh, bpy.types.Operator):
    """Use what the substance says again, on all selected strings"""
    bl_idname = "object.sdfify_follow_string"
    bl_label = "Use That of the Substance"

    key: StringProperty(options={"HIDDEN"})

    def execute(self, context):
        for thing in meshes(context):
            if strings.is_string(thing) and self.key in strings.SHAPE and self.key in thing:
                del thing[self.key]
                strings.show(thing, substances.of(thing, context.scene))
        return {"FINISHED"}


class SDFIFY_OT_string(bpy.types.Operator):
    """Add a string at the 3D cursor: an edge with two ends. Move those to what should hold them, or extrude more"""
    bl_idname = "mesh.sdfify_string"
    bl_label = "String"
    bl_options = {"REGISTER", "UNDO"}

    like: EnumProperty(name="Like", default="rope", items=[
        (key, key.title(), one.description) for key, one in ready_made.READY.items() if one.type == "string"])
    length: FloatProperty(name="Length", default=4, min=0.1, soft_max=50, unit="LENGTH",
                          description="The way between its ends")

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT"

    def execute(self, context):
        mesh = bpy.data.meshes.new(self.like)
        mesh.from_pydata([(-self.length / 2, 0, 0), (self.length / 2, 0, 0)], [(0, 1)], [])
        thing = bpy.data.objects.new(f"{self.like}-string", mesh)
        thing.location = context.scene.cursor.location
        context.collection.objects.link(thing)
        strings.make(thing)
        substances.give(thing, substances.add_ready(context.scene, self.like, again=False))
        for one in context.selected_objects:
            one.select_set(False)
        thing.select_set(True)
        context.view_layer.objects.active = thing
        return {"FINISHED"}


CLASSES = (SDFIFY_OT_follow_string, SDFIFY_OT_string)


def menu(self, _context):
    self.layout.operator(SDFIFY_OT_string.bl_idname, icon="CURVE_PATH")


def register():
    for key, (name, *_) in strings.SHAPE.items():
        setattr(bpy.types.Object, f"sdfengine_{name}", field(key))
    for one in CLASSES:
        bpy.utils.register_class(one)
    bpy.types.VIEW3D_MT_mesh_add.append(menu)


def unregister():
    bpy.types.VIEW3D_MT_mesh_add.remove(menu)
    for one in reversed(CLASSES):
        bpy.utils.unregister_class(one)
    for name, *_ in strings.SHAPE.values():
        delattr(bpy.types.Object, f"sdfengine_{name}")
