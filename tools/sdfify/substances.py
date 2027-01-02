"""Substances: named sets of properties that say how something behaves, and which materials it has.

They work like materials in Blender. Many objects can share one, and a change to it changes all of them. The scene
holds them, in its field `sdfengine_substances`. An object says which one it is made of in its custom property
`substance`. Materials that somebody picked for an object count for more than those of its substance.

The game reads them from the custom property `substances` of the scene, which `write` keeps up to date. There, each has
the same keys as the custom properties of objects (`crates/sdfengine-core/src/own_substances.rs`).

Each is of one of the types in ready_made.py: rigid, soft, or for strings. The file doesn't say which, as that is clear
from its properties: only what is soft has `elastic`, and only strings have `string_diameter` too.

To add a property, add a field to SDFIFY_PG_substance, its key to `describe` and `_fill`, and what the panel needs to
know about it to ready_made.py.
"""

import json
import re
from typing import NamedTuple

import bpy
from bpy.props import (
    BoolProperty, CollectionProperty, EnumProperty, FloatProperty, IntProperty, PointerProperty, StringProperty)

from . import materials, nodes, ready_made, settings, strings
from .scene_settings import SUBSTANCES
from .settings import SUBSTANCE

FIELD = "sdfengine_substances"
INDEX = "sdfengine_substance_index"


class Usual(NamedTuple):
    """What the game takes for the substances that it has itself, from crates/sdfengine-core/src/substance.rs."""
    strength: float
    crumble: float
    density: float  # Compared to water.
    breaks: str
    imprint: float = 0.0


USUAL = {
    "concrete": Usual(14000.0, 0.4, 2.38, "Lumps and dust. Weak when it is bent or pulled"),
    "glass": Usual(350.0, 0.7, 2.38, "Jagged teeth and shards. It can't carry a building, unless it is very thick"),
    "wood": Usual(5000.0, 0.5, 0.71, "Upright splinters"),
    "iron": Usual(100000.0, 0.0, 7.62, "Smooth cuts"),
    "snow": Usual(60.0, 0.8, 0.4, "Soft lumps. Feet and whatever falls on it leave crisp prints", 1.0),
    "sand": Usual(25.0, 1.0, 1.79, "Round edges, and many small pieces. Prints in it round out", 0.3),
}
# Stone only looks different.
KINDS = ("concrete", "stone", "glass", "wood", "iron", "snow", "sand")

# While this is set, changes to fields don't call for anything. For changing many at once.
_quiet = False


def usual_of(kind):
    """The substance of the game that something of this kind of material behaves like."""
    return kind if kind in USUAL else "concrete"


def _changed(_one, context):
    if not _quiet:
        update(context.scene)


def _renamed(one, context):
    """Gives the objects the new name, and makes sure that there is just one of it."""
    global _quiet
    if _quiet or one.name == one.known_as:
        return
    scene = one.id_data
    _quiet = True
    try:
        old, one.name = one.known_as, free_name(scene, one.name, one)
        one.known_as = one.name
    finally:
        _quiet = False
    for thing in _with(scene, old):
        thing[SUBSTANCE] = one.name
    write(scene)


def _retyped(one, context):
    """Numbers that were as usual for the old type become those of the new one."""
    global _quiet
    if _quiet or one.type == one.known_type:
        return
    _quiet = True
    try:
        old, new = (_starts(type_, one.breaks_like) for type_ in (one.known_type, one.type))
        for field in old.keys() & new.keys():
            if round(getattr(one, field), 5) == old[field]:
                setattr(one, field, new[field])
        one.known_type = one.type
    finally:
        _quiet = False
    update(context.scene)


def _starts(type_, breaks_like):
    """What the numbers of a type start at, by the names of their fields."""
    rigid = {key: getattr(USUAL[breaks_like], key) for key in ("strength", "crumble", "density", "imprint")}
    more = {"rigid": {}, "soft": ready_made.SOFT, "string": ready_made.STRING}[type_]
    # A type that doesn't have some of them leaves them ready for the one that does.
    made = {**ready_made.STRING, **ready_made.SOFT, **rigid, **more}
    made["string_section"] = made.pop("cell_size")
    return made


class SDFIFY_PG_substance(bpy.types.PropertyGroup):
    name: StringProperty(name="Name", update=_renamed)
    known_as: StringProperty(options={"HIDDEN"})  # The name that objects have.
    type: EnumProperty(
        name="Type", update=_retyped, items=ready_made.TYPES,
        description="What kind of thing it is. Only what matters for that shows below")
    # Empty in files from before SDFify 2.0. `bring_up_to_date` looks for that.
    known_type: StringProperty(options={"HIDDEN"})
    breaks_like: EnumProperty(
        name="Breaks Like", update=_changed,
        description="What cuts and breaks look like",
        items=[(key, key.title(), usual.breaks) for key, usual in USUAL.items()])
    strength: FloatProperty(
        name="Strength", default=14000, min=1, max=1e6, precision=0, step=10000, update=_changed,
        description="How much it can carry, as the height in metres of a pillar that would crush its own base. "
                    "Concrete has 14000 and glass 350")
    crumble: FloatProperty(
        name="Crumble", default=0.4, min=0, max=1, subtype="FACTOR", update=_changed,
        description="0 is one clean break, and 1 is many small pieces. Concrete has 0.4 and glass 0.7")
    density: FloatProperty(
        name="Density", default=2.38, min=0.01, max=20, precision=2, step=10, update=_changed,
        description="How many times heavier than water it is, or tonnes in a cubic metre. "
                    "Concrete has 2.38, wood 0.71 and iron 7.62")
    flammable: FloatProperty(
        name="Flammable", default=0, min=0, max=20, precision=2, step=10, update=_changed,
        description="How fast it burns, where wood has 1. At 0 it never does")
    surface_friction: FloatProperty(
        name="Surface Friction", default=0.6, min=0, max=5, precision=2, step=5, update=_changed,
        description="How well things and feet hold on to it, without making it a loose block. Ice has 0.05. Of two "
                    "things that touch, the more slippery one counts")
    imprint: FloatProperty(
        name="Imprintability", default=0, min=0, max=1, subtype="FACTOR", update=_changed,
        description="How well feet and whatever falls on it leave prints. At 0 it takes none, and at 1 they are deep, "
                    "crisp and stay. In between they are shallower and round out. Snow has 1 and sand 0.3")
    flex: FloatProperty(
        name="Flex", default=0.3, min=0, max=1, subtype="FACTOR", update=_changed,
        description="How far a blow can bend it: 0 is rigid, and 1 is as floppy as wet cloth")
    elastic: FloatProperty(
        name="Elastic", default=ready_made.SOFT["elastic"], min=5, max=5000, precision=0, step=1000, update=_changed,
        description="How hard it is to stretch, in kilopascals. Something half the size needs half the number to "
                    "wobble as much")
    tears_at: FloatProperty(
        name="Tears At", default=ready_made.SOFT["tears_at"], min=1.1, max=10, precision=2, step=10, update=_changed,
        description="It tears where it is stretched to this many times its length")
    string_diameter: FloatProperty(
        name="Diameter", default=ready_made.STRING["string_diameter"], min=0.002, max=1, precision=3, step=0.5,
        unit="LENGTH", update=_changed, description="How thick the threads are. Thicker ones carry more")
    string_slack: FloatProperty(
        name="Slack", default=ready_made.STRING["string_slack"], min=-0.5, max=3, precision=2, step=1, update=_changed,
        description="How much longer a thread is than the way between its ends, as a share of that. Below 0 it is "
                    "pulled tight")
    string_section: FloatProperty(
        name="Bends Every", default=ready_made.STRING["cell_size"], min=0.02, max=2, precision=3, step=5,
        unit="LENGTH", update=_changed,
        description="Distance between the points that a thread bends at. Smaller ones make rounder arcs, and more work")
    stickiness: FloatProperty(
        name="Stickiness", default=ready_made.STRING["stickiness"], min=0, max=1e5, precision=0, step=10000,
        update=_changed,
        description="How hard something has to be pulled to come off a metre of thread, in newtons. At 0 nothing "
                    "sticks to it")
    loose: BoolProperty(
        name="Loose Blocks", update=_changed,
        description="Objects lie on others without being joined to them, like the stones of a dry wall")
    friction: FloatProperty(
        name="Friction", default=0.6, min=0, max=5, update=_changed,
        description="The push it takes to slide a loose block, as a share of the weight on it")
    outside_surface: EnumProperty(
        name="Outside Surface", update=_changed,
        description="What the surface looks like where it isn't a plain side of a box",
        items=[(key, label, text) for key, label, _, text in nodes.OUTSIDE_STYLES])
    inside_surface: EnumProperty(
        name="Inside Surface", update=_changed,
        description="What it looks like where it was cut or broken. Only shows in the game",
        items=[(key, label, text) for key, label, _, text in nodes.INSIDE_STYLES])
    # Up to SDFify 1.11 there was one choice for both. `bring_up_to_date` moves it to those above.
    surface: EnumProperty(
        options={"HIDDEN"}, items=[(key, label, "") for key, label, *_ in nodes.INSIDE_STYLES])
    outside: PointerProperty(
        name="Outside", type=bpy.types.Material, update=_changed,
        description="The material of objects made of this that have none of their own")
    inside: PointerProperty(
        name="Inside", type=bpy.types.Material, update=_changed,
        description="What shows where they are cut or broken, unless they have one of their own for that. "
                    "Left empty, it is up to the outside")
    # What else a level says about it, as JSON. It isn't shown, but goes into the export again.
    others: StringProperty(options={"HIDDEN"})


def of_scene(scene):
    return getattr(scene, FIELD)


def named(scene, name):
    return next((one for one in of_scene(scene) if one.name == name), None) if name else None


def of(thing, scene):
    """The substance of an object, or None. Also None if it asks for one that the scene doesn't have."""
    return named(scene, thing.get(SUBSTANCE))


def _with(scene, name):
    return [thing for thing in scene.objects if thing.get(SUBSTANCE) == name and not thing.library]


def users(scene, one):
    """The objects that are made of a substance."""
    return _with(scene, one.name)


def free_name(scene, name, besides=None):
    """The name itself, or with a number if another substance has it."""
    name = name.strip() or "substance"
    taken = {one.name.lower() for one in of_scene(scene) if one != besides}
    start, count, free = name, 1, name
    while free.lower() in taken:
        free, count = f"{start}.{count:03}", count + 1
    return free


def type_of(values):
    """The type of a substance with these keys."""
    if "string_diameter" in values or "string_slack" in values:
        return "string"
    return "soft" if "elastic" in values else "rigid"


def _usual_flammable(one, outside):
    """What the game takes if nothing says how fast something burns. The names of some materials count, as in
    crates/sdfengine-core/src/fire.rs."""
    name = outside.name.lower() if outside else ""
    named = next((much for word, much in (
        ("bark", 1.0), ("foliage", 0.5), ("leaf", 0.5), ("leaves", 0.5), ("needles", 0.5)) if word in name), None)
    return named if named is not None else float(one.breaks_like == "wood")


def _kind_of(material):
    """What the game takes something for whose material has this name."""
    words = re.split(r"[\W\d_]+", material.lower())
    return materials.kind_of(material) or next((kind for kind in ("snow", "sand") if kind in words), None)


# The keys that SDFify hasn't known for as long as the others.
SINCE_2 = ("flammable", "flex", "elastic", "tears_at", "string_diameter", "string_slack", "stickiness")


def _fill_new(one, values, outside):
    """Sets the type and what came with it. Needs `breaks_like`, and returns the keys that it has dealt with."""
    one.type = one.known_type = type_of(values)
    starts = _starts(one.type, one.breaks_like)
    for key, field in [(key, key) for key in SINCE_2[1:]] + [("cell_size", "string_section")]:
        value = values.get(key) if field != "string_section" or one.type == "string" else None
        setattr(one, field, value if isinstance(value, (int, float)) else starts[field])
    value = values.get("flammable")
    one.flammable = value if isinstance(value, (int, float)) else _usual_flammable(one, outside)
    return {*SINCE_2, *(("cell_size",) if one.type == "string" else ())}


def _fill(one, values, outside, inside):
    """Sets everything but the name, from the keys that the game reads. What isn't there is as usual."""
    kind = str(values.get("breaks_like") or (outside and _kind_of(outside.name))).lower()
    one.breaks_like = usual_of(kind)
    usual = USUAL[one.breaks_like]

    def number(key, default):
        value = values.get(key)
        return float(value) if isinstance(value, (int, float)) else default

    one.strength = number("strength", usual.strength)
    one.crumble = number("crumble", usual.crumble)
    one.imprint = number("imprint", usual.imprint)
    new = _fill_new(one, values, outside)
    one.density = number("density", _starts(one.type, one.breaks_like)["density"])
    one.surface_friction = number("surface_friction", 0.6)
    one.loose = "friction" in values
    one.friction = number("friction", 0.6)
    one.outside_surface, one.inside_surface = settings.read_styles(values)
    one.outside, one.inside = outside, inside
    known = {"breaks_like", "strength", "crumble", "density", "friction", "surface_friction", "imprint", "surface",
             "inside_surface", "material", "inside_material", "inside_color", *new}
    others = {key: value for key, value in values.items() if key not in known}
    one.others = json.dumps(others) if others else ""


def add(scene, name, values, outside=None, inside=None):
    """Defines a substance. `values` has the keys that the game reads."""
    global _quiet
    _quiet = True
    try:
        name = free_name(scene, name)
        one = of_scene(scene).add()
        one.name = one.known_as = name
        _fill(one, values, outside, inside)
    finally:
        _quiet = False
    setattr(scene, INDEX, len(of_scene(scene)) - 1)
    write(scene)
    return one


def ensure(scene, name, values, outside=None, inside=None):
    """The same, but if the scene has one that is just like it, under this name or this name with a number, that will
    do. For what is added again and again, such as a second castle."""
    chosen = getattr(scene, INDEX)
    made = add(scene, name, values, outside, inside).name
    wanted_ = describe(named(scene, made))
    for one in of_scene(scene):
        start, _, number = one.name.rpartition(".")
        if one.name != made and name in (one.name, start if number.isdigit() else None) and describe(one) == wanted_:
            found = one.name
            remove(scene, named(scene, made))
            setattr(scene, INDEX, chosen)
            return named(scene, found)
    return named(scene, made)


def add_ready(scene, name, again=True):
    """One of the ready-made ones, to start from. With `again` off, one that is there and just like it will do."""
    ready = ready_made.READY[name]
    values = dict(ready.values)
    if ready.color:
        looks = materials.colored(name, ready.color, ready.roughness), None
    else:
        values["breaks_like"] = usual_of(name)
        looks = materials.get(name), materials.get(name, inside=True)
    return (add if again else ensure)(scene, name.title(), values, *looks)


def fits(thing, one):
    """Whether an object can be made of a substance. Threads are edges, and everything else has faces."""
    return (one.type == "string") == (strings.is_string(thing) or strings.can_be(thing))


def add_like(scene, thing):
    """One that behaves as an object does now."""
    outside = thing.active_material
    one = settings.modifier(thing)
    values = {key: value for key, value in settings.wanted(thing, one).items() if key in settings.BEHAVIOUR} if one else {}
    values.update({key: thing[key] for key in settings.ONLY_IN_FILES if key in thing})
    if strings.is_string(thing):
        values.update({key: thing.get(key, ready_made.STRING[key]) for key in strings.KEYS})
    name = outside.name.split(".")[0] if outside else "substance"
    return add(scene, name.title(), values, outside, settings.setting(one, "Inside Material").value if one else None)


def copy(scene, one, thing=None):
    """Another like it. With the materials of an object, if there is one, and the numbers that its threads have."""
    # All of it is read before `add`, after which Blender can have `one` in another place.
    outside, inside = one.outside, one.inside
    values = {key: value for key, value in describe(one).items() if key not in settings.INSIDE_KEYS}
    if thing:
        modifier = settings.modifier(thing)
        outside = thing.active_material or outside
        if strings.is_string(thing):
            values.update({key: thing[key] for key in strings.KEYS if key in thing})
        inside = settings.setting(modifier, "Inside Material").value if modifier else inside
    return add(scene, one.name.split(".")[0], values, outside, inside)


def remove(scene, one):
    """Its objects are up to their materials again."""
    for thing in users(scene, one):
        take(thing)
    all_ = of_scene(scene)
    all_.remove(next(n for n, other in enumerate(all_) if other == one))
    setattr(scene, INDEX, max(0, min(getattr(scene, INDEX), len(all_) - 1)))
    if not all_ and SUBSTANCES in scene:
        del scene[SUBSTANCES]
    write(scene)


def describe(one):
    """What the game gets to know about a substance."""
    made = json.loads(one.others) if one.others else {}
    if one.type == "string":
        # The game only reads the others with these two.
        for key in ("string_diameter", "elastic"):
            made[key] = round(getattr(one, key), 5)
        _unusual(one, made, {"string_slack": "string_slack", "cell_size": "string_section", "tears_at": "tears_at",
                             "stickiness": "stickiness", "density": "density"})
        if one.outside:
            made["material"] = one.outside.name
        return made
    made.update(breaks_like=one.breaks_like, surface=one.outside_surface, inside_surface=one.inside_surface)
    _unusual(one, made, {key: key for key in ("strength", "crumble", "density")})
    if round(one.flammable, 5) != _usual_flammable(one, one.outside):
        made["flammable"] = round(one.flammable, 5)
    if one.type == "rigid" and not one.loose and round(one.surface_friction, 5) != 0.6:
        made["surface_friction"] = round(one.surface_friction, 5)
    if one.type == "rigid":
        _unusual(one, made, {"imprint": "imprint"})
    if one.type == "soft":
        made["elastic"] = round(one.elastic, 5)
        _unusual(one, made, {"tears_at": "tears_at", "flex": "flex"})
    if one.loose:
        made["friction"] = round(one.friction, 5)
    if one.outside:
        made["material"] = one.outside.name  # Only for opening the level in Blender again.
    if one.inside:
        made.update(settings.inside_keys(one.inside))
    return made


def _unusual(one, made, fields):
    """Adds the numbers that aren't as usual. Those that are, are left to the game, which has them more exactly."""
    usual = _starts(one.type, one.breaks_like)
    for key, field in fields.items():
        number = round(getattr(one, field), 5)
        if number != usual[field]:
            made[key] = number


def write(scene):
    """Brings the custom property of the scene up to date."""
    if scene.library or not of_scene(scene):
        return  # What somebody typed in there by hand stays.
    made = {one.name: describe(one) for one in of_scene(scene)}
    now = scene.get(SUBSTANCES)
    if not hasattr(now, "to_dict") or now.to_dict() != made:
        scene[SUBSTANCES] = made


def bring_up_to_date(scene):
    """Moves what files of older versions say to where it is now."""
    global _quiet
    old = [one for one in of_scene(scene) if one.is_property_set("surface")] if not scene.library else []
    _quiet = True
    try:
        for one in old:
            one.outside_surface, one.inside_surface = settings.read_styles({"surface": one.surface})
            one.property_unset("surface")
        for one in of_scene(scene) if not scene.library else ():
            if not one.known_type:
                _add_type(one)
    finally:
        _quiet = False
    # Also for objects from before SDFify 1.15, which don't know yet which materials they got from it.
    if of_scene(scene) and not scene.library:
        update(scene)


def _add_type(one):
    """For a substance from before there were types. What makes it soft was only passed on then, in `others`."""
    others = json.loads(one.others) if one.others else {}
    flammable = one.flammable if one.is_property_set("flammable") else None
    known = _fill_new(one, others, one.outside)
    if flammable is not None:
        one.flammable = flammable
    if one.type != "rigid" and round(one.density, 5) == USUAL[one.breaks_like].density:
        # It wasn't exported, and the game takes that of water then.
        one.density = _starts(one.type, one.breaks_like)["density"]
    others = {key: value for key, value in others.items() if key not in known}
    one.others = json.dumps(others) if others else ""


def update(scene):
    """After a change: tells the game, and shows it on all objects."""
    write(scene)
    for thing in scene.objects:
        one = of(thing, scene) if SUBSTANCE in thing and not thing.library else None
        if one:
            show(thing, one)


def show(thing, one):
    """Makes an object look like its substance, except for materials of its own."""
    show_outside(thing, one)
    strings.show(thing, one)
    modifier = settings.modifier(thing)
    if modifier:
        changed = settings.show_styles(modifier, one.outside_surface, one.inside_surface)
        own = has_own_inside(thing, one)
        inside = settings.setting(modifier, "Inside Material")
        if not own and inside.value != one.inside:
            inside.value = one.inside
            changed = True
        _remember(thing, settings.GIVEN_INSIDE, None if own else one.inside)
        if changed:
            thing.update_tag()


def show_outside(thing, one):
    if one.outside:
        own = has_own_outside(thing, one)
        if not own:
            dress(thing, one.outside)
        _remember(thing, settings.GIVEN_OUTSIDE, None if own else one.outside)


def _remember(thing, field, material):
    if getattr(thing, field) != material:
        setattr(thing, field, material)


def has_own_outside(thing, one):
    """Whether somebody picked a material for an object, so that it doesn't have that of its substance."""
    return any(slot.material and slot.material not in (getattr(thing, settings.GIVEN_OUTSIDE), one.outside)
               for slot in thing.material_slots)


def has_own_inside(thing, one):
    """The same for the inside."""
    modifier = settings.modifier(thing)
    inside = settings.setting(modifier, "Inside Material").value if modifier else None
    return bool(inside) and inside not in (getattr(thing, settings.GIVEN_INSIDE), one.inside)


def drop_own(thing, one, inside):
    """Gives an object the material of its substance again, outside or inside."""
    modifier = settings.modifier(thing)
    if not inside and one.outside:
        dress(thing, one.outside)
    elif inside and modifier:
        settings.setting(modifier, "Inside Material").value = one.inside
        thing.update_tag()
    show(thing, one)
    settings.write(thing)


def keep_up(thing, scene):
    """After a change to an object. A material that was taken away makes room for that of the substance."""
    one = of(thing, scene) if SUBSTANCE in thing and not thing.library else None
    if one:
        show(thing, one)


def is_door(thing):
    """Whether it is a collider on a hinge. It has a substance, which says how heavy it is, but can't be carved."""
    return "hinge" in thing and not settings.is_carvable(thing)


def dress(thing, material):
    """Gives an object this material and no other. Others that share its mesh keep theirs."""
    slots = thing.material_slots
    if len(slots) and all(slot.material == material for slot in slots):
        return
    if not len(slots):
        thing.data.materials.append(None)
    for slot in thing.material_slots:
        if thing.data.users > 1:
            slot.link = "OBJECT"
        slot.material = material


def give(thing, one):
    """Makes an object of a substance. What it had set for itself goes, except for its materials."""
    own = settings.BEHAVIOUR + settings.ONLY_IN_FILES + (strings.KEYS if strings.is_string(thing) else ())
    for key in own:
        if key in thing:
            del thing[key]
    thing[SUBSTANCE] = one.name
    show(thing, one)
    settings.write(thing)


def take(thing):
    """An object without a substance is up to its materials again."""
    if SUBSTANCE in thing:
        del thing[SUBSTANCE]
    strings.show(thing, None)
    one = settings.modifier(thing)
    if one:
        for switch, _ in settings.NUMBERS.values():
            settings.setting(one, switch).value = False
        settings.show_styles(one, *settings.read_styles({}))
        if not settings.own_inside(thing, one):
            settings.setting(one, "Inside Material").value = None
        _remember(thing, settings.GIVEN_INSIDE, None)
        thing.update_tag()
        settings.write(thing)


def merge(scene, found, things, material_of):
    """Adds the substances of a level that was opened. One that differs from what the scene has under its name gets
    another name, also in the objects that came with it. `material_of` finds a material by its name in the file.
    Returns those that are used now."""
    names, used = {}, []
    for name, values in found.items():
        if not isinstance(values, dict):
            continue
        outside, inside = (material_of(values.get(key), values.get(color)) for key, color in (
            ("material", None), ("inside_material", "inside_color")))
        used.append(ensure(scene, name, values, outside, inside).name)
        names[name.strip().lower()] = used[-1]
    for thing in things:
        new = names.get(str(thing.get(SUBSTANCE, "")).strip().lower())
        if new:
            thing[SUBSTANCE] = new
    return [named(scene, name) for name in used]


def register():
    bpy.utils.register_class(SDFIFY_PG_substance)
    setattr(bpy.types.Scene, FIELD, CollectionProperty(type=SDFIFY_PG_substance))
    setattr(bpy.types.Scene, INDEX, IntProperty(name="Substance", options={"HIDDEN"}))


def unregister():
    delattr(bpy.types.Scene, INDEX)
    delattr(bpy.types.Scene, FIELD)
    bpy.utils.unregister_class(SDFIFY_PG_substance)
