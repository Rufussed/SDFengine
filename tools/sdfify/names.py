"""What the names of objects say to the game. docs/blender-naming.md explains them, and
crates/sdfengine-core/src/names.rs reads them. Keep the three the same."""

import re

SHAPES = ("cuboid", "cylinder", "cone", "prism", "mesh")


def words(name):
    return [word for word in re.split(r"[\W_]+", name.lower()) if word]


def carvable_shape(name):
    """The shape right before "sdf", or None if the name has no such marker."""
    found = words(name)
    if found.count("sdf") != 1:
        return None
    at = found.index("sdf")
    return found[at - 1] if at and found[at - 1] in SHAPES else None


def use(name):
    """What a carvable object does to the others: "solid", "hole" or "inset". None if it isn't one."""
    if not carvable_shape(name):
        return None
    found = words(name)
    return "hole" if "sub" in found else "inset" if "inset" in found else "solid"


def water_role(name):
    """What an object that only has to do with water is for: "fluid" if it is full of it, "source" or "remover".
    None for all others."""
    found = words(name)
    if "sdf" in found or not ("water" in found or "fluid" in found):
        return None
    return next((role for role in ("source", "remover") if role in found), "fluid")


def is_string(name):
    """Whether the edges of an object are threads."""
    found = words(name)
    return "string" in found and not {"sdf", "water", "fluid", "snow", "sand"} & set(found)


def is_solid(name):
    """Whether it is an ordinary collider, which nothing can carve."""
    found = words(name)
    return "sdf" not in found and not water_role(name) and not is_string(name) and ("col" in found or "colvis" in found)


def without_markers(name):
    """The part of a name that is the user's own."""
    name = re.sub(r"\.\d+$", "", name)
    if is_string(name):
        name = re.sub(r"(?i)(^|[\W_])string$", "", name)
    shapes = "|".join(SHAPES)
    if carvable_shape(name):
        name = re.sub(r"(?i)(^|[\W_])(sub|inset)(?=$|[\W_])", "", name)
    name = re.sub(rf"(?i)(^|[\W_])(({shapes})[\W_]+)?sdf(?=$|[\W_])", "", name)
    name = re.sub(r"(?i)(^|[\W_])(water|fluid)([\W_]+(simple|complex|source|remover))?(?=$|[\W_])", "", name)
    return name.strip(" -_.") or "object"


ENDINGS = {"solid": "", "hole": "-sub", "inset": "-inset"}


def carvable(name, shape, use="solid"):
    return f"{without_markers(name)}-{shape}-sdf{ENDINGS[use]}"


def string(name):
    return f"{without_markers(name)}-string"


def fluid(name, simple):
    return f"{without_markers(name)}-fluid-{'simple' if simple else 'complex'}"


def water(name, role):
    return f"{without_markers(name)}-water-{role}"


def finish(material):
    """What the game makes of a material: its name can mention one of these."""
    name = material.name.lower() if material else ""
    return next((word for word in ("stone", "concrete", "glass") if word in name), "plain")
