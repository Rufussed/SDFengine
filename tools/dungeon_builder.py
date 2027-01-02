"""Generate a hexagonal field of rock columns and matching floor tiles, enemies to put there, and humans to move by bones."""
bl_info = {
    "name": "DungeonBuilder",
    "author": "SDFengine",
    "version": (1, 8, 0),
    "blender": (5, 0, 0),
    "location": "3D View > Sidebar > DungeonBuilder",
    "category": "Add Mesh",
}

import json
import math
import random

import bmesh
import bpy
import numpy as np
from bpy.props import CollectionProperty, EnumProperty, StringProperty, BoolProperty, FloatProperty, IntProperty, PointerProperty
from bpy_extras.io_utils import ExportHelper
from mathutils import Matrix, Vector, noise
from mathutils.bvhtree import BVHTree


def update_field():
    context = bpy.context
    scene = context.scene
    if not scene or scene.session_uid != pending_scene:
        return None
    if context.mode != 'OBJECT' or bpy.app.is_job_running('RENDER'):
        return 0.25
    for i, s in enumerate(grids(scene)):
        if s.as_pointer() in pending and s.live and s.rocks and s.floor and s.copies:
            if not validation_error(s):
                bpy.ops.dungeon.build(index=i, incremental=True)
    pending.clear()
    return None


pending_scene = None
pending = set()


def schedule(self, context):
    global pending_scene
    if self.live and self.rocks and self.id_data == context.scene:
        pending_scene = self.id_data.session_uid
        pending.add(self.as_pointer())
        if not bpy.app.timers.is_registered(update_field):
            bpy.app.timers.register(update_field, first_interval=0.1)


def validation_error(s):
    if s.width > s.span or s.span / s.width > 300:
        return "Choose 1 to 300 cells across"
    if s.low > s.high:
        return "Shortest exceeds tallest"
    if max(s.radius, s.corridor) > max(10, s.span):
        return "Reduce chamber or passage size"
    return ""


class DungeonSettings(bpy.types.PropertyGroup):
    live: BoolProperty(name="Live Update", default=True, update=schedule)
    span: FloatProperty(name="Field across flats", default=300, min=1, unit='LENGTH', update=schedule)
    width: FloatProperty(name="Cell across flats", default=3, min=0.1, unit='LENGTH', update=schedule)
    fit: BoolProperty(name="Fit to Grid", default=False, update=schedule,
        description="Shape the pillars so that all their corners lie on the grid of SDFify. The game then keeps "
                    "their edges and flat tops exact. The hexagons get slightly irregular, and the rows move with them. "
                    "Their heights go in steps of a cell, from one cell up")
    grid_cell: FloatProperty(name="Grid Cell", default=.3, min=.05, max=1, precision=3, unit='LENGTH', update=schedule,
        description="The SDFify cell size, which the pillars get too. For pillars 3 m wide, 0.3 m fits well")
    ground: BoolProperty(name="Solid Floor", default=True, update=schedule,
        description="Make the floor one big hexagon that the pillars stand in, instead of a tile for each. The game "
                    "takes it as ground: it holds them up, never moves and can't be broken. Its rim is hidden "
                    "inside the outermost pillars, and it is as thick as they are long")
    depth: FloatProperty(name="Tile thickness", default=5, min=0.01, unit='LENGTH', update=schedule)
    offset: FloatProperty(name="Z Offset", default=0, unit='LENGTH', update=schedule)
    low: FloatProperty(name="Shortest", default=24, min=0.1, unit='LENGTH', update=schedule)
    high: FloatProperty(name="Tallest", default=34, min=0.1, unit='LENGTH', update=schedule)
    rooms: IntProperty(name="Chambers", default=42, min=0, max=200, update=schedule)
    radius: FloatProperty(name="Chamber radius", default=10, min=1, unit='LENGTH', update=schedule)
    corridor: FloatProperty(name="Passage width", default=7, min=1, unit='LENGTH', update=schedule)
    loops: IntProperty(name="Extra routes", default=12, min=0, max=100, update=schedule)
    origin: PointerProperty(type=bpy.types.Object)
    copies: PointerProperty(type=bpy.types.Collection)
    scale: FloatProperty(name="Hill size", default=18, min=0.1, unit='LENGTH', update=schedule)
    contrast: FloatProperty(name="Contrast", default=1.8, min=0.1, max=6, update=schedule)
    seed: IntProperty(name="Seed", default=42, min=0, update=schedule)
    floor: PointerProperty(type=bpy.types.Object)
    rocks: PointerProperty(type=bpy.types.Object)


def hexagon(s):
    """The width of a cell across its flats, and half the length of the sides along y. The points of the hexagon
    are twice that from its middle, and rows are three times that apart."""
    half, side = s.width/2, s.width/(2*math.sqrt(3))
    if s.fit:
        half, side = (max(1, round(v/s.grid_cell)) * s.grid_cell for v in (half, side))
    return 2*half, side


def tallest(s):
    """The length of the pillars, which are all the same and stick out of the ground by different amounts."""
    return (max(1, round(s.high/s.grid_cell)) * s.grid_cell if s.fit else s.high) + sunk(s)


def sunk(s):
    """How much of the tallest pillar is in a solid floor. The game holds what is more than half a metre in it."""
    if not s.ground:
        return 0
    return math.ceil(1/s.grid_cell - 1e-4) * s.grid_cell if s.fit else 1


def step(s):
    """What heights are multiples of, or 0 if they can be anything."""
    return s.grid_cell if s.fit else 0


def stepped(height, cell):
    """At least one cell, or the top would lie in the floor and flicker."""
    return max(1, round(height/cell)) * cell if cell else height


def irregular(s):
    """How much the sides of the hexagon differ, as a share of their length."""
    width, side = hexagon(s)
    slanted = math.hypot(width/2, side)
    return abs(slanted - 2*side) / max(slanted, 2*side)


def fitted(points, s):
    """Where cells go. Everything else is worked out for regular hexagons, so fitting doesn't change the maze."""
    if not s.fit:
        return points
    width, side = hexagon(s)
    along, across = width/s.width, 3*side / (s.width*math.sqrt(3)/2)
    return [(x*along, y*across) for x, y in points]


def signatures(s):
    """What the floor, the pillars and the maze were made from, to tell what has to be made again."""
    fit = (s.grid_cell,) if s.fit else ()
    # How thick a solid floor is depends on the pillars. The 0 tells it from tiles.
    floor = (s.span, s.width, 0, s.high, *fit) if s.ground else (s.span, s.width, s.depth, *fit)
    rock = (s.width, s.high, step(s), sunk(s)) if s.ground else (s.width, s.high, *fit)
    return (floor, rock,
            (s.span, s.width, s.rooms, s.radius, s.corridor, s.loops, s.seed))


def rings(s):
    """How far the field reaches from its middle to each of its six sides, in half cells."""
    return math.floor(s.span / s.width) - 1


def cells(s):
    # Axial coordinates. Clip against the six flat faces of the larger hexagon.
    limit = rings(s)
    bound = 2 * limit // 3
    for r in range(-bound, bound + 1):
        for q in range(-bound, bound + 1):
            if max(abs(2*q + r), abs(q + 2*r), abs(q - r)) <= limit:
                yield (q + r/2) * s.width, r * math.sqrt(3)/2 * s.width


def relief(points, s):
    rng = random.Random(s.seed)
    u, v, w = (rng.uniform(-500, 500) for _ in range(3))
    values = [noise.noise((u + x/s.scale, v + y/s.scale, w),
                          noise_basis='PERLIN_NEW') for x, y in points]
    lo, hi = min(values), max(values)
    for value in values:
        t = (value - lo) / (hi - lo) if hi > lo else 0.5
        gain = s.contrast
        t = 0.5 + 0.5 * math.tanh(gain * (2*t - 1)) / math.tanh(gain)
        yield s.low + t*(s.high - s.low)


def carve(points, s):
    """Stamp irregular rooms and winding paths into a set of axial coordinates."""
    if not s.rooms:
        return set()
    rng = random.Random(s.seed)
    w = s.width
    dy = w * math.sqrt(3)/2

    def axial(x, y):
        r = round(y/dy)
        return round(x/w - r/2), r

    grid = {axial(*p): p for p in points}
    # Leave an unbroken outer wall.
    interior = {k for k in grid if all((k[0]+a, k[1]+b) in grid
                for a, b in ((1,0), (-1,0), (0,1), (0,-1), (1,-1), (-1,1)))}
    opened = set()

    def stamp(x, y, radius):
        q, r = axial(x, y)
        reach = math.ceil(radius/dy) + 1
        for j in range(r-reach, r+reach+1):
            mid = round(x/w - j/2)
            for i in range(mid-reach, mid+reach+1):
                if (i,j) in interior and math.dist(grid[i,j], (x,y)) <= radius:
                    opened.add((i,j))

    candidates = [p for p in points if math.hypot(*p) < s.span/2 - s.radius]
    rng.shuffle(candidates)
    rooms = [(0, 0)]
    for p in candidates:
        if len(rooms) >= s.rooms:
            break
        if all(math.dist(p, c) > 2.45*s.radius for c in rooms):
            rooms.append(p)
    for x, y in rooms:
        radius = s.radius * rng.uniform(.72, 1.24)
        stamp(x, y, radius*.85)
        for _ in range(5):
            angle = rng.uniform(0, math.tau)
            stamp(x + .52*radius*math.cos(angle), y + .52*radius*math.sin(angle),
                  radius*rng.uniform(.42, .75))

    # Kruskal's spanning tree connects every chamber. Short spare edges add loops.
    groups = list(range(len(rooms)))
    edges, spare = [], []
    for length, i, j in sorted((math.dist(a, b), i, j)
                               for i, a in enumerate(rooms) for j, b in enumerate(rooms[:i])):
        if groups[i] == groups[j]:
            spare.append((i,j))
        else:
            old = groups[j]
            groups = [groups[i] if g == old else g for g in groups]
            edges.append((i,j))
    for i, j in edges + spare[:s.loops]:
        x, y = rooms[i]
        dx, dy_path = rooms[j][0]-x, rooms[j][1]-y
        steps = math.ceil(math.hypot(dx, dy_path)*3/w)
        bend = rng.choice((-1, 1))*rng.uniform(.14, .29)
        wave = rng.uniform(-.12, .12)
        for n in range(steps+1):
            t = n/steps
            offset = bend*math.sin(math.pi*t) + wave*math.sin(math.tau*t)
            stamp(x + dx*t - dy_path*offset, y + dy_path*t + dx*offset,
                  max(.76*w, s.corridor/2*(1+.13*math.sin(math.tau*t))))
    return opened


def basalt(tiles=False, width=3):
    mat = bpy.data.materials.new("Basalt Pavers" if tiles else "Weathered Basalt")
    mat.diffuse_color = (.235, .108, .048, 1)
    mat.use_nodes = True
    tree = mat.node_tree
    link = tree.links.new
    shader = tree.nodes.get("Principled BSDF")
    shader.inputs["Roughness"].default_value = .86

    def node(kind, x, y):
        n = tree.nodes.new("ShaderNode" + kind)
        n.location = (x, y)
        return n

    geo = node("NewGeometry", -1400, 100)
    if tiles:
        info = node("Attribute", -1150, 450)
        info.attribute_name = "tile_tone"
    else:
        info = node("ObjectInfo", -1150, 450)
    stone = node("TexNoise", -1150, 130)
    stone.inputs["Scale"].default_value = .56
    stone.inputs["Detail"].default_value = 7
    link(geo.outputs["Position"], stone.inputs["Vector"])
    variation = node("MixRGB", -900, 260)
    variation.inputs[0].default_value = .32
    link(stone.outputs["Fac"], variation.inputs[1])
    link(info.outputs["Fac" if tiles else "Random"], variation.inputs[2])
    normal = node("SeparateXYZ", -900, -20)
    link(geo.outputs["Normal"], normal.inputs[0])
    weather = node("Math", -680, 240)
    weather.operation = 'MULTIPLY_ADD'
    link(normal.outputs["Z"], weather.inputs[0])
    weather.inputs[1].default_value = .15
    link(variation.outputs[0], weather.inputs[2])
    ramp = node("ValToRGB", -460, 260)
    stops = ramp.color_ramp.elements
    stops[0].position = .2
    stops[0].color = (.055, .025, .014, 1)
    stops[1].position = .85
    stops[1].color = (.53, .295, .142, 1)
    stops.new(.52).color = (.235, .108, .048, 1)
    if not tiles:
        for stop in stops:
            stop.color = tuple(c * .55 for c in stop.color[:3]) + (1,)
        mat.diffuse_color = stops[1].color[:]
    link(weather.outputs[0], ramp.inputs[0])
    link(ramp.outputs[0], shader.inputs["Base Color"])
    grain = node("TexNoise", -680, -180)
    grain.inputs["Scale"].default_value = 16
    grain.inputs["Detail"].default_value = 5
    link(geo.outputs["Position"], grain.inputs["Vector"])
    bump = node("Bump", -380, -180)
    link(grain.outputs["Fac"], bump.inputs["Height"])
    bump.inputs["Strength"].default_value = .49 if tiles else .55
    bump.inputs["Distance"].default_value = .055
    rock = node("TexNoise", -1050, -1170)
    rock.label = "Fractured stone"
    rock.inputs["Scale"].default_value = 2.7 if tiles else 1.65
    rock.inputs["Detail"].default_value = 4
    rock.inputs["Roughness"].default_value = .65
    link(geo.outputs["Position"], rock.inputs["Vector"])
    surface = node("Bump", -320, -1090)
    surface.label = "Broken surface"
    surface.inputs["Strength"].default_value = .46
    surface.inputs["Distance"].default_value = .085 if tiles else .12
    link(rock.outputs["Fac"], surface.inputs["Height"])
    link(bump.outputs[0], surface.inputs["Normal"])
    link(surface.outputs[0], shader.inputs["Normal"])
    if tiles:
        # The maximum projection onto the three hex axes gives distance
        # from the center as a fraction of the apothem.
        local = node("Attribute", -2100, -580)
        local.attribute_name = "tile_xy"
        absolute = node("VectorMath", -1900, -580)
        absolute.operation = 'ABSOLUTE'
        link(local.outputs["Vector"], absolute.inputs[0])
        x = node("SeparateXYZ", -1680, -460)
        link(absolute.outputs[0], x.inputs[0])
        diagonal = node("VectorMath", -1680, -680)
        diagonal.operation = 'DOT_PRODUCT'
        diagonal.inputs[1].default_value = (.5, math.sqrt(3)/2, 0)
        link(absolute.outputs[0], diagonal.inputs[0])
        edge = node("Math", -1440, -550)
        edge.operation = 'MAXIMUM'
        link(x.outputs[0], edge.inputs[0])
        link(diagonal.outputs["Value"], edge.inputs[1])
        mask = node("MapRange", -1180, -550)
        mask.interpolation_type = 'SMOOTHERSTEP'
        mask.inputs["From Min"].default_value = .995
        mask.inputs["From Max"].default_value = .9985
        link(edge.outputs[0], mask.inputs[0])
        joint = node("MixRGB", -40, 260)
        joint.inputs[2].default_value = (.025, .027, .031, 1)
        link(mask.outputs[0], joint.inputs[0])
        link(ramp.outputs[0], joint.inputs[1])
        link(joint.outputs[0], shader.inputs["Base Color"])
        # Work in half-cell units. Hash each tile center and the center
        # across the nearest edge to give both sides the same step height.
        coords = node("TexCoord", -3800, -1800)
        scale = node("VectorMath", -3580, -1800)
        scale.name = "Half-cell units"
        scale.operation = 'SCALE'
        scale.inputs["Scale"].default_value = 2/width
        link(coords.outputs["Object"], scale.inputs[0])
        origin = node("VectorMath", -3370, -1800)
        origin.operation = 'SUBTRACT'
        link(scale.outputs[0], origin.inputs[0])
        link(local.outputs[0], origin.inputs[1])

        def elevation(center, y):
            quant = node("VectorMath", -2650, y)
            quant.operation = 'ROUND'
            link(center, quant.inputs[0])
            sample = node("TexWhiteNoise", -2440, y)
            link(quant.outputs[0], sample.inputs[0])
            return sample.outputs["Value"]

        own = elevation(origin.outputs[0], -1750)
        # Snap the radial angle to the nearest multiple of 60 degrees.
        unit = node("VectorMath", -3800, -2160)
        unit.operation = 'NORMALIZE'
        link(local.outputs[0], unit.inputs[0])
        polar = node("SeparateXYZ", -3590, -2160)
        link(unit.outputs[0], polar.inputs[0])
        angle = node("Math", -3380, -2160)
        angle.operation = 'ARCTAN2'
        link(polar.outputs["Y"], angle.inputs[0])
        link(polar.outputs["X"], angle.inputs[1])
        snap = node("Math", -3170, -2160)
        snap.operation = 'MULTIPLY_ADD'
        snap.inputs[1].default_value = 3/math.pi
        snap.inputs[2].default_value = 0
        link(angle.outputs[0], snap.inputs[0])
        sector = node("Math", -2960, -2160)
        sector.operation = 'ROUND'
        link(snap.outputs[0], sector.inputs[0])
        radians = node("Math", -2960, -2460)
        radians.operation = 'MULTIPLY'
        radians.inputs[1].default_value = math.pi/3
        link(sector.outputs[0], radians.inputs[0])
        neighbor = node("VectorRotate", -2960, -2760)
        neighbor.rotation_type = 'Z_AXIS'
        neighbor.inputs["Vector"].default_value = (2, 0, 0)
        link(radians.outputs[0], neighbor.inputs["Angle"])
        adjacent = node("VectorMath", -2670, -2760)
        adjacent.operation = 'ADD'
        link(origin.outputs[0], adjacent.inputs[0])
        link(neighbor.outputs[0], adjacent.inputs[1])
        other = elevation(adjacent.outputs[0], -2310)
        step = node("Math", -2200, -2000)
        step.label = "Neighbor minus tile height"
        step.operation = 'SUBTRACT'
        link(other, step.inputs[0])
        link(own, step.inputs[1])

        def near_edge(start, y):
            fade = node("MapRange", -1940, y)
            fade.interpolation_type = 'SMOOTHERSTEP'
            fade.inputs["From Min"].default_value = start
            fade.inputs["From Max"].default_value = 1
            link(edge.outputs[0], fade.inputs[0])
            product = node("Math", -1710, y)
            product.operation = 'MULTIPLY'
            link(step.outputs[0], product.inputs[0])
            link(fade.outputs[0], product.inputs[1])
            return product.outputs[0]

        shade = node("Math", -1450, -1870)
        shade.label = "Contact shadow on lower tile"
        shade.operation = 'MULTIPLY'
        shade.inputs[1].default_value = 1.24
        shade.use_clamp = True
        link(near_edge(.87, -1870), shade.inputs[0])
        shadow = node("MixRGB", -1170, -1850)
        shadow.blend_type = 'MULTIPLY'
        shadow.inputs[2].default_value = (.20, .17, .15, 1)
        link(shade.outputs[0], shadow.inputs[0])
        link(ramp.outputs[0], shadow.inputs[1])
        link(shadow.outputs[0], joint.inputs[1])
        lip = node("Bump", -1300, -2300)
        lip.label = "Signed tile step"
        lip.inputs["Distance"].default_value = .10
        lip.inputs["Strength"].default_value = .92
        link(near_edge(.975, -2300), lip.inputs["Height"])
        link(surface.outputs[0], lip.inputs["Normal"])
        link(lip.outputs[0], shader.inputs["Normal"])
        shader.location = (230, 260)
        tree.nodes.get("Material Output").location = (580, 260)
    return mat


def scale_tiles(material, s):
    """Tells the pavers how big a tile is. They count in half cells of a regular hexagon."""
    node = material.node_tree.nodes.get("Half-cell units") if material and material.node_tree else None
    if not node:
        return
    if s.fit or node.operation == 'MULTIPLY':
        width, side = hexagon(s)
        node.operation = 'MULTIPLY'
        node.inputs[1].default_value = (2/width, 1/(math.sqrt(3)*side), 2/width)
    else:
        node.inputs["Scale"].default_value = 2/s.width


def tile_coordinates(mesh):
    # Normalized local coordinates repeat independently on each closed prism.
    xy = mesh.attributes.new("tile_xy", 'FLOAT_VECTOR', 'POINT')
    ring = [1,1,0, 0,2,0, -1,1,0, -1,-1,0, 0,-2,0, 1,-1,0]
    ring[1::3] = [y/math.sqrt(3) for y in ring[1::3]]
    count = len(mesh.vertices)//12
    xy.data.foreach_set("vector", ring * (2*count))
    tone = mesh.attributes.new("tile_tone", 'FLOAT', 'POINT')
    rng = random.Random(73)
    tones = [rng.uniform(.18, .82) for _ in range(count)]
    tone.data.foreach_set("value", [t for t in tones for _ in range(12)])


def ground_mesh(mesh, s):
    """One hexagon under the whole field. In every other row the last pillar is half a cell further in. The sides
    are a quarter of a cell inside the outer face of those, so that every pillar at the rim hides them, and a
    quarter inside the others, so that the floor holds those too."""
    reach = max(rings(s) - .5, .5) * s.width/2
    ring = [(1, 1), (0, 2), (-1, 1), (-1, -1), (0, -2), (1, -1)]
    ring = fitted([(x*reach, y*reach/math.sqrt(3)) for x, y in ring], s)
    verts = [(x, y, z) for z in (-tallest(s), 0) for x, y in ring]
    faces = [(5, 4, 3, 2, 1, 0), (6, 7, 8, 9, 10, 11), *((i, (i+1) % 6, (i+1) % 6 + 6, i + 6) for i in range(6))]
    mesh.from_pydata(verts, [], faces)
    mesh.update()


def name_floor(s):
    """The game takes what has this ending for solid ground. It can't have it as thousands of tiles."""
    name = s.floor.name
    if s.ground and "-colvis" not in name:
        s.floor.name = name + "-colvis"
    elif not s.ground and "-colvis" in name:
        s.floor.name = name.replace("-colvis", "")


def stone_sides(s):
    mesh = s.floor.data
    rock = s.rocks.data.materials[0]
    slot = mesh.materials.find(rock.name)
    if slot < 0:
        slot = len(mesh.materials)
        mesh.materials.append(rock)
    for face in mesh.polygons:
        # The pavers need tiles.
        if s.ground or abs(face.normal.z) < .01:
            face.material_index = slot
    mesh.update()


class DUNGEON_OT_pavers(bpy.types.Operator):
    bl_idname = "dungeon.pavers"
    bl_label = "Apply Basalt Pavers"
    bl_options = {'UNDO'}

    def execute(self, context):
        mesh = context.scene.dungeon_builder.floor.data
        if "tile_xy" not in mesh.attributes:
            tile_coordinates(mesh)
        mesh.materials.clear()
        mesh.materials.append(basalt(tiles=True, width=context.scene.dungeon_builder.width))
        scale_tiles(mesh.materials[0], context.scene.dungeon_builder)
        stone_sides(context.scene.dungeon_builder)
        mesh.update()
        return {'FINISHED'}


class DUNGEON_OT_flatten(bpy.types.Operator):
    bl_idname = "dungeon.flat_basalt"
    bl_label = "Apply Flat Basalt"
    bl_options = {'UNDO'}

    def execute(self, context):
        s = context.scene.dungeon_builder
        mesh = s.rocks.data
        mesh.clear_geometry()
        fill_mesh(mesh, [(0, 0)], s, True)
        mesh.materials.clear()
        mesh.materials.append(basalt())
        return {'FINISHED'}


def fill_mesh(mesh, points, s, pillars):
    # Each cell is a closed solid. Shared integer corner coordinates keep
    # adjoining hexagons coincident even at the outer edge of the field.
    corners = [(1, 1), (0, 2), (-1, 1), (-1, -1), (0, -2), (1, -1)]
    width, dy = hexagon(s)
    dx = width/2
    verts, faces = [], []

    for x, y in points:
        base = len(verts)
        bottom, shoulder = (0, tallest(s)) if pillars else (-s.depth, 0)
        for z in (bottom, shoulder):
            verts.extend((x + i*dx, y + j*dy, z) for i, j in corners)
        faces.append(tuple(range(base+5, base-1, -1)))
        faces.append(tuple(range(base+6, base+12)))
        for i in range(6):
            a, b = base+i, base+(i+1)%6
            faces.append((a, b, b+6, a+6))
    if not pillars:
        # Three corner vectors cancel inside the grid. At the rim their
        # sum points outward, even at reentrant corners. Inset each shared
        # vertex together so the floor clears the pillar faces by 5 cm.
        shifts = {}
        for x, y in points:
            for i, j in corners:
                key = (round(x/dx) + i, round(y/dy) + j)
                u, v = shifts.get(key, (0, 0))
                shifts[key] = (u + i, v + j)
        for k, (x, y, z) in enumerate(verts):
            u, v = shifts[round(x/dx), round(y/dy)]
            if u or v:
                verts[k] = (x - .05*u, y - .05*v/math.sqrt(3), z)
    mesh.from_pydata(verts, [], faces)
    if not pillars:
        tile_coordinates(mesh)
    mesh.update()
    return mesh


def axial_cell(x, y, width):
    r = round(y / (width * math.sqrt(3)/2))
    return round(x / width - r/2), r


def pillar_component(context, s):
    from sdfify import components

    master = s.rocks
    home = components.home_of(context.scene, master)
    if home:
        return next(c for c in home.children if master.name in c.objects)
    old = list(master.users_collection)
    home = components.new_home(context.scene.collection)
    own = components.add(home, master)
    own.instance_offset = master.location
    for collection in old:
        collection.objects.unlink(master)
        if collection.name == "componenets" and not collection.objects and not collection.children:
            bpy.data.collections.remove(collection)
    master.hide_viewport = master.hide_render = False
    components.show(context, home, False)
    return own


def fit_component(s):
    """Gives the pillar the cell size that it was made for."""
    if not s.fit:
        return
    from sdfify import settings
    one = settings.modifier(s.rocks)
    if one:
        settings.setting(one, "Cell Size").value = s.grid_cell
        s.rocks.update_tag()
        settings.write(s.rocks)
    else:
        s.rocks["cell_size"] = s.grid_cell  # SDFify takes it from here.


def saved_cells(s, key):
    return {tuple(pair) for pair in json.loads(s.get(key, "[]"))}


def remember_cells(s, occupied, deleted):
    s["occupied_cells"] = json.dumps(sorted(occupied))
    s["deleted_cells"] = json.dumps(sorted(deleted))


class DUNGEON_OT_convert(bpy.types.Operator):
    """Replace only the linked pillars currently present, without regenerating the field"""
    bl_idname = "dungeon.convert_components"
    bl_label = "Convert to SDFify Components"
    bl_options = {'UNDO'}

    def execute(self, context):
        from sdfify import components

        s = context.scene.dungeon_builder
        old = [o for o in s.copies.objects if o.get("dungeon_copy")]
        if not old or any(o.type != 'MESH' or o.data != s.rocks.data or o.modifiers
                          or o.parent or len(o.users_collection) != 1 for o in old):
            self.report({'ERROR'}, "Expected linked, unmodified pillar meshes")
            return {'CANCELLED'}
        # The panel may contain a seed change that hasn't yet been built.
        if "last_maze" in s:
            s["seed"] = int(s["last_maze"][-1])
        points = list(cells(s))
        expected = {axial_cell(x, y, s.width) for x, y in points} - carve(points, s)
        occupied = set()
        own = pillar_component(context, s)
        replacements = []
        for obj in old:
            cell = axial_cell(obj.location.x, obj.location.y, s.width)
            occupied.add(cell)
            new = components.instance("Dungeon instance", own)
            new["dungeon_copy"] = True
            new["dungeon_cell"] = cell
            new.matrix_world = obj.matrix_world.copy()
            s.copies.objects.link(new)
            replacements.append((new, obj.name, obj.select_get(), obj == context.object))
        bpy.data.batch_remove(ids=old)
        for obj, name, selected, active in replacements:
            obj.name = name
            if selected:
                obj.select_set(True)
            if active:
                context.view_layer.objects.active = obj
        remember_cells(s, occupied, expected - occupied)
        return {'FINISHED'}


class DUNGEON_OT_build(bpy.types.Operator):
    bl_idname = "dungeon.build"
    bl_label = "Build Hex Field"
    bl_options = {'REGISTER', 'UNDO'}
    index: IntProperty(default=0, options={'HIDDEN', 'SKIP_SAVE'})
    incremental: BoolProperty(default=False, options={'HIDDEN', 'SKIP_SAVE'})

    @classmethod
    def poll(cls, context):
        return context.mode == 'OBJECT'

    def execute(self, context):
        scene = context.scene
        s = grids(scene)[self.index]
        error = validation_error(s)
        if error:
            self.report({'ERROR'}, error)
            return {'CANCELLED'}
        make_local(context, s)
        points = list(cells(s))
        places = fitted(points, s)
        grid, rock, maze = signatures(s)
        live = self.incremental and s.rocks and s.floor and s.copies
        try:
            from sdfify import components
        except ImportError:
            self.report({'ERROR'}, "Install SDFify to build component instances")
            return {'CANCELLED'}
        if s.copies and any(o.type == 'MESH' and o.get("dungeon_copy") for o in s.copies.objects):
            if 'FINISHED' not in bpy.ops.dungeon.convert_components():
                return {'CANCELLED'}
            return {'FINISHED'}
        if not s.copies:
            s.copies = bpy.data.collections.new("Dungeon Pillars")
            scene.collection.children.link(s.copies)
        previous = {tuple(o["dungeon_cell"]): o for o in s.copies.objects
                    if o.get("dungeon_copy") and "dungeon_cell" in o}
        deleted = saved_cells(s, "deleted_cells") | (saved_cells(s, "occupied_cells") - previous.keys())
        same_maze = live and tuple(s.get("last_maze", ())) == maze
        opened = None if same_maze else carve(points, s)
        # Pillars that somebody moved up or down stay so, as long as the terrain is the same.
        same_relief = (same_maze and tuple(s.get("last_relief", ())) == (s.low, s.offset, s.scale, s.contrast)
                       and s.get("last_rocks", (0, 0))[1] == s.high)
        old_length = max(corner.co.z for corner in s.rocks.data.vertices) if same_relief else 0
        old_step = next(iter(s.get("last_rocks", ())[2:]), 0)
        occupied = set()
        for key, name, signature in [('floor', 'Hex Floor', grid), ('rocks', 'Rock Pillars', rock)]:
            if live and tuple(s.get("last_" + key, ())) == signature:
                continue
            mesh = bpy.data.meshes.new(name)
            if key == 'floor' and s.ground:
                ground_mesh(mesh, s)
            else:
                fill_mesh(mesh, places if key == 'floor' else [(0, 0)], s, key == 'rocks')
            obj = getattr(s, key)
            if obj and obj.type == 'MESH' and obj.name in scene.objects and obj.users_scene == (scene,):
                old = obj.data
                for mat in old.materials:
                    mesh.materials.append(mat)
                obj.data = mesh
                if not old.users:
                    bpy.data.meshes.remove(old)
            else:
                obj = bpy.data.objects.new(name, mesh)
                scene.collection.objects.link(obj)
                setattr(s, key, obj)
            if not mesh.materials:
                mesh.materials.append(basalt(tiles=key == "floor", width=s.width))
            if key == "floor":
                scale_tiles(mesh.materials[0], s)
        if not live or tuple(s.get("last_floor", ())) != grid:
            stone_sides(s)
        name_floor(s)
        if not components.home_of(scene, s.rocks):
            s.rocks.name = "Pillar Master"
        own = pillar_component(context, s)
        fit_component(s)
        root = grid_origin(scene, s)
        length = tallest(s)
        for (x, y), (px, py), height in zip(points, places, relief(points, s)):
            cell = axial_cell(x, y, s.width)
            if cell in deleted or (cell not in previous if same_maze else cell in opened):
                continue
            occupied.add(cell)
            obj = previous.pop(cell, None)
            is_new = obj is None
            if is_new:
                obj = components.instance(f"Pillar {cell[0]} {cell[1]}", own)
                obj["dungeon_copy"] = True
                obj["dungeon_cell"] = cell
                obj.parent = root
                s.copies.objects.link(obj)
            top = stepped(height + s.offset, step(s))
            if same_relief and not is_new:
                by_hand = obj.location.z - (stepped(height + s.offset, old_step) - old_length)
                top += by_hand if abs(by_hand) > 1e-3 else 0
                top = stepped(top, step(s))
            z = top - length
            if (abs(obj.location.x-px) > 1e-5 or abs(obj.location.y-py) > 1e-5
                    or abs(obj.location.z-z) > 1e-5):
                obj.location = (px, py, z)
        if previous:
            bpy.data.batch_remove(ids=list(previous.values()))
        remember_cells(s, occupied, deleted)
        s["last_relief"] = (s.low, s.offset, s.scale, s.contrast)
        s["last_floor"] = grid
        s["last_rocks"] = rock
        s["last_maze"] = tuple(float(v) for v in maze)
        if not self.incremental:
            self.report({'INFO'}, f"{len(occupied):,} pillars, {len(points)-len(occupied):,} open tiles")
        return {'FINISHED'}


def grids(scene):
    return [scene.dungeon_builder, *scene.dungeon_grids]


def select_only(context, obj):
    for other in context.selected_objects:
        other.select_set(False)
    obj.select_set(True)
    context.view_layer.objects.active = obj


def grid_origin(scene, s):
    if not s.origin:
        root = bpy.data.objects.new("hexgrid-hex", None)
        root.empty_display_type = 'PLAIN_AXES'
        root.empty_display_size = 8
        root.show_in_front = True
        scene.collection.objects.link(root)
        s.origin = root
        s["last_relief"] = (s.low, s.offset, s.scale, s.contrast)
        for obj in [s.floor, *s.copies.objects]:
            if obj and (obj == s.floor or obj.get("dungeon_copy")):
                obj.parent = root
    return s.origin


class DUNGEON_OT_origin(bpy.types.Operator):
    bl_idname = "dungeon.origin"
    bl_label = "Select Grid Parent"
    bl_options = {'UNDO'}
    index: IntProperty(default=0)

    def execute(self, context):
        s = grids(context.scene)[self.index]
        select_only(context, grid_origin(context.scene, s))
        return {'FINISHED'}


class LayoutRecord(bpy.types.PropertyGroup):
    source: PointerProperty(type=bpy.types.Collection)
    settings: PointerProperty(type=DungeonSettings)


def copy_settings(src, dst):
    for key in ("span", "width", "depth", "offset", "low", "high", "rooms",
                "radius", "corridor", "loops", "scale", "contrast", "seed", "live", "fit", "grid_cell", "ground"):
        dst[key] = getattr(src, key)
    for key in ("last_floor", "last_rocks", "last_maze", "last_relief", "occupied_cells", "deleted_cells"):
        if key in src:
            value = src[key]
            dst[key] = value if isinstance(value, str) else tuple(value)


def snapshot(scene, s, name):
    """Unlinked collections persist through scene pointers without appearing in exports."""
    rec = scene.dungeon_layouts.add()
    rec.name = name
    saved = rec.settings
    copy_settings(s, saved)
    rec.source = bpy.data.collections.new(name)
    saved.copies = bpy.data.collections.new(name + " pillars")
    rec.source.children.link(saved.copies)
    saved.floor = s.floor.copy()
    saved.floor.data = s.floor.data.copy()
    saved.floor.parent = None
    rec.source.objects.link(saved.floor)
    saved.rocks = s.rocks.copy()
    saved.rocks.data = s.rocks.data.copy()
    own = bpy.data.collections.new(name + " pillar")
    own.objects.link(saved.rocks)
    own.instance_offset = s.rocks.users_collection[0].instance_offset
    rec.source["pillar_collection"] = own
    for obj in s.copies.objects:
        if not obj.get("dungeon_copy"):
            continue
        new = obj.copy()
        new.parent = None
        new.instance_collection = own
        saved.copies.objects.link(new)
    return rec


def place(context, rec):
    obj = bpy.data.objects.new("hexgrid-hex", None)
    obj.instance_type = 'COLLECTION'
    obj.instance_collection = rec.source
    s = context.scene.dungeon_grids.add()
    copy_settings(rec.settings, s)
    s.origin = obj
    s.floor, s.rocks, s.copies = rec.settings.floor, rec.settings.rocks, rec.settings.copies
    s["live"] = True
    obj.empty_display_size = 8
    obj.location = context.scene.cursor.location
    context.scene.collection.objects.link(obj)
    select_only(context, obj)


def editable_copy(context, rec):
    scene = context.scene
    src = rec.settings
    s = scene.dungeon_grids.add()
    copy_settings(src, s)
    s["live"] = True
    s.copies = bpy.data.collections.new("Dungeon Pillars")
    scene.collection.children.link(s.copies)
    s.floor = src.floor.copy()
    s.floor.data = src.floor.data.copy()
    scene.collection.objects.link(s.floor)
    s.rocks = src.rocks.copy()
    s.rocks.data = src.rocks.data.copy()
    own = pillar_component(context, s)
    for obj in src.copies.objects:
        new = obj.copy()
        new.instance_collection = own
        s.copies.objects.link(new)
    root = grid_origin(scene, s)
    root.location = scene.cursor.location
    select_only(context, root)


class DUNGEON_OT_layout(bpy.types.Operator):
    bl_idname = "dungeon.layout"
    bl_label = "Grid Layout"
    bl_options = {'UNDO'}
    index: IntProperty(default=0)
    action: StringProperty(options={'SKIP_SAVE'})
    title: StringProperty(name="Layout name", default="hexgrid-hex")

    def invoke(self, context, event):
        if self.action == 'SAVE':
            self.title = grids(context.scene)[self.index].origin.name
            return context.window_manager.invoke_props_dialog(self)
        return self.execute(context)

    def draw(self, context):
        self.layout.prop(self, "title")

    def execute(self, context):
        scene = context.scene
        if self.action in {'SAVE', 'GENERATE'}:
            s = grids(scene)[self.index]
            if self.action == 'GENERATE' and validation_error(s):
                self.report({'ERROR'}, validation_error(s))
                return {'CANCELLED'}
            if self.action == 'GENERATE':
                grid, rock, maze = signatures(s)
                if (tuple(s.get("last_maze", ())) != maze or
                        tuple(s.get("last_floor", ())) != grid or
                        tuple(s.get("last_rocks", ())) != rock or
                        tuple(s.get("last_relief", ())) != (s.low, s.offset, s.scale, s.contrast)):
                    bpy.ops.dungeon.build(index=self.index, incremental=True)
            name = self.title.strip() or "hexgrid-hex"
            rec = snapshot(scene, s, name)
            if self.action == 'SAVE':
                rec.name = rec.source.name
                return {'FINISHED'}
            place(context, rec)
            scene.dungeon_layouts.remove(len(scene.dungeon_layouts)-1)
        else:
            rec = scene.dungeon_layouts[self.index]
            if self.action == 'EDIT':
                editable_copy(context, rec)
            else:
                place(context, rec)
        return {'FINISHED'}


def part_settings(obj):
    kind = obj.get("dungeon_part")
    if kind in {"bridge", "stairs"}:
        return getattr(obj, "dungeon_" + kind)


def part_angle(b):
    return (math.pi/2 if b.axis == 'Y' else 0) + (math.pi if getattr(b, "reverse", False) else 0)


def bind_part(obj, kind, source):
    obj["dungeon_part"] = kind
    b = part_settings(obj)
    for key in source.bl_rna.properties.keys():
        if key != "rna_type":
            b[key] = source[key] if key in source else getattr(source, key)
    # RNA enums use integer storage even when the default hasn't been changed.
    b["axis"] = int(source.axis == 'Y')
    obj["dungeon_angle"] = part_angle(b)
    return b


def part_error(b):
    if isinstance(b, BridgeSettings) and not b.height/b.steps < b.thick < b.height:
        return "Thickness must be between riser and deck height"
    return ""


def refresh_part(obj):
    b = part_settings(obj)
    if not b or not b.live or part_error(b) or obj.type != 'MESH':
        return
    mesh = bridge_mesh(b) if obj["dungeon_part"] == "bridge" else stairs_mesh(b)
    old = obj.data
    for mat in old.materials:
        mesh.materials.append(mat)
    obj.data = mesh
    if not old.users:
        bpy.data.meshes.remove(old)
    angle = part_angle(b)
    obj.rotation_euler.z += angle - obj["dungeon_angle"]
    obj["dungeon_angle"] = angle


def schedule_part(self, context):
    obj = self.id_data
    if isinstance(obj, bpy.types.Object) and self.live:
        pending_parts.add(obj.session_uid)
        if not bpy.app.timers.is_registered(update_parts):
            bpy.app.timers.register(update_parts, first_interval=1/60)


pending_parts = set()


def update_parts():
    if bpy.context.mode != 'OBJECT' or bpy.app.is_job_running('RENDER'):
        return .2
    for obj in bpy.context.scene.objects:
        if obj.session_uid in pending_parts:
            refresh_part(obj)
    pending_parts.clear()
    return None


class DUNGEON_OT_bind(bpy.types.Operator):
    """Read the dimensions of an existing DungeonBuilder staircase or bridge"""
    bl_idname = "dungeon.bind_part"
    bl_label = "Enable Live Controls"
    bl_options = {'UNDO'}

    def execute(self, context):
        obj = context.object
        verts = obj.data.vertices
        n = len(verts)//2
        stairs = obj.name.startswith("Stairs")
        kind = 'stairs' if stairs else 'bridge'
        if n < 5 or (not stairs and n % 4):
            return {'CANCELLED'}
        b = bind_part(obj, kind, getattr(context.scene, "dungeon_" + kind))
        b["width"] = abs(verts[0].co.y)*2
        b["axis"] = int(abs(math.sin(obj.rotation_euler.z)) > .7)
        if stairs:
            b["steps"] = (n-2)//2
            top = verts[2*b.steps].co
            b["run"], b["rise"] = top.x, top.z
            b["thick"] = top.z - verts[2*b.steps+1].co.z
            b["reverse"] = math.cos(obj.rotation_euler.z - b["axis"]*math.pi/2) < 0
        else:
            b["steps"] = (n-4)//4
            top = verts[2*b.steps-1].co
            b["height"], b["length"] = top.z, -2*top.x
            b["lock_pitch"] = False
            b["run"] = top.x - verts[0].co.x
            b["thick"] = top.z - verts[n-3].co.z
        obj["dungeon_angle"] = part_angle(b)
        return {'FINISHED'}


def make_local(context, s):
    """Keep the placed origin and detach this layout only on its first edit."""
    root = s.origin
    if not root or root.instance_type != 'COLLECTION':
        return
    scene = context.scene
    src = s.copies
    s.copies = bpy.data.collections.new("Dungeon Pillars")
    scene.collection.children.link(s.copies)
    s.floor = s.floor.copy()
    s.floor.data = s.floor.data.copy()
    s.floor.parent = root
    scene.collection.objects.link(s.floor)
    s.rocks = s.rocks.copy()
    s.rocks.data = s.rocks.data.copy()
    own = pillar_component(context, s)
    for obj in src.objects:
        new = obj.copy()
        new.instance_collection = own
        new.parent = root
        s.copies.objects.link(new)
    root.instance_type = 'NONE'
    root.instance_collection = None


class BridgeSettings(bpy.types.PropertyGroup):
    axis: EnumProperty(name="Direction", items=[('X','X','Along X'), ('Y','Y','Along Y')], update=schedule_part)
    length: FloatProperty(name="Deck length", default=100, min=1, unit='LENGTH', update=schedule_part)
    width: FloatProperty(name="Width", default=15, min=.1, unit='LENGTH', update=schedule_part)
    thick: FloatProperty(name="Thickness", default=3, min=.1, unit='LENGTH', update=schedule_part)
    height: FloatProperty(name="Deck height", default=8, min=.2, unit='LENGTH', update=schedule_part)
    # Existing bridges keep their custom run. New bridges start at 45 degrees.
    lock_pitch: BoolProperty(name="45° stairs", update=schedule_part,
        get=lambda b: bool(b.get("lock_pitch", isinstance(b.id_data, bpy.types.Scene))),
        set=lambda b, value: b.__setitem__("lock_pitch", value),
        description="Keep each tread as deep as one riser is high, on both ends")
    run: FloatProperty(name="Run per end", default=15, min=.1, unit='LENGTH', update=schedule_part)
    steps: IntProperty(name="Risers per end", default=40, min=2, max=200, update=schedule_part)
    live: BoolProperty(name="Live Update", default=True, update=schedule_part)


def bridge_run(b):
    # The deck starts at the last riser, so there is one fewer tread.
    return b.height * (b.steps-1) / b.steps if b.lock_pitch else b.run


def bridge_mesh(b):
    # Extrude a single stepped profile across the width, with sloping soffits.
    half = b.length/2
    run = bridge_run(b)
    end = half + run
    rise = b.height/b.steps
    tread = run/(b.steps-1)
    left = [(-end, 0)]
    for i in range(b.steps):
        x = -end + i*tread
        if i:
            left.append((x, i*rise))
        left.append((x, (i+1)*rise))
    landing = half + run*b.thick/b.height
    profile = left + [(-x, z) for x, z in reversed(left)]
    profile += [(landing, 0), (half, b.height-b.thick),
                (-half, b.height-b.thick), (-landing, 0)]
    return extrude_profile("Bridge", profile, b.width)


def extrude_profile(name, profile, width):
    n = len(profile)
    verts = [(x,y,z) for y in (-width/2,width/2) for x,z in profile]
    faces = [tuple(reversed(range(n))), tuple(range(n, 2*n))]
    for i in range(n):
        j = (i+1)%n
        faces.append((i,j,n+j,n+i))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    return mesh


class DUNGEON_OT_bridge(bpy.types.Operator):
    bl_idname = "dungeon.bridge"
    bl_label = "Generate Bridge"
    bl_options = {'UNDO'}

    def execute(self, context):
        scene = context.scene
        b = scene.dungeon_bridge
        if b.thick >= b.height or b.thick <= b.height/b.steps:
            self.report({'ERROR'}, "Thickness must exceed one riser and stay below deck height")
            return {'CANCELLED'}
        bind_part(place_stone(context, bridge_mesh(b), b.axis), "bridge", b)
        return {'FINISHED'}


def place_stone(context, mesh, axis):
    scene = context.scene
    s = scene.dungeon_builder
    mesh.materials.append(s.rocks.data.materials[0] if s.rocks and s.rocks.data.materials else basalt())
    obj = bpy.data.objects.new(mesh.name, mesh)
    scene.collection.objects.link(obj)
    obj.location = scene.cursor.location
    obj.rotation_euler.z = math.pi/2 if axis == 'Y' else 0
    select_only(context, obj)
    return obj


class StairSettings(bpy.types.PropertyGroup):
    axis: EnumProperty(name="Uphill", items=[('X','X','Along X'), ('Y','Y','Along Y')], update=schedule_part)
    reverse: BoolProperty(name="Reverse direction", update=schedule_part)
    run: FloatProperty(name="Horizontal run", default=100, min=.1, unit='LENGTH', update=schedule_part)
    rise: FloatProperty(name="Total rise", default=100, min=.1, unit='LENGTH', update=schedule_part)
    width: FloatProperty(name="Width", default=15, min=.1, unit='LENGTH', update=schedule_part)
    thick: FloatProperty(name="Slab thickness", default=3, min=.01, unit='LENGTH', update=schedule_part)
    steps: IntProperty(name="Steps", default=400, min=1, max=2000, update=schedule_part)
    live: BoolProperty(name="Live Update", default=True, update=schedule_part)


def stairs_mesh(b):
    profile = [(0, 0)]
    for i in range(b.steps):
        z = (i+1)*b.rise/b.steps
        profile.extend([(i*b.run/b.steps, z), ((i+1)*b.run/b.steps, z)])
    # Clip the sloping underside to ground level at the foot.
    if b.thick < b.rise:
        profile.extend([(b.run, b.rise-b.thick), (b.run*b.thick/b.rise, 0)])
    else:
        profile.append((b.run, 0))
    return extrude_profile("Stairs", profile, b.width)


class DUNGEON_OT_stairs(bpy.types.Operator):
    bl_idname = "dungeon.stairs"
    bl_label = "Generate Stairs"
    bl_options = {'UNDO'}

    def execute(self, context):
        scene = context.scene
        b = scene.dungeon_stairs
        obj = place_stone(context, stairs_mesh(b), b.axis)
        bind_part(obj, "stairs", b)
        if b.reverse:
            obj.rotation_euler.z += math.pi
        return {'FINISHED'}


# Enemies. Each is an empty with an armature and one closed mesh per rigid part, named so that the game can carve them. A
# part has its origin at the joint that it turns about, and is parented to the bone that turns there. Nothing is skinned,
# so parts never bend. They face -Y, which is the front in the game. All numbers below are in metres for a spider of size 1.
ENEMY_MATERIALS = {
    # Base color, roughness, coat, metallic, and transmission. Their names avoid the words that make the game draw its
    # own glass, stone or iron.
    "spider shell": ((.012, .008, .016), .22, .6, 0, 0),
    "spider skin": ((.62, .46, .37), .5, .1, 0, 0),
    "spider eye": ((.002, .002, .003), .04, 1, 0, 0),
    "spider mark": ((.85, .035, .008), .3, .4, 0, 0),
    "spider lips": ((.5, .001, .018), .06, 1, 0, 0),
    "spider fang": ((.86, .82, .72), .12, 1, 0, 0),
    "spider maw": ((.02, .001, .003), .55, 0, 0, 0),
    "spider obsidian": ((.03, .008, .06), .06, 1, 0, .45),
    "spider opal": ((.72, .66, .85), .12, 1, 0, .45),
    "spider basalt": ((.022, .021, .026), .8, 0, 0, 0),
    "spider marble": ((.68, .64, .57), .42, .1, 0, 0),
    "spider gunmetal": ((.06, .055, .075), .24, 0, 1, 0),
    "spider silver": ((.82, .77, .66), .18, 0, 1, 0),
}
# What a creature is made of: what its body and its head look like, how it breaks, and whether it is flesh inside.
ENEMY_SUBSTANCES = {
    "FLESH": ("Shell and skin", "spider shell", "spider skin", None),
    "GLASS": ("Black glass", "spider obsidian", "spider opal", "glass"),
    "STONE": ("Stone", "spider basalt", "spider marble", "stone"),
    "METAL": ("Metal", "spider gunmetal", "spider silver", "iron"),
}
# The neck starts as shell and ends as skin. It changes between these shares of its length.
NECK_FADE = (.12, .9)
ENEMY_INSIDE = ("spider flesh", (.38, .012, .03))
# Where each pair of legs goes, in degrees from the front, and how long it is. The first is the longest, like that of
# a black widow, and the third the shortest.
SPIDER_LEGS = ((32, 1), (68, .78), (108, .62), (150, .94))
# The part of a leg below the knee: how much of it is above the foot joint, and by how many degrees the foot points
# further outwards than that.
SHIN = .74
FOOT_WIDENS = 5
SPIDER_BODY = Vector((0, 0, 1.18))
SPIDER_BODY_RADII = Vector((.44, .58, .3))
# Where the neck comes out of the body, and what everything from there up is multiplied by.
SPIDER_NECK = SPIDER_BODY + Vector((0, -.3, .16))
SPIDER_NECK_SHAPE = Matrix(((.79696, 0, 0), (0, .7053, .03374), (0, .03374, .68216)))


def smoothstep(x):
    x = min(max(x, 0), 1)
    return x*x*(3 - 2*x)


def spheroid(radii, around=32, rings=16, shape=None):
    """`shape` moves the points of the unit sphere before it is stretched."""
    points = [Vector((0, 0, -1))]
    for i in range(1, rings):
        a = math.pi*i/rings
        points += [Vector((math.sin(a)*math.cos(b), math.sin(a)*math.sin(b), -math.cos(a)))
                   for b in (math.tau*k/around for k in range(around))]
    points.append(Vector((0, 0, 1)))
    faces = [(0, 1 + (k+1) % around, 1 + k) for k in range(around)]
    for i in range(rings-2):
        a, b = 1 + i*around, 1 + (i+1)*around
        faces += [(a+k, a+(k+1) % around, b+(k+1) % around, b+k) for k in range(around)]
    last = len(points) - 1
    faces += [(last-around+k, last-around+(k+1) % around, last) for k in range(around)]
    return [Vector(a*r for a, r in zip(shape(p) if shape else p, radii)) for p in points], faces


def round_part(e, radii, around=32, rings=16, shape=None):
    """A spheroid, or a cut gem of one."""
    return spheroid(radii, 12, 8 if not shape else 9, shape) if e.faceted else spheroid(radii, around, rings, shape)


def loft(rings):
    """Closes a tube through rings of points, which all have the same number."""
    n = len(rings[0])
    faces = [tuple(reversed(range(n))), tuple(range((len(rings)-1)*n, len(rings)*n))]
    for i in range(len(rings)-1):
        a, b = i*n, (i+1)*n
        faces += [(a+k, a+(k+1) % n, b+(k+1) % n, b+k) for k in range(n)]
    return [p for ring in rings for p in ring], faces


# How big the ball at a joint is, and how wide the ends are that meet there, both as shares of the width of a segment.
# The smaller the ends, the further it bends before they meet: about 135 degrees with these.
BALL, WRIST = 1.3, .5
# The same for slim ones, whose balls are hardly wider than they are, and which narrow over a longer way.
SLIM_BALL, SLIM_WRIST = 1.08, .44


def socket(z, ball, wide, sides, up):
    """Rings of a hollow that fits a ball around z, from its rim inwards. The hollow opens downwards if `up` is 1."""
    return [[Vector((r*math.cos(a), r*math.sin(a), z + up*math.sqrt(max(ball*ball - r*r, 0))))
             for a in (math.tau*(k+.5)/sides for k in range(sides))] for r in (wide, wide*.6, wide*.15)]


def segment(e, length, start, end, next_start=None):
    """Along Z from the joint at 0: a ball there, a tapered prism, and a socket for the ball of the next segment, whose
    width at its start is `next_start`. Without a next one it ends in a blunt tip."""
    slim = e.style == 'FLOWING'
    size, wrist, slope = (SLIM_BALL, SLIM_WRIST, 2) if slim else (BALL, WRIST, 1.2)
    sides, ball = e.sides, size*start
    # The limb is thicker where it leaves its own ball, as thin glass snaps there.
    stem = wrist*1.3 if slim else wrist

    def ring(z, r):
        return [Vector((r*math.cos(a), r*math.sin(a), z)) for a in (math.tau*(k+.5)/sides for k in range(sides))]
    low = ball*.8
    if next_start:
        far = size*next_start
        wide = min(wrist*next_start, end)
        high = length - math.sqrt(far*far - wide*wide)
    else:
        far, high = 0, length
    # It narrows towards its joints over some distance, so that two of them can fold up tightly.
    room = .4*(high-low)
    rings = [ring(ball*.4, stem*start), ring(low, stem*start), ring(low + min(slope*start, room), start)]
    if next_start:
        rings += [ring(high - min(slope*end, room), end), *socket(length, far, wide, sides, -1)]
    else:
        rings += [ring(high, end), ring(high + .7*end, .5*end)]
    points, faces = loft(rings)
    round_points, round_faces = spheroid([ball]*3, *((8, 5) if e.faceted else (24, 14) if slim else (16, 10)))
    return points + round_points, faces + [tuple(len(points) + k for k in face) for face in round_faces]


# For flowing segments: how far around its ball a hollow reaches, and where the ball ends and the limb starts, in degrees
# from the axis. What is left of 180 is how far a joint bends, in every direction.
CUP, STEM = 56, 60


def flowing(path, side, place, width, ball, next_ball=None, steps=14):
    """A smooth limb along a path from the joint at its start, where it has a ball, to a hollow for the next ball.
    `path` and `width` take a share of its length. Where one limb ends and the next starts, their outlines meet at
    the ball, so that only a fine seam shows. Returns its rings, and the share where each is, or None for the rest."""
    around, back = 24, place.inverted()
    fine = [path(i/64)[0] for i in range(65)]
    long = sum((b-a).length for a, b in zip(fine, fine[1:]))

    def ring(middle, way, r):
        front = side.cross(way)
        return [back @ (middle + side*r*math.cos(a) + front*r*math.sin(a))
                for a in (math.tau*k/around for k in range(around))]

    at, way = path(0)
    rings, shares = [], []
    for angle in (176, 160, 142, 124, 106, 90, 75, STEM):
        a = math.radians(angle)
        rings.append(ring(at + way*ball*math.cos(a), way, ball*math.sin(a)))
        shares.append(None)
    stem, start = ball*math.sin(math.radians(STEM)), ball*math.cos(math.radians(STEM))/long
    if next_ball:
        rim, stop = next_ball*math.sin(math.radians(CUP)), 1 - next_ball*math.cos(math.radians(CUP))/long
    else:
        rim, stop = width(1)*.8, 1
    for i in range(1, steps+1):
        x = i/steps
        # More rings near the ends, where the outline changes quickly.
        share = start + (stop-start)*(x - math.sin(math.tau*x)/math.tau*.6)
        # From the ball to the full width, and back to the rim of the hollow.
        opens = smoothstep((share-start)*long/(1.3*ball))
        closes = smoothstep((stop-share)*long/(1.3*next_ball)) if next_ball else 1
        r = width(share)
        r = r + (stem-r)*(1-opens)
        r = r + (rim*1.04-r)*(1-closes)
        middle, way = path(share)
        rings.append(ring(middle, way, r))
        shares.append(share)
    at, way = path(1)
    if next_ball:
        for angle in (CUP, 38, 20, 5):
            a = math.radians(angle)
            rings.append(ring(at - way*next_ball*math.cos(a), way, next_ball*math.sin(a)))
            shares.append(None)
    else:
        for a in (35, 65, 86):
            a = math.radians(a)
            r = width(1)
            rings.append(ring(at + way*r*math.sin(a), way, r*math.cos(a)))
            shares.append(None)
    return rings, shares


def hermite(p0, m0, p1, m1):
    """A curve between two points, with these directions there."""
    def path(x):
        at = (2*x**3-3*x*x+1)*p0 + (x**3-2*x*x+x)*m0 + (3*x*x-2*x**3)*p1 + (x**3-x*x)*m1
        way = (6*x*x-6*x)*p0 + (3*x*x-4*x+1)*m0 + (6*x-6*x*x)*p1 + (3*x*x-2*x)*m1
        return at, way.normalized()
    return path


def limb(e, start, end, side, r0, r1, r2=None, ways=None, facets=False):
    """A segment from joint to joint in the style of the enemy: where it goes, its points and its faces. `r2` is how
    wide the next one starts, if there is one, and `ways` how it curves at both ends. With facets it is straight, and
    its grid runs along it, so that flat sides stay flat where they are cut."""
    if e.style == 'CARVED' or facets:
        return aimed(start, end, side), *segment(e, (end-start).length, r0, r1, r2)
    long = (end-start).length
    way0, way1 = ways or [(end-start).normalized()]*2
    place = aimed(start, start + way0, side)
    side = place.col[0].to_3d()
    # A little fuller in the first half, like a muscle.
    return place, *loft(flowing(hermite(start, way0*long, end, way1*long), side, place,
                                lambda x: (r0 + (r1-r0)*x) * (1 + .16*math.sin(math.pi*x**.8)),
                                FLOW_BALL*r0, FLOW_BALL*r2 if r2 else None)[0])


FLOW_BALL = 1.06


def aimed(at, to, side):
    """Turns Z from one point to another, with X as close to `side` as it goes."""
    z = (to - at).normalized()
    y = z.cross(side).normalized()
    turn = Matrix((y.cross(z), y, z)).transposed().to_4x4()
    return Matrix.Translation(at) @ turn


def spider_parts(e):
    """Yields the name of each part, the one it hangs on, its material, cell size, place, points and faces."""
    cell, thick = e.cell, e.leg_thickness
    middle = SPIDER_BODY
    yield "body", None, "spider shell", cell, Matrix.Translation(middle), *round_part(e, SPIDER_BODY_RADII)

    # The abdomen hangs on a narrow waist, with its back end lower.
    joint = middle + Vector((0, .61756, .06))
    yield "waist", "body", "spider shell", cell*.6, Matrix.Translation(joint), *round_part(e, (.13, .2, .12), 20, 10)
    big = Vector((.49129, .59472, .47836)) * e.abdomen
    tilt = Matrix.Rotation(math.radians(-14), 4, 'X')
    offset = Vector((0, .93*big.y, .42*big.z))
    points, faces = round_part(e, big, 40, 20)
    at = Matrix.Translation(joint + Vector((0, .1, 0)))
    yield "abdomen", "waist", "spider shell", cell*.75, at, [offset + tilt @ p for p in points], faces
    points, faces = hourglass(big)
    yield "hourglass-inset", "abdomen", "spider mark", cell*.4, at, [offset + tilt @ p for p in points], faces
    for name, x in (("L", .09), ("R", -.09)):
        tail = Vector((x*.64643*e.abdomen, big.y*.93, -big.z*.3))
        base = at @ (offset + tilt @ tail)
        tip = base + Vector((x*.8, 1, -.45)).normalized()*.08404*e.abdomen
        yield f"spinneret-{name}", "abdomen", "spider shell", cell*.4, *limb(
            e, base, tip, Vector((1, 0, 0)), .03*e.abdomen, .02263*e.abdomen)

    for name, side in (("L", 1), ("R", -1)):
        # Its ball only just touches the front of the body.
        way = Vector((side*.24, -.9, -.36)).normalized()
        base = middle + Vector(a*b for a, b in zip(way, SPIDER_BODY_RADII)) + way*BALL*.08*.85
        tip = base + Vector((side*.02, -.12, -.24))
        yield f"jaw-{name}", "body", "spider shell", cell*.5, *limb(e, base, tip, Vector((1, 0, 0)), .08, .062, .045)
        end = tip + Vector((-side*.07, .06, -.2))
        yield f"fang-{name}", f"jaw-{name}", "spider shell", cell*.4, *limb(e, tip, end, Vector((1, 0, 0)), .045, .018)

    # The neck is modelled in proportions that are easy to read. Rufus then narrowed and shortened all of it by hand.
    for name, above, material, size, place, points, faces in spider_neck(e):
        def shaped(p):
            return SPIDER_NECK + SPIDER_NECK_SHAPE @ (p - SPIDER_NECK)

        at = shaped(place.translation)
        turned = Matrix.Translation(at) @ place.to_3x3().to_4x4()
        if name.startswith("neck"):
            turned = aimed(at, at + SPIDER_NECK_SHAPE @ place.col[2].to_3d(), Vector((1, 0, 0)))
        back = turned.inverted()
        points = [back @ shaped(place @ p) for p in points]
        if name.startswith("neck"):
            # How far along the neck each ring is, by its height in this part.
            shares, around = material
            heights = [sum(p.z for p in points[i*around:(i+1)*around])/around for i in range(len(shares))]
            material = [(z*e.size, share) for z, share in zip(heights, shares) if share is not None]
        yield name, above, material, size, turned, points, faces

    for pair, (angle, long) in enumerate(SPIDER_LEGS, 1):
        for name, side in (("L", 1), ("R", -1)):
            a = math.radians(angle)
            out = Vector((side*math.sin(a), -math.cos(a), 0))
            across = Vector((-out.y, out.x, 0))
            # On the rim of the body, a little inside.
            rim = 1/math.hypot(out.x/SPIDER_BODY_RADII.x, out.y/SPIDER_BODY_RADII.y)
            hip = middle + out*rim*.82 + Vector((0, 0, -.04))
            reach = e.reach*long
            tip = .024*thick
            # The ball of the hip only just touches the body.
            outer = middle + out*(rim + (BALL if e.style == 'CARVED' else SLIM_BALL)*.085*thick*.85) + Vector((0, 0, .02))
            # A short joint at the body, up to the big knee, and out and down from there.
            knee = hip + out*(.24 + .38*reach) + Vector((0, 0, .1 + e.knees*(.45 + .55*long)))
            end = hip + out*(.24 + .92*reach)
            end.z = .7*tip
            # The foot goes on almost like the section above it, a little wider: the joint is inside of the straight line.
            lower = end - knee
            inside = (lower.cross(across)).normalized()
            inside = inside if inside.dot(out) < 0 else -inside
            bow = lower.length * math.radians(FOOT_WIDENS) * SHIN*(1 - SHIN)
            joints = [outer, outer + out*.27 + Vector((0, 0, .13)), knee, knee + lower*SHIN + inside*bow, end]
            above = f"{name}{pair}"
            hangs_on = "body"
            # One arch from the hip over the knee to the tip. Joints lie on it, so nothing has a kink there.
            femur, tibia, foot = ((b-a).normalized() for a, b in zip(joints[1:], joints[2:]))
            up = Vector((0, 0, 1))
            ways = [(out + up*.25).normalized(), (femur + up*.35).normalized(), (out - up*.3).normalized(),
                    (tibia + foot).normalized(), (foot - up*.2).normalized()]
            widths = ((.085, .092), (.088, .072), (.08, .05), (.05, .024))
            for n, bone in enumerate(("coxa", "femur", "tibia", "foot")):
                part, start, end = f"{bone}-{above}", joints[n], joints[n+1]
                r0, r1, r2 = (r*thick for r in (*widths[n], widths[n+1][0] if n < 3 else 0))
                yield (part, hangs_on, "spider shell", cell*.5,
                       *limb(e, start, end, across, r0, r1, r2, ways[n:n+2], e.faceted_legs))
                hangs_on = part


def hourglass(big):
    """Two triangles that meet at their tips, on the underside of the abdomen towards the back."""
    rows, columns = 16, 6
    def point(i, k, out):
        v, u = 2*i/rows - 1, 2*k/columns - 1
        along, across = math.radians(36 + 32*v), u*(.055 + .27*abs(v))
        p = Vector((math.sin(across), math.cos(across)*math.sin(along), -math.cos(across)*math.cos(along)))
        return Vector(a*b*out for a, b in zip(p, big))
    rings = []
    for i in range(rows+1):
        rings.append([point(i, k, 1.012) for k in range(columns+1)] + [point(i, k, .9) for k in range(columns, -1, -1)])
    return loft(rings)


def vertebra(e, along, radius, t0, t1, place):
    """One carved piece of a neck that doesn't hide its joints: a cup that opens downwards over the ball of the one
    below, with a ball of its own on top and a spine at the back."""
    around, back, side = 8, place.inverted(), Vector((1, 0, 0))
    tall = (along(t1)[0]-along(t0)[0]).length

    def ball_at(t):
        # The same for both pieces that meet there, so that the hollow fits the ball.
        lengths = [(along(b)[0]-along(a)[0]).length for a, b in ((t+t0-t1, t), (t, t+t1-t0)) if a > -1e-6 and b < 1+1e-6]
        return .62*min(radius(t), *lengths)

    def ring(at, r):
        t = t0 + (t1-t0)*at
        middle, way = along(t)
        front = side.cross(way)
        return [back @ (middle + side*r*math.cos(a) + front*r*math.sin(a))
                for a in (math.tau*(k+.5)/around for k in range(around))]

    # From the hollow under it outwards, up the cup, and to the narrow end that carries the ball.
    low, high = ball_at(t0), ball_at(t1)
    if t0 == 0:
        rings, shares = [ring(0, radius(0))], [t0]
    else:
        rings = list(reversed(socket(0, low, low*.8, around, 1)))
        shares = [None]*len(rings)
    lip = low*.6/tall
    # The first one is the widest and leans the most, so it leaves more room for the cup above it.
    for at, wide in ((lip, 1.22), (max(.6, lip + .12), 1.1)) if t0 else ((.2, 1), (.5, .75)):
        rings.append(ring(at, radius(t0 + (t1-t0)*at)*wide))
        shares.append(t0 + (t1-t0)*at)
    rings.append(ring(1 - .35*high/tall, high*.8))
    shares.append(t1)
    points, faces = loft(rings)

    def add(more, sides):
        nonlocal points, faces
        faces = faces + [tuple(len(points) + k for k in face) for face in sides]
        points = points + more

    top, up = along(t1)
    more, sides = spheroid([high]*3, 12, 8)
    add([back @ (top + p) for p in more], sides)
    if t0 == 0:
        # It stands in the body, where a spine would be in the way.
        return (shares, around), e.cell*.4, place, points, faces
    middle, way = along(t0 + (t1-t0)*max(.45, lip))
    behind, r = -side.cross(way), radius((t0+t1)/2)
    if behind.y < 0:
        behind = -behind
    # The spine starts outside the hollow and points a bit down, but stays above the cup below.
    add(*loft([[back @ (middle + behind*r*out + side*x*wide*r + way*(z*high_ + drop)*tall)
                for x, z in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
               for out, wide, high_, drop in ((.75, .3, .16, .1), (1.4, .22, .15, .1), (2.1, .08, .06, 0))]))
    return (shares, around), e.cell*.4, place, points, faces


def spider_neck(e):
    """The human part: pieces of neck, a head, eight eyes, and a smile with fangs."""
    long, big = e.neck, e.head
    base = SPIDER_NECK
    # It rises out of the front of the body, leans back, and holds the head forward.
    curve = [base, base + Vector((0, -.3, .42))*long, base + Vector((0, .14, .86))*long, base + Vector((0, -.12, 1.32))*long]

    def along(t):
        s = 1-t
        at = s**3*curve[0] + 3*s*s*t*curve[1] + 3*s*t*t*curve[2] + t**3*curve[3]
        way = 3*s*s*(curve[1]-curve[0]) + 6*s*t*(curve[2]-curve[1]) + 3*t*t*(curve[3]-curve[2])
        return at, way.normalized()

    def radius(t):
        # Wide where it leaves the body, slender in the middle, and wider again under the skull.
        return .125 + .13*(1 - smoothstep(t/.38)) + .035*smoothstep((t-.6)/.4)*big

    side, hangs_on = Vector((1, 0, 0)), "body"
    if e.style == 'CARVED':
        joints = [n/e.neck_pieces for n in range(e.neck_pieces+1)]
    else:
        # The first piece reaches up to where the neck is slender.
        joints = [0] + [.3 + .7*n/max(e.neck_pieces-1, 1) for n in range(e.neck_pieces)]
        joints[-1] = 1
    for n, (t0, t1) in enumerate(zip(joints, joints[1:]), 1):
        place = aimed(along(t0)[0], along(t0)[0] + along(t0)[1], side)
        if e.style == 'CARVED':
            made = vertebra(e, along, radius, t0, t1, place)
        else:
            def between(x):
                return t0 + (t1-t0)*x

            rings, shares = flowing(lambda x: along(between(x)), side, place, lambda x: radius(between(x)),
                                    FLOW_BALL*radius(t0) if n > 1 else radius(0),
                                    FLOW_BALL*radius(t1) if n < e.neck_pieces else None)
            shares = [None if x is None else between(x) for x in shares]
            made = ((shares, len(rings[0])), e.cell*.45, place, *loft(rings))
        yield f"neck-{n}", hangs_on, *made
        hangs_on = f"neck-{n}"

    def skull(p):
        down, up = smoothstep(-p.z), max(p.z, 0)
        # Towards the chin it gets narrower, but the chin itself is blunt.
        blunt = max(math.hypot(p.x, p.y), 1e-6)**(-.3*down)
        x = p.x * blunt * (1 - .44*down) * (1 + .05*up)
        # The back of the head is long, and the jaw is flat underneath.
        y = p.y * blunt * (1.1 - .62*down if p.y > 0 else .95 - .1*down) - .1*down
        return Vector((x, y, p.z))

    radii = Vector((.33, .4, .46)) * big
    nape = along(1)[0]
    middle = Vector((0, -.08, .29))*big
    points, faces = round_part(e, radii, 72, 48, skull)
    for p in points:
        if p.y < 0:
            w, out = math.atan2(p.x, -p.y)*FACE, Vector((p.x, p.y, 0)).normalized()
            p += out*features(w, p.z/big)*big
    points = [middle + p for p in points]
    yield "head", hangs_on, "spider skin", e.cell*.55, Matrix.Translation(nape), points, faces

    face = BVHTree.FromPolygons(points, faces)
    n = 0
    # Two rows of four, as on a black widow. The two in the middle of the lower row are where a human has theirs.
    for z, eyes in ((.0, ((.085, .062), (.2, .044))), (.13, ((.06, .04), (.165, .05)))):
        for x, r in eyes:
            for way in (1, -1):
                n += 1
                spot = middle + Vector((way*x, 0, z + .25*x*x))*big
                hit, normal, *_ = face.ray_cast(Vector((spot.x, -9, spot.z)), Vector((0, 1, 0)))
                hit += normal * r*big*.2 + Vector((0, .02729, -.00135))*big
                place = Matrix.Translation(nape + hit)
                yield f"eye-{n}", "head", "spider eye", max(.01, e.cell*.25), place, *spheroid([r*big]*3, 20, 10)
    yield from spider_mouth(e, face, middle, Matrix.Translation(nape))


def tube(middles, fronts, radii, around=16):
    """A round tube through these points, with rounded ends. `fronts` say which way its outside faces at each."""
    last = len(middles) - 1
    rings = []
    for i, (at, front, r) in enumerate(zip(middles, fronts, radii)):
        way = (middles[min(i+1, last)] - middles[max(i-1, 0)]).normalized()
        side = way.cross(front).normalized()
        front = side.cross(way)

        def ring(along, wide):
            return [at + way*along + (side*math.cos(a) + front*math.sin(a))*wide
                    for a in (math.tau*k/around for k in range(around))]
        dome = [(r*math.sin(a), r*math.cos(a)) for a in (math.radians(b) for b in (30, 60, 84))]
        if i == 0:
            rings += [ring(-along, wide) for along, wide in reversed(dome)]
        rings.append(ring(0, r))
        if i == last:
            rings += [ring(*one) for one in dome]
    return loft(rings)


# The face is drawn on a map, in metres around it and up from the middle of the head. This many metres are a radian.
FACE = .26
# How far out the corners of the mouth and the fangs are on the map.
CORNER, FANGS = .152, .078


def mouth_line(w):
    """How high the lips meet."""
    out = abs(w)/CORNER
    # Past the corners it levels off, as the shape of the face follows it there.
    return -.255 + .1*(out*out if out < 1 else 2 - math.exp(2 - 2*out))


def bump(x, wide):
    return math.exp(-.5*(x/wide)**2)


def features(w, z):
    """How far the face stands out from a plain egg, on that map."""
    over = z - mouth_line(w) + .012
    # The upper jaw pushes out over the mouth, and fades towards the eyes. Under it the face falls back to the lower jaw.
    jaw = .078*bump(w, .1) * (bump(max(over-.045, 0), .058) if over > 0 else 1 - .45*smoothstep(-over/.05))
    jaw *= smoothstep((z + .455)/.08)
    # Room for the fangs in front of the lower lip.
    jaw -= .056*bump(abs(w) - FANGS, .036)*smoothstep(-over/.04)*smoothstep((z + .43)/.08)
    chin = .06*bump(w, .07)*bump(z + .4, .035)
    cheeks = .022*bump(abs(w) - .235, .055)*bump(z + .03, .06) - .02*bump(abs(w) - .2, .05)*bump(z + .25, .06)
    brow = .016*bump(z - .215, .035)*bump(w, .2)
    return jaw + chin + cheeks + brow


def spider_mouth(e, face, middle, place):
    """A smile that puckers for a kiss: full lips that are almost closed and end in points that curve up, the dark between
    them, and two fangs that come down from the upper jaw, behind the upper lip and in front of the lower one."""
    big, cell = e.head, max(.01, e.cell*.25)

    def on_face(w, z):
        a = w/FACE
        out = Vector((math.sin(a), -math.cos(a), 0))
        # From outside, as the ray would otherwise find the inside of the skull.
        return face.ray_cast(middle + Vector((0, 0, z))*big + out*9, -out)[0], out

    def upper(w):
        """Height, how far in front of the face its middle is, and radius."""
        x = 1 - min(abs(w)/CORNER, 1)**2
        r = .003 + .0225*x**.75 + .014*bump(w, .05)
        # Two peaks of a cupid's bow, and a bulge around the top of each fang.
        z = mouth_line(w) + .78*r*smoothstep(x*4) + .022*bump(abs(w) - .032, .015)
        return z, .3*r + .012*bump(w, .045) + .02*bump(abs(w) - FANGS, .026), r

    def lower(w):
        x = 1 - min(abs(w)/CORNER, 1)**2
        r = .003 + .02*x**.75 + .02*bump(w, .042)
        gap = .004*x + .004*bump(w, .028)
        return mouth_line(w) - (.8*r + gap)*smoothstep(x*4), r

    def upper_at(w):
        z, forward, r = upper(w)
        spot, out = on_face(w, z)
        return spot + out*forward*big, out, r*big

    def lower_at(w):
        z, r = lower(w)
        # It lies on the lower jaw, which is hollow behind the fangs, and is pushed forward between them.
        spot, out = on_face(w, z)
        return spot + out*(.35*r + .02*bump(w, .03))*big, out, r*big

    spread = [CORNER*k/40 for k in range(-40, 41)]
    # Two parts, so that she can open her mouth later. The lower one ends before the corners, where the game would
    # cut the upper one out of it. Their cells are small, so that the game sees no gaps where they are thin.
    for name, line in (("upper", [upper_at(w) for w in spread]), ("lower", [lower_at(w*.93) for w in spread])):
        middles, fronts, radii = (list(one) for one in zip(*line))
        # The face under them has flat bits, which would show as ripples.
        for _ in range(6):
            middles[1:-1] = [(a + b*2 + c)/4 for a, b, c in zip(middles, middles[1:], middles[2:])]
        yield f"lip-{name}", "head", "spider lips", e.cell*.2, place, *tube(middles, fronts, radii)

    # Only behind the opening between the fangs, as the game cuts an inset out of everything that it overlaps, and
    # the lips would fall apart.
    rings = []
    for k in range(-20, 21):
        w = .056*k/20
        a, b = lower(w)[0], upper(w)[0]
        spots = [on_face(w, a + (b-a)*(.2 + .6*i/6)) for i in range(7)]
        rings.append([p + out*.004*big for p, out in spots] + [p - out*.04*big for p, out in reversed(spots)])
    yield "mouth-inset", "head", "spider maw", cell, place, *loft(rings)

    for name, way in (("L", 1), ("R", -1)):
        at, out, r = upper_at(way*FANGS)
        root = at - out*.014*big
        down, long = Vector((0, 0, -1)), .25*big
        tip = root + down*long + out*.004*big
        path = hermite(root, (down + out*.13).normalized()*long, tip, (down - out*.12).normalized()*long)
        shares = [i/18 for i in range(19)]
        points, faces = tube([path(x)[0] - root for x in shares], [out]*19,
                             [(.004 + .022*(1-x)**.7)*big for x in shares])
        yield f"bite-{name}", "head", "spider fang", cell, place @ Matrix.Translation(root), points, faces


# Parts that sit still on the one they hang on, so they have no bone of their own.
SPIDER_FIXED = ("hourglass", "eye", "lip", "mouth", "bite")
# What each is called, how the names of its parts start, what makes them, and which of them have no bone.
ENEMIES = {"SPIDER": ("spiderCreature", "spider", spider_parts, SPIDER_FIXED)}


def enemy_material(name):
    made = bpy.data.materials.get(name)
    if made:
        return made
    color, roughness, coat, metallic, transmission = ENEMY_MATERIALS[name]
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    made.diffuse_color = (*color, 1)
    made.roughness = roughness
    inputs = made.node_tree.nodes["Principled BSDF"].inputs
    inputs["Base Color"].default_value = (*color, 1)
    inputs["Roughness"].default_value = roughness
    inputs["Coat Weight"].default_value = coat
    inputs["Metallic"].default_value = metallic
    inputs["Transmission Weight"].default_value = transmission
    return made


def fade_mapping(mesh, cell):
    """Maps an image once onto the grid that the game puts around a part. The game lays images on carvable things by
    position, from the lowest corner of that grid, and repeats them. So the image has to be as tall as the grid, and
    then nothing repeats. Returns where the image starts, and how many metres it covers."""
    heights = [v.co.z for v in mesh.vertices]
    start = math.floor(min(heights)/cell + 1e-3) * cell
    tall = (math.ceil(max(heights)/cell - 1e-3) + 1) * cell - start
    uvs = mesh.uv_layers.new(name="fade").uv
    for loop in mesh.loops:
        x, _, z = mesh.vertices[loop.vertex_index].co
        uvs[loop.index].vector = (.5 + x/tall, (z-start)/tall)
    return start, tall


def fade_images(name, looks, stops, start, tall, known=(None, None)):
    """Two images that fade upwards from one look to another: one of the colour, and one with the coat in red, the
    roughness in green and the metalness in blue, which is where a GLB has them. `stops` are heights, and how far along the neck those are."""
    side = 128
    rows = start + (np.arange(side)+.5)/side*tall
    zs, shares = (np.array(one) for one in zip(*stops))
    # Goes on in the same way past both ends, where the domes are.
    at = np.interp(rows, zs, shares)
    at += np.minimum(rows-zs[0], 0)*(shares[1]-shares[0])/(zs[1]-zs[0])
    at += np.maximum(rows-zs[-1], 0)*(shares[-1]-shares[-2])/(zs[-1]-zs[-2])
    x = np.clip((at-NECK_FADE[0])/(NECK_FADE[1]-NECK_FADE[0]), 0, 1)
    x = (x*x*(3-2*x))[:, None]
    (dark, *gloss0), (pale, *gloss1) = (ENEMY_MATERIALS[look] for look in looks)

    def encoded(color):
        # Blended as sRGB, which looks even. An image holds that anyway.
        return np.array([12.92*c if c <= .0031308 else 1.055*c**(1/2.4) - .055 for c in color])

    one = np.ones_like(x)
    pictures = (np.hstack([(1-x)*encoded(dark) + x*encoded(pale), one]),
                np.hstack([(1-x)*gloss0[n] + x*gloss1[n] for n in (1, 0, 2)] + [one]))
    made = []
    for image, kind, picture in zip(known, ("color", "gloss"), pictures):
        if not image:
            image = bpy.data.images.new(f"{name} {kind}", side, side, is_data=kind == "gloss")
        image.pixels.foreach_set(np.repeat(picture[:, None], side, axis=1).astype(np.float32).ravel())
        image.update()
        image.pack()
        made.append(image)
    return made


def fade_material(name, images):
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    made.diffuse_color = (.2, .15, .13, 1)
    nodes, links = made.node_tree.nodes, made.node_tree.links
    shader = nodes["Principled BSDF"]
    split = nodes.new("ShaderNodeSeparateColor")
    split.location = (-250, 0)
    for image, y, target in zip(images, (300, 0), (shader.inputs["Base Color"], split.inputs[0])):
        node = nodes.new("ShaderNodeTexImage")
        node.image, node.location = image, (-550, y)
        links.new(node.outputs["Color"], target)
    links.new(split.outputs["Red"], shader.inputs["Coat Weight"])
    links.new(split.outputs["Green"], shader.inputs["Roughness"])
    links.new(split.outputs["Blue"], shader.inputs["Metallic"])
    return made


def fade(thing, name, looks, stops, cell):
    """Gives a part of the neck its share of the fade. Leaves a material that somebody else put there alone."""
    start, tall = fade_mapping(thing.data, cell)
    thing["texture_size"] = round(tall, 5)
    old = thing.data.materials[0] if thing.data.materials else None
    images = [node.image for node in old.node_tree.nodes if node.type == 'TEX_IMAGE'] if old else []
    if old and not (len(images) == 2 and all(image and "dungeon_fade" in image for image in images)):
        return
    images.sort(key=lambda image: image.colorspace_settings.is_data)
    if old and old.users == 1:
        fade_images(name, looks, stops, start, tall, images)
        clear_as(old, looks)
        return
    # New, or shared with a copy of this enemy that may have another shape.
    images = fade_images(name, looks, stops, start, tall)
    for image in images:
        image["dungeon_fade"] = True
    thing.data.materials.clear()
    thing.data.materials.append(fade_material(name, images))
    clear_as(thing.data.materials[0], looks)


def clear_as(material, looks):
    """Lets as much light through as the two looks do on average, as an image can't say that."""
    shader = material.node_tree.nodes["Principled BSDF"]
    shader.inputs["Transmission Weight"].default_value = sum(ENEMY_MATERIALS[look][4] for look in looks)/2


def enemy_mesh(name, points, faces, size, old=None):
    """A mesh with this shape: the old one, if nothing else uses it."""
    if old and old.users == 1 and not old.library and not old.shape_keys:
        mesh = old
        mesh.clear_geometry()
    else:
        mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([p*size for p in points], [], faces)
    # Round parts are smooth, unless they are cut like gems. Prisms keep their edges.
    mesh.polygons.foreach_set("use_smooth", [len(points) > 100] * len(faces))
    if len(points) > 100:
        mesh.set_sharp_from_angle(angle=math.radians(29))
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    return mesh


def enemy_root(obj):
    """The empty of the enemy that an object belongs to."""
    while obj and "dungeon_enemy_kind" not in obj:
        obj = obj.parent
    return obj


def bone_name(key):
    """`femur-L1` becomes `femur1.L`: Blender mirrors poses between bones whose names end in .L and .R."""
    kind, _, rest = key.partition("-")
    return f"{kind}{rest[1:]}.{rest[0]}" if rest[:1] in ("L", "R") else key


def enemy_bones(made, places, fixed, size):
    """The bones that turn the parts: name, parent, matrix at the joint with Y along the bone, length, and whether it
    starts right where its parent ends."""
    moving = {key: (above, points) for key, above, _, _, _, points, _ in made if not key.startswith(fixed)}
    below = {key: [k for k, (above, _) in moving.items() if above == key] for key in moving}
    bones = []
    for key, (above, points) in moving.items():
        place = places[key]
        joint = place.translation
        middle = sum(points, Vector()) / len(points) * size
        if len(below[key]) == 1:
            # To the next joint.
            along = places[below[key][0]].translation - joint
        elif middle.length < .01*size:
            # It turns about its middle, so its bone only shows where its front is.
            along = Vector((0, .6*min(p.y for p in points)*size, 0))
        else:
            # Through the middle to the far end.
            way = middle.normalized()
            along = place.to_3x3() @ (way * max(p.dot(way) for p in points) * size)
        y = along.normalized()
        z = place.col[0].to_3d().cross(y).normalized()
        turn = Matrix((y.cross(z), y, z)).transposed().to_4x4()
        bones.append((bone_name(key), bone_name(above) if above else None, Matrix.Translation(joint) @ turn,
                      along.length, bool(above) and len(below[above]) == 1))
    return bones


def enemy_armature(root):
    return next((thing for thing in root.children if "dungeon_enemy_armature" in thing), None)


def shape_armature(root, bones):
    """Gives an enemy its bones, or moves those that it has to where its joints are now. Poses, animations, constraints
    and bones that somebody added stay."""
    armature = enemy_armature(root)
    if not armature:
        name = f"{root.name}-armature"
        armature = bpy.data.objects.new(name, bpy.data.armatures.new(name))
        root.users_collection[0].objects.link(armature)
        armature["dungeon_enemy_armature"] = True
        armature.parent = root
        # The bones are inside of the parts.
        armature.show_in_front = True
        armature.data.display_type = 'STICK'
    elif armature.data.users > 1:
        # A linked copy of an enemy has sliders of its own.
        armature.data = armature.data.copy()
    old, new = set(root.get("dungeon_enemy_bones", "").split()), [bone[0] for bone in bones]
    known = set(armature.data.bones.keys())
    layer = bpy.context.view_layer
    active, mode = layer.objects.active, bpy.context.mode
    hidden = armature.hide_get(), armature.hide_viewport
    if mode == 'POSE':
        bpy.ops.object.mode_set(mode='OBJECT')
    # Bones can only be changed in the edit mode of a visible armature.
    armature.hide_viewport = False
    armature.hide_set(False)
    layer.objects.active = armature
    bpy.ops.object.mode_set(mode='EDIT')
    try:
        edit = armature.data.edit_bones
        for name in old - set(new):
            if name in edit:
                edit.remove(edit[name])
        for name in new:
            if name in edit:
                edit[name].use_connect = False
            else:
                edit.new(name)
        for name, _, place, long, _ in bones:
            bone = edit[name]
            bone.head, bone.tail = (0, 0, 0), (0, long, 0)
            bone.matrix = place
        for name, above, _, _, joined in bones:
            edit[name].parent = edit[above] if above else None
            edit[name].use_connect = joined
    finally:
        bpy.ops.object.mode_set(mode='OBJECT')
        armature.hide_set(hidden[0])
        armature.hide_viewport = hidden[1]
        layer.objects.active = active
        if mode == 'POSE' and active:
            bpy.ops.object.mode_set(mode='POSE')
    for name, above, _, _, joined in bones:
        if name not in known and above and not joined:
            # Parts turn in their sockets, and only the body can be pulled away, which takes all the others along.
            armature.pose.bones[name].lock_location = (True, True, True)
    root["dungeon_enemy_bones"] = " ".join(new)
    return armature


def build_enemy(root):
    """Makes the parts of an enemy, or gives those that it has their new shape. What somebody deleted stays deleted."""
    e = root.dungeon_enemy
    _, prefix, parts, fixed = ENEMIES[root["dungeon_enemy_kind"]]
    _, dark, pale, breaks_like = ENEMY_SUBSTANCES[e.substance]
    looks = {"spider shell": dark, "spider skin": pale}
    known = {thing["dungeon_enemy_part"]: thing for thing in root.children_recursive if "dungeon_enemy_part" in thing}
    before = set(root.get("dungeon_enemy_parts", " ".join(known)).split())
    made = list(parts(e))
    places = {key: Matrix.Translation(place.translation*e.size) @ place.to_quaternion().to_matrix().to_4x4()
              for key, _, _, _, place, _, _ in made}
    # Fewer pieces of neck than before.
    for key in known.keys() - places.keys():
        bpy.data.objects.remove(known.pop(key))
    armature = shape_armature(root, enemy_bones(made, places, fixed, e.size))
    for key, above, material, cell, _, points, faces in made:
        thing = known.get(key)
        if not thing and key in before:
            continue
        name = f"{prefix}-{key}-mesh-sdf" if not key.endswith("-inset") else f"{prefix}-{key[:-6]}-mesh-sdf-inset"
        mesh = enemy_mesh(name, points, faces, e.size, thing and thing.data)
        if thing and thing.data != mesh:
            for one in thing.data.materials:
                mesh.materials.append(one)
            thing.data = mesh
        if not thing:
            thing = bpy.data.objects.new(name, mesh)
            root.users_collection[0].objects.link(thing)
            thing["dungeon_enemy_part"] = key
        # The game takes no smaller ones.
        thing["cell_size"] = max(.01, round(cell*e.size, 4))
        if isinstance(material, str):
            wear(mesh, looks.get(material, material))
        else:
            fade(thing, f"{prefix} {key}", (dark, pale), material, thing["cell_size"])
        behave(thing, breaks_like)
        bone = armature.data.bones[bone_name(above if key.startswith(fixed) else key)]
        thing.parent, thing.parent_type, thing.parent_bone = armature, 'BONE', bone.name
        thing.matrix_parent_inverse.identity()
        # What is parented to a bone counts from its far end.
        thing.matrix_basis = (bone.matrix_local @ Matrix.Translation((0, bone.length, 0))).inverted() @ places[key]
        known[key] = thing
    root["dungeon_enemy_parts"] = " ".join(places)


def wear(mesh, look):
    """Gives a part its material, unless somebody gave it another one."""
    if not mesh.materials:
        mesh.materials.append(enemy_material(look))
    elif mesh.materials[0] and mesh.materials[0].name in ENEMY_MATERIALS and mesh.materials[0].name != look:
        mesh.materials[0] = enemy_material(look)


def behave(thing, breaks_like):
    """How the game treats a part. Rigid substances are the same all through, and as heavy as they are."""
    ours = {"breaks_like": breaks_like} if breaks_like else dict(
        zip(("inside_material", "inside_color", "density"), (*ENEMY_INSIDE, 1.0)))
    if breaks_like == "glass":
        # Ordinary glass is too weak for such thin legs. This is as strong as steel, but still shatters.
        ours["strength"] = 200000.0
    for key in ("breaks_like", "strength", "inside_material", "inside_color", "density"):
        if key in ours:
            thing[key] = ours[key]
        elif key in thing:
            del thing[key]


def schedule_enemy(self, context):
    obj = self.id_data
    if isinstance(obj, bpy.types.Object) and self.live and "dungeon_enemy_kind" in obj:
        pending_enemies.add(obj.session_uid)
        if not bpy.app.timers.is_registered(update_enemies):
            bpy.app.timers.register(update_enemies, first_interval=1/60)


pending_enemies = set()


def update_enemies():
    if bpy.context.mode not in ('OBJECT', 'POSE') or bpy.app.is_job_running('RENDER'):
        return .2
    for obj in bpy.context.scene.objects:
        if obj.session_uid in pending_enemies:
            build_enemy(obj)
    pending_enemies.clear()
    # Once a slider has come to rest, and not for each step on its way.
    if bpy.app.timers.is_registered(remember_enemies):
        bpy.app.timers.unregister(remember_enemies)
    bpy.app.timers.register(remember_enemies, first_interval=.2)
    return None


def remember_enemies():
    """Adds an undo step for what the timer changed. Without one, Ctrl+Z after moving a slider can crash Blender."""
    windows = bpy.context.window_manager.windows
    if windows:
        with bpy.context.temp_override(window=windows[0]):
            bpy.ops.ed.undo_push(message="Reshape Enemy")
    return None


class EnemySettings(bpy.types.PropertyGroup):
    kind: EnumProperty(name="Enemy", items=[(key, label, "") for key, (label, *_) in ENEMIES.items()])
    live: BoolProperty(name="Live Update", default=True, update=schedule_enemy,
        description="Reshape the enemy when a number changes. Its bones keep their pose, but parts that were "
                    "moved without their bones go back to them")
    substance: EnumProperty(name="Made of", update=schedule_enemy,
        items=[(key, label, "") for key, (label, *_) in ENEMY_SUBSTANCES.items()])
    faceted: BoolProperty(name="Faceted body", default=False, update=schedule_enemy,
        description="Cut the round parts like gems, with flat sides")
    style: EnumProperty(name="Segments", update=schedule_enemy, items=[
        ('FLOWING', "Flowing", "Smooth limbs that run into each other, with a fine seam at each ball joint"),
        ('CARVED', "Carved", "Tapered prisms with balls between them, and a neck of vertebrae with spines")])
    faceted_legs: BoolProperty(name="Faceted legs", default=True, update=schedule_enemy,
        description="Straight leg sections with flat sides and crisp edges. Otherwise they are round and arched")
    neck_pieces: IntProperty(name="Neck pieces", default=5, min=2, max=16, update=schedule_enemy,
        description="How many rigid pieces the neck has. It bends between them")
    size: FloatProperty(name="Size", default=1.15178, min=.2, max=10, update=schedule_enemy,
        description="1 is a spider about 2.7 m tall")
    neck: FloatProperty(name="Neck length", default=1, min=.3, max=3, update=schedule_enemy)
    head: FloatProperty(name="Head size", default=1, min=.4, max=2.5, update=schedule_enemy)
    abdomen: FloatProperty(name="Abdomen size", default=1, min=.4, max=2, update=schedule_enemy)
    reach: FloatProperty(name="Leg reach", default=2.1, min=1, max=5, update=schedule_enemy,
        description="How far the front legs reach out, in metres at size 1. The others follow")
    knees: FloatProperty(name="Knee height", default=.95, min=.2, max=2.5, update=schedule_enemy,
        description="How far the knees of the front legs are above the body, in metres at size 1")
    leg_thickness: FloatProperty(name="Leg thickness", default=1, min=.5, max=3, update=schedule_enemy)
    sides: IntProperty(name="Carved sides", default=6, min=3, max=12, update=schedule_enemy)
    cell: FloatProperty(name="Cell size", default=.04, min=.02, max=.2, precision=3, update=schedule_enemy,
        description="Cell size for carving the body, in metres at size 1. Thinner parts get smaller ones")


ENEMY_KEYS = ("substance", "faceted", "style", "faceted_legs", "neck_pieces", "size", "neck", "head", "abdomen", "reach", "knees", "leg_thickness", "sides", "cell")


class DUNGEON_OT_enemy(bpy.types.Operator):
    """Generate the enemy at the 3D cursor. Its front is -Y"""
    bl_idname = "dungeon.enemy"
    bl_label = "Generate Enemy"
    bl_options = {'UNDO'}

    def execute(self, context):
        source = context.scene.dungeon_enemy
        name = ENEMIES[source.kind][0]
        home = bpy.data.collections.new(name)
        context.scene.collection.children.link(home)
        root = bpy.data.objects.new(name, None)
        root.empty_display_size = .5
        root.location = context.scene.cursor.location
        home.objects.link(root)
        for key in ("kind", *ENEMY_KEYS):
            setattr(root.dungeon_enemy, key, getattr(source, key))
        root["dungeon_enemy_kind"] = source.kind
        build_enemy(root)
        select_only(context, root)
        return {'FINISHED'}


class DUNGEON_OT_enemy_armature(bpy.types.Operator):
    """Give an enemy from before there were armatures its bones. Its parts get the shape and place that the sliders say"""
    bl_idname = "dungeon.enemy_armature"
    bl_label = "Add Armature"
    bl_options = {'UNDO'}

    @classmethod
    def poll(cls, context):
        root = enemy_root(context.object)
        return context.mode == 'OBJECT' and root and not enemy_armature(root)

    def execute(self, context):
        build_enemy(enemy_root(context.object))
        return {'FINISHED'}


class DUNGEON_OT_export_enemy(bpy.types.Operator, ExportHelper):
    """Save the selected enemy or humanoid as a GLB file of its own, standing at the origin"""
    bl_idname = "dungeon.export_enemy"
    bl_label = "Export as GLB"
    filename_ext = ".glb"
    filter_glob: StringProperty(default="*.glb", options={'HIDDEN'})

    @classmethod
    def poll(cls, context):
        return context.mode == 'OBJECT' and (enemy_root(context.object) or humanoid_root(context.object))

    def execute(self, context):
        enemy = enemy_root(context.object)
        root = enemy or humanoid_root(context.object)
        chosen, active = list(context.selected_objects), context.object
        place = root.matrix_basis.copy()
        # What ties the parts to these sliders stays out of the file, or sliders with other numbers would reshape them
        # once they are imported into a level.
        marks = [(thing, key, thing[key]) for thing in (root, *root.children_recursive)
                 for key in ("dungeon_enemy_kind", "dungeon_enemy_part", "dungeon_enemy_parts",
                             "dungeon_enemy_bones", "dungeon_enemy_armature") if key in thing]
        try:
            for thing, key, _ in marks:
                del thing[key]
            root.matrix_basis = Matrix()
            select_only(context, root)
            for thing in root.children_recursive:
                thing.select_set(True)
            context.view_layer.update()
            return bpy.ops.export_scene.gltf(filepath=self.filepath, export_format='GLB', use_selection=True,
                                             export_extras=True, export_apply=False,
                                             # The bones of a humanoid have to be where they are in its body, which no pose
                                             # bends in the game.
                                             export_rest_position_armature=not enemy)
        finally:
            for thing, key, value in marks:
                thing[key] = value
            root.matrix_basis = place
            select_only(context, active)
            for thing in chosen:
                thing.select_set(True)


# Everybody that the game walks with on two legs hangs on an object whose name starts with this.
HUMANOID = "humanoidCreature"
# The joints of a human who is 2 m tall and faces -Y, in metres. Each bone has what it hangs on, where it starts and
# where it ends. Those of the right side are mirrored. The game goes by the names, which are those of Mixamo, and by
# where bones start. `Build::default` in crates/sdfengine-characters/src/jelly_man/build.rs has the same numbers.
ARMS_DROP, LEGS_SPREAD = .3, .13
ARM = Vector((math.cos(ARMS_DROP), 0, -math.sin(ARMS_DROP)))
LEG = Vector((math.sin(LEGS_SPREAD), 0, -math.cos(LEGS_SPREAD)))
SHOULDER, HIP = Vector((.24, 0, 1.55)), Vector((.18, 0, 1.02))
ELBOW, HAND = SHOULDER + .32*ARM, SHOULDER + .64*ARM
KNEE, ANKLE = HIP + .5*LEG, HIP + .92*LEG
HUMAN_BONES = [
    ("Hips", None, Vector((0, 0, 1.05)), Vector((0, 0, 1.35))),
    ("Spine2", "Hips", Vector((0, 0, 1.35)), Vector((0, 0, 1.6))),
    ("Head", "Spine2", Vector((0, 0, 1.6)), Vector((0, 0, 1.9))),
    ("LeftShoulder", "Spine2", Vector((.08, 0, 1.55)), SHOULDER),
    ("LeftArm", "LeftShoulder", SHOULDER, ELBOW),
    ("LeftForeArm", "LeftArm", ELBOW, HAND),
    ("LeftHand", "LeftForeArm", HAND, HAND + .1*ARM),
    ("LeftUpLeg", "Hips", HIP, KNEE),
    ("LeftLeg", "LeftUpLeg", KNEE, ANKLE),
    ("LeftFoot", "LeftLeg", ANKLE, ANKLE + Vector((0, -.1, -.05))),
]
# The outline of a gingerbread man: lines from one point to another, in x and z, that are this thick to either side, each
# on the right and the left. Then how softly those run into each other, half the thickness of the dough, how round its
# edges are, and the size of its faces.
DOUGH_LINES = [
    ((0, 1.05), (0, 1.36), .225),  # belly and chest
    ((0, 1.79), (0, 1.79), .25),  # head
    ((.20, 1.54), (.84, 1.36), .115),  # arm
    ((.17, 1.02), (.30, .125), .125),  # leg
]
DOUGH_BLEND, DOUGH_HALF_THICK, DOUGH_ROUND, DOUGH_STEP = .05, .14, .07, .04
DOUGH_COLOR = (.42, .13, .025)
# How it behaves in the game, see docs/blender-naming.md.
DOUGH = {"elastic": 15.0, "tears_at": 6.0, "flex": .1, "cell_size": .025}


def dough_distance(p):
    """From points to the surface of a gingerbread man, negative inside."""
    flat = None
    for a, b, thick in DOUGH_LINES:
        a, way = np.array(a), np.subtract(b, a)
        off = np.stack([np.abs(p[..., 0]), p[..., 2]], -1) - a
        share = np.clip(off @ way / max(way @ way, 1e-9), 0, 1)
        far = np.linalg.norm(off - share[..., None]*way, axis=-1) - thick
        if flat is None:
            flat = far
        else:
            mix = np.maximum(DOUGH_BLEND - np.abs(flat-far), 0)/DOUGH_BLEND
            flat = np.minimum(flat, far) - mix*mix*DOUGH_BLEND/4
    across, along = flat + DOUGH_ROUND, np.abs(p[..., 1]) - DOUGH_HALF_THICK + DOUGH_ROUND
    return np.hypot(np.maximum(across, 0), np.maximum(along, 0)) + np.minimum(np.maximum(across, along), 0) - DOUGH_ROUND


def gingerbread_mesh():
    """A closed mesh around that, out of quads: one corner in each cell of a grid that the surface goes through."""
    step = DOUGH_STEP
    low = np.array((-1.04, -.24, -.08))
    counts = np.round((np.array((1.04, .24, 2.16)) - low)/step).astype(int) + 1
    grid = np.stack(np.meshgrid(*map(np.arange, counts), indexing="ij"), -1)
    far = dough_distance(low + grid*step)
    inside = far < 0
    # The middle of where the surface crosses the edges of each cell.
    total, count = np.zeros((*counts-1, 3)), np.zeros(counts-1)
    edges = []
    for axis in range(3):
        rest = [n for n in range(3) if n != axis]
        here, there = (np.take(far, range(k, counts[axis]-1+k), axis) for k in (0, 1))
        crossed = np.argwhere((here < 0) != (there < 0))
        at = crossed.astype(float)
        a, b = here[tuple(crossed.T)], there[tuple(crossed.T)]
        at[:, axis] += a/(a-b)
        for shift in ((0, 0), (1, 0), (1, 1), (0, 1)):
            cell = crossed.copy()
            cell[:, rest] -= shift
            np.add.at(total, tuple(cell.T), at)
            np.add.at(count, tuple(cell.T), 1)
        edges.append((axis, rest, crossed))
    cells = np.argwhere(count > 0)
    points = low + step*total[count > 0]/count[count > 0][:, None]
    for _ in range(2):
        # Onto the surface.
        slope = np.stack([dough_distance(points+d) - dough_distance(points-d) for d in np.eye(3)*1e-3], -1)
        slope /= np.maximum(np.linalg.norm(slope, axis=1, keepdims=True), 1e-9)
        points -= slope*dough_distance(points)[:, None]
    number = np.full(counts-1, -1)
    number[tuple(cells.T)] = np.arange(len(cells))
    faces = []
    for axis, rest, crossed in edges:
        ring = []
        for shift in ((0, 0), (1, 0), (1, 1), (0, 1)):
            cell = crossed.copy()
            cell[:, rest] -= shift
            ring.append(number[tuple(cell.T)])
        ring = np.stack(ring, 1)
        # So that all of them face outwards.
        turned = inside[tuple(crossed.T)] == (axis == 1)
        ring[turned] = ring[turned][:, ::-1]
        faces += ring.tolist()
    points[:, 2] -= points[:, 2].min()
    mesh = bpy.data.meshes.new("gingerbread")
    mesh.from_pydata(points.tolist(), [], faces)
    mesh.polygons.foreach_set("use_smooth", [True]*len(faces))
    look = bpy.data.materials.get("gingerbread") or bpy.data.materials.new("gingerbread")
    if look.users == 0:
        look.use_nodes = True
        look.diffuse_color = (*DOUGH_COLOR, 1)
        inputs = look.node_tree.nodes["Principled BSDF"].inputs
        inputs["Base Color"].default_value = (*DOUGH_COLOR, 1)
        inputs["Roughness"].default_value = .4
    mesh.materials.append(look)
    return mesh


def humanoid_root(obj):
    """The empty of the humanoid that an object belongs to."""
    while obj and not obj.name.lower().startswith(HUMANOID.lower()):
        obj = obj.parent
    return obj


def human_armature(context, root):
    """Gives a humanoid its bones, in the pose that its model stands in."""
    armature = bpy.data.objects.new("humanoid-armature", bpy.data.armatures.new("humanoid-armature"))
    root.users_collection[0].objects.link(armature)
    armature.parent = root
    # The bones are inside of the body.
    armature.show_in_front = True
    armature.data.display_type = 'STICK'
    # Whoever moves a joint moves that on the other side as well.
    armature.data.use_mirror_x = True
    select_only(context, armature)
    bpy.ops.object.mode_set(mode='EDIT')
    try:
        bones = armature.data.edit_bones
        for side in ("Left", "Right"):
            for name, above, start, end in HUMAN_BONES:
                if side == "Right":
                    if not name.startswith("Left"):
                        continue
                    name, above = name.replace("Left", side), above.replace("Left", side)
                    start, end = (Vector((-p.x, p.y, p.z)) for p in (start, end))
                bone = bones.new(name)
                bone.head, bone.tail = start, end
                bone.parent = bones.get(above) if above else None
                bone.use_connect = bool(above) and (bone.parent.tail - start).length < 1e-5
                bone.align_roll(Vector((0, -1, 0)) if abs(bone.y_axis.y) < .7 else Vector((0, 0, 1)))
    finally:
        bpy.ops.object.mode_set(mode='OBJECT')
    return armature


class DUNGEON_OT_humanoid(bpy.types.Operator):
    """Add the bones that the game walks with at the 3D cursor, facing -Y. In the game, the first humanoid of a level is the player, and all others go round in circles"""
    bl_idname = "dungeon.humanoid"
    bl_label = "Add Humanoid"
    bl_options = {'REGISTER', 'UNDO'}

    shape: EnumProperty(name="Body", items=[
        ('GINGERBREAD', "Gingerbread man", "One soft mesh, like a big cutout, that hangs on the bones"),
        ('NONE', "Armature only", "For a mesh of your own")])

    @classmethod
    def poll(cls, context):
        return context.mode == 'OBJECT'

    def execute(self, context):
        home = bpy.data.collections.new(HUMANOID)
        context.scene.collection.children.link(home)
        root = bpy.data.objects.new(HUMANOID, None)
        root.empty_display_size = .5
        root.location = context.scene.cursor.location
        home.objects.link(root)
        armature = human_armature(context, root)
        if self.shape == 'GINGERBREAD':
            body = bpy.data.objects.new("humanoid-gingerbread-mesh-sdf", gingerbread_mesh())
            home.objects.link(body)
            body.parent = armature
            for key, value in DOUGH.items():
                body[key] = value
        select_only(context, root)
        return {'FINISHED'}


def humanoid_problem(root):
    """What keeps a humanoid from walking in the game, if anything does."""
    armature = next((thing for thing in root.children_recursive if thing.type == 'ARMATURE'), None)
    if not armature:
        return "It has no armature"
    # The game does without the shoulders, and older armatures don't have them.
    needed = {name for name, *_ in HUMAN_BONES if name != "LeftShoulder"}
    needed |= {name.replace("Left", "Right") for name in needed}
    missing = sorted(needed - {bone.name.rpartition(":")[2] for bone in armature.data.bones})
    if missing:
        return "Missing bones: " + ", ".join(missing)
    if not any("sdf" in thing.name and (thing.get("elastic") or thing.get("substance"))
               for thing in root.children_recursive if thing.type == 'MESH'):
        return "Needs a -mesh-sdf with the property 'elastic'"
    return ""


class DUNGEON_PT_field(bpy.types.Panel):
    bl_label = "DungeonBuilder"
    bl_space_type = 'VIEW_3D'
    bl_region_type = 'UI'
    bl_category = "DungeonBuilder"

    def draw(self, context):
        layout = self.layout
        layout.enabled = context.mode == 'OBJECT'
        layout.use_property_decorate = False
        active = context.object
        while active and not part_settings(active) and active.parent:
            if any(g.origin == active for g in grids(context.scene)):
                break
            active = active.parent
        b = part_settings(active) if active else None
        if b:
            box = layout.box()
            box.prop(active, "name", text="Name", icon='OBJECT_DATA')
            box.prop(b, "live", toggle=True, icon='FILE_REFRESH')
            box.row().prop(b, "axis", expand=True)
            if isinstance(b, StairSettings):
                box.prop(b, "reverse")
                keys = ("run", "rise", "width", "thick", "steps")
            else:
                self.draw_bridge(box, b)
                keys = ()
            box.use_property_split = True
            for key in keys:
                box.prop(b, key)
            if isinstance(b, StairSettings):
                box.label(text=f"Tread {b.run/b.steps:.3f} m   Rise {b.rise/b.steps:.3f} m")
                if not b.live:
                    box.label(text="Enable Live Update to preview edits", icon='INFO')
            if part_error(b):
                box.label(text=part_error(b), icon='ERROR')
        elif active and active.type == 'MESH' and active.name.startswith(("Stairs", "Bridge")):
            layout.operator("dungeon.bind_part")
        enemy = enemy_root(context.object)
        if enemy:
            box = layout.box()
            box.prop(enemy, "name", text="Name", icon='ARMATURE_DATA')
            box.prop(enemy.dungeon_enemy, "live", toggle=True, icon='FILE_REFRESH')
            self.draw_enemy(box, enemy.dungeon_enemy)
            if not enemy_armature(enemy):
                box.operator("dungeon.enemy_armature", icon='ARMATURE_DATA')
            box.operator("dungeon.export_enemy", icon='EXPORT')
        human = None if enemy else humanoid_root(context.object)
        if human:
            box = layout.box()
            box.label(text=human.name, icon='ARMATURE_DATA')
            box.label(text="Move joints in Edit Mode")
            box.label(text="The game ignores poses")
            problem = humanoid_problem(human)
            if problem:
                box.label(text=problem, icon='ERROR')
            box.operator("dungeon.export_enemy", icon='EXPORT')
        for i, s in enumerate(grids(context.scene)):
            if active and active == s.origin:
                box = layout.box()
                box.prop(active, "name", text="Grid name", icon='OBJECT_DATA')
                if active.instance_type == 'COLLECTION':
                    box.label(text="First edit makes this grid independent")
                self.draw_grid(box, s, i, select_parent=active != context.object)
        for i, s in enumerate(grids(context.scene)):
            if (active and active == s.origin) or (i and not s.origin):
                continue
            header, body = layout.panel(f"dungeon_grid_{i}", default_closed=True)
            header.label(text=s.origin.name if s.origin else "hexgrid-hex")
            if body:
                self.draw_grid(body, s, i)
        if context.scene.dungeon_layouts:
            header, body = layout.panel("dungeon_saved")
            header.label(text="Saved Layouts")
            if body:
                for i, rec in enumerate(context.scene.dungeon_layouts):
                    body.label(text=rec.name)
                    row = body.row(align=True)
                    for action, text in [('PLACE','Instance'), ('EDIT','Editable Copy')]:
                        op = row.operator('dungeon.layout', text=text)
                        op.action, op.index = action, i
        editing_bridge = isinstance(part_settings(active), BridgeSettings) if active else False
        header, body = layout.panel("dungeon_bridge_new" if editing_bridge else "dungeon_bridge",
                                    default_closed=editing_bridge)
        header.label(text="Create Separate Bridge" if editing_bridge else "New Bridge")
        if body:
            b = context.scene.dungeon_bridge
            body.row().prop(b, "axis", expand=True)
            self.draw_bridge(body, b)
            if part_error(b):
                body.label(text=part_error(b), icon='ERROR')
            body.label(text="Place at 3D cursor")
            body.operator("dungeon.bridge")

        # Keep creation defaults separate from edits to the selected staircase.
        editing = active and isinstance(part_settings(active), StairSettings) and active.select_get()
        header, body = layout.panel("dungeon_stairs_new" if editing else "dungeon_stairs",
                                    default_closed=bool(editing))
        header.label(text="Create Separate Stairs" if editing else "New Stairs")
        if body:
            if editing:
                body.label(text="New stairs only", icon='INFO')
            b = context.scene.dungeon_stairs
            body.row().prop(b, "axis", expand=True)
            body.prop(b, "reverse")
            body.use_property_split = True
            for key in ("run", "rise", "width", "thick", "steps"):
                body.prop(b, key)
            body.label(text=f"Tread {b.run/b.steps:.3f} m   Rise {b.rise/b.steps:.3f} m")
            body.label(text="Foot at 3D cursor")
            body.operator("dungeon.stairs")

        header, body = layout.panel("dungeon_enemies_new" if enemy else "dungeon_enemies", default_closed=bool(enemy))
        header.label(text="Create Separate Enemy" if enemy else "Enemies")
        if body:
            e = context.scene.dungeon_enemy
            body.prop(e, "kind", text="")
            self.draw_enemy(body, e)
            body.label(text="Place at 3D cursor, facing -Y")
            body.operator("dungeon.enemy", text=f"Generate {ENEMIES[e.kind][0]}")

        header, body = layout.panel("dungeon_humanoids", default_closed=bool(enemy))
        header.label(text="Humanoids")
        if body:
            body.label(text="Place at 3D cursor, facing -Y")
            body.operator("dungeon.humanoid", text="Add Gingerbread Man").shape = 'GINGERBREAD'
            body.operator("dungeon.humanoid", text="Add Armature Only").shape = 'NONE'

    @staticmethod
    def draw_enemy(layout, e):
        col = layout.column(align=True)
        col.use_property_split = True
        for key in ENEMY_KEYS:
            col.prop(e, key)

    @staticmethod
    def draw_bridge(layout, b):
        layout.use_property_split = True
        for key in ("length", "width", "thick", "height", "steps"):
            layout.prop(b, key)
        layout.prop(b, "lock_pitch", toggle=True)
        if not b.lock_pitch:
            layout.prop(b, "run")
        run = bridge_run(b)
        layout.label(text=f"Tread {run/(b.steps-1):.3f} m   Rise {b.height/b.steps:.3f} m")
        layout.label(text=f"Overall length {b.length+2*run:.3f} m")

    @staticmethod
    def draw_fit(layout, s):
        layout.prop(s, "fit")
        if not s.fit:
            return
        layout.prop(s, "grid_cell")
        width, side = hexagon(s)
        layout.label(text=f"{width:.3g} x {4*side:.3g} x {tallest(s):.4g} m")
        off = irregular(s)
        layout.label(text=f"Sides differ by {off:.0%}", icon='ERROR' if off > .08 else 'NONE')

    def draw_grid(self, layout, s, i, select_parent=True):
        if select_parent and (s.origin or s.floor):
            layout.operator("dungeon.origin").index = i
        if s.origin:
            layout.prop(s.origin, "location", text="Origin")
        layout.use_property_split = True
        layout.prop(s, "live", toggle=True, icon='FILE_REFRESH')
        if validation_error(s):
            layout.label(text=validation_error(s), icon='ERROR')
        for title, props in [('Ground', ('span', 'width', 'depth')),
                             ('Pillars', ('low', 'high', 'offset')),
                             ('Maze', ('rooms', 'radius', 'corridor', 'loops')),
                             ('Rolling terrain', ('scale', 'contrast', 'seed'))]:
            col = layout.column(align=True)
            col.label(text=title)
            if title == 'Ground':
                col.prop(s, "ground")
            for prop in props:
                if prop != 'depth' or not s.ground:
                    col.prop(s, prop)
            if title == 'Pillars':
                self.draw_fit(col, s)
        if s.rocks and s.copies and "occupied_cells" not in s:
            layout.operator("dungeon.convert_components")
        if s.rocks and s.floor and s.origin:
            layout.operator('dungeon.build', text="Rebuild").index = i
            layout.label(text="Instances appear at 3D cursor")
            for action, text in [('SAVE','Save Layout'), ('GENERATE','Generate')]:
                op = layout.operator('dungeon.layout', text=text)
                op.action, op.index = action, i
        else:
            layout.operator('dungeon.build', text="Generate").index = i


classes = (DUNGEON_OT_bind, DungeonSettings, LayoutRecord, BridgeSettings, StairSettings, DUNGEON_OT_stairs, DUNGEON_OT_convert,
           DUNGEON_OT_pavers, DUNGEON_OT_flatten, DUNGEON_OT_build,
           DUNGEON_OT_origin, DUNGEON_OT_layout, DUNGEON_OT_bridge,
           EnemySettings, DUNGEON_OT_enemy, DUNGEON_OT_enemy_armature, DUNGEON_OT_export_enemy, DUNGEON_OT_humanoid,
           DUNGEON_PT_field)

def register():
    for cls in classes:
        bpy.utils.register_class(cls)
    bpy.types.Object.dungeon_bridge = PointerProperty(type=BridgeSettings)
    bpy.types.Object.dungeon_stairs = PointerProperty(type=StairSettings)
    bpy.types.Object.dungeon_enemy = PointerProperty(type=EnemySettings)
    bpy.types.Scene.dungeon_enemy = PointerProperty(type=EnemySettings)
    bpy.types.Scene.dungeon_grids = CollectionProperty(type=DungeonSettings)
    bpy.types.Scene.dungeon_layouts = CollectionProperty(type=LayoutRecord)
    bpy.types.Scene.dungeon_stairs = PointerProperty(type=StairSettings)
    bpy.types.Scene.dungeon_bridge = PointerProperty(type=BridgeSettings)
    bpy.types.Scene.dungeon_builder = PointerProperty(type=DungeonSettings)


def unregister():
    if bpy.app.timers.is_registered(update_field):
        bpy.app.timers.unregister(update_field)
    if bpy.app.timers.is_registered(update_parts):
        bpy.app.timers.unregister(update_parts)
    if bpy.app.timers.is_registered(update_enemies):
        bpy.app.timers.unregister(update_enemies)
    if bpy.app.timers.is_registered(remember_enemies):
        bpy.app.timers.unregister(remember_enemies)
    del bpy.types.Object.dungeon_enemy
    del bpy.types.Scene.dungeon_enemy
    del bpy.types.Object.dungeon_bridge
    del bpy.types.Object.dungeon_stairs
    del bpy.types.Scene.dungeon_grids
    del bpy.types.Scene.dungeon_layouts
    del bpy.types.Scene.dungeon_stairs
    del bpy.types.Scene.dungeon_bridge
    del bpy.types.Scene.dungeon_builder
    for cls in reversed(classes):
        bpy.utils.unregister_class(cls)


if __name__ == "__main__":
    register()
