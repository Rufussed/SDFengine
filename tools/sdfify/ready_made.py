"""What substances can be: their types, the numbers to compare with, and ready-made ones to start from.

Only tables, for substances.py and the panels. The same lists are in docs/blender-naming.md.
"""

from typing import NamedTuple

TYPES = (
    ("rigid", "Rigid", "Keeps its shape until it is cut or breaks"),
    ("soft", "Soft", "Stretches, wobbles and springs back, like jelly or rubber"),
    ("string", "String", "For objects made of edges without faces. Each edge is a thread, as of a web, a rope or a chain"),
)

# The properties that matter for each type, in the order of the panel. `friction` has a switch of its own there.
SHOWN = {
    "rigid": ("breaks_like", "strength", "crumble", "density", "flammable", "surface_friction", "imprint",
              "friction"),
    "soft": ("flex", "elastic", "tears_at", "density"),
    "string": ("string_diameter", "string_slack", "string_section", "elastic", "tears_at", "stickiness", "density"),
}

# What a new one starts with that isn't up to what it breaks like.
SOFT = {"density": 1.0, "elastic": 30.0, "tears_at": 2.2, "flex": 0.3}
# As `Silk::default` in crates/sdfengine-core/src/strings.rs.
STRING = {"density": 1.0, "elastic": 4000.0, "tears_at": 3.0,
          "string_diameter": 0.03, "string_slack": -0.06, "cell_size": 0.25, "stickiness": 0.0}

# Shown below each slider.
REFERENCES = {
    "strength": (("sand", 25), ("snow", 60), ("glass", 350), ("wood", 5000), ("concrete", 14000), ("iron", 100000)),
    "crumble": (("iron", 0), ("concrete", 0.4), ("wood", 0.5), ("glass", 0.7), ("snow", 0.8), ("sand", 1)),
    "density": (("snow", 0.4), ("wood", 0.71), ("water", 1), ("sand", 1.8), ("concrete", 2.4), ("iron", 7.6)),
    "flammable": (("never", 0), ("leaves", 0.5), ("wood", 1), ("straw", 4)),
    "surface_friction": (("ice", 0.05), ("usual", 0.6)),
    "imprint": (("none", 0), ("sand", 0.3), ("snow", 1)),
    "friction": (("slippery", 0.2), ("rough stone", 0.6)),
    "flex": (("rigid", 0), ("gingerbread", 0.1), ("usual", 0.3), ("wet cloth", 1)),
    "elastic": (("gingerbread", 15), ("jelly", 30), ("soft rubber", 1000), ("web", 4000)),
    "tears_at": (("jelly", 2.2), ("web", 3)),
    "string_diameter": (("web", 0.03), ("rope", 0.05), ("chain", 0.06)),
    "string_slack": (("web", -0.06), ("straight", 0), ("clothesline", 0.1)),
    "string_section": (("usual", 0.25),),
    "stickiness": (("dry", 0), ("sticky web", 10000)),
}


class Ready(NamedTuple):
    type: str
    description: str
    values: dict  # With the keys that the game reads.
    color: tuple = None  # None for those that the game has a pattern for, see materials.py.
    roughness: float = 0.9


READY = {
    **{kind: Ready("rigid", f"The game's own {kind}", {"breaks_like": kind})
       for kind in ("concrete", "stone", "glass", "wood", "iron")},
    "snow": Ready("rigid", "Packed snow. Takes deep and crisp prints, and hardly carries anything", {
        "breaks_like": "snow"}, (0.80, 0.88, 1.0), 0.9),
    "sand": Ready("rigid", "Damp sand, as for a castle. Takes prints that round out", {
        "breaks_like": "sand"}, (0.50, 0.36, 0.20), 0.9),
    "straw": Ready("rigid", "Light and weak, and burns four times as fast as wood", {
        "breaks_like": "wood", "strength": 300.0, "crumble": 0.9, "density": 0.1, "flammable": 4.0},
        (0.62, 0.45, 0.16), 1.0),
    "ice": Ready("rigid", "So slippery that feet and loose things slide on it. Breaks like glass, and floats", {
        "breaks_like": "glass", "strength": 1000.0, "crumble": 0.6, "density": 0.92, "surface_friction": 0.05},
        (0.55, 0.74, 0.84), 0.08),
    "jelly": Ready("soft", "Wobbles at every touch, and tears easily", SOFT, (0.16, 0.62, 0.10), 0.2),
    "rubber": Ready("soft", "Gives way a little, springs back, and hardly tears", {
        "elastic": 1000.0, "tears_at": 4.0, "flex": 0.2, "density": 1.1}, (0.05, 0.05, 0.055), 0.6),
    "silk": Ready("string", "Tight and stretchy threads, as of a spider's web", STRING, (0.86, 0.88, 0.92), 0.35),
    "sticky silk": Ready("string", "Thin threads that catch what touches them, as of the rings of a spider's web", {
        **STRING, "string_diameter": 0.028, "stickiness": 10000.0}, (0.86, 0.88, 0.92), 0.35),
    "rope": Ready("string", "Hangs in an arc, and stretches little", {
        "string_diameter": 0.05, "string_slack": 0.1, "cell_size": 0.2, "elastic": 5000.0, "tears_at": 1.5,
        "density": 0.9}, (0.42, 0.29, 0.14), 1.0),
    # Its density is that of iron with the air between its links. It is a plain string for now.
    "chain": Ready("string", "Heavy, and stretches as little as the game allows. Looks like a plain string for now", {
        "string_diameter": 0.06, "string_slack": 0.1, "cell_size": 0.15, "elastic": 5000.0, "tears_at": 1.5,
        "density": 3.0}, (0.16, 0.165, 0.18), 0.45),
}


def choices():
    """For a menu: the ready-made ones under a heading for each type."""
    items = []
    for type_, label, _ in TYPES:
        items.append(("", label, ""))
        items += [(key, key.title(), one.description) for key, one in READY.items() if one.type == type_]
    return items


def reference_lines(key, width):
    """The numbers to compare with, in as many lines as it takes if that many letters fit into one."""
    lines = [""]
    for name, number in REFERENCES.get(key, ()):
        part = f"{name} {number:g}"
        longer = f"{lines[-1]}, {part}" if lines[-1] else part
        if lines[-1] and len(longer) > width:
            lines.append(part)
        else:
            lines[-1] = longer
    return [line for line in lines if line]
