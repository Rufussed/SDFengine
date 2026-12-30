"""Substances: named sets of properties that say how something behaves, and which materials it has.

They work like materials in Blender. Many objects can share one, and a change to it changes all of them. The scene
holds them, in its field `sdfengine_substances`. An object says which one it is made of in its custom property
`substance`. Materials that somebody picked for an object count for more than those of its substance.

The game reads them from the custom property `substances` of the scene, which `write` keeps up to date. There, each has
the same keys as the custom properties of objects (`crates/sdfengine-core/src/own_substances.rs`).

To add a property, add a field to SDFIFY_PG_substance, and its key to `describe` and `_fill`.
"""

import json
from typing import NamedTuple

import bpy
from bpy.props import (
    BoolProperty, CollectionProperty, EnumProperty, FloatProperty, IntProperty, PointerProperty, StringProperty)

from . import materials, nodes, settings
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


USUAL = {
    "concrete": Usual(14000.0, 0.4, 2.38, "Lumps and dust. Weak when it is bent or pulled"),
    "glass": Usual(350.0, 0.7, 2.38, "Jagged teeth and shards. It can't carry a building, unless it is very thick"),
    "wood": Usual(5000.0, 0.5, 0.71, "Upright splinters"),
    "iron": Usual(100000.0, 0.0, 7.62, "Smooth cuts"),
}
# Stone only looks different.
KINDS = ("concrete", "stone", "glass", "wood", "iron")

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


class SDFIFY_PG_substance(bpy.types.PropertyGroup):
    name: StringProperty(name="Name", update=_renamed)
    known_as: StringProperty(options={"HIDDEN"})  # The name that objects have.
    breaks_like: EnumProperty(
        name="Breaks Like", update=_changed,
        description="What cuts and breaks look like, and whether dust or shards fly",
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


def _fill(one, values, outside, inside):
    """Sets everything but the name, from the keys that the game reads. What isn't there is as usual."""
    kind = str(values.get("breaks_like") or (outside and materials.kind_of(outside.name))).lower()
    one.breaks_like = usual_of(kind)
    usual = USUAL[one.breaks_like]

    def number(key, default):
        value = values.get(key)
        return float(value) if isinstance(value, (int, float)) else default

    one.strength = number("strength", usual.strength)
    one.crumble = number("crumble", usual.crumble)
    one.density = number("density", usual.density)
    one.loose = "friction" in values
    one.friction = number("friction", 0.6)
    one.outside_surface, one.inside_surface = settings.read_styles(values)
    one.outside, one.inside = outside, inside
    known = {"breaks_like", "strength", "crumble", "density", "friction", "surface", "inside_surface", "material",
             "inside_material", "inside_color"}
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


def add_usual(scene, kind):
    """One that is like those of the game, to start from."""
    usual = USUAL[usual_of(kind)]
    values = {"breaks_like": usual_of(kind), **usual._asdict()}
    del values["breaks"]
    return add(scene, kind.title(), values, materials.get(kind), materials.get(kind, inside=True))


def add_like(scene, thing):
    """One that behaves as an object does now."""
    outside = thing.active_material
    one = settings.modifier(thing)
    values = {key: value for key, value in settings.wanted(thing, one).items() if key in settings.BEHAVIOUR}
    values.update({key: thing[key] for key in ("breaks_like", "density") if key in thing})
    name = outside.name.split(".")[0] if outside else "substance"
    return add(scene, name.title(), values, outside, settings.setting(one, "Inside Material").value)


def copy(scene, one, thing=None):
    """Another like it. With the materials of an object, if there is one."""
    # All of it is read before `add`, after which Blender can have `one` in another place.
    outside, inside = one.outside, one.inside
    values = {key: value for key, value in describe(one).items() if key not in settings.INSIDE_KEYS}
    if thing:
        modifier = settings.modifier(thing)
        outside = thing.active_material or outside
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
    made.update(breaks_like=one.breaks_like, surface=one.outside_surface, inside_surface=one.inside_surface)
    # Numbers that are as usual are left to the game, which has them more exactly.
    usual = USUAL[one.breaks_like]
    for key in ("strength", "crumble", "density"):
        number = round(getattr(one, key), 5)
        if number != getattr(usual, key):
            made[key] = number
    if one.loose:
        made["friction"] = round(one.friction, 5)
    if one.outside:
        made["material"] = one.outside.name  # Only for opening the level in Blender again.
    if one.inside:
        made.update(settings.inside_keys(one.inside))
    return made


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
    finally:
        _quiet = False
    # Also for objects from before SDFify 1.15, which don't know yet which materials they got from it.
    if of_scene(scene) and not scene.library:
        update(scene)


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
    for key in settings.BEHAVIOUR + settings.ONLY_IN_FILES:
        if key in thing:
            del thing[key]
    thing[SUBSTANCE] = one.name
    show(thing, one)
    settings.write(thing)


def take(thing):
    """An object without a substance is up to its materials again."""
    if SUBSTANCE in thing:
        del thing[SUBSTANCE]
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
