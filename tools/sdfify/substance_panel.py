"""The part of the sidebar where substances are defined and given to objects. See substances.py."""

import bpy
from bpy.props import BoolProperty, EnumProperty, StringProperty

from . import components, ready_made, settings, strings, substances
from .panel import NeedsMesh, SDFIFY_OT_add, active, draw_reference, meshes


def chosen(scene):
    """The one that is picked in the list."""
    all_ = substances.of_scene(scene)
    index = getattr(scene, substances.INDEX)
    return all_[index] if 0 <= index < len(all_) else None


def choose(scene, one):
    index = next(n for n, other in enumerate(substances.of_scene(scene)) if other == one)
    if getattr(scene, substances.INDEX) != index:
        setattr(scene, substances.INDEX, index)


class SDFIFY_OT_new_substance(bpy.types.Operator):
    """Define a new substance, which you can then change and give to objects"""
    bl_idname = "scene.sdfify_new_substance"
    bl_label = "New Substance"
    bl_options = {"REGISTER", "UNDO"}

    like: EnumProperty(name="Like", items=[
        ("object", "From Active Object", "It gets the settings and materials of the active object, which is then "
                                         "made of it"),
        *ready_made.choices()])

    def execute(self, context):
        if self.like != "object":
            substances.add_ready(context.scene, self.like)
            return {"FINISHED"}
        thing = active(context)
        if context.mode != "OBJECT" or not thing or thing.type != "MESH" or thing.library:
            self.report({"WARNING"}, "Select a mesh first, in Object Mode")
            return {"CANCELLED"}
        if not settings.modifier(thing) and not strings.modifier(thing):
            SDFIFY_OT_add.add(thing, context)
        old = substances.of(thing, context.scene)
        one = substances.copy(context.scene, old, thing) if old else substances.add_like(context.scene, thing)
        substances.give(thing, one)
        return {"FINISHED"}


class NeedsSubstance:
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return chosen(context.scene) is not None


class SDFIFY_OT_copy_substance(NeedsSubstance, bpy.types.Operator):
    """Make a copy of this substance, to change without changing the objects that have it"""
    bl_idname = "scene.sdfify_copy_substance"
    bl_label = "Copy Substance"

    def execute(self, context):
        substances.copy(context.scene, chosen(context.scene))
        return {"FINISHED"}


class SDFIFY_OT_remove_substance(NeedsSubstance, bpy.types.Operator):
    """Delete this substance. Objects that are made of it keep their material, and behave as that says"""
    bl_idname = "scene.sdfify_remove_substance"
    bl_label = "Delete Substance"

    def execute(self, context):
        substances.remove(context.scene, chosen(context.scene))
        return {"FINISHED"}


class SDFIFY_OT_give_substance(NeedsMesh, bpy.types.Operator):
    """Make the selected objects of this substance. They keep materials that you picked for them, and get its materials for the rest. Other settings that it has too are replaced"""
    bl_idname = "object.sdfify_give_substance"
    bl_label = "Give to Selected"

    substance: StringProperty(name="Substance", description="Its name. Empty for none")
    ready: StringProperty(name="Ready-Made", options={"HIDDEN", "SKIP_SAVE"},
                          description="One of the ready-made ones instead, which the scene gets if it doesn't have it")

    def execute(self, context):
        scene = context.scene
        if self.ready in ready_made.READY:
            one = substances.add_ready(scene, self.ready, again=False)
        else:
            one = substances.named(scene, self.substance)
        if self.substance and not one:
            self.report({"WARNING"}, f"There is no substance {self.substance}")
            return {"CANCELLED"}
        wrong = 0
        for thing in meshes(context):
            if not one:
                substances.take(thing)
                continue
            if not substances.fits(thing, one):
                wrong += 1
                continue
            # Before SDFify looks at it, which goes by the material.
            substances.show_outside(thing, one)
            if not (settings.modifier(thing) or strings.modifier(thing) or substances.is_door(thing)):
                SDFIFY_OT_add.add(thing, context)
            substances.give(thing, one)
        if one:
            choose(scene, one)
        if wrong:
            self.report({"WARNING"}, f"{one.name} is only for strings, so for objects made of edges without faces"
                        if one.type == "string" else f"{one.name} isn't for strings. Pick Silk, Rope, Chain or another String "
                                                     "of your own")
        return {"FINISHED"}


class SDFIFY_OT_follow_substance(NeedsMesh, bpy.types.Operator):
    """Use the material of the substance again, on all selected objects"""
    bl_idname = "object.sdfify_follow_substance"
    bl_label = "Use Material of Substance"

    inside: BoolProperty(name="Inside", description="The Inside Material, and not the Outside Material")

    def execute(self, context):
        for thing in meshes(context):
            one = substances.of(thing, context.scene)
            if one:
                substances.drop_own(thing, one, self.inside)
        return {"FINISHED"}


class SDFIFY_OT_show_substance(bpy.types.Operator):
    """Pick the substance of this object in the list of Substances, to see and change its properties"""
    bl_idname = "object.sdfify_show_substance"
    bl_label = "Show in Substances"

    @classmethod
    def poll(cls, context):
        return bool(context.object and substances.of(active(context), context.scene))

    def execute(self, context):
        choose(context.scene, substances.of(active(context), context.scene))
        return {"FINISHED"}


class SDFIFY_MT_substance(bpy.types.Menu):
    bl_idname = "SDFIFY_MT_substance"
    bl_label = "Substance"

    def draw(self, context):
        give = SDFIFY_OT_give_substance.bl_idname
        self.layout.operator(give, text="None, as its material says", icon="X").substance = ""
        thing = active(context)
        known = [one for one in substances.of_scene(context.scene) if thing and substances.fits(thing, one)]
        for one in known:
            self.layout.operator(give, text=one.name).substance = one.name
        names = {one.name.lower() for one in known}
        is_string = bool(thing) and (strings.is_string(thing) or strings.can_be(thing))
        self.layout.separator()
        for key, one in ready_made.READY.items():
            if key not in names and (one.type == "string") == is_string:
                self.layout.operator(give, text=key.title(), icon="ADD").ready = key


class SDFIFY_PT_substances(bpy.types.Panel):
    bl_label = "Substances"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "SDFengine"
    bl_order = 1  # Right after that of the object.

    def draw(self, context):
        layout, scene = self.layout, context.scene
        if substances.of_scene(scene):
            row = layout.row()
            row.template_list("UI_UL_list", "sdfify_substances", scene, substances.FIELD, scene, substances.INDEX,
                              rows=3)
            column = row.column(align=True)
            column.operator(SDFIFY_OT_copy_substance.bl_idname, text="", icon="DUPLICATE")
            column.operator(SDFIFY_OT_remove_substance.bl_idname, text="", icon="TRASH")
        else:
            layout.label(text="How things behave, by name", icon="INFO")
        layout.operator_menu_enum(SDFIFY_OT_new_substance.bl_idname, "like", icon="ADD")
        one = chosen(scene)
        if not one:
            return

        layout.operator(SDFIFY_OT_give_substance.bl_idname, icon="CHECKMARK").substance = one.name
        column = layout.column()
        column.use_property_split = True
        column.row().prop(one, "type", expand=True)
        column.separator()
        for key in ready_made.SHOWN[one.type]:
            if key == "surface_friction" and one.loose:
                continue  # Loose blocks have that of their own, which comes next.
            if key == "friction":
                column.prop(one, "loose")
                if not one.loose:
                    continue
            column.prop(one, key)
            draw_reference(column, context, key)
        # The game draws strings and soft things in the one colour of their material.
        column.prop(one, "outside", text=None if one.type == "rigid" else "Material")
        if one.type == "rigid":
            column.prop(one, "inside")
            column.prop(one, "outside_surface")
            column.prop(one, "inside_surface")
        things = substances.users(scene, one)
        idle = components.of_scene(scene)
        count = len(set(things) - idle) + sum(components.behind(thing) in things for thing in scene.objects
                                              if components.is_instance(thing))
        layout.label(text=f"{count} object{'' if count == 1 else 's'} made of it")


CLASSES = (SDFIFY_OT_new_substance, SDFIFY_OT_copy_substance, SDFIFY_OT_remove_substance, SDFIFY_OT_give_substance,
           SDFIFY_OT_follow_substance, SDFIFY_OT_show_substance, SDFIFY_MT_substance, SDFIFY_PT_substances)


def register():
    for one in CLASSES:
        bpy.utils.register_class(one)


def unregister():
    for one in reversed(CLASSES):
        bpy.utils.unregister_class(one)
