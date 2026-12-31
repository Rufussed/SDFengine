"""Generate a hexagonal field of rock columns and matching floor tiles."""
bl_info = {
    "name": "DungeonBuilder",
    "author": "SDFengine",
    "version": (1, 4, 0),
    "blender": (5, 0, 0),
    "location": "3D View > Sidebar > DungeonBuilder",
    "category": "Add Mesh",
}

import json
import math
import random

import bpy
from bpy.props import CollectionProperty, EnumProperty, StringProperty, BoolProperty, FloatProperty, IntProperty, PointerProperty
from mathutils import noise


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
           DUNGEON_OT_origin, DUNGEON_OT_layout, DUNGEON_OT_bridge, DUNGEON_PT_field)

def register():
    for cls in classes:
        bpy.utils.register_class(cls)
    bpy.types.Object.dungeon_bridge = PointerProperty(type=BridgeSettings)
    bpy.types.Object.dungeon_stairs = PointerProperty(type=StairSettings)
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
