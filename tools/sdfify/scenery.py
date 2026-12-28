"""What the buttons that add a whole building share: materials, boxes, ground, a camera, and the
objects of the building itself, parented to an empty at its foot."""

import math

import bpy
from bpy.props import FloatProperty
from mathutils import Matrix, Vector

from . import holes, names, settings

# Base Color and roughness, as in tools/building.py.
LOOKS = {
    "concrete": ((0.42, 0.41, 0.39), 0.9),
    "glass": ((0.42, 0.66, 0.80), 0.1),
    "wood": ((0.23, 0.13, 0.065), 0.8),
    "ground": ((0.214, 0.274, 0.196), 1.0),
}
GROUND_SIZE = (4000.0, 4000.0, 2.0)


def look(name, given=None):
    """The material of this name. One that is there already stays as it is. A new one has the given colour
    and roughness, or else those in LOOKS."""
    found = bpy.data.materials.get(name)
    if found:
        return found
    made = bpy.data.materials.new(name)
    color, roughness = given or LOOKS[name]
    made.diffuse_color = (*color, 1.0)
    shader = next(node for node in made.node_tree.nodes if node.type == "BSDF_PRINCIPLED")
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    shader.inputs["Roughness"].default_value = roughness
    return made


def unit(x, y):
    """A direction in a plane, made 1 long."""
    long = math.hypot(x, y)
    return x / long, y / long


def box_mesh(name, size, material):
    x, y, z = (side / 2 for side in size)
    corners = [(a, b, c) for a in (-x, x) for b in (-y, y) for c in (-z, z)]
    sides = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(corners, [], sides)
    mesh.materials.append(material)
    return mesh


class Building:
    """The objects of one building. They are parented to an empty at its foot, which moves and turns all of
    them, and are in a collection of their own."""

    def __init__(self, scene, name, size):
        self.collection = bpy.data.collections.new(name.title())
        scene.collection.children.link(self.collection)
        self.foot = bpy.data.objects.new(name, None)
        self.foot.empty_display_type = "ARROWS"
        self.foot.empty_display_size = size
        self.foot.matrix_world = Matrix.Translation(scene.cursor.location)
        self.collection.objects.link(self.foot)

    def add(self, name, mesh, location, turn=0.0):
        """Adds an object, turned about the vertical axis. Its settings are up to the caller."""
        thing = bpy.data.objects.new(f"{self.foot.name.split('.')[0]}-{name}", mesh)
        thing.location = location
        thing.rotation_euler.z = turn
        thing.parent = self.foot
        self.collection.objects.link(thing)
        if names.use(thing.name) == "hole":
            thing.display_type = "WIRE"
        return thing

    def finish(self, context):
        """To be called once all objects have their settings. Selects them, so that all of it can be moved,
        deleted or zoomed to right after this."""
        holes.sync()
        for thing in context.selected_objects:
            thing.select_set(False)
        for thing in (self.foot, *self.foot.children):
            thing.select_set(True)
        context.view_layer.objects.active = self.foot


def has_ground(scene, place):
    """Whether there is something solid that can't be carved right below this place."""
    x, y, z = place.translation
    for thing in scene.objects:
        found = names.words(thing.name)
        if thing.type != "MESH" or "sdf" in found or not {"col", "colvis"} & set(found):
            continue
        corners = [thing.matrix_world @ Vector(corner) for corner in thing.bound_box]
        low, high = ([pick(c[axis] for c in corners) for axis in range(3)] for pick in (min, max))
        if low[0] <= x <= high[0] and low[1] <= y <= high[1] and abs(high[2] - z) < 0.5:
            return True
    return False


def add_ground(scene, place):
    thing = bpy.data.objects.new("ground-colvis", box_mesh("ground", GROUND_SIZE, look("ground")))
    thing.location = place.translation - Vector((0, 0, GROUND_SIZE[2] / 2))
    scene.collection.objects.link(thing)


def place_camera(scene, place, size, spot, target):
    """Makes sure that the player doesn't start inside the building: that is where the camera of a new
    Blender file is. `size` is that of the building, and `spot` and `target` are where to stand instead and
    what to look at, from its foot. Returns what it did, if anything."""
    camera, done = scene.camera, "moved the camera out of the building"
    if camera:
        x, y, z = place.inverted() @ camera.matrix_world.translation
        if abs(x) > size[0] / 2 + 1 or abs(y) > size[1] / 2 + 1 or not 0 <= z <= size[2] + 2:
            return None
    else:
        camera = bpy.data.objects.new("start", bpy.data.cameras.new("start"))
        scene.collection.objects.link(camera)
        scene.camera, done = camera, "added a camera, where the player starts"
    camera.data.clip_end = max(camera.data.clip_end, 3000.0)
    spot = place @ Vector(spot)
    ahead = place @ Vector(target) - spot
    camera.matrix_world = Matrix.Translation(spot) @ ahead.to_track_quat("-Z", "Y").to_matrix().to_4x4()
    return done


def add_surroundings(scene, place, size, spot, target):
    """Ground and a camera, as far as they are missing. Says what it did."""
    done = []
    if not has_ground(scene, place):
        add_ground(scene, place)
        done.append("added ground")
    done.append(place_camera(scene, place, size, spot, target))
    return done


def length(name, default, lowest, highest, description):
    return FloatProperty(name=name, default=default, min=lowest, max=highest, step=50, precision=1,
                         unit="LENGTH", description=description)
