"""Copies the settings of the modifier into custom properties, which is where the game reads them.

What is left at its default isn't written, so that the game decides.

The cell size can follow that of the scene. The modifier has no way to say so, as it always needs a number.
So the object remembers which number it got from the scene, in FOLLOWS. As long as the modifier still has that
one, it follows. Any other number was put there by somebody, and is the object's own from then on.
"""

import bpy
from bpy.props import FloatProperty, PointerProperty

from . import materials, names, nodes, scene_settings
from .scene_settings import FOLLOWS, GIVEN_INSIDE, GIVEN_OUTSIDE

NUMBERS = {"strength": ("Own Strength", "Strength"), "crumble": ("Own Crumble", "Crumble"),
           "friction": ("Loose Block", "Friction")}
KEYS = ("cell_size", *NUMBERS, "surface", "inside_surface", "inside_material", "inside_color",
        *(f"bond_{side}" for side in nodes.BONDS))
# The custom property with the name of the substance that an object is made of. See substances.py.
SUBSTANCE = "substance"
INSIDE_KEYS = ("inside_material", "inside_color")
# Those that are up to the substance, if the object has one. What is there already then is left alone, because it
# came with a level, and counts for more than the substance. Those of the inside are the exception: see GIVEN_INSIDE.
BEHAVIOUR = (*NUMBERS, "surface", "inside_surface", *INSIDE_KEYS)
# These have no place in the modifier, only in substances and in files.
ONLY_IN_FILES = ("breaks_like", "density", "flammable", "surface_friction", "imprint", "elastic", "tears_at", "flex", "stickiness")


def modifier(thing):
    """The SDFify modifier of an object, if it has one."""
    for one in getattr(thing, "modifiers", ()):
        if one.type == "NODES" and one.node_group and "sdfify_version" in one.node_group:
            return one
    return None


def add_modifier(thing, cell_size=None, preview=True, inside=None):
    """Gives an object the SDFify modifier. Settings that it had before in its custom properties count.
    Without a cell size it follows that of the scene."""
    one = thing.modifiers.new("SDFify", "NODES")
    one.node_group = nodes.group()
    if cell_size or "cell_size" in thing:
        setattr(thing, FOLLOWS, 0)
        setting(one, "Cell Size").value = cell_size or float(thing["cell_size"])
    else:
        follow(thing, one, bpy.context.scene)
    setting(one, "Preview").value = preview
    read(thing, one)
    if inside:  # It counts for more than the name of one.
        setting(one, "Inside Material").value = inside
    return one


def setting(one, name):
    """One of the inputs of the modifier. Read or set its `value`."""
    return nodes.socket(one, name)


def styles(one):
    """What the game calls the surfaces that were chosen, outside and inside."""
    def style(name, known):
        try:
            chosen = setting(one, name).value
        except KeyError:  # From an older version, and not brought up to date yet.
            chosen = ""
        return next((key for key, label, *_ in known if label == chosen), known[0][0])

    if nodes.is_outdated():
        both = style(nodes.SURFACE, nodes.INSIDE_STYLES)
        return read_styles({"surface": both})
    return style(nodes.OUTSIDE, nodes.OUTSIDE_STYLES), style(nodes.INSIDE, nodes.INSIDE_STYLES)


def read_styles(values):
    """The same from custom properties. Like the game, the inside is like the outside unless it says otherwise."""
    def style(key, known, otherwise):
        name = str(values.get(key, "")).lower()
        return name if name in {key for key, *_ in known} else otherwise

    usual = nodes.OUTSIDE_STYLES[0][0]
    outside = style("surface", nodes.OUTSIDE_STYLES, usual)
    return outside, style("inside_surface", nodes.INSIDE_STYLES, style("surface", nodes.INSIDE_STYLES, usual))


def style_keys(outside, inside):
    """The custom properties for these."""
    made = {} if outside == nodes.OUTSIDE_STYLES[0][0] else {"surface": outside}
    if inside != outside:
        made["inside_surface"] = inside
    return made


def show_styles(one, outside, inside):
    """Sets them in the modifier. Returns whether that changed anything."""
    changed = False
    for name, key, known in ((nodes.OUTSIDE, outside, nodes.OUTSIDE_STYLES), (nodes.INSIDE, inside, nodes.INSIDE_STYLES)):
        label = next(label for one_key, label, *_ in known if one_key == key)
        if setting(one, name).value != label:
            setting(one, name).value = label
            changed = True
    return changed


def follow(thing, one, scene):
    """Gives an object the cell size of the scene, and lets it follow when that changes."""
    socket = setting(one, "Cell Size")
    cell = scene_settings.value(scene, "cell_size")
    if abs(socket.value - cell) > 1e-6:
        socket.value = cell
        thing.update_tag()
    # Read back, because Blender rounds it.
    if getattr(thing, FOLLOWS) != socket.value:
        setattr(thing, FOLLOWS, socket.value)


def follows(thing, one):
    """Whether the cell size of an object is that of the scene, and not its own."""
    return getattr(thing, FOLLOWS) == setting(one, "Cell Size").value


def follow_all(scene):
    """Brings the objects that follow the scene up to date with it."""
    for thing in scene.objects:
        # Quick to look at, unlike modifiers. A castle has a thousand objects.
        one = modifier(thing) if getattr(thing, FOLLOWS) and not thing.library else None
        if one and follows(thing, one):
            follow(thing, one, scene)


def cell_size(thing, scene):
    """The cell size that the game will use for an object, with or without the modifier."""
    one = modifier(thing)
    if one:
        return setting(one, "Cell Size").value
    return float(thing.get("cell_size", scene_settings.value(scene, "cell_size")))


def inside_keys(material):
    """The custom properties that tell the game about the material on the inside."""
    return {"inside_material": material.name,
            "inside_color": [round(min(max(c, 0.0), 1.0), 5) for c in materials.base_color(material)]}


def own_inside(thing, one):
    """The Inside Material that somebody picked for an object with a substance, or None if it has that of the
    substance."""
    inside = setting(one, "Inside Material").value
    return None if inside == getattr(thing, GIVEN_INSIDE) else inside


def wanted(thing, one):
    """The custom properties that fit the settings of a modifier."""
    def value(name):
        return setting(one, name).value

    made = {} if follows(thing, one) else {"cell_size": round(value("Cell Size"), 5)}
    for key, (switch, name) in NUMBERS.items():
        if value(switch):
            made[key] = round(value(name), 5)
    made.update(style_keys(*styles(one)))
    if value("Inside Material"):
        made.update(inside_keys(value("Inside Material")))
    for side in nodes.BONDS:
        if not value(f"Bond {side.title()}"):
            made[f"bond_{side}"] = False
    return made


def write(thing):
    """Brings the custom properties up to date. Leaves alone what is right already."""
    one = modifier(thing)
    if not one or thing.library:
        return
    if getattr(thing, FOLLOWS) and not follows(thing, one):
        setattr(thing, FOLLOWS, 0)  # Somebody gave it a cell size of its own.
    made = wanted(thing, one)
    if SUBSTANCE in thing and not own_inside(thing, one):
        made = {key: value for key, value in made.items() if key not in INSIDE_KEYS}
    for key in KEYS:
        if SUBSTANCE in thing and key in BEHAVIOUR and key not in INSIDE_KEYS:
            continue
        now = thing.get(key)
        if hasattr(now, "to_list"):
            now = [round(part, 5) for part in now.to_list()]
        if key not in made:
            if now is not None:
                del thing[key]
        elif now != made[key] or isinstance(now, bool) != isinstance(made[key], bool):
            thing[key] = made[key]


def read(thing, one):
    """The other way round, for an object that had these properties before it got the modifier."""
    for key, (switch, name) in NUMBERS.items():
        if key in thing:
            setting(one, switch).value = True
            setting(one, name).value = float(thing[key])
    show_styles(one, *read_styles(thing))
    inside = bpy.data.materials.get(str(thing.get("inside_material", "")))
    if inside:
        setting(one, "Inside Material").value = inside
    for side in nodes.BONDS:
        setting(one, f"Bond {side.title()}").value = bool(thing.get(f"bond_{side}", True))


def is_carvable(thing):
    return names.carvable_shape(thing.name) is not None


def register():
    setattr(bpy.types.Object, FOLLOWS, FloatProperty(options={"HIDDEN"}))
    for name in (GIVEN_OUTSIDE, GIVEN_INSIDE):
        setattr(bpy.types.Object, name, PointerProperty(type=bpy.types.Material, options={"HIDDEN"}))
    scene_settings.listeners.append(follow_all)


def unregister():
    scene_settings.listeners.remove(follow_all)
    for name in (GIVEN_INSIDE, GIVEN_OUTSIDE, FOLLOWS):
        delattr(bpy.types.Object, name)
