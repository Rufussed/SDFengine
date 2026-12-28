"""Works out which boxes a skyscraper is made of. It knows nothing about Blender: add_skyscraper.py
makes the boxes there, and tools/building.py puts the same ones into the scenes of the game.

A concrete core, floors, a roof, glass walls and pillars. Parts that touch are joined by the game.
Sizes are in metres, in steps of 0.5, which is the size of the game's cells. y is up, as in GLB files,
and the front is at +z.
"""

import math
from typing import NamedTuple

# As in crates/sdfengine-core/src/level.rs.
CELL = 0.5
MAX_POINTS = 4_000_000
MAX_SIDE = 500.0


class Part(NamedTuple):
    name: str
    size: tuple
    middle: tuple
    look: str  # "concrete" or "glass"
    cell_size: float | None = None  # None is the game's own, CELL.


def pillar_lines(length, pillar, spacing):
    """Where rows of pillars stand along one side: at both ends, and evenly in between, as close to
    `spacing` metres apart as fits. Rounded to half metres, like everything else."""
    end = (length - pillar) / 2
    gaps = max(1, round(2 * end / spacing))
    return [round(2 * (-end + 2 * end * n / gaps)) / 2 for n in range(gaps + 1)]


def parts(*, storeys, storey_height, width, depth, floor_thickness, glass_thickness,
          core_width, core_depth, core_wall, pillar_width=0, pillar_spacing=20):
    """All boxes of a skyscraper that stands on the ground, with its middle at 0, 0. It gets pillars if
    they have a width. The glass is added outside the width and depth."""
    made = []
    height = storeys * storey_height

    def cuboid(name, size, bottom, look, x=0, z=0, cell_size=None):
        """A box whose underside is at the given height."""
        made.append(Part(name, tuple(size), (x, bottom + size[1] / 2, z), look, cell_size))

    # The core, hollowed out by a second cuboid.
    cuboid("core-cuboid-sdf", (core_width, height, core_depth), 0, "concrete")
    inside = [side - 2 * core_wall for side in (core_width, height, core_depth)]
    cuboid("core-inside-cuboid-sdf-sub", inside, core_wall, "concrete")

    # The pillars run through all the floors, so there is one per spot and not one per storey.
    if pillar_width:
        rows = pillar_lines(depth, pillar_width, pillar_spacing)
        columns = pillar_lines(width, pillar_width, pillar_spacing)
        spots = [
            (x, z) for z in rows for x in columns
            if abs(x) >= (core_width + pillar_width) / 2 or abs(z) >= (core_depth + pillar_width) / 2
        ]
        for number, (x, z) in enumerate(spots):
            size = (pillar_width, height, pillar_width)
            cuboid(f"pillar-{number}-cuboid-sdf", size, 0, "concrete", x, z)

    # The floors. The roof is one more, resting on top of the core.
    floor = (width, floor_thickness, depth)
    for storey in range(storeys):
        cuboid(f"floor-{storey}-cuboid-sdf", floor, storey * storey_height, "concrete")
    cuboid("roof-cuboid-sdf", floor, height, "concrete")

    # Glass against the edges of the floors, from the ground to the top of the roof. The front and
    # back cover the edges of the sides.
    top = height + floor_thickness
    # Its grid needs two cells from one face to the other.
    cell = glass_thickness / 2 if glass_thickness < 2 * CELL else None
    front = (width + 2 * glass_thickness, top, glass_thickness)
    side = (glass_thickness, top, depth)
    x = (width + glass_thickness) / 2
    z = (depth + glass_thickness) / 2
    cuboid("glass-front-cuboid-sdf", front, 0, "glass", z=z, cell_size=cell)
    cuboid("glass-back-cuboid-sdf", front, 0, "glass", z=-z, cell_size=cell)
    cuboid("glass-left-cuboid-sdf", side, 0, "glass", x=-x, cell_size=cell)
    cuboid("glass-right-cuboid-sdf", side, 0, "glass", x=x, cell_size=cell)
    return made


def snapped(size):
    """The nearest half metre."""
    return math.floor(size / CELL + 0.5) * CELL


def plan(*, width, depth, height, storey_height=5.0, floor_thickness=1.0, glass_thickness=0.5,
         core_share=0.2, core_wall=2.0, pillar_width=3.0, pillar_spacing=0.0):
    """Turns wishes into settings for `parts`: everything in steps of half a metre, a whole number of
    storeys, and a core that takes up a share of the width and depth. A spacing of 0 leaves only the
    pillars at the corners."""
    width, depth, storey_height, floor_thickness, glass_thickness, core_wall, pillar_width = (
        snapped(size) for size in (
            width, depth, storey_height, floor_thickness, glass_thickness, core_wall, pillar_width))

    def core(side):
        # In whole metres on both sides of the middle, and with a shaft of at least 2 m.
        return max(2 * snapped(side * core_share / 2), 2 * core_wall + 2)

    return {
        "storeys": max(1, math.floor(height / storey_height + 0.5)), "storey_height": storey_height,
        "width": width, "depth": depth,
        "floor_thickness": floor_thickness, "glass_thickness": glass_thickness,
        "core_width": core(width), "core_depth": core(depth), "core_wall": core_wall,
        "pillar_width": pillar_width,
        # As far apart as the building is wide, there are none in between.
        "pillar_spacing": pillar_spacing or max(width, depth),
    }


def problems(settings):
    """Why the game couldn't make a building with these settings for `parts`, in words."""
    height = settings["storeys"] * settings["storey_height"]
    pillar, wall, floor = (settings[key] for key in ("pillar_width", "core_wall", "floor_thickness"))
    glass = settings["glass_thickness"]
    longest = max(height + floor, *(settings[key] + 2 * glass for key in ("width", "depth")))
    if longest > MAX_SIDE:
        yield f"It is {longest:g} m long or high, but the limit is {MAX_SIDE:g} m"
    if floor >= settings["storey_height"]:
        yield "The floors are as thick as the storeys are high"
    if height <= 2 * wall:
        yield "It is too low for the walls of its core"
    for side, core in (("width", "core_width"), ("depth", "core_depth")):
        if settings[core] + 2 * pillar > settings[side]:
            yield f"Its {side} has no room for a core of {settings[core]:g} m and pillars of {pillar:g} m"
    if pillar and settings["pillar_spacing"] < 2 * pillar:
        yield f"Its pillars have to be at least {2 * pillar:g} m apart"
    # The game makes the cells of a sheet with too many of them bigger, which are too big for thin glass.
    area = (max(settings["width"], settings["depth"]) + 2 * glass) * (height + floor)
    if glass < 2 * CELL and area * glass / (glass / 2) ** 3 > MAX_POINTS:
        yield f"Its walls are too big for glass of {glass:g} m. Make it 1 m thick"
