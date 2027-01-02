"""Bakes materials that a GLB can't carry, while the scene is exported for the game.

Carvable objects have no texture mapping in the game, which lays images on by position. So their
materials, and those for their insides, become tiles that repeat without seams. Everything else gets
images on its own texture mapping. The game's own concrete, glass and stone are left alone.

The baking itself is in the folder baking, which is that of the addon GLB Baker.
"""

from contextlib import contextmanager

import bpy

from . import materials, names, settings, substances
from .baking import models, portable, tiles


def baked_by(material):
    """Why a material will be baked, or None if it won't."""
    if not material or materials.pattern_node(material):
        return None
    return portable.trouble(material)


def _is_seen(thing):
    """Holes, fluids and invisible colliders have materials that nobody sees. Of strings, only the colour is."""
    return not (names.use(thing.name) == "hole" or names.water_role(thing.name) or names.is_string(thing.name)
                or "col" in names.words(thing.name))


def _users(things):
    """For each material to bake into a tile: the biggest object that shows it, and whether only inside."""
    found = {}
    for thing in things:
        one = settings.modifier(thing)
        if one and settings.SUBSTANCE not in thing:
            inner = settings.setting(one, "Inside Material").value
        else:
            inner = bpy.data.materials.get(materials.inside_name(thing) or "")
        size = thing.dimensions.x * thing.dimensions.y * thing.dimensions.z
        shown = [(slot.material, False) for slot in thing.material_slots]
        for material, inside in [*shown, (inner, True)]:
            if baked_by(material):
                rank = (not inside, size)
                if material not in found or rank > found[material][0]:
                    found[material] = (rank, thing)
    return {material: (thing, not outside) for material, ((outside, _), thing) in found.items()}


@contextmanager
def for_export(things, tile_size=4.0, pixels=512, tell=None):
    """The scene has baked materials for as long as this lasts. Gives lines for the user."""
    substances.write(bpy.context.scene)
    seen = [thing for thing in things if thing.type == "MESH" and thing.data.vertices and _is_seen(thing)]
    carvable = [thing for thing in seen if settings.is_carvable(thing)]
    ordinary = [thing for thing in seen if not settings.is_carvable(thing)]
    results, notes = models.bake(
        ordinary, size=pixels, storage="SMALL", skip=lambda material: not baked_by(material))
    made = []
    try:
        users = _users(carvable)
        for count, (material, (thing, inside)) in enumerate(users.items()):
            if tell:
                tell(count, len(users))
            # A material can ask for a size of its own.
            own = material.get("tile_size")
            size = own if isinstance(own, (int, float)) and own > 0 else tile_size
            made.append((tiles.bake(material, thing, size, pixels, inside=inside), material))
            notes += [f"{material.name} {line}" for line in portable.warnings(material)]
        with models.in_place(results, made), _replaced(made):
            yield notes
    finally:
        models.discard(results)
        models.remove_materials([new for new, _ in made])
        # The names of materials went into the custom properties.
        for thing in carvable:
            settings.write(thing)
        substances.write(bpy.context.scene)


@contextmanager
def _replaced(pairs):
    """The tiles take the place of the originals everywhere, also as Inside Material."""
    try:
        for new, original in pairs:
            original.user_remap(new)
        yield
    finally:
        for new, original in pairs:
            new.user_remap(original)
