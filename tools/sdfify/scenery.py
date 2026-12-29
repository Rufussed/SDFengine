"""What the buttons that add a whole building share: boxes, ground, a camera, and the
objects of the building itself, parented to an empty at its foot."""

import math

import bpy
from bpy.props import FloatProperty
from mathutils import Matrix, Vector

from . import components, holes, materials, names

GROUND_COLOR = (0.214, 0.274, 0.196)
GROUND_SIZE = (4000.0, 4000.0, 2.0)
# Between components that are laid out beside a building, in metres.
GAP = 1.0


def ground_material():
    found = bpy.data.materials.get("ground")
    if not found:
        found = bpy.data.materials.new("ground")
        found.diffuse_color = (*GROUND_COLOR, 1.0)
        shader = materials.shader_of(found)
        shader.inputs["Base Color"].default_value = found.diffuse_color
        shader.inputs["Roughness"].default_value = 1.0
    return found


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
    """The objects of one building. They are instances of components, of which there is one for each distinct part.
    They are parented to an empty at its foot, which moves and turns all of them, and are in a collection of their own,
    with the components in another one inside that."""

    def __init__(self, scene, name, size):
        self.collection = bpy.data.collections.new(name.title())
        scene.collection.children.link(self.collection)
        self.foot = bpy.data.objects.new(name, None)
        self.foot.empty_display_type = "ARROWS"
        self.foot.empty_display_size = size
        self.foot.matrix_world = Matrix.Translation(scene.cursor.location)
        self.collection.objects.link(self.foot)

        self.home = components.new_home(self.collection)
        self.parts = {}  # The collection of each component.

    def component(self, name, mesh):
        """Adds a component, to place later. Its settings are up to the caller."""
        thing = bpy.data.objects.new(f"{self.foot.name.split('.')[0]}-{name}", mesh)
        self.parts[thing] = components.add(self.home, thing)
        if names.use(thing.name) == "hole":
            thing.display_type = "WIRE"
        return thing

    def place(self, name, component, location, turn=0.0):
        """Puts an instance of a component somewhere, turned about the vertical axis."""
        thing = components.instance(f"{self.foot.name.split('.')[0]}-{name}", self.parts[component])
        thing.location = location
        thing.rotation_euler.z = turn
        thing.parent = self.foot
        self.collection.objects.link(thing)

    def lay_out(self, width):
        """Puts the components in rows beside the building, where they can be seen when they are switched on."""
        x, y, deepest = 0.0, 0.0, 0.0
        corner = self.foot.location + Vector((0.75 * width, -0.5 * width, 0))
        for own in self.home.children:
            thing = own.objects[0]
            low, high = ([pick(c[axis] for c in thing.bound_box) for axis in range(3)] for pick in (min, max))
            if x and x + high[0] - low[0] > width:
                x, y, deepest = 0.0, y + deepest + GAP, 0.0
            thing.location = corner + Vector((x - low[0], y - low[1], -low[2]))
            own.instance_offset = thing.location
            x += high[0] - low[0] + GAP
            deepest = max(deepest, high[1] - low[1])

    def finish(self, context, width):
        """To be called once everything is in place. Selects it, so that all of it can be moved, deleted or zoomed to
        right after this. `width` is that of the building."""
        # First without holes, as a component can only show those that all its instances have.
        holes.split({own: self.home for own in self.parts.values()})
        self.lay_out(width)
        holes.sync()
        for thing in context.selected_objects:
            thing.select_set(False)
        components.show(context, self.home, False)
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
    thing = bpy.data.objects.new("ground-colvis", box_mesh("ground", GROUND_SIZE, ground_material()))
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
