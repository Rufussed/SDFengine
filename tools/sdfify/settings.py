"""Copies the settings of the modifier into custom properties, which is where the game reads them.

What is left at its default isn't written, so that the game decides.
"""

import bpy

from . import names, nodes

NUMBERS = {"strength": ("Own Strength", "Strength"), "crumble": ("Own Crumble", "Crumble"),
           "friction": ("Loose Block", "Friction")}
KEYS = ("cell_size", *NUMBERS, "inside_material", "inside_color",
        *(f"bond_{side}" for side in nodes.BONDS))


def modifier(thing):
    """The SDFify modifier of an object, if it has one."""
    for one in getattr(thing, "modifiers", ()):
        if one.type == "NODES" and one.node_group and "sdfify_version" in one.node_group:
            return one
    return None


def add_modifier(thing, cell_size, preview=True):
    """Gives an object the SDFify modifier. Settings that it had before in its custom properties count."""
    one = thing.modifiers.new("SDFify", "NODES")
    one.node_group = nodes.group()
    setting(one, "Cell Size").value = cell_size
    setting(one, "Preview").value = preview
    read(thing, one, bpy.data.materials)
    return one


def setting(one, name):
    """One of the inputs of the modifier. Read or set its `value`."""
    for item in one.node_group.interface.items_tree:
        if item.item_type == "SOCKET" and item.in_out == "INPUT" and item.name == name:
            return getattr(one.properties.inputs, item.identifier)
    raise KeyError(name)


def base_color(material):
    """The Base Color of a material, which is what the exporter takes for the outside too."""
    if material.node_tree:
        for node in material.node_tree.nodes:
            if node.type == "BSDF_PRINCIPLED":
                return tuple(node.inputs["Base Color"].default_value)[:3]
    return tuple(material.diffuse_color)[:3]


def wanted(one):
    """The custom properties that fit the settings of a modifier."""
    def value(name):
        return setting(one, name).value

    made = {"cell_size": round(value("Cell Size"), 5)}
    for key, (switch, name) in NUMBERS.items():
        if value(switch):
            made[key] = round(value(name), 5)
    inside = value("Inside Material")
    if inside:
        made["inside_material"] = inside.name
        made["inside_color"] = [round(min(max(c, 0.0), 1.0), 5) for c in base_color(inside)]
    for side in nodes.BONDS:
        if not value(f"Bond {side.title()}"):
            made[f"bond_{side}"] = False
    return made


def write(thing):
    """Brings the custom properties up to date. Leaves alone what is right already."""
    one = modifier(thing)
    if not one or thing.library:
        return
    made = wanted(one)
    for key in KEYS:
        now = thing.get(key)
        if hasattr(now, "to_list"):
            now = [round(part, 5) for part in now.to_list()]
        if key not in made:
            if now is not None:
                del thing[key]
        elif now != made[key] or isinstance(now, bool) != isinstance(made[key], bool):
            thing[key] = made[key]


def read(thing, one, materials):
    """The other way round, for an object that had these properties before it got the modifier."""
    for key, (switch, name) in NUMBERS.items():
        if key in thing:
            setting(one, switch).value = True
            setting(one, name).value = float(thing[key])
    if "cell_size" in thing:
        setting(one, "Cell Size").value = float(thing["cell_size"])
    inside = materials.get(str(thing.get("inside_material", "")))
    if inside:
        setting(one, "Inside Material").value = inside
    for side in nodes.BONDS:
        setting(one, f"Bond {side.title()}").value = bool(thing.get(f"bond_{side}", True))


def is_carvable(thing):
    return names.carvable_shape(thing.name) is not None
