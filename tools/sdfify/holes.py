"""Objects that are cut out of the others that they overlap, and objects that are set into them.

The game goes by the endings of their names. For the preview they are also kept in a collection, which
the modifiers of all other objects take away from their shapes.
"""

import bpy
import numpy
from mathutils import Matrix, Vector

from . import names, nodes, settings

COLLECTION = "SDFify Holes"
# Things that only touch don't overlap, whatever the rounding. In metres.
TOUCH = 1e-3


def makes_room(thing):
    return names.use(thing.name) in ("hole", "inset")


def _instancers():
    """The empties that show copies of a collection."""
    return [thing for thing in bpy.context.scene.objects
            if thing.instance_type == "COLLECTION" and thing.instance_collection]


def set_input(one, collection):
    """Tells a modifier what to take away from the shape."""
    socket = settings.setting(one, "Holes")
    if socket.value != collection:
        socket.value = collection


def sync():
    """Brings the collection up to date with the names, and the modifiers with the collection."""
    scene = bpy.context.scene
    if any(group.get("sdfify_version", nodes.VERSION) != nodes.VERSION for group in bpy.data.node_groups):
        nodes.group()
    cutters = [thing for thing in scene.objects if thing.type == "MESH" and makes_room(thing)]
    home = bpy.data.collections.get(COLLECTION)
    if not home and cutters:
        home = bpy.data.collections.new(COLLECTION)
    if home:
        # It has to be in the scene, or objects would stay in it after they are deleted.
        if home not in scene.collection.children_recursive:
            scene.collection.children.link(home)
        for thing in cutters:
            if thing.name not in home.objects:
                home.objects.link(thing)
        for thing in [thing for thing in home.objects if thing not in cutters]:
            if len(thing.users_collection) == 1:
                scene.collection.objects.link(thing)
            home.objects.unlink(thing)
    # All copies of an object look the same, so a hole in one of them would show up in all.
    copied = {thing for one in _instancers() for thing in one.instance_collection.all_objects}
    for thing in scene.objects:
        one = settings.modifier(thing)
        if one and not thing.library:
            set_input(one, None if thing in copied or makes_room(thing) else home)
            thing.update_tag()


def _bounds(thing, matrix=None):
    """The lowest and the highest corner of the box around it, in the scene. Including what holes have taken
    away already, which isn't in its own box any more."""
    points = numpy.empty((len(thing.data.vertices), 3), numpy.float32)
    thing.data.vertices.foreach_get("co", points.ravel())
    points = numpy.vstack([points, numpy.array([tuple(corner) for corner in thing.bound_box])])
    ends = points.min(axis=0), points.max(axis=0)
    corners = [(matrix or thing.matrix_world) @ Vector((float(ends[i][0]), float(ends[j][1]), float(ends[k][2])))
               for i in (0, 1) for j in (0, 1) for k in (0, 1)]
    return tuple(Vector(pick(c[axis] for c in corners) for axis in range(3)) for pick in (min, max))


def _overlap(a, b):
    return all(a[0][n] + TOUCH < b[1][n] and b[0][n] + TOUCH < a[1][n] for n in range(3))


def _place(empty, thing):
    """Where an empty shows the copy of an object."""
    offset = Matrix.Translation(-empty.instance_collection.instance_offset)
    return empty.matrix_world @ offset @ thing.matrix_world


def _solid(things):
    return [thing for thing in things
            if thing.type == "MESH" and settings.is_carvable(thing) and not makes_room(thing)]


def touched(cutters):
    """What these overlap: carvable objects, and the empties that show copies of some."""
    boxes = [_bounds(thing) for thing in cutters]

    def meets(thing, matrix=None):
        box = _bounds(thing, matrix)
        return any(_overlap(box, other) for other in boxes)

    objects = [thing for thing in _solid(bpy.context.scene.objects) if meets(thing)]
    empties = [empty for empty in _instancers()
               if any(meets(thing, _place(empty, thing))
                      for thing in _solid(empty.instance_collection.all_objects))]
    return objects, empties


def hidden_by_copying(cutters):
    """The part of that which can't show a hole, because it has to look like all its copies."""
    objects, empties = touched(cutters)
    copied = {thing for one in _instancers() for thing in one.instance_collection.all_objects}
    return [thing for thing in objects if thing in copied], empties


def separate(cutters):
    """Turns copies that have a hole into objects of their own. They still share their mesh with the
    others. Returns how many that were, and how many it couldn't do."""
    bpy.context.view_layer.update()
    originals, empties = hidden_by_copying(cutters)
    done = 0
    for empty in empties:
        _realize(empty)
        done += 1
    failed = 0
    for thing in originals:
        if _swap(thing, cutters):
            done += 1
        else:
            failed += 1
    sync()
    return done, failed


def _realize(empty):
    """Puts real objects in the place of an empty."""
    for thing in empty.instance_collection.all_objects:
        copy = thing.copy()
        copy.parent = None
        copy.matrix_world = _place(empty, thing)
        for collection in empty.users_collection:
            collection.objects.link(copy)
    bpy.data.objects.remove(empty)


def _swap(thing, cutters):
    """Moves the original of some copies out of the way of a hole. It takes the place of one of the copies,
    and gets replaced by an object of its own."""
    owner = next((one.instance_collection for one in _instancers()
                  if one.instance_collection.objects.get(thing.name) == thing), None)
    if not owner or len(owner.all_objects) != 1 or thing.parent:
        return False
    boxes = [_bounds(cutter) for cutter in cutters]
    for empty in _instancers():
        if empty.instance_collection != owner:
            continue
        there = _place(empty, thing)
        move = there.translation - thing.matrix_world.translation
        same_way = all(abs(a - b) < 1e-5 for row, other in zip(there.to_3x3(), thing.matrix_world.to_3x3())
                       for a, b in zip(row, other))
        if not same_way or any(_overlap(_bounds(thing, there), box) for box in boxes):
            continue
        copy = thing.copy()
        copy.matrix_world = thing.matrix_world
        # With its neighbours.
        here = thing.matrix_world.translation
        nearest = min(_instancers(), key=lambda one: (one.matrix_world.translation - here).length)
        for collection in nearest.users_collection:
            collection.objects.link(copy)
        # The other copies stay where they are.
        owner.instance_offset += move
        thing.matrix_world = there
        bpy.data.objects.remove(empty)
        bpy.context.view_layer.update()
        return True
    return False
