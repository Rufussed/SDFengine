"""Bakes ordinary models: each object gets images that fit its own texture mapping."""

from contextlib import contextmanager

import bpy
import numpy as np

from . import portable
from .bench import UV_NAME, Bench
from .channels import Channels, to_bake
from .finish import Baked

# How far the images go on past the edges of each part, so that no gaps show from far away.
MARGIN = 1 / 128


class Result:
    """What came out for one object."""

    def __init__(self, thing, mesh, applied, materials):
        self.thing, self.mesh = thing, mesh
        self.applied = applied  # Whether the modifiers are part of the mesh.
        self.materials = materials  # Each new material, with the one that it was made from.


def bake(things, size=1024, storage="MIXED", samples=8, reuse_uv=True, apply_modifiers=True, skip=None, tell=None):
    """Bakes the materials of these objects that a GLB can't carry. Returns a list of Results, with new
    meshes that have new materials, and lines for the user. The objects themselves don't change.

    `skip(material)` leaves out more materials. `tell(done, total)` hears how far it is.
    """
    notes, jobs = [], {}
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for thing in things:
        wanted = [slot.material for slot in thing.material_slots if needs_baking(slot.material, skip)]
        if not wanted:
            continue
        if thing.type != "MESH":
            notes.append(f"{thing.name} is a {thing.type.lower()}, not a mesh. Convert it to a mesh to bake it")
        elif thing.library or thing.override_library:
            notes.append(f"{thing.name} is linked from another file, so it can't be baked here")
        else:
            jobs.setdefault(_same(thing, wanted), []).append(thing)
    results = []
    if not jobs:
        return results, notes
    prepared = [(copies, *_mesh_of(copies[0], depsgraph, apply_modifiers)) for copies in jobs.values()]
    with Bench(samples) as bench:
        for count, (copies, mesh, applied) in enumerate(prepared):
            if tell:
                tell(count, len(prepared))
            made = _bake_one(bench, copies[0], mesh, size, storage, reuse_uv, skip)
            results += [Result(thing, mesh, applied, made) for thing in copies]
    for material in {m for thing in things for m in _materials(thing) if needs_baking(m, skip)}:
        notes += [f"{material.name} {line}" for line in portable.warnings(material)]
    return results, notes


def with_copied(things):
    """These objects, and those in the collections that they are copies of."""
    found, waiting = {}, list(things)
    while waiting:
        thing = waiting.pop()
        if thing not in found:
            found[thing] = True
            if thing.instance_collection:
                waiting += thing.instance_collection.all_objects
    return list(found)


def needs_baking(material, skip=None):
    return bool(portable.trouble(material)) and not (skip and skip(material))


def _materials(thing):
    return [slot.material for slot in thing.material_slots]


def _same(thing, wanted):
    """Objects with the same key look the same, so they can share what is baked."""
    if thing.modifiers or any(portable.differs_by_object(material) for material in wanted):
        return thing
    bumpy = any(portable.has_bumps(material) for material in wanted)
    size = tuple(round(length, 4) for length in thing.matrix_world.to_scale()) if bumpy else None
    return (thing.data, size, *_materials(thing))


def _mesh_of(thing, depsgraph, apply_modifiers):
    """A copy of the mesh, with the modifiers in it if that is possible."""
    bends = thing.data.shape_keys or any(one.type == "ARMATURE" and one.show_viewport for one in thing.modifiers)
    if bends or not apply_modifiers:
        # It has to stay able to move.
        mesh = thing.data.copy()
    else:
        mesh = bpy.data.meshes.new_from_object(
            thing.evaluated_get(depsgraph), preserve_all_data_layers=True, depsgraph=depsgraph)
    # Patterns can be measured from the box around the original.
    where, size = thing.data.texspace_location.copy(), thing.data.texspace_size.copy()
    mesh.use_auto_texspace = False
    mesh.texspace_location, mesh.texspace_size = where, size
    mesh.name = f"{thing.data.name} baked"
    # Materials can belong to the object instead of the mesh.
    for index, material in enumerate(_materials(thing)):
        if index < len(mesh.materials):
            mesh.materials[index] = material
        else:
            mesh.materials.append(material)
    return mesh, not bends and apply_modifiers


def _bake_one(bench, original, mesh, size, storage, reuse_uv, skip):
    """Gives the mesh its new materials, and returns those with what they were made from."""
    slots = np.zeros(len(mesh.polygons), np.int32)
    mesh.polygons.foreach_get("material_index", slots)
    slots = np.minimum(slots, max(len(mesh.materials) - 1, 0))
    wanted = [needs_baking(material, skip) for material in mesh.materials]
    in_use = [want and bool((slots == index).any()) for index, want in enumerate(wanted)]
    if not any(in_use):
        return []
    thing = bench.put(mesh, original)
    baked_faces = np.array(in_use)[slots]
    shown = next((layer.name for layer in mesh.uv_layers if layer.active_render), None)
    uv_name = _mapping(thing, baked_faces, reuse_uv, original.matrix_world.to_scale())

    # Slots that stay as they are get an empty stand-in, because Blender wants an image in every slot.
    empty = bpy.data.materials.new("not baked")
    slot_channels = [Channels(material if use else empty) for material, use in zip(mesh.materials, in_use)]
    made = []
    try:
        chosen = [one for one, use in zip(slot_channels, in_use) if use]
        margin = max(2, round(size * MARGIN))
        covered = None
        pixels = {key: bench.bake(thing, slot_channels, key, size, margin=margin)[0] for key in to_bake(chosen)}
        if pixels:
            _, covered = bench.bake(thing, slot_channels, "alpha", size, margin=0)
        baked = Baked(original.name, pixels, covered, storage)
        uv = np.empty(len(mesh.loops) * 2, np.float32)
        mesh.uv_layers[uv_name].uv.foreach_get("vector", uv)
        for index, (one, use) in enumerate(zip(slot_channels, in_use)):
            if use:
                shares = pixels and len(chosen) > 1
                where = _covered_by(mesh, uv.reshape(-1, 2), slots == index, covered) if shares else None
                made.append((baked.material(one, where, uv_name), mesh.materials[index]))
                mesh.materials[index] = made[-1][0]
    finally:
        for one in slot_channels:
            one.free()
        bpy.data.materials.remove(empty)
    if uv_name != UV_NAME:
        mesh.uv_layers.remove(mesh.uv_layers[UV_NAME])
    elif all(use or not (slots == index).any() for index, use in enumerate(in_use)):
        # Nothing uses the old ones any more, and some programs only look at the first.
        for name in [layer.name for layer in mesh.uv_layers if layer.name != UV_NAME]:
            mesh.uv_layers.remove(mesh.uv_layers[name])
        shown = UV_NAME
    if shown and shown in mesh.uv_layers:
        mesh.uv_layers[shown].active_render = True
        mesh.uv_layers.active = mesh.uv_layers[shown]
    return made


def _covered_by(mesh, uv, faces, covered):
    """The part of the images that some faces are on. Looks at the corners and middles of triangles, so it
    can miss a few pixels, but it is only used to see whether they differ."""
    mesh.calc_loop_triangles()
    count = len(mesh.loop_triangles)
    corners, owner = np.empty(count * 3, np.int32), np.empty(count, np.int32)
    mesh.loop_triangles.foreach_get("loops", corners)
    mesh.loop_triangles.foreach_get("polygon_index", owner)
    corners = uv[corners.reshape(-1, 3)[faces[owner]]]
    height, width = covered.shape
    where = np.zeros_like(covered)
    steps = 24 if count < 5_000 else 8 if count < 100_000 else 3
    for a in range(steps + 1):
        for b in range(steps + 1 - a):
            share = np.array((a, b, steps - a - b), np.float32) / steps
            x, y = np.einsum("tcd,c->td", corners, share).T
            where[np.clip((y * height).astype(int), 0, height - 1), np.clip((x * width).astype(int), 0, width - 1)] = 1
    return where & covered


# Texture mapping.

def _mapping(thing, faces, reuse, scale):
    """Finds or makes a mapping where no two of these faces share a place. Returns its name."""
    mesh = thing.data
    shown = next((layer for layer in mesh.uv_layers if layer.active_render), None)
    if UV_NAME in mesh.uv_layers:
        mesh.uv_layers.remove(mesh.uv_layers[UV_NAME])
    shown_name = shown.name if shown else None
    if shown_name and len(mesh.uv_layers) >= 8:
        spare = next(layer.name for layer in mesh.uv_layers if layer.name != shown_name)
        mesh.uv_layers.remove(mesh.uv_layers[spare])
    mesh.uv_layers.new(name=UV_NAME)
    own = None
    if shown_name and reuse and _is_unwrapped(thing, faces, shown_name):
        own = shown_name
        _copy_uv(mesh, own, mesh, UV_NAME)
    else:
        _unwrap(thing, faces, scale)
    # Faces that aren't baked must not draw over the others.
    uv = np.empty(len(mesh.loops) * 2, np.float32)
    mesh.uv_layers[UV_NAME].uv.foreach_get("vector", uv)
    uv = uv.reshape(-1, 2)
    uv[~faces[_faces_of_loops(mesh)]] = 0
    mesh.uv_layers[UV_NAME].uv.foreach_set("vector", uv.ravel())
    if shown_name:
        mesh.uv_layers[shown_name].active_render = True
    return own or UV_NAME


def _faces_of_loops(mesh):
    sizes = np.empty(len(mesh.polygons), np.int32)
    mesh.polygons.foreach_get("loop_total", sizes)
    return np.repeat(np.arange(len(sizes)), sizes)


def _copy_uv(source, source_name, target, target_name):
    uv = np.empty(len(source.loops) * 2, np.float32)
    source.uv_layers[source_name].uv.foreach_get("vector", uv)
    target.uv_layers[target_name].uv.foreach_set("vector", uv)


@contextmanager
def _editing(thing, faces, layer):
    """Edit Mode with only these faces visible and selected."""
    mesh = thing.data
    mesh.uv_layers.active = mesh.uv_layers[layer]
    mesh.polygons.foreach_set("hide", ~faces)
    bpy.ops.object.mode_set(mode="EDIT")
    try:
        bpy.context.tool_settings.mesh_select_mode = (False, False, True)
        bpy.ops.mesh.select_all(action="SELECT")
        yield
    finally:
        bpy.ops.object.mode_set(mode="OBJECT")
        mesh.polygons.foreach_set("hide", np.zeros(len(mesh.polygons), bool))
        mesh.vertices.foreach_set("hide", np.zeros(len(mesh.vertices), bool))
        mesh.edges.foreach_set("hide", np.zeros(len(mesh.edges), bool))


def _is_unwrapped(thing, faces, name):
    """Whether a mapping is inside the image and has no parts on top of each other."""
    import bmesh

    mesh = thing.data
    uv = np.empty(len(mesh.loops) * 2, np.float32)
    mesh.uv_layers[name].uv.foreach_get("vector", uv)
    own = uv.reshape(-1, 2)[faces[_faces_of_loops(mesh)]]
    if own.min() < -1e-4 or own.max() > 1 + 1e-4:
        return False
    mesh.calc_loop_triangles()
    corners, owner = np.empty(len(mesh.loop_triangles) * 3, np.int32), np.empty(len(mesh.loop_triangles), np.int32)
    mesh.loop_triangles.foreach_get("loops", corners)
    mesh.loop_triangles.foreach_get("polygon_index", owner)
    a, b, c = uv.reshape(-1, 2)[corners.reshape(-1, 3)[faces[owner]]].transpose(1, 0, 2)
    areas = np.abs((b - a)[:, 0] * (c - a)[:, 1] - (b - a)[:, 1] * (c - a)[:, 0]) / 2
    # Squashed faces have no place in the image, and tiny layouts would look blurred.
    if (areas < 1e-10).mean() > 0.01 or areas.sum() < 0.1:
        return False
    with _editing(thing, faces, name):
        bpy.ops.uv.select_all(action="DESELECT")
        bpy.ops.uv.select_overlap()
        edited = bmesh.from_edit_mesh(mesh)
        return not any(loop.uv_select_vert for face in edited.faces if not face.hide for loop in face.loops)


def _unwrap(thing, faces, scale):
    mesh = thing.data
    # In its real proportions, so that stretched objects get even detail.
    before = np.empty(len(mesh.vertices) * 3, np.float32)
    mesh.vertices.foreach_get("co", before)
    real = before.reshape(-1, 3) * np.array(scale, np.float32)
    mesh.vertices.foreach_set("co", real.ravel())
    try:
        with _editing(thing, faces, UV_NAME):
            bpy.ops.uv.smart_project(
                angle_limit=1.15, margin_method="FRACTION", island_margin=MARGIN, correct_aspect=False)
    finally:
        mesh.vertices.foreach_set("co", before)
        mesh.update()


# Using the results.

@contextmanager
def named_as_original(pairs):
    """New materials have the names of the originals for as long as this lasts. `pairs` are (new, original).
    If several were made from one, the others get a number."""
    pairs = list(dict.fromkeys(pairs))
    before = [(one, one.name) for pair in pairs for one in reversed(pair)]
    originals = {original: original.name for _, original in pairs}
    try:
        for original, name in originals.items():
            original.name = f"{name} (original)"
        for new, original in pairs:
            new.name = originals[original]
        yield
    finally:
        for new, _ in pairs:
            new.name = "baked"
        for one, name in before:
            one.name = name


@contextmanager
def in_place(results, more=()):
    """The objects have their baked meshes for as long as this lasts, for an export. `more` has pairs of
    other new materials and their originals, which get the names first."""
    with named_as_original([*more, *(pair for one in results for pair in one.materials)]), _swapped(results):
        yield


@contextmanager
def _swapped(results):
    before = []
    try:
        for one in results:
            thing = one.thing
            before.append((thing, thing.data, [(slot.link, slot.material) for slot in thing.material_slots], [
                (m, m.show_viewport) for m in thing.modifiers]))
            for slot in thing.material_slots:
                slot.link = "DATA"
            thing.data = one.mesh
            if one.applied:
                for modifier in thing.modifiers:
                    modifier.show_viewport = False
        bpy.context.view_layer.update()
        yield
    finally:
        for thing, mesh, slots, modifiers in reversed(before):
            thing.data = mesh
            for slot, (link, material) in zip(thing.material_slots, slots):
                slot.link = link
                if link == "OBJECT":
                    slot.material = material
            for modifier, shown in modifiers:
                modifier.show_viewport = shown
        bpy.context.view_layer.update()


def copies(results):
    """Baked copies next to the originals, in a collection of their own."""
    collection = bpy.data.collections.new("Baked")
    bpy.context.scene.collection.children.link(collection)
    made = []
    for one in results:
        thing = one.thing.copy()
        for slot in thing.material_slots:
            slot.link = "DATA"
        thing.data = one.mesh
        if one.applied:
            thing.modifiers.clear()
        thing.name = f"{one.thing.name} baked"
        collection.objects.link(thing)
        made.append(thing)
    return made


def discard(results):
    """Removes everything that was made, after an export."""
    # The exporter leaves some of it marked as used, so this doesn't ask.
    for mesh in {one.mesh for one in results}:
        bpy.data.meshes.remove(mesh)
    remove_materials({new for one in results for new, _ in one.materials})


def remove_materials(materials):
    """Removes baked materials with their images."""
    images = set()
    for material in materials:
        images |= {node.image for node in material.node_tree.nodes if node.type == "TEX_IMAGE" and node.image}
        bpy.data.materials.remove(material)
    for image in images:
        bpy.data.images.remove(image)
