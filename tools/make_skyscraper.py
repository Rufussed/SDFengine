"""Makes assets/scenes/scene02-skyscraper.glb, a simplified skyscraper with a concrete core.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_skyscraper.py --replace
That loses whatever was changed in Blender. It needs only Python.

How the parts fit together is in sdfify/skyscraper.py, which the addon for Blender uses too.
"""

from building import add_ground, add_materials, add_skyscraper
from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# The building. Sizes are in metres, in steps of 0.5, and no side can be longer than 500.
# ---------------------------------------------------------------------------------------------

STOREYS = 16            # How many floors, not counting the roof.
STOREY_HEIGHT = 5       # From the bottom of one floor to the bottom of the next.
                        # Height of the building = STOREYS x STOREY_HEIGHT, here 80 m.

BUILDING_WIDTH = 50     # Left to right.
BUILDING_DEPTH = 50     # Front to back.
FLOOR_THICKNESS = 1
GLASS_THICKNESS = 0.5   # Added outside the width and depth.

CORE_WIDTH = 10         # The concrete core, measured on the outside.
CORE_DEPTH = 10
CORE_WALL = 2           # Also the thickness of the core's top and bottom.

PILLAR_WIDTH = 3        # Square concrete pillars, at the corners of every floor...
PILLAR_SPACING = 50     # ...and about this far apart across it, with equal gaps. As much as
                        # the width leaves only the corners, and 20 adds some in between.

# ---------------------------------------------------------------------------------------------

HEIGHT = STOREYS * STOREY_HEIGHT
OUTPUT = scene_file("scene02-skyscraper.glb")


def check():
    """Stops with an explanation if the numbers can't make a building."""
    sizes = {
        name: value for name, value in globals().items()
        if name.isupper() and isinstance(value, (int, float))
    }
    for name, value in sizes.items():
        if value <= 0 or value * 2 != int(value * 2):
            raise SystemExit(f"{name} is {value}, but it must be above 0, in steps of 0.5")
    if STOREYS != int(STOREYS):
        raise SystemExit("STOREYS must be a whole number")
    longest = max(HEIGHT + FLOOR_THICKNESS, max(BUILDING_WIDTH, BUILDING_DEPTH) + 2 * GLASS_THICKNESS)
    if longest > 500:
        raise SystemExit(f"The building is {longest} m long or high, but the limit is 500")
    if 2 * CORE_WALL >= min(CORE_WIDTH, CORE_DEPTH, HEIGHT):
        raise SystemExit("CORE_WALL is so thick that the core has no space inside")
    if CORE_WIDTH >= BUILDING_WIDTH or CORE_DEPTH >= BUILDING_DEPTH:
        raise SystemExit("The core must be narrower than the building")
    if PILLAR_SPACING < 2 * PILLAR_WIDTH:
        raise SystemExit("PILLAR_SPACING must be at least twice PILLAR_WIDTH")
    if FLOOR_THICKNESS >= STOREY_HEIGHT:
        raise SystemExit("FLOOR_THICKNESS must be less than STOREY_HEIGHT")


def build():
    scene = Scene()
    looks = add_materials(scene)
    add_ground(scene, looks)
    add_skyscraper(
        scene, looks, storeys=STOREYS, storey_height=STOREY_HEIGHT,
        width=BUILDING_WIDTH, depth=BUILDING_DEPTH,
        floor_thickness=FLOOR_THICKNESS, glass_thickness=GLASS_THICKNESS,
        core_width=CORE_WIDTH, core_depth=CORE_DEPTH, core_wall=CORE_WALL,
        pillar_width=PILLAR_WIDTH, pillar_spacing=PILLAR_SPACING,
    )

    # Where the player starts: off one corner, far enough away to see most of the building.
    away = max(HEIGHT, 3 * BUILDING_WIDTH, 3 * BUILDING_DEPTH)
    scene.camera("start", (-0.54 * away, 0.2 * away, 0.86 * away), (0, 0.43 * HEIGHT, 0))
    scene.save(OUTPUT)
    put_on_platform(OUTPUT, 90)


check()
build()
print(f"{OUTPUT.name}: {STOREYS} storeys, {BUILDING_WIDTH} x {BUILDING_DEPTH} m, {HEIGHT} m high")
