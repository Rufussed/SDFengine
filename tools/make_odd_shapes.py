"""Makes assets/scenes/scene12-odd-shapes.glb: odd shapes that can be carved, each with a different inside.

They are ordinary meshes with "mesh-sdf" in their names. Needs Blender's Python module:
pip install bpy, then python tools/make_odd_shapes.py --replace
"""

import math

import bpy
from mathutils import Matrix, Vector, noise

from hexagon import put_on_platform
from output import scene_file

OUTPUT = scene_file("scene12-odd-shapes.glb")


def material(name, color, roughness=0.8):
    """The name decides what it looks like: concrete, stone, glass, or else a plain colour."""
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    shader = made.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    shader.inputs["Roughness"].default_value = roughness
    return made


def finish(name, look, inside=None, **properties):
    """Names the object that was just made, which is what the game goes by."""
    made = bpy.context.object
    made.name = name
    made.data.materials.clear()
    made.data.materials.append(look)
    if inside:
        made["inside_material"], made["inside_color"] = inside
    for key, value in properties.items():
        made[key] = value
    return made


def stand_on(made, z):
    """Moves an object up or down until its lowest point is at this height."""
    bpy.context.view_layer.update()
    made.location.z += z - min((made.matrix_world @ v.co).z for v in made.data.vertices)


def plinth(x, y, width, height):
    bpy.ops.mesh.primitive_cube_add(size=1, location=(x, y, height / 2))
    bpy.context.object.scale = (width, width, height)
    finish("plinth-cuboid-sdf", concrete)


def lathe(outline, sides=48):
    """A mesh from (radius, height) pairs that go round the z axis, from the bottom to the top."""
    corners, faces = [], []
    for radius, height in outline:
        for n in range(sides):
            turn = math.tau * n / sides
            corners.append((radius * math.cos(turn), radius * math.sin(turn), height))
    for ring in range(len(outline) - 1):
        for n in range(sides):
            a, b = ring * sides + n, ring * sides + (n + 1) % sides
            faces.append((a, b, b + sides, a + sides))
    faces.append(tuple(reversed(range(sides))))
    faces.append(tuple(range(len(corners) - sides, len(corners))))
    mesh = bpy.data.meshes.new("lathe")
    mesh.from_pydata(corners, [], faces)
    made = bpy.data.objects.new("lathe", mesh)
    bpy.context.collection.objects.link(made)
    bpy.context.view_layer.objects.active = made


def arch(width, height, depth):
    """An upright slab with a round top, with its middle at the bottom."""
    radius = width / 2
    outline = [(-radius, 0), (radius, 0)] + [
        (radius * math.cos(math.pi * n / 24), height - radius + radius * math.sin(math.pi * n / 24))
        for n in range(25)]
    corners = [(x, y, z) for y in (-depth / 2, depth / 2) for x, z in outline]
    count = len(outline)
    faces = [tuple(range(count)), tuple(reversed(range(count, 2 * count)))]
    faces += [(n, n + count, (n + 1) % count + count, (n + 1) % count) for n in range(count)]
    mesh = bpy.data.meshes.new("arch")
    mesh.from_pydata(corners, [], faces)
    made = bpy.data.objects.new("arch", mesh)
    bpy.context.collection.objects.link(made)
    bpy.context.view_layer.objects.active = made


bpy.ops.wm.read_factory_settings(use_empty=True)
concrete = material("concrete", (0.42, 0.41, 0.39))

bpy.ops.mesh.primitive_plane_add(size=2000)
finish("ground-colvis", material("ground", (0.214, 0.274, 0.196), 1.0))

# Blender's monkey, of pale stone with red flesh. Its mesh has gaps at the eyes.
plinth(0, 0, 14, 6)
bpy.ops.mesh.primitive_monkey_add(size=18)
monkey = finish("monkey-mesh-sdf", material("stone", (0.50, 0.46, 0.38)),
                ("flesh", (0.55, 0.05, 0.04)), cell_size=0.25)
monkey.modifiers.new("smooth", "SUBSURF").levels = 1
bpy.ops.object.modifier_apply(modifier="smooth")
stand_on(monkey, 5.0)

# A ring of concrete with a yellow core.
plinth(-26, 4, 10, 4)
bpy.ops.mesh.primitive_torus_add(major_radius=8, minor_radius=2, major_segments=64,
                                 minor_segments=24, rotation=(math.pi / 2, 0, 0.5))
ring = finish("ring-mesh-sdf", concrete, ("core", (0.75, 0.45, 0.03)), cell_size=0.25)
ring.location = (-26, 4, 0)
stand_on(ring, 3.0)

# A pawn, blue all over and of concrete inside.
lathe([(5, 0), (5, 1.5), (4, 2.5), (3.4, 3), (2.2, 7), (1.8, 11), (3.2, 12), (3.2, 12.6),
       (2, 13.2), (3, 14.5), (3.4, 16), (3, 17.6), (1.8, 18.8), (0.4, 19.3)])
pawn = finish("pawn-mesh-sdf", material("blue", (0.03, 0.12, 0.45)),
              ("concrete", (0.42, 0.41, 0.39)), cell_size=0.25)
pawn.location = (17, 2, 0)

# A boulder with a purple geode's inside.
bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=4, radius=7)
boulder = finish("boulder-mesh-sdf", material("dark stone", (0.16, 0.15, 0.14)),
                 ("geode", (0.30, 0.06, 0.50)), cell_size=0.25)
for v in boulder.data.vertices:
    way = v.co.normalized()
    v.co *= 1 + 0.35 * noise.noise(way * 1.7) + 0.08 * noise.noise(way * 6)
boulder.data.transform(Matrix.Diagonal((1.3, 1, 0.8, 1)))
boulder.location = (31, -8, 0)
stand_on(boulder, 0)

# A drop of green glass.
plinth(-15, -14, 5, 3)
lathe([(0.8 + 2.6 * math.sin(math.pi * t / 20) * (1 - t / 34), t * 0.4) for t in range(21)])
drop = finish("drop-mesh-sdf", material("green glass", (0.1, 0.6, 0.25), 0.1), cell_size=0.2)
drop.location = (-15, -14, 3)

# A wall at the back. "sub" cuts two arches and a monkey out of it, and "inset" sets a pane of glass, a bit
# bigger than the hole, into each arch.
bpy.ops.mesh.primitive_cube_add(size=1, location=(0, 28, 18))
bpy.context.object.scale = (56, 2, 36)
finish("wall-cuboid-sdf", concrete)
blue_glass = material("blue glass", (0.15, 0.35, 0.8), 0.1)
for x in (-14, 14):
    arch(6, 12, 4)
    finish("arch-mesh-sdf-sub", blue_glass, cell_size=0.25).location = (x, 28, 19)
    arch(6.8, 12.8, 0.6)
    finish("pane-mesh-sdf-inset", blue_glass, cell_size=0.2).location = (x, 28, 18.6)
bpy.ops.mesh.primitive_monkey_add(size=9, location=(0, 28, 29))
finish("monkey-mesh-sdf-sub", concrete, cell_size=0.25)

bpy.ops.object.camera_add(location=(4, -62, 17))
camera = bpy.context.object
camera.rotation_euler = (Vector((-1, 0, 9)) - camera.location).to_track_quat("-Z", "Y").to_euler()

bpy.ops.export_scene.gltf(filepath=str(OUTPUT), export_format="GLB", export_extras=True,
                          export_cameras=True, export_texcoords=False)
put_on_platform(OUTPUT, 70)
