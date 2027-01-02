"""The buttons, in the sidebar of the 3D view under "SDFengine"."""

import bpy
from bpy.props import BoolProperty, EnumProperty, FloatProperty, StringProperty
from bpy_extras.io_utils import ExportHelper

from . import (
    add_castle, add_skyscraper, bake, checks, components, hierarchy, holes, names, nodes, opening, ready_made,
    scene_settings, settings, strings, substances)
from .baking import models

# What the last check found, by the name of the object.
_found = {}


def meshes(context):
    """What the buttons change: the selected meshes, and for instances the components that they show."""
    found = dict.fromkeys(components.behind(thing) for thing in context.selected_objects)
    return [thing for thing in found if thing.type == "MESH" and not thing.library]


def active(context):
    """What the panel shows: the active object, or the component behind it."""
    return components.behind(context.object)


def draw_reference(layout, context, key):
    """The numbers to compare a setting with, small and grey below it, in lines as wide as the sidebar."""
    region = context.region
    letters = int((region.width / context.preferences.system.ui_scale - 50) / 6.2) if region else 36
    column = layout.column(align=True)
    column.scale_y = 0.65
    column.active = False
    for line in ready_made.reference_lines(key, max(20, letters)):
        column.label(text=line)


class NeedsMesh:
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT" and bool(meshes(context))


class SDFIFY_OT_add(NeedsMesh, bpy.types.Operator):
    """Make the selected objects carvable: add the SDFify modifier, and set their names and custom properties"""
    bl_idname = "object.sdfify"
    bl_label = "SDFify"

    def execute(self, context):
        problems = 0
        for thing in meshes(context):
            self.add(thing, context)
        holes.sync()
        for thing in meshes(context):
            _found[thing.name] = checks.check(thing, context)
            problems += sum(is_problem for is_problem, _ in _found[thing.name])
        if problems:
            self.report({"WARNING"}, f"SDFify found {problems} possible problems. See the SDFengine tab")
        return {"FINISHED"}

    @staticmethod
    def add(thing, context):
        if strings.can_be(thing):
            strings.make(thing)
            strings.show(thing, substances.of(thing, context.scene))
            return
        mesh = checks.original(thing, context)
        try:
            shape = names.carvable_shape(thing.name)
            if not shape:
                # Boxes and cylinders of these materials look best as such. Plain ones would turn into
                # mirrors, so they stay meshes, which keep their colour.
                special = names.finish(thing.active_material) != "plain"
                shape = checks.shape_of(mesh) if special and mesh.faces else "mesh"
                thing.name = names.carvable(thing.name, shape)
            size = [b - a for a, b in zip(*checks.bounds(mesh))] if mesh.verts else [1.0]
        finally:
            mesh.free()
        if not settings.modifier(thing):
            # The game draws boxes and cylinders exactly, so for those the original is the better preview.
            settings.add_modifier(thing, SDFIFY_OT_add.own_cell_size(size, context.scene),
                                  shape not in ("cuboid", "cylinder"))
        settings.write(thing)

    @staticmethod
    def own_cell_size(size, scene):
        """Small things need cells smaller than the default. A cell size that somebody chose for the
        scene is for everything, though."""
        cell = checks.nice_cell_size(size)
        chosen = scene_settings.is_set(scene, "cell_size")
        return None if chosen or cell >= scene_settings.value(scene, "cell_size") else cell


USES = (
    ("solid", "Solid", "An ordinary carvable object"),
    ("hole", "Hole", "Leaves its space empty in every carvable object that it overlaps. It isn't there itself"),
    ("inset", "Inset", "Cuts its shape out of what it overlaps and fills the hole, like a window in a wall"),
)


class SDFIFY_OT_use(NeedsMesh, bpy.types.Operator):
    """Choose what the selected objects do to the carvable objects that they overlap"""
    bl_idname = "object.sdfify_use"
    bl_label = "Solid, Hole or Inset"

    use: EnumProperty(name="Use", items=USES)

    @classmethod
    def description(cls, _context, properties):
        return next(text for key, _, text in USES if key == properties.use)

    def execute(self, context):
        for thing in meshes(context):
            if strings.is_string(thing) or strings.can_be(thing):
                self.report({"WARNING"}, f"{thing.name} is made of edges only, which can only be strings")
                continue
            if not settings.modifier(thing):
                SDFIFY_OT_add.add(thing, context)
            shape = names.carvable_shape(thing.name)
            if self.use == "hole":
                # Nobody sees what it looks like, so a plain box can be one, which has exact sides.
                mesh = checks.original(thing, context)
                shape = checks.shape_of(mesh) if mesh.faces else shape
                mesh.free()
            elif names.use(thing.name) == "hole" and names.finish(thing.active_material) == "plain":
                shape = "mesh"
            if shape != names.carvable_shape(thing.name):
                # The preview of a hole is what the others lose, so it has to be exact if the game's is.
                settings.setting(settings.modifier(thing), "Preview").value = shape == "mesh"
            thing.name = names.carvable(thing.name, shape, self.use)
            # Otherwise it would be in the way of the hole.
            thing.display_type = "WIRE" if self.use == "hole" else "TEXTURED"
        holes.sync()
        for thing in meshes(context):
            _found[thing.name] = checks.check(thing, context)
        return {"FINISHED"}


class SDFIFY_OT_separate(NeedsMesh, bpy.types.Operator):
    """Copies of a collection all look the same, so none can show a hole of its own. This turns the ones that the selected objects overlap into separate objects, which can"""
    bl_idname = "object.sdfify_separate"
    bl_label = "Show in Copies"

    def execute(self, context):
        cutters = [thing for thing in context.selected_objects if holes.is_cutter(thing)]
        done, failed = holes.separate(cutters)
        for thing in map(components.behind, cutters):
            _found[thing.name] = checks.check(thing, context)
        if failed:
            self.report({"WARNING"}, f"Can't show the hole in {failed} objects that others copy")
        else:
            self.report({"INFO"}, f"Copies that are objects of their own now: {done}")
        return {"FINISHED"}


class SDFIFY_OT_component(bpy.types.Operator):
    """Switch the collection Components on and select the component that this is an instance of, to edit its shape. All instances follow. On a component, it switches the collection off again"""
    bl_idname = "object.sdfify_component"
    bl_label = "Edit Component"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        thing = active(context)
        return context.mode == "OBJECT" and bool(thing) and bool(components.home_of(context.scene, thing))

    def execute(self, context):
        thing = active(context)
        home = components.home_of(context.scene, thing)
        back = thing == context.object
        if back:
            thing = next(iter(components.instances(context.scene, thing)), None)
        for one in context.selected_objects:
            one.select_set(False)
        components.show(context, home, not back)
        if thing:
            thing.select_set(True)
            context.view_layer.objects.active = thing
            self.look_at_selected(context)
        return {"FINISHED"}

    @staticmethod
    def look_at_selected(context):
        """Components stand beside the building, so they may be out of sight."""
        if context.area and context.area.type == "VIEW_3D":
            region = next(one for one in context.area.regions if one.type == "WINDOW")
            with context.temp_override(region=region):
                bpy.ops.view3d.view_selected()


class SDFIFY_OT_own(bpy.types.Operator):
    """Turn the selected instances into objects of their own, with settings of their own. They keep sharing their mesh with the component until you make it single-user"""
    bl_idname = "object.sdfify_own"
    bl_label = "Make Separate"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT" and any(components.is_instance(thing) for thing in context.selected_objects)

    def execute(self, context):
        context.view_layer.update()
        made = [new for thing in context.selected_objects if components.is_instance(thing)
                for new in holes.realize(thing)]
        holes.sync()
        for thing in made:
            thing.select_set(True)
        if made:
            context.view_layer.objects.active = made[0]
        return {"FINISHED"}


class SDFIFY_OT_remove(NeedsMesh, bpy.types.Operator):
    """Make the selected objects ordinary again: remove the modifier, the ending of the name and the custom properties"""
    bl_idname = "object.sdfify_remove"
    bl_label = "Undo SDFify"

    def execute(self, context):
        for thing in meshes(context):
            one = settings.modifier(thing) or strings.modifier(thing)
            if one:
                thing.modifiers.remove(one)
            if strings.is_string(thing):
                for key in (*strings.KEYS, settings.SUBSTANCE):
                    if key in thing:
                        del thing[key]
                thing.name = names.without_markers(thing.name)
            elif one or settings.is_carvable(thing):
                for key in (*settings.KEYS, settings.SUBSTANCE):
                    if key in thing:
                        del thing[key]
                if holes.makes_room(thing):
                    thing.display_type = "TEXTURED"
                thing.name = names.without_markers(thing.name)
        holes.sync()
        return {"FINISHED"}


class SDFIFY_OT_apply(NeedsMesh, bpy.types.Operator):
    """Turn the preview into the real mesh, to fix it by hand. It stays carvable, with the same settings"""
    bl_idname = "object.sdfify_apply"
    bl_label = "Apply to Edit by Hand"

    def execute(self, context):
        for thing in meshes(context):
            one = settings.modifier(thing)
            if not one:
                continue
            settings.write(thing)
            settings.setting(one, "Preview").value = True
            settings.setting(one, "Show Cells").value = False
            # The game cuts those out itself, wherever they are by then.
            holes.set_input(one, None)
            if thing.data.users > 1:
                # Others that share the mesh keep it.
                thing.data = thing.data.copy()
            with context.temp_override(object=thing, active_object=thing, selected_objects=[thing]):
                # Whatever comes before it is part of the preview too.
                for name in [m.name for m in thing.modifiers]:
                    last = name == one.name
                    bpy.ops.object.modifier_apply(modifier=name)
                    if last:
                        break
            # The preview comes with an empty material slot at the end.
            while len(thing.data.materials) > 1 and thing.data.materials[-1] is None:
                thing.data.materials.pop()
        return {"FINISHED"}


class SDFIFY_OT_snap(bpy.types.Operator):
    """Move every corner of the mesh to the nearest point of the grid. Good for blocky shapes, but it crushes details smaller than a cell. In Edit Mode it moves only what is selected"""
    bl_idname = "object.sdfify_snap"
    bl_label = "Snap Corners to Cells"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        thing = active(context)
        return bool(thing and thing.type == "MESH" and thing.mode in ("OBJECT", "EDIT")
                    and settings.is_carvable(thing))

    def execute(self, context):
        import bmesh

        thing = active(context)
        cell = settings.cell_size(thing, context.scene)
        steps = [cell / max(abs(s), 1e-9) for s in thing.matrix_world.to_scale()]
        editing = thing.mode == "EDIT"
        mesh = bmesh.from_edit_mesh(thing.data) if editing else bmesh.new()
        if not editing:
            mesh.from_mesh(thing.data)
        moved = [corner for corner in mesh.verts if corner.select or not editing]
        for corner in moved:
            corner.co = [round(c / step) * step for c, step in zip(corner.co, steps)]
        before = len(mesh.verts)
        bmesh.ops.remove_doubles(mesh, verts=moved, dist=min(steps) * 1e-3)
        merged = before - len(mesh.verts)
        if editing:
            bmesh.update_edit_mesh(thing.data)
        else:
            mesh.to_mesh(thing.data)
            mesh.free()
            thing.data.update()
        if merged:
            self.report({"WARNING"}, f"{merged} corners landed on the same point as another, and were merged")
        return {"FINISHED"}


class SDFIFY_OT_follow(NeedsMesh, bpy.types.Operator):
    """Give the selected objects the cell size of the scene, and let them follow when that changes"""
    bl_idname = "object.sdfify_follow"
    bl_label = "Use the Scene's Cell Size"

    def execute(self, context):
        for thing in meshes(context):
            one = settings.modifier(thing)
            if one:
                settings.follow(thing, one, context.scene)
                settings.write(thing)
                _found[thing.name] = checks.check(thing, context)
        return {"FINISHED"}


class SDFIFY_OT_check(NeedsMesh, bpy.types.Operator):
    """Look for gaps, thin parts and grids that are too big"""
    bl_idname = "object.sdfify_check"
    bl_label = "Check"

    def execute(self, context):
        holes.sync()
        for thing in meshes(context):
            _found[thing.name] = checks.check(thing, context)
        return {"FINISHED"}


def fallback_options():
    """Keep a core glTF texture source for the game when an image is WebP."""
    props = bpy.ops.export_scene.gltf.get_rna_type().properties
    for key in ("export_compressed_images_fallback", "export_image_webp_fallback"):
        if key in props:
            return {key: True}
    return {}


class SDFIFY_OT_export(bpy.types.Operator, ExportHelper):
    """Save the scene as a GLB file, with everything that the game needs switched on"""
    bl_idname = "export_scene.sdfengine"
    bl_label = "Export for SDFengine"

    filename_ext = ".glb"
    filter_glob: StringProperty(default="*.glb", options={"HIDDEN"})
    selected: BoolProperty(name="Selected Objects Only")
    children: BoolProperty(
        name="Include Children of Selected Objects", default=True,
        description="With Selected Objects Only, include visible selectable descendants, including visual leaves")
    bake: BoolProperty(
        name="Bake Materials", default=True,
        description="Turn materials that a GLB can't carry into images. Your own materials stay as they are")
    tile_size: FloatProperty(
        name="Tile Size", default=4.0, min=0.1, soft_max=20, unit="LENGTH",
        description="How much of a pattern the images of carvable objects show before they repeat. "
                    "A material can have its own, in a custom property tile_size")
    image_size: EnumProperty(name="Image Size", default="512", items=[
        (str(n), f"{n} x {n}", "") for n in (256, 512, 1024)])

    @staticmethod
    def needs_applying():
        """Whether anything has a shape that isn't simply its mesh. Applying modifiers stores the mesh
        of every copy again, so it isn't done for nothing."""
        return any(
            thing.type not in {"MESH", "EMPTY", "CAMERA", "LIGHT"}
            or any(m.show_viewport and m not in (settings.modifier(thing), strings.modifier(thing)) for m in thing.modifiers)
            for thing in bpy.data.objects)

    def execute(self, context):
        with hierarchy.include_children(context, self.selected and self.children):
            return self.export(context)

    def export(self, context):
        if not self.bake:
            return self.save()
        things = context.selected_objects if self.selected else context.scene.objects
        with bake.for_export(models.with_copied(things), self.tile_size, int(self.image_size)) as notes:
            done = self.save()
        for line in notes:
            self.report({"WARNING"}, line)
        return done

    def save(self):
        # SDFify hides its own previews meanwhile, so applying modifiers only counts for the others.
        return bpy.ops.export_scene.gltf(
            filepath=self.filepath, export_format="GLB", export_extras=True, export_cameras=True,
            export_lights=True,
            export_apply=self.needs_applying(), export_yup=True, export_animations=False,
            export_materials="EXPORT", export_image_format="AUTO", export_texcoords=True,
            use_selection=self.selected, export_hierarchy_flatten_objs=False,
            **fallback_options())


class SDFIFY_PT_main(bpy.types.Panel):
    bl_label = "SDFify"
    bl_idname = "SDFIFY_PT_main"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "SDFengine"

    def draw(self, context):
        layout = self.layout
        thing = active(context)
        one = settings.modifier(thing) if thing else None
        self.draw_component(layout, context, thing)
        if context.object and context.object.children:
            layout.operator(hierarchy.SDFIFY_OT_hierarchy.bl_idname, icon="OUTLINER")
        if thing and thing.type == "MESH" and not one and thing.parent and settings.is_carvable(thing.parent):
            layout.label(text=f"Parent: {thing.parent.name}", icon="LINKED")
        if thing and (strings.modifier(thing) or strings.is_string(thing) and strings.can_be(thing)):
            self.draw_string(layout, context, thing)
            return
        if not one and thing and strings.can_be(thing):
            layout.operator(SDFIFY_OT_add.bl_idname, icon="MOD_REMESH")
            layout.label(text="Edges without faces become strings", icon="INFO")
            return
        if not one:
            if thing and substances.is_door(thing):
                layout.label(text="A door that nothing breaks", icon="INFO")
                column = layout.column()
                column.use_property_split = True
                self.draw_look(column, context, thing, None)
                return
            layout.operator(SDFIFY_OT_add.bl_idname, icon="MOD_REMESH")
            self.draw_uses(layout, thing)
            if thing and settings.is_carvable(thing):
                layout.label(text="Carvable, with its settings in", icon="CHECKMARK")
                layout.label(text="Custom Properties", icon="BLANK1")
                self.draw_tools(layout, thing)
                layout.operator(SDFIFY_OT_remove.bl_idname, icon="X")
            return

        self.draw_checks(layout, thing)
        self.draw_uses(layout, thing)
        if holes.is_cutter(context.object):
            layout.operator(SDFIFY_OT_separate.bl_idname, icon="DUPLICATE")
        column = layout.column()
        column.use_property_split = True
        self.draw_cell_size(column, thing, one)
        self.draw_setting(column, one, "Preview")
        self.draw_setting(column, one, "Show Cells")
        self.draw_look(column, context, thing, one)
        self.draw_tools(layout, thing)
        layout.operator(SDFIFY_OT_apply.bl_idname, icon="CHECKMARK")
        layout.operator(SDFIFY_OT_remove.bl_idname, icon="X")

    @classmethod
    def draw_string(cls, layout, context, thing):
        """For threads. What they are made of is up to their substance. An object can have its own thickness and slack,
        and then there is an arrow to go back."""
        if not strings.modifier(thing):
            layout.operator(SDFIFY_OT_add.bl_idname, icon="MOD_REMESH")
        cls.draw_checks(layout, thing)
        column = layout.column()
        column.use_property_split = True
        made_of = substances.of(thing, context.scene)
        cls.draw_substance(column, context, thing)
        if made_of:
            column.operator("object.sdfify_show_substance", icon="TRIA_DOWN")
        for key, (field, *_) in strings.SHAPE.items():
            row = column.row(align=True)
            value = row.row(align=True)
            value.active = key in thing
            value.prop(thing, f"sdfengine_{field}")
            if key in thing:
                row.operator("object.sdfify_follow_string", text="", icon="LOOP_BACK").key = key
        row = cls.draw_material(column, made_of and made_of.outside,
                                made_of and substances.has_own_outside(thing, made_of), inside=False)
        row.prop(thing, "active_material", text="Material")
        layout.operator(SDFIFY_OT_remove.bl_idname, icon="X")

    @staticmethod
    def draw_component(layout, context, thing):
        """For an instance, or for the component itself: how many things change along with it."""
        is_instance = thing != context.object
        home = components.home_of(context.scene, thing) if thing else None
        if not is_instance and not home:
            return
        box = layout.box()
        count = len(components.instances(context.scene, thing))
        box.label(text=thing.name, icon="OUTLINER_OB_GROUP_INSTANCE" if is_instance else "OUTLINER_COLLECTION")
        box.label(text=f"Changes reach {count} instance{'' if count == 1 else 's'}")
        row = box.row(align=True)
        if home:
            row.operator(SDFIFY_OT_component.bl_idname, text="Edit Component" if is_instance else "Hide Components",
                         icon="EDITMODE_HLT" if is_instance else "HIDE_ON")
        if is_instance:
            row.operator(SDFIFY_OT_own.bl_idname, icon="UNLINKED")

    @staticmethod
    def draw_setting(layout, one, name, text=None):
        socket = settings.setting(one, name)
        layout.prop(socket, "value", text=text or name)

    @staticmethod
    def draw_cell_size(layout, thing, one):
        """Grey while it is that of the scene, as in the scene settings. Changing it makes it the object's own."""
        row = layout.row(align=True)
        value = row.row(align=True)
        value.active = not settings.follows(thing, one)
        SDFIFY_PT_main.draw_setting(value, one, "Cell Size")
        if value.active:
            row.operator(SDFIFY_OT_follow.bl_idname, text="", icon="LOOP_BACK")

    @classmethod
    def draw_look(cls, layout, context, thing, one):
        """The substance, and the materials and surfaces outside and inside. The materials are those of the object. The
        surfaces are those of the substance, if there is one. `one` is the modifier, which doors don't have."""
        cls.draw_substance(layout, context, thing)
        made_of = substances.of(thing, context.scene)
        if made_of:
            layout.operator("object.sdfify_show_substance", icon="TRIA_DOWN")
        # Blender's own material slot, so that it is the same as in the Material tab.
        row = cls.draw_material(layout, made_of and made_of.outside, made_of and substances.has_own_outside(thing, made_of),
                                inside=False)
        row.prop(thing, "active_material", text="Outside Material")
        if made_of and made_of.type != "rigid":
            return  # The game draws those in the colour of the material outside.
        if one:
            row = cls.draw_material(layout, made_of, made_of and substances.has_own_inside(thing, made_of), inside=True)
            cls.draw_setting(row, one, "Inside Material")
        if made_of:
            layout.label(text=f"For everything made of {made_of.name}:")
            if not one:  # A door has no place for one of its own.
                layout.prop(made_of, "inside", text="Inside Material")
            layout.prop(made_of, "outside_surface")
            layout.prop(made_of, "inside_surface")
        elif one and not nodes.is_outdated():
            cls.draw_setting(layout, one, nodes.OUTSIDE)
            cls.draw_setting(layout, one, nodes.INSIDE)

    @staticmethod
    def draw_material(layout, from_substance, is_own, inside):
        """The row for a material. Grey while it is that of the substance, like the cell size of the scene. Picking
        another makes it the object's own, and then there is an arrow to go back."""
        row = layout.row(align=True)
        value = row.row(align=True)
        value.active = bool(is_own or not from_substance)
        if from_substance and is_own:
            row.operator("object.sdfify_follow_substance", text="", icon="LOOP_BACK").inside = inside
        return value

    @staticmethod
    def draw_substance(layout, context, thing):
        """What it is made of, with a menu to pick another."""
        name = thing.get(settings.SUBSTANCE)
        split = layout.split(factor=0.4)
        split.label(text="Substance")
        missing = name is not None and not substances.of(thing, context.scene)
        split.menu("SDFIFY_MT_substance", text=str(name or "None"), icon="ERROR" if missing else "NONE")

    @staticmethod
    def draw_uses(layout, thing):
        now = names.use(thing.name) if thing else None
        row = layout.row(align=True)
        for key, label, _ in USES:
            row.operator(SDFIFY_OT_use.bl_idname, text=label, depress=key == now).use = key

    @staticmethod
    def draw_tools(layout, thing):
        layout.operator(SDFIFY_OT_snap.bl_idname, icon="SNAP_GRID")

    @staticmethod
    def draw_checks(layout, thing):
        box = layout.box()
        for is_problem, line in _found.get(thing.name, ()):
            # Labels don't wrap, so long lines go on in the next.
            rest, icon = line, "ERROR" if is_problem else "INFO"
            while rest:
                cut = len(rest) if len(rest) <= 32 else rest.rfind(" ", 0, 33)
                cut = cut if cut > 0 else len(rest)
                box.label(text=rest[:cut], icon=icon)
                rest, icon = rest[cut:].strip(), "BLANK1"
        box.operator(SDFIFY_OT_check.bl_idname, icon="VIEWZOOM")


class Section:
    """A part of the panel that shows for objects with the modifier."""
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "SDFengine"
    bl_parent_id = "SDFIFY_PT_main"
    bl_options = {"DEFAULT_CLOSED"}

    @classmethod
    def poll(cls, context):
        return bool(context.object and settings.modifier(active(context)))


class SDFIFY_PT_breaking(Section, bpy.types.Panel):
    bl_label = "Breaking"

    def draw(self, context):
        one = settings.modifier(active(context))
        if settings.SUBSTANCE in active(context):
            self.layout.label(text="Up to its substance", icon="INFO")
            return
        for switch, name in settings.NUMBERS.values():
            row = self.layout.row()
            SDFIFY_PT_main.draw_setting(row, one, switch, "Loose Block" if name == "Friction" else name)
            value = row.row()
            value.enabled = settings.setting(one, switch).value
            value.prop(settings.setting(one, name), "value", text="Friction" if name == "Friction" else "")


class SDFIFY_PT_bonds(Section, bpy.types.Panel):
    bl_label = "Bonds"

    @classmethod
    def poll(cls, context):
        # What is soft isn't joined to anything.
        made_of = substances.of(active(context), context.scene) if Section.poll(context) else None
        return Section.poll(context) and not (made_of and made_of.type == "soft")

    # A small unfolded cube, seen from above.
    LAYOUT = ((None, "back", None), ("left", "top", "right"), (None, "front", None),
              (None, "bottom", None))

    def draw(self, context):
        one = settings.modifier(active(context))
        self.layout.label(text="Sides joined to what they touch")
        grid = self.layout.column(align=True)
        for sides in self.LAYOUT:
            row = grid.row(align=True)
            for side in sides:
                if side:
                    row.prop(settings.setting(one, f"Bond {side.title()}"), "value",
                             text=side.title(), toggle=True)
                else:
                    row.label(text="")


class SDFIFY_PT_generate(bpy.types.Panel):
    bl_label = "Generate"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "SDFengine"
    bl_order = 2

    def draw(self, _context):
        self.layout.operator(add_skyscraper.SDFIFY_OT_skyscraper.bl_idname, icon="MESH_CUBE")
        self.layout.operator(add_castle.SDFIFY_OT_castle.bl_idname, icon="HOME")
        self.layout.operator("mesh.sdfify_string", icon="CURVE_PATH")


class SDFIFY_PT_export(bpy.types.Panel):
    bl_label = "GLB File"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "SDFengine"
    bl_order = 2

    def draw(self, _context):
        self.layout.operator(opening.SDFIFY_OT_open.bl_idname, icon="IMPORT")
        self.layout.operator(SDFIFY_OT_export.bl_idname, icon="EXPORT")


CLASSES = (
    SDFIFY_OT_add, SDFIFY_OT_use, SDFIFY_OT_separate, SDFIFY_OT_component, SDFIFY_OT_own, SDFIFY_OT_remove, SDFIFY_OT_apply, SDFIFY_OT_snap,
    SDFIFY_OT_follow, SDFIFY_OT_check,
    hierarchy.SDFIFY_OT_hierarchy, SDFIFY_OT_export, SDFIFY_PT_main, SDFIFY_PT_breaking, SDFIFY_PT_bonds,
    SDFIFY_PT_generate, SDFIFY_PT_export,
)


def menu(self, _context):
    self.layout.operator(SDFIFY_OT_export.bl_idname, text="SDFengine (.glb)")


def import_menu(self, _context):
    self.layout.operator(opening.SDFIFY_OT_open.bl_idname, text="SDFengine (.glb)")


def register():
    for one in CLASSES:
        bpy.utils.register_class(one)
    bpy.types.TOPBAR_MT_file_export.append(menu)
    bpy.types.TOPBAR_MT_file_import.append(import_menu)


def unregister():
    bpy.types.TOPBAR_MT_file_import.remove(import_menu)
    bpy.types.TOPBAR_MT_file_export.remove(menu)
    for one in reversed(CLASSES):
        bpy.utils.unregister_class(one)
    _found.clear()
