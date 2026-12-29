"""Objects that are cut out of the others that they overlap, and objects that are set into them.

The game goes by the endings of their names. For the preview they are also kept in a collection, which
the modifiers of all other objects take away from their shapes.
"""

import bpy
import numpy
from mathutils import Matrix

from . import components, names, nodes, settings

COLLECTION = "SDFify Holes"
# Things that only touch don't overlap, whatever the rounding. In metres.
TOUCH = 1e-3
# In the collections of what is cut out of all copies of something: a description of that.
CUTS = "sdfify_cuts"


def makes_room(thing):
    return names.use(thing.name) in ("hole", "inset")


def _instancers():
    """The empties that show copies of a collection."""
    return [thing for thing in bpy.context.scene.objects if components.is_instance(thing)]


def set_input(one, collection):
    """Tells a modifier what to take away from the shape."""
    socket = settings.setting(one, "Holes")
    if socket.value != collection:
        socket.value = collection


def sync():
    """Brings the collection up to date with the names, and the modifiers with the collection."""
    scene = bpy.context.scene
    if nodes.is_outdated():
        nodes.group()
    idle = components.of_scene(scene)  # Only their instances cut anything.
    cutters = [thing for thing in scene.objects if thing not in idle and is_cutter(thing)]
    home = bpy.data.collections.get(COLLECTION)
    if not home and cutters:
        home = bpy.data.collections.new(COLLECTION)
    if home:
        # It has to be in the scene, or objects would stay in it after they are deleted.
        if home not in scene.collection.children_recursive:
            scene.collection.children.link(home)
        inside = set(home.objects)
        for thing in cutters:
            if thing not in inside:
                home.objects.link(thing)
        for thing in inside - set(cutters):
            if len(thing.users_collection) == 1:
                scene.collection.objects.link(thing)
            home.objects.unlink(thing)
    bpy.context.view_layer.update()
    copied = _copied()
    shared = shared_cuts(cutters)
    for thing in scene.objects:
        one = settings.modifier(thing)
        if one and not thing.library:
            if thing in copied:
                # All copies of an object look the same, so a hole in one of them would show up in all.
                away = _cuts_collection(thing, shared[thing]) if shared.get(thing) else None
            else:
                away = None if makes_room(thing) else home
            set_input(one, away)
            thing.update_tag()


# ---------------------------------------------------------------------------------------------
# What cuts what
# ---------------------------------------------------------------------------------------------

def is_cutter(thing):
    """Whether it cuts others: a mesh, or an instance of some."""
    if components.is_instance(thing):
        return any(inner.type == "MESH" and makes_room(inner) for inner in thing.instance_collection.all_objects)
    return thing.type == "MESH" and makes_room(thing)


def _copied():
    return {thing for one in _instancers() for thing in one.instance_collection.all_objects}


def _ends(thing):
    """The lowest and the highest corner of the box around it, along its own axes. Including what holes have taken
    away already, which isn't in its own box any more."""
    points = numpy.empty((len(thing.data.vertices), 3), numpy.float32)
    thing.data.vertices.foreach_get("co", points.ravel())
    points = numpy.vstack([points, numpy.array([tuple(corner) for corner in thing.bound_box])])
    return points.min(axis=0), points.max(axis=0)


class Shape:
    """A mesh somewhere in the scene, and the box around it."""

    def __init__(self, thing, matrix, known):
        self.thing, self.matrix = thing, numpy.array(matrix)
        if thing not in known:
            known[thing] = _ends(thing)
        self.ends = known[thing]

    def seen_from(self, other):
        """The matrix that takes this to where it is for the other."""
        return numpy.linalg.inv(other.matrix) @ self.matrix

    def box(self, matrix):
        corners = numpy.array([(self.ends[i][0], self.ends[j][1], self.ends[k][2], 1.0)
                               for i in (0, 1) for j in (0, 1) for k in (0, 1)])
        moved = (corners @ matrix.T)[:, :3]
        return moved.min(axis=0), moved.max(axis=0)

    def reach(self):
        """The middle and the radius of a ball around it, which is quicker to compare than boxes."""
        low, high = self.box(self.matrix)
        return (low + high) / 2, float(numpy.linalg.norm(high - low)) / 2

    def meets(self, other):
        """Whether their boxes overlap, each seen along the axes of the other."""
        def apart(one, two):
            size = numpy.linalg.norm(two.matrix[:3, :3], axis=0)  # How long its axes are, in metres.
            low, high = one.box(one.seen_from(two))
            return any((low + TOUCH / size >= two.ends[1]) | (two.ends[0] + TOUCH / size >= high))

        return not apart(self, other) and not apart(other, self)


def _shapes(things, wanted, known):
    """The meshes that these are, or are instances of."""
    for thing in things:
        if components.is_instance(thing):
            for inner in thing.instance_collection.all_objects:
                if inner.type == "MESH" and wanted(inner):
                    yield Shape(inner, _place(thing, inner), known)
        elif thing.type == "MESH" and wanted(thing):
            yield Shape(thing, thing.matrix_world, known)


class Cutters:
    """Finds those that cut something."""

    def __init__(self, things):
        self.known = {}
        self.shapes = list(_shapes(things, makes_room, self.known))
        reaches = [shape.reach() for shape in self.shapes]
        self.middles = numpy.array([middle for middle, _ in reaches]).reshape(-1, 3)
        self.radii = numpy.array([radius for _, radius in reaches])

    def of(self, shape):
        middle, radius = shape.reach()
        near = numpy.linalg.norm(self.middles - middle, axis=1) < self.radii + radius
        return [self.shapes[n] for n in numpy.flatnonzero(near) if self.shapes[n].meets(shape)]

    def shapes_in(self, thing):
        return list(_shapes([thing], _is_solid, self.known))


def _is_solid(thing):
    return thing.type == "MESH" and settings.is_carvable(thing) and not makes_room(thing)


def _place(empty, thing):
    """Where an empty shows the copy of an object."""
    offset = Matrix.Translation(-empty.instance_collection.instance_offset)
    return empty.matrix_world @ offset @ thing.matrix_world


def _description(cut, shape):
    """Two places get the same hole if this is the same for both: what makes it, and where from there. Only the part
    of a box that is inside counts, so a shaft cuts all floors that it goes through in the same way."""
    matrix = cut.seen_from(shape)
    turned = matrix[:3, :3]
    straight = numpy.count_nonzero(numpy.abs(turned) > 1e-4 * numpy.abs(turned).max()) == 3
    if straight and names.carvable_shape(cut.thing.name) == "cuboid":
        low, high = cut.box(matrix)
        margin = 0.1 * (shape.ends[1] - shape.ends[0])
        low, high = numpy.maximum(low, shape.ends[0] - margin), numpy.minimum(high, shape.ends[1] + margin)
        return ("box", *(numpy.round(numpy.concatenate([low, high]), 2) + 0.0).tolist())
    if names.carvable_shape(cut.thing.name) == "cylinder":
        # How far it is turned about its axis makes no difference.
        long = numpy.linalg.norm(matrix[:3, 0])
        matrix = numpy.column_stack([matrix[:3, 2:], numpy.full(3, long)])
    return (cut.thing.data.name, *(numpy.round(matrix[:3].ravel(), 2) + 0.0).tolist())


def cuts_in(shape, cutters):
    """What cuts a shape, by the descriptions of those cuts."""
    return {_description(cut, shape): cut for cut in cutters.of(shape)}


def shared_cuts(things):
    """For each object with copies that are all cut in the same way: how. Those can show their holes."""
    cutters = Cutters(things)
    found = {}
    if not cutters.shapes:
        return found
    scene = bpy.context.scene
    copied, idle = _copied(), components.of_scene(scene)
    for thing in scene.objects:
        # The original of some copies counts too, if it is part of the scene.
        if thing in idle or not (components.is_instance(thing) or thing in copied):
            continue
        for shape in cutters.shapes_in(thing):
            cuts = cuts_in(shape, cutters)
            known = found.setdefault(shape.thing, {key: (cut.thing, cut.seen_from(shape)) for key, cut in cuts.items()})
            if known is not None and set(known) != set(cuts):
                found[shape.thing] = None
    return found


def _cuts_collection(thing, cuts):
    """A collection of what is cut out of all copies of an object, placed around the original. It isn't in the scene:
    only the modifier uses it."""
    now = settings.setting(settings.modifier(thing), "Holes").value
    described = repr((sorted(cuts), [round(n, 4) for row in thing.matrix_world for n in row]))
    if now and now.get(CUTS) == described and len(now.objects) == len(cuts):
        return now
    if now and CUTS in now:
        for old in list(now.objects):
            bpy.data.objects.remove(old)
    else:
        now = bpy.data.collections.new(f"Holes in {thing.name}")
    now[CUTS] = described
    for cutter, matrix in cuts.values():
        # Without the ending of the name, or it would cut other things too.
        made = bpy.data.objects.new("cut", cutter.data)
        made.matrix_world = thing.matrix_world @ Matrix(matrix.tolist())
        now.objects.link(made)
    return now


def touched(things):
    """What these overlap: carvable objects, and the empties that show copies of some."""
    cutters = Cutters(things)
    idle = components.of_scene(bpy.context.scene)
    objects, empties = [], []
    for thing in bpy.context.scene.objects:
        if thing not in idle and any(cutters.of(shape) for shape in cutters.shapes_in(thing)):
            (empties if components.is_instance(thing) else objects).append(thing)
    return objects, empties


def hidden_by_copying(things):
    """The part of that which can't show a hole, because it has to look like copies without it."""
    objects, empties = touched(things)
    idle = components.of_scene(bpy.context.scene)
    shared = shared_cuts([thing for thing in bpy.context.scene.objects if thing not in idle and is_cutter(thing)])
    copied = _copied()

    def shows(empty):
        solid = [inner for inner in empty.instance_collection.all_objects if _is_solid(inner)]
        return all(shared.get(inner) for inner in solid)

    return ([thing for thing in objects if thing in copied and not shared.get(thing)],
            [empty for empty in empties if not shows(empty)])


def split(collections):
    """Makes more components, so that all instances of one are cut in the same way. Those can show their holes. The new
    ones share their mesh with the old one."""
    scene = bpy.context.scene
    bpy.context.view_layer.update()
    idle = components.of_scene(scene)
    cutters = Cutters([thing for thing in scene.objects if thing not in idle and is_cutter(thing)])
    if not cutters.shapes:
        return
    groups = {}
    for empty in _instancers():
        home = collections.get(empty.instance_collection)
        for shape in cutters.shapes_in(empty) if home else ():
            cuts = frozenset(cuts_in(shape, cutters))
            groups.setdefault(empty.instance_collection, {}).setdefault(cuts, []).append(empty)
    for collection, ways in groups.items():
        first, *others = sorted(ways, key=lambda cuts: (len(cuts), sorted(cuts)))
        for cuts in others:
            copy = collection.all_objects[0].copy()
            own = components.add(collections[collection], copy)
            for empty in ways[cuts]:
                empty.instance_collection = own


def separate(cutters):
    """Turns copies that have a hole into objects of their own. They still share their mesh with the
    others. Returns how many that were, and how many it couldn't do."""
    bpy.context.view_layer.update()
    originals, empties = hidden_by_copying(cutters)
    done = 0
    for empty in empties:
        realize(empty)
        done += 1
    failed = 0
    for thing in originals:
        if _swap(thing, cutters):
            done += 1
        else:
            failed += 1
    sync()
    return done, failed


def realize(empty):
    """Puts real objects in the place of an empty. Returns them."""
    made = []
    for thing in empty.instance_collection.all_objects:
        copy = thing.copy()
        copy.lock_location = copy.lock_rotation = copy.lock_scale = (False,) * 3
        copy.parent = empty.parent
        copy.matrix_parent_inverse = empty.matrix_parent_inverse
        copy.matrix_world = _place(empty, thing)
        for collection in empty.users_collection:
            collection.objects.link(copy)
        made.append(copy)
    bpy.data.objects.remove(empty)
    return made


def _swap(thing, cutters):
    """Moves the original of some copies out of the way of a hole. It takes the place of one of the copies,
    and gets replaced by an object of its own."""
    owner = next((one.instance_collection for one in _instancers()
                  if one.instance_collection.objects.get(thing.name) == thing), None)
    if not owner or len(owner.all_objects) != 1 or thing.parent:
        return False
    cutters = Cutters(cutters)
    for empty in _instancers():
        if empty.instance_collection != owner:
            continue
        there = _place(empty, thing)
        move = there.translation - thing.matrix_world.translation
        same_way = all(abs(a - b) < 1e-5 for row, other in zip(there.to_3x3(), thing.matrix_world.to_3x3())
                       for a, b in zip(row, other))
        if not same_way or cutters.of(Shape(thing, there, cutters.known)):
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
