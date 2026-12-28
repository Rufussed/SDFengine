"""The button that adds a whole skyscraper, ready to be carved. skyscraper.py works out its parts."""

import bpy
from bpy.props import BoolProperty, FloatProperty
from mathutils import Matrix, Vector

from . import holes, names, settings, skyscraper

# Base Color and roughness, as in tools/building.py.
LOOKS = {
    "concrete": ((0.42, 0.41, 0.39), 0.9),
    "glass": ((0.42, 0.66, 0.80), 0.1),
    "ground": ((0.214, 0.274, 0.196), 1.0),
}
GROUND_SIZE = (4000.0, 4000.0, 2.0)


def z_up(vector):
    """From the axes of GLB files to those of Blender."""
    x, y, z = vector
    return Vector((x, -z, y))


def look(name):
    """The material of this name. One that is there already stays as it is."""
    found = bpy.data.materials.get(name)
    if found:
        return found
    made = bpy.data.materials.new(name)
    color, roughness = LOOKS[name]
    made.diffuse_color = (*color, 1.0)
    shader = next(node for node in made.node_tree.nodes if node.type == "BSDF_PRINCIPLED")
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    shader.inputs["Roughness"].default_value = roughness
    return made


def box_mesh(name, size, material):
    x, y, z = (side / 2 for side in size)
    corners = [(a, b, c) for a in (-x, x) for b in (-y, y) for c in (-z, z)]
    sides = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(corners, [], sides)
    mesh.materials.append(material)
    return mesh


def build(plan, collection, place):
    """Makes the objects of a skyscraper. They are parented to an empty at its foot, which moves and
    turns all of them."""
    foot = bpy.data.objects.new("skyscraper", None)
    foot.empty_display_type = "ARROWS"
    foot.empty_display_size = 5.0
    foot.matrix_world = place
    collection.objects.link(foot)

    meshes = {}  # Parts of the same size share one, such as the floors.
    for part in skyscraper.parts(**plan):
        size = tuple(abs(side) for side in z_up(part.size))
        if (size, part.look) not in meshes:
            meshes[size, part.look] = box_mesh(part.name.split("-")[0], size, look(part.look))
        thing = bpy.data.objects.new(f"skyscraper-{part.name}", meshes[size, part.look])
        thing.location = z_up(part.middle)
        thing.parent = foot
        collection.objects.link(thing)
        if names.use(thing.name) == "hole":
            thing.display_type = "WIRE"
        # These are plain boxes, which the game draws exactly, so there is no need for the preview.
        settings.add_modifier(thing, part.cell_size or skyscraper.CELL, preview=False)
        settings.write(thing)
    holes.sync()
    return foot


def has_ground(scene, place):
    """Whether there is something solid that can't be carved right below this place."""
    x, y, z = place.translation
    for thing in scene.objects:
        found = names.words(thing.name)
        if thing.type != "MESH" or "sdf" in found or not {"col", "colvis"} & set(found):
            continue
        corners = [thing.matrix_world @ Vector(corner) for corner in thing.bound_box]
        low, high = ([pick(c[axis] for c in corners) for axis in range(3)] for pick in (min, max))
        if low[0] <= x <= high[0] and low[1] <= y <= high[1] and abs(high[2] - z) < skyscraper.CELL:
            return True
    return False


def add_ground(scene, place):
    thing = bpy.data.objects.new("ground-colvis", box_mesh("ground", GROUND_SIZE, look("ground")))
    thing.location = place.translation - Vector((0, 0, GROUND_SIZE[2] / 2))
    scene.collection.objects.link(thing)


def place_camera(scene, plan, place):
    """Makes sure that the player doesn't start inside the building: that is where the camera of a new
    Blender file is. Returns what it did, if anything."""
    width, depth = plan["width"], plan["depth"]
    height = plan["storeys"] * plan["storey_height"]
    camera, done = scene.camera, "moved the camera out of the building"
    if camera:
        x, y, z = place.inverted() @ camera.matrix_world.translation
        if abs(x) > width / 2 + 1 or abs(y) > depth / 2 + 1 or not 0 <= z <= height + 2:
            return None
    else:
        camera = bpy.data.objects.new("start", bpy.data.cameras.new("start"))
        scene.collection.objects.link(camera)
        scene.camera, done = camera, "added a camera, where the player starts"
    camera.data.clip_end = max(camera.data.clip_end, 3000.0)
    # Off one corner, far enough away to see most of the building, as in the game's third scene.
    away = max(height, 3 * width, 3 * depth)
    spot = place @ Vector((-0.54 * away, -0.86 * away, 0.2 * away))
    ahead = place @ Vector((0, 0, 0.43 * height)) - spot
    camera.matrix_world = Matrix.Translation(spot) @ ahead.to_track_quat("-Z", "Y").to_matrix().to_4x4()
    return done


def length(name, default, lowest, highest, description):
    return FloatProperty(name=name, default=default, min=lowest, max=highest, step=50, precision=1,
                         unit="LENGTH", description=description)


class SDFIFY_OT_skyscraper(bpy.types.Operator):
    """Add a skyscraper with a concrete core, floors and glass walls, ready to be carved. It stands at the 3D cursor"""
    bl_idname = "mesh.sdfify_skyscraper"
    bl_label = "Skyscraper"
    bl_options = {"REGISTER", "UNDO"}

    # Those of the third scene of the game, in tools/make_scene3.py.
    width: length("Width", 50, 10, 499, "Left to right, without the glass")
    depth: length("Depth", 50, 10, 499, "Front to back, without the glass")
    height: length("Height", 80, 5, 499, "Up to the roof. Rounded to whole storeys")
    storey_height: length("Storey Height", 5, 2, 50, "From one floor to the next")
    floor_thickness: length("Floors", 1, 1, 10, "How thick the floors and the roof are")
    glass_thickness: length("Glass", 0.5, 0.5, 5, "How thick the outer walls are. Added outside the width and depth")
    core_share: FloatProperty(
        name="Core", default=20, min=5, max=80, precision=0, subtype="PERCENTAGE",
        description="How much of the width and depth the concrete core takes up")
    core_wall: length("Core Walls", 2, 1, 20, "How thick the walls of the core are")
    pillar_width: length("Pillars", 3, 0, 20, "How wide the pillars at the corners are. 0 for none")
    pillar_spacing: length("Inner Pillars Every", 0, 0, 499,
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
        collection = bpy.data.collections.new("Skyscraper")
        scene.collection.children.link(collection)
        foot = build(plan, collection, place)
        # So that all of it can be moved, deleted or zoomed to right after this.
        for thing in context.selected_objects:
            thing.select_set(False)
        for thing in (foot, *foot.children):
            thing.select_set(True)
        context.view_layer.objects.active = foot

        done = ["{storeys} floors and a roof, {width:g} x {depth:g} m, {height:g} m high".format(
            height=plan["storeys"] * plan["storey_height"], **plan)]
        if self.surroundings:
            if not has_ground(scene, place):
                add_ground(scene, place)
                done.append("added ground")
            done.append(place_camera(scene, plan, place))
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
