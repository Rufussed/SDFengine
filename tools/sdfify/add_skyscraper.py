"""The button that adds a whole skyscraper, ready to be carved. skyscraper.py works out its parts."""

import bpy
from bpy.props import BoolProperty, FloatProperty
from mathutils import Matrix, Vector

from . import materials, names, scene_settings, scenery, settings, skyscraper, substances


def z_up(vector):
    """From the axes of GLB files to those of Blender."""
    x, y, z = vector
    return Vector((x, -z, y))


# The substances, by the look of a part. Glass breaks into teeth anyway, but here it says so.
SUBSTANCES = {
    "concrete": ("Skyscraper Concrete", {"breaks_like": "concrete"}),
    "glass": ("Skyscraper Glass", {"breaks_like": "glass", "surface": "smooth", "inside_surface": "jagged"}),
}


def substance(scene, look):
    name, values = SUBSTANCES[look]
    return substances.ensure(scene, name, values, materials.get(look), materials.get(look, inside=True))


def build(context, plan):
    """Makes the objects of a skyscraper at the 3D cursor."""
    made_of = {look: substance(context.scene, look).name for look in SUBSTANCES}
    made = scenery.Building(context.scene, "skyscraper", 5.0)
    known = {}  # The components. Parts of the same size and look are instances of one, such as the floors.
    for part in skyscraper.parts(**plan):
        size = tuple(abs(side) for side in z_up(part.size))
        is_hole = names.use(part.name) == "hole"
        key = (size, part.look, is_hole)
        if key not in known:
            # Without the numbers that say which one it is.
            kind = "-".join(word for word in part.name.split("-") if word and not word.isdigit())
            mesh = scenery.box_mesh(part.name.split("-")[0], size, materials.get(part.look))
            thing = known[key] = made.component(kind, mesh)
            # Without a cell size of its own, a part follows that of the scene.
            # These are plain boxes, which the game draws exactly, so there is no need for the preview.
            settings.add_modifier(thing, part.cell_size, preview=False)
            settings.write(thing)
            if not is_hole:  # There is nothing of those.
                substances.give(thing, substances.named(context.scene, made_of[part.look]))
        made.place(names.without_markers(part.name), known[key], z_up(part.middle))
    made.finish(context, plan["width"])


class SDFIFY_OT_skyscraper(bpy.types.Operator):
    """Add a skyscraper with a concrete core, floors and glass walls, ready to be carved. It stands at the 3D cursor"""
    bl_idname = "mesh.sdfify_skyscraper"
    bl_label = "Skyscraper"
    bl_options = {"REGISTER", "UNDO"}

    # Those of the third scene of the game, in tools/make_scene3.py.
    width: scenery.length("Width", 50, 10, 499, "Left to right, without the glass")
    depth: scenery.length("Depth", 50, 10, 499, "Front to back, without the glass")
    height: scenery.length("Height", 80, 5, 499, "Up to the roof. Rounded to whole storeys")
    storey_height: scenery.length("Storey Height", 5, 2, 50, "From one floor to the next")
    floor_thickness: scenery.length("Floors", 1, 1, 10, "How thick the floors and the roof are")
    glass_thickness: scenery.length("Glass", 0.5, 0.5, 5, "How thick the outer walls are. Added outside the width and depth")
    core_share: FloatProperty(
        name="Core", default=20, min=5, max=80, precision=0, subtype="PERCENTAGE",
        description="How much of the width and depth the concrete core takes up")
    core_wall: scenery.length("Core Walls", 2, 1, 20, "How thick the walls of the core are")
    pillar_width: scenery.length("Pillars", 3, 0, 20, "How wide the pillars at the corners are. 0 for none")
    pillar_spacing: scenery.length("Inner Pillars Every", 0, 0, 499,
                           "How far apart to put more pillars across the floors. 0 for only the corners")
    surroundings: BoolProperty(
        name="Ground and Camera", default=True,
        description="Add ground if there is none here, and a camera if the scene has none. A camera "
                    "inside the building moves outside, because that is where the player starts")

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT"

    def invoke(self, context, _event):
        return context.window_manager.invoke_props_dialog(self, confirm_text="Add")

    def plan(self):
        return skyscraper.plan(
            core_share=self.core_share / 100,
            **{name: getattr(self, name) for name in (
                "width", "depth", "height", "storey_height", "floor_thickness", "glass_thickness",
                "core_wall", "pillar_width", "pillar_spacing")})

    def draw(self, _context):
        layout = self.layout
        layout.use_property_split = True
        for group in (("width", "depth", "height"),
                      ("storey_height", "floor_thickness", "glass_thickness"),
                      ("core_share", "core_wall"), ("pillar_width", "pillar_spacing"),
                      ("surroundings",)):
            column = layout.column(align=True)
            for name in group:
                column.prop(self, name)
        plan = self.plan()
        layout.label(text="{storeys} floors and a roof, core of {core_width:g} x {core_depth:g} m".format(**plan))
        for problem in skyscraper.problems(plan):
            layout.label(text=problem, icon="ERROR")

    def execute(self, context):
        plan = self.plan()
        found = list(skyscraper.problems(plan))
        if found:
            self.report({"ERROR"}, ". ".join(found))
            return {"CANCELLED"}
        scene = context.scene
        place = Matrix.Translation(scene.cursor.location)
        # As in the skyscraper scenes of the game.
        scene_settings.suggest(scene, "fade_volume", 12.0)
        build(context, plan)
        done = ["{storeys} floors and a roof, {width:g} x {depth:g} m, {height:g} m high".format(
            height=plan["storeys"] * plan["storey_height"], **plan)]
        if self.surroundings:
            width, depth = plan["width"], plan["depth"]
            height = plan["storeys"] * plan["storey_height"]
            # Off one corner, far enough away to see most of the building, as in the game's third scene.
            away = max(height, 3 * width, 3 * depth)
            done += scenery.add_surroundings(scene, place, (width, depth, height),
                                             (-0.54 * away, -0.86 * away, 0.2 * away), (0, 0, 0.43 * height))
        self.report({"INFO"}, "Skyscraper: " + ", ".join(filter(None, done)))
        return {"FINISHED"}


def menu(self, _context):
    self.layout.operator(SDFIFY_OT_skyscraper.bl_idname, icon="MESH_CUBE")


def register():
    bpy.utils.register_class(SDFIFY_OT_skyscraper)
    bpy.types.VIEW3D_MT_mesh_add.append(menu)


def unregister():
    bpy.types.VIEW3D_MT_mesh_add.remove(menu)
    bpy.utils.unregister_class(SDFIFY_OT_skyscraper)
