"""Finds what would go wrong with an object in the game, before it is exported."""

import math

import bmesh
import bpy
from mathutils import Vector
from mathutils.bvhtree import BVHTree

from . import bake, components, holes, names, settings, strings, substances

# As in crates/sdfengine-core/src/level.rs.
MAX_POINTS = 4_000_000
MAX_SIDE = 500.0
# Faces to measure the thickness at. More would only take longer.
SAMPLES = 4000


def original(thing, context):
    """The object's mesh in metres along its own axes, with all its modifiers but SDFify."""
    one = settings.modifier(thing) or strings.modifier(thing)
    shown = one.show_viewport if one else False
    if shown:
        one.show_viewport = False
    try:
        # The changes above only count once this has run.
        context.view_layer.update()
        seen = thing.evaluated_get(context.evaluated_depsgraph_get())
        mesh = seen.to_mesh()
        made = bmesh.new()
        made.from_mesh(mesh)
        seen.to_mesh_clear()
    finally:
        if shown:
            one.show_viewport = True
    scale = thing.matrix_world.to_scale()
    for corner in made.verts:
        corner.co = Vector(abs(s) * c for s, c in zip(scale, corner.co))
    made.normal_update()
    return made


def bounds(mesh):
    corners = [corner.co for corner in mesh.verts]
    low = Vector(min(c[axis] for c in corners) for axis in range(3))
    high = Vector(max(c[axis] for c in corners) for axis in range(3))
    return low, high


def nice_cell_size(size):
    """A cell size that suits something this big: about 40 cells along its longest side."""
    ideal = max(size) / 40
    steps = (0.01, 0.02, 0.025, 0.05, 0.1, 0.125, 0.2, 0.25, 0.5)
    return min(steps, key=lambda step: abs(math.log(step / max(ideal, 1e-4))))


def grid_size(low, high, cell):
    """How many cells there are along each axis."""
    return [max(2, math.ceil(b / cell - 0.002) - math.floor(a / cell + 0.002))
            for a, b in zip(low, high)]


def shape_of(mesh):
    """Whether it is a plain box or an upright cylinder, for which the game has exact shapes. These are
    the same tests as in the game."""
    low, high = bounds(mesh)
    size = high - low
    whole = size.x * size.y * size.z
    if whole <= 0:
        return "mesh"
    filled = abs(mesh.calc_volume(signed=True)) / whole
    if abs(filled - 1) < 0.001:
        return "cuboid"
    # A cone frustum or a prism could have the same volume, so all corners have to be on the rim too.
    middle, radius = (low + high) / 2, size.x / 2
    on_rim = all(abs(math.hypot(v.co.x - middle.x, v.co.y - middle.y) / radius - 1) < 0.02
                 and min(abs(v.co.z - low.z), abs(v.co.z - high.z)) < 1e-3 * size.z
                 or math.hypot(v.co.x - middle.x, v.co.y - middle.y) < 1e-3 * radius
                 for v in mesh.verts)
    round_enough = abs(filled / (math.pi / 4) - 1) < 0.05 and abs(size.x / size.y - 1) < 0.03
    return "cylinder" if on_rim and round_enough else "mesh"


def thin_share(mesh, cell):
    """The share of the surface with less than two cells of material behind it, and the thickness that
    all but the thinnest twentieth has. Splits the mesh into triangles, because the middle of a bent
    face isn't on it."""
    bmesh.ops.triangulate(mesh, faces=mesh.faces[:])
    tree = BVHTree.FromBMesh(mesh)
    faces = [face for face in mesh.faces if face.calc_area() > 0]
    found = []
    for face in faces[::max(1, len(faces) // SAMPLES)]:
        middle = face.calc_center_median()
        start = middle - face.normal * 1e-4
        _, _, _, thickness = tree.ray_cast(start, -face.normal)
        if thickness is not None:
            found.append((thickness, face.calc_area()))
    total = sum(area for _, area in found)
    if not total:
        return 0.0, None
    thin = sum(area for thickness, area in found if thickness < 2 * cell * 0.999) / total
    passed, typical = 0.0, None
    for thickness, area in sorted(found):
        passed += area
        if passed >= 0.05 * total:
            typical = thickness
            break
    return thin, typical


def check(thing, context):
    """Lines to show, each with whether it is a problem."""
    if thing.type != "MESH":
        return [(True, "Not a mesh. Convert it to one first")]
    mesh = original(thing, context)
    try:
        return list(find(thing, mesh))
    finally:
        mesh.free()


def _substance(thing):
    """Whether its substance is there, and what it doesn't leave up to that."""
    name = thing.get(settings.SUBSTANCE)
    if name is None:
        return
    if not substances.of(thing, bpy.context.scene) and str(name).lower() not in substances.KINDS:
        yield True, f"The scene has no substance {name}. Pick another"
    # A material of its own is nothing special. The panel shows it.
    own = [key for key in settings.BEHAVIOUR + settings.ONLY_IN_FILES
           if key in thing and key not in settings.INSIDE_KEYS]
    made_of = substances.of(thing, bpy.context.scene)
    if made_of and not substances.fits(thing, made_of):
        yield True, (f"{made_of.name} is for strings, which are objects made of edges only"
                     if made_of.type == "string" else f"{made_of.name} isn't a String. Pick one that is")
    if own:
        yield False, (f"Its own {', '.join(own)} counts for more than its substance. Give it the substance "
                      "again to change that")


def find_string(thing, mesh):
    """The same as `find` for strings."""
    if mesh.faces:
        yield True, "It has faces. In Edit Mode, press X and choose Only Faces"
    if not mesh.edges:
        yield True, "It has no edges"
        return
    context = bpy.context
    yield from _substance(thing)
    places = [thing.matrix_world @ corner.co for corner in thing.data.vertices]
    others = [one for one in context.scene.objects if one != thing and strings.is_string(one)]
    held = strings.held(places, others, context.evaluated_depsgraph_get())
    count = [0] * len(places)
    for edge in thing.data.edges:
        for n in edge.vertices:
            count[n] += 1
    ends = [n for n in range(len(places)) if count[n] == 1]
    loose = sum(not held[n] for n in ends)
    if not any(held):
        yield True, "Nothing holds it, so it falls. Move an end to within 5 cm of something solid"
    elif loose:
        yield False, f"{loose} of its {len(ends)} loose ends hang free"
    if any(bake.baked_by(slot.material) for slot in thing.material_slots):
        yield True, "Threads are of one colour. Use a material without other nodes"
    yield False, f"Threads: {len(thing.data.edges)}"


def find(thing, mesh):
    if names.is_string(thing.name):
        yield from find_string(thing, mesh)
        return
    if not mesh.faces:
        yield True, "It has no faces"
        return
    cell = settings.cell_size(thing, bpy.context.scene)
    yield from _substance(thing)
    shape = names.carvable_shape(thing.name)
    low, high = bounds(mesh)

    cells = grid_size(low, high, cell)
    points = math.prod(n + 1 for n in cells)
    # Two bytes for each on the graphics chip, and four in main memory.
    yield False, f"{cells[0]} x {cells[1]} x {cells[2]} cells, {points * 6 / 1e6:.1f} MB"
    size = [(b - a) for a, b in zip(low, high)]
    if math.prod(size) / cell ** 3 > MAX_POINTS:
        finest = (math.prod(size) / MAX_POINTS) ** (1 / 3)
        yield True, f"Too many cells. The game will use {finest:.2f} m instead"
    if max(size) > MAX_SIDE:
        yield True, "Longer than 500 m, so it can't be carved"

    if shape in ("cuboid", "cylinder"):
        if shape != shape_of(mesh):
            yield True, f"Named a {shape}, but it isn't one. Was its rotation applied?"
    else:
        gaps = sum(1 for edge in mesh.edges if len(edge.link_faces) != 2)
        if gaps:
            yield True, f"Not closed: {gaps} edges without exactly two faces. Small gaps get mended"
        if mesh.calc_volume(signed=True) < 0 and not gaps:
            yield False, "Its normals point inwards. The game copes with that"
        thin, typical = thin_share(mesh, cell)
        if thin > 0.05:
            advice = f". Try cells of {typical / 2:.2g} m" if typical and typical / 2 >= 0.01 else ""
            yield True, f"{thin:.0%} of it is thinner than two cells and may vanish{advice}"
    if holes.makes_room(thing):
        scene = bpy.context.scene
        # A component does nothing itself, so what its instances cut counts.
        idle = thing in components.of_scene(scene)
        cutters = components.instances(scene, thing) + ([] if idle else [thing])
        objects, empties = holes.touched(cutters)
        hidden, copies = holes.hidden_by_copying(cutters)
        if not objects and not empties:
            yield True, "It doesn't overlap anything carvable, so it makes no hole"
        elif hidden or copies:
            yield True, ("Some of what it cuts are copies, which can't show the hole here. The game cuts "
                         f"them anyway. Press Show in Copies ({len(hidden) + len(copies)})")
    if names.use(thing.name) == "hole":
        return  # Its materials don't show.
    if any(bake.baked_by(slot.material) for slot in thing.material_slots):
        yield False, "Its material has nodes that a GLB can't store. The export bakes them into images"
    if len({slot.material for slot in thing.material_slots}) > 1:
        yield False, "Several materials: the game uses the one that covers the most"
