"""Components: one of each distinct part of a building, of which everything that stands in it is an instance.

An instance is an empty that shows a collection, so each component is in a collection of its own. Those are all in the
collection "Components" of the building. That one is switched off in the view layer, so the components themselves
aren't in the way, and exports leave them out. Change one, and all its instances change.

The rest of the addon works with the component when an instance is selected: see `behind`.
"""

import bpy

COLLECTION = "Components"
# The custom property by which that collection is known, as somebody may rename it.
MARK = "sdfify_components"


def new_home(parent):
    """The collection for the components of a building."""
    home = bpy.data.collections.new(COLLECTION)
    home[MARK] = True
    parent.children.link(home)
    return home


def homes(scene):
    return [one for one in scene.collection.children_recursive if one.get(MARK)]


def of_scene(scene):
    """All components. They aren't part of the level themselves."""
    return {thing for home in homes(scene) for thing in home.all_objects}


def add(home, thing):
    """Gives an object a collection of its own among the components. Returns that."""
    own = bpy.data.collections.new(thing.name)
    home.children.link(own)
    own.objects.link(thing)
    # Moving it would move all its instances the other way.
    thing.lock_location = thing.lock_rotation = thing.lock_scale = (True,) * 3
    return own


def instance(name, collection):
    made = bpy.data.objects.new(name, None)
    made.empty_display_size = 0.1
    made.instance_type = "COLLECTION"
    made.instance_collection = collection
    return made


def is_instance(thing):
    return thing.instance_type == "COLLECTION" and thing.instance_collection is not None


def instances(scene, thing):
    """The empties that show a component, or another object in a collection."""
    return [one for one in scene.objects if is_instance(one) and behind(one) == thing]


def behind(thing):
    """The object that has the settings: for an instance of a single mesh that mesh, otherwise the thing itself."""
    if thing and is_instance(thing):
        inner = thing.instance_collection.all_objects
        if len(inner) == 1 and inner[0].type == "MESH":
            return inner[0]
    return thing


def layers(view_layer, home):
    """Where a collection is in the view layer, as that is what can be switched on and off."""
    waiting = [view_layer.layer_collection]
    while waiting:
        one = waiting.pop()
        if one.collection == home:
            yield one
        waiting += one.children


def are_shown(context, home):
    return any(not one.exclude for one in layers(context.view_layer, home))


def show(context, home, on=True):
    for one in layers(context.view_layer, home):
        if one.exclude == on:
            one.exclude = not on


# Where the components were, while an export has them at the origin.
_moved = []


def to_origin(scene):
    """For an export. Every instance is placed by way of where its component is, and far from the origin that costs so
    much precision that the game wouldn't see that some blocks are the same."""
    for home in homes(scene):
        for own in home.children_recursive:
            if len(own.objects) == 1 and (own.instance_offset - own.objects[0].location).length < 1e-6:
                _moved.append((own, own.objects[0], own.instance_offset.copy()))
                own.objects[0].location = own.instance_offset = (0, 0, 0)


def back_again():
    while _moved:
        own, thing, spot = _moved.pop()
        thing.location = own.instance_offset = spot


def home_of(scene, thing):
    """The collection "Components" that an object is in, or None."""
    return next((home for home in homes(scene) if home.all_objects.get(thing.name) == thing), None)
