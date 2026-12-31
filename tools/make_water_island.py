"""Makes assets/scenes/scene07-water-island.glb: a spring, a stream, a fountain and two small waterfalls on an island in the
sky.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_water_island.py --replace
That loses whatever was changed in Blender. It needs only Python.

The water never stops: a spring on the rocks and a fountain in the pool add to it, and a remover far below the
island takes away what falls off. docs/blender-naming.md says how to make those.
"""

import math

from glb import Scene
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. The stream runs along x, from left to right.
# ---------------------------------------------------------------------------------------------

SPRING = 4000               # Litres per minute.
FOUNTAIN = 1500
FOUNTAIN_SPEED = 5.5        # In metres per second, which makes it about 1.5 m high.
WATER_CELL_SIZE = 0.1
CELL_SIZE = 0.1             # Of everything that can be carved.
STRENGTH = 300              # So that something this small can break.

ISLAND = (11, 0.8, 7)
WALL = 0.2                  # Thickness of everything that holds water. At least one of its cells.
# Where the basin of the spring, the stream and the pool begin and end.
BASIN = (-4.8, -3.4)
STREAM = (-3.5, -0.9)
POOL = (-1.4, 3.4)
OUTLET = (3.3, 5.8)
# Heights of the floors at those ends.
BASIN_FLOOR = 2.3
STREAM_FLOOR = (2.45, 1.75)
POOL_FLOOR = 0.1
OUTLET_FLOOR = (0.35, 0.1)
# Widths inside.
BASIN_WIDTH = 1.2
STREAM_WIDTH = 0.6
POOL_WIDTH = 3.6
OUTLET_WIDTH = 0.8
POOL_RIM = 0.7
REMOVER = -3.5              # Height of the remover.

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene07-water-island.glb")

scene = Scene()
looks = {
    "grass": scene.material("grass", (0.16, 0.30, 0.09), 1.0),
    "earth": scene.material("earth", (0.20, 0.13, 0.08), 1.0),
    "stone": scene.material("stone", (0.42, 0.40, 0.37), 0.9),
    "dark stone": scene.material("dark stone", (0.26, 0.25, 0.24), 0.9),
    "leaves": scene.material("leaves", (0.10, 0.26, 0.07), 1.0),
    "blossom": scene.material("blossom", (0.75, 0.32, 0.42), 1.0),
    "bark": scene.material("bark", (0.16, 0.09, 0.05), 1.0),
    "water": scene.material("water", (0.05, 0.20, 0.25), 0.1),
}


def between(name, low, high, look, **properties):
    """A box from one corner to the opposite one."""
    size = tuple(b - a for a, b in zip(low, high))
    middle = tuple((a + b) / 2 for a, b in zip(low, high))
    return scene.box(name, size, middle, looks[look], **properties)


def stone(name, low, high, look="stone"):
    return between(f"{name}-cuboid-sdf", low, high, look, cell_size=CELL_SIZE, strength=STRENGTH)


def channel(name, ends, floors, width, rim):
    """A gutter that slopes down from one end to the other."""
    slope = math.atan2(floors[1] - floors[0], ends[1] - ends[0])
    length = math.hypot(floors[1] - floors[0], ends[1] - ends[0])
    middle = ((ends[0] + ends[1]) / 2, (floors[0] + floors[1]) / 2)

    def plank(part, up, height, z, depth):
        """`up` is how far its underside is above the floor, at a right angle to it."""
        along = up + height / 2
        x, y = middle[0] - math.sin(slope) * along, middle[1] + math.cos(slope) * along
        made = scene.box(f"{name}-{part}-cuboid-sdf", (length, height, depth), (x, y, z), looks["stone"],
                         cell_size=CELL_SIZE, strength=STRENGTH)
        made["rotation"] = [0.0, 0.0, math.sin(slope / 2), math.cos(slope / 2)]

    plank("floor", -WALL, WALL, 0, width + 2 * WALL)
    for side, z in (("left", -1), ("right", 1)):
        plank(side, 0, rim, z * (width + WALL) / 2, WALL)


# The island, which nothing can break. Its underside is only for looks.
between("island-colvis", [-ISLAND[0] / 2, -ISLAND[1], -ISLAND[2] / 2], [ISLAND[0] / 2, 0, ISLAND[2] / 2], "grass")
for step, (shrink, look) in enumerate([(0.86, "earth"), (0.62, "dark stone"), (0.34, "earth")]):
    top = -ISLAND[1] - step * 0.8
    scene.box(f"underside-{step}", (ISLAND[0] * shrink, 0.8, ISLAND[2] * shrink), (-0.4 * step, top - 0.4, 0), looks[look])

# The rocks with the spring. Its basin is open towards the stream.
half = BASIN_WIDTH / 2
stone("rock", (BASIN[0] - 0.3, 0, -half - 0.4), (BASIN[1], BASIN_FLOOR, half + 0.4), "dark stone")
stone("ledge", (BASIN[1], 0, -0.7), (BASIN[1] + 0.8, 1.7, 0.7), "dark stone")
stone("step", (BASIN[1], 0, -1.2), (BASIN[1] + 0.5, 0.8, 1.2))
rim = BASIN_FLOOR + 0.55
stone("basin-back", (BASIN[0] - WALL, BASIN_FLOOR, -half - WALL), (BASIN[0], rim, half + WALL))
for side, z in (("left", -half - WALL), ("right", half)):
    stone(f"basin-{side}", (BASIN[0], BASIN_FLOOR, z), (BASIN[1], rim, z + WALL))
gap = STREAM_WIDTH / 2
for side, low, high in (("left", -half, -gap), ("right", gap, half)):
    stone(f"basin-front-{side}", (BASIN[1] - WALL, BASIN_FLOOR, low), (BASIN[1], rim, high))
middle = (BASIN[0] + BASIN[1] - WALL) / 2
between("spring-cuboid-sdf", (middle - 0.3, BASIN_FLOOR, -0.3), (middle + 0.3, BASIN_FLOOR + 0.1, 0.3), "dark stone",
        cell_size=0.05, water_source=SPRING, water_side="top")

channel("stream", STREAM, STREAM_FLOOR, STREAM_WIDTH, 0.3)
stone("post", (-1.8, 0, -0.4), (-1.5, 1.8, 0.4), "dark stone")

# The pool, with an opening in its wall for the way out.
half = POOL_WIDTH / 2
between("pool-floor-colvis", (POOL[0], 0, -half), (POOL[1], POOL_FLOOR, half), "dark stone")
for side, z in (("left", -half - WALL), ("right", half)):
    stone(f"pool-{side}", (POOL[0] - WALL, 0, z), (POOL[1] + WALL, POOL_RIM, z + WALL))
stone("pool-back", (POOL[0] - WALL, 0, -half), (POOL[0], POOL_RIM, half))
gap = OUTLET_WIDTH / 2
for side, low, high in (("left", -half, -gap - WALL), ("right", gap + WALL, half)):
    stone(f"pool-front-{side}", (POOL[1], 0, low), (POOL[1] + WALL, POOL_RIM, high))
stone("sill", (POOL[1], 0, -gap - WALL), (POOL[1] + WALL, OUTLET_FLOOR[0] - WALL + 0.02, gap + WALL))
channel("outlet", OUTLET, OUTLET_FLOOR, OUTLET_WIDTH, 0.35)

# Full from the start, or it would take a minute until any water gets to the end.
between("pool-water-complex", (POOL[0], POOL_FLOOR, -half), (POOL[1], OUTLET_FLOOR[0] + 0.1, half), "water",
        cell_size=WATER_CELL_SIZE)

# A pillar in the pool with a round nozzle on it.
scene.cylinder("pillar-cylinder-sdf", (0.5, 0.6, 0.5), (1.4, POOL_FLOOR + 0.3, 0), looks["stone"],
               cell_size=0.05, strength=STRENGTH)
scene.cylinder("fountain-cylinder-sdf", (0.2, 0.2, 0.2), (1.4, POOL_FLOOR + 0.7, 0), looks["dark stone"],
               cell_size=0.025, strength=STRENGTH, water_source=FOUNTAIN, water_speed=FOUNTAIN_SPEED,
               water_side="top")

# Where the water ends. Nobody sees it.
scene.plane("abyss-water-remover", 7, 7, (6.5, REMOVER, 0), looks["water"])

# Some trees and bushes, only to look at.
for x, z, size, crown in [(-2.6, -2.6, 1.0, "blossom"), (4.4, -2.5, 0.8, "leaves"), (-4.6, 2.6, 0.7, "blossom")]:
    scene.cylinder("trunk", (0.16 * size, 1.4 * size, 0.16 * size), (x, 0.7 * size, z), looks["bark"])
    for dx, dy, dz, width in [(0, 1.7, 0, 1.3), (0.35, 1.4, 0.2, 0.9), (-0.3, 1.5, -0.2, 0.9), (0.05, 2.2, 0, 0.8)]:
        scene.box("crown", [width * size] * 3, (x + dx * size, dy * size, z + dz * size), looks[crown], turn=dx + dy)
for x, z, size in [(-3.0, 2.5, 0.5), (-0.4, 2.7, 0.4), (4.6, 2.4, 0.6), (4.9, 1.8, 0.35), (0.8, -2.7, 0.45)]:
    scene.box("bush", (size, size * 0.8, size), (x, size * 0.4, z), looks["leaves"], turn=x)

scene.camera("start", (5.2, 3.6, 8.2), (0.7, 0.1, 0))
scene.save(OUTPUT)
print(f"{OUTPUT.name}: {SPRING + FOUNTAIN} litres per minute")
