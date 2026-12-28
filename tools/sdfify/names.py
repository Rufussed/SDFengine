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


def is_fluid(name):
    found = words(name)
    return "sdf" not in found and ("water" in found or "fluid" in found)


def without_markers(name):
    """The part of a name that is the user's own."""
    name = re.sub(r"\.\d+$", "", name)
    shapes = "|".join(SHAPES)
    if carvable_shape(name):
        name = re.sub(r"(?i)(^|[\W_])(sub|inset)(?=$|[\W_])", "", name)
    name = re.sub(rf"(?i)(^|[\W_])(({shapes})[\W_]+)?sdf(?=$|[\W_])", "", name)
    name = re.sub(r"(?i)(^|[\W_])(water|fluid)([\W_]+(simple|complex))?(?=$|[\W_])", "", name)
    return name.strip(" -_.") or "object"


ENDINGS = {"solid": "", "hole": "-sub", "inset": "-inset"}


def carvable(name, shape, use="solid"):
    return f"{without_markers(name)}-{shape}-sdf{ENDINGS[use]}"


def fluid(name, simple):
    return f"{without_markers(name)}-fluid-{'simple' if simple else 'complex'}"


def finish(material):
    """What the game makes of a material: its name can mention one of these."""
    name = material.name.lower() if material else ""
    return next((word for word in ("stone", "concrete", "glass") if word in name), "plain")
