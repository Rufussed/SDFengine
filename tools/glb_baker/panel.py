"""The buttons of GLB Baker."""

import bpy
from bpy.props import BoolProperty, EnumProperty, FloatProperty, IntProperty, StringProperty
from bpy_extras.io_utils import ExportHelper

from .baking import models, portable, tiles

SIZES = [(str(n), f"{n} x {n}", "") for n in (256, 512, 1024, 2048, 4096)]
STORAGE = (
    ("MIXED", "Colours as JPEG", "Small files. Normals and roughness stay exact, as PNG"),
    ("SMALL", "All as JPEG", "The smallest files. Shiny surfaces can show slight blotches"),
    ("EXACT", "All as PNG", "Exact, but several times bigger"),
)


class BakeSettings:
    """What both ways of baking ask for."""
    size: EnumProperty(name="Image Size", items=SIZES, default="1024", description="Pixels for each object")
    storage: EnumProperty(name="Images", items=STORAGE)
    reuse_uv: BoolProperty(
        name="Keep Good UV Maps", default=True,
        description="Bake to the UV map that an object has, if no parts of it overlap. Otherwise a new one is made")
    samples: IntProperty(
        name="Samples", default=8, min=1, max=1024,
        description="More gives smoother edges, and less noise with Ambient Occlusion and Bevel nodes")

    def bake(self, context, things, **more):
        """The results, after telling the user what couldn't be done."""
        manager = context.window_manager
        manager.progress_begin(0, 1)
        try:
            results, notes = models.bake(
                things, size=int(self.size), storage=self.storage, samples=self.samples, reuse_uv=self.reuse_uv,
                tell=lambda done, total: manager.progress_update(done / total), **more)
        finally:
            manager.progress_end()
        for line in notes:
            self.report({"WARNING"}, line)
        return results


class GLBBAKER_OT_export(BakeSettings, bpy.types.Operator, ExportHelper):
    """Save a GLB file in which every material looks as in Blender. Those that GLB doesn't know are baked into images. The scene stays as it is"""
    bl_idname = "export_scene.glb_baked"
    bl_label = "Export GLB with Baked Materials"

    filename_ext = ".glb"
    filter_glob: StringProperty(default="*.glb", options={"HIDDEN"})
    selected: BoolProperty(name="Selected Objects Only")
    apply_modifiers: BoolProperty(
        name="Apply Modifiers", default=True, description="Armatures and shape keys always stay as they are")
    animations: BoolProperty(name="Animations", default=True)

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT"

    def execute(self, context):
        results = self.bake(
            context, models.with_copied(
                context.selected_objects if self.selected else context.scene.objects), apply_modifiers=self.apply_modifiers)
        try:
            with models.in_place(results):
                return bpy.ops.export_scene.gltf(
                    filepath=self.filepath, export_format="GLB", use_selection=self.selected,
                    export_apply=self.apply_modifiers, export_animations=self.animations, export_extras=True,
                    export_image_format="AUTO")
        finally:
            models.discard(results)


class GLBBAKER_OT_copies(BakeSettings, bpy.types.Operator):
    """Make copies of the selected objects with baked materials, in a collection called Baked. Any exporter can save those"""
    bl_idname = "object.glb_bake_copies"
    bl_label = "Bake to Copies"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT" and bool(context.selected_objects)

    def invoke(self, context, _event):
        return context.window_manager.invoke_props_dialog(self)

    def execute(self, context):
        results = self.bake(context, context.selected_objects)
        if not results:
            self.report({"INFO"}, "Nothing here needs baking")
            return {"CANCELLED"}
        made = models.copies(results)
        for thing in context.selected_objects:
            thing.select_set(False)
        for thing in made:
            thing.select_set(True)
        context.view_layer.objects.active = made[0]
        self.report({"INFO"}, f"Baked copies in the collection {made[0].users_collection[0].name}: {len(made)}")
        return {"FINISHED"}


class GLBBAKER_OT_tile(bpy.types.Operator):
    """Bake the active material into images that repeat without seams, as a new material. For big surfaces, or to use the same material on many objects"""
    bl_idname = "material.glb_bake_tile"
    bl_label = "Make Seamless Tile"
    bl_options = {"REGISTER", "UNDO"}

    length: FloatProperty(
        name="Tile Size", default=4.0, min=0.01, soft_max=50, unit="LENGTH",
        description="How much of the pattern one tile shows. It moves a little to fit bricks and other regular patterns")
    size: EnumProperty(name="Image Size", items=SIZES, default="1024")
    storage: EnumProperty(name="Images", items=STORAGE)
    facing: EnumProperty(name="Seen From", items=(
        ("AUTO", "Automatic", "The way that most of the object faces"),
        ("FRONT", "Front", "As on a wall"), ("SIDE", "Side", "As on a wall"), ("TOP", "Top", "As on a floor")))

    @classmethod
    def poll(cls, context):
        thing = context.object
        return bool(context.mode == "OBJECT" and thing and thing.type == "MESH" and thing.data.vertices
                    and thing.active_material)

    def invoke(self, context, _event):
        return context.window_manager.invoke_props_dialog(self)

    def execute(self, context):
        made = tiles.bake(context.object.active_material, context.object, self.length, int(self.size), self.storage,
                          facing=self.facing)
        made.use_fake_user = True
        across, up = made["tile_size"]
        self.report({"INFO"}, f"New material {made.name}. One tile covers {across:.2f} x {up:.2f} m")
        return {"FINISHED"}


class GLBBAKER_PT_main(bpy.types.Panel):
    bl_label = "GLB Baker"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "GLB Baker"

    def draw(self, context):
        layout = self.layout
        thing = context.object
        if thing and thing.material_slots:
            box = layout.box()
            for material in dict.fromkeys(slot.material for slot in thing.material_slots if slot.material):
                reason = portable.trouble(material)
                box.label(text=material.name, icon="RENDER_STILL" if reason else "CHECKMARK")
                box.label(text=f"To bake: {reason}" if reason else "GLB can carry it as it is", icon="BLANK1")
        layout.operator(GLBBAKER_OT_export.bl_idname, icon="EXPORT")
        layout.operator(GLBBAKER_OT_copies.bl_idname, icon="DUPLICATE")
        layout.operator(GLBBAKER_OT_tile.bl_idname, icon="TEXTURE")


CLASSES = (GLBBAKER_OT_export, GLBBAKER_OT_copies, GLBBAKER_OT_tile, GLBBAKER_PT_main)


def menu(self, _context):
    self.layout.operator(GLBBAKER_OT_export.bl_idname, text="GLB with Baked Materials (.glb)")


def register():
    for one in CLASSES:
        bpy.utils.register_class(one)
    bpy.types.TOPBAR_MT_file_export.append(menu)


def unregister():
    bpy.types.TOPBAR_MT_file_export.remove(menu)
    for one in reversed(CLASSES):
        bpy.utils.unregister_class(one)
