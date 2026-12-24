"""Makes assets/scenes/scene3.glb, a simplified skyscraper with a concrete core.

Change the numbers below, then run: python3 tools/make_scene3.py
It needs only Python. On a phone, edit this file on github.com and commit it to main: the website
runs this script every time it is published.

Every part is a carvable cuboid, named as in docs/blender-naming.md. Parts that touch are joined.
"""

from pathlib import Path

from glb import Scene

# ---------------------------------------------------------------------------------------------
# The building. Sizes are in metres, in steps of 0.5, and no side can be longer than 500.
# ---------------------------------------------------------------------------------------------

STOREYS = 42            # How many floors, not counting the roof.
STOREY_HEIGHT = 5       # From the bottom of one floor to the bottom of the next.
                        # Height of the building = STOREYS x STOREY_HEIGHT, here 210 m.

BUILDING_WIDTH = 70     # Left to right.
BUILDING_DEPTH = 70     # Front to back.
FLOOR_THICKNESS = 1
GLASS_THICKNESS = 1     # Added outside the width and depth.

CORE_WIDTH = 20         # The concrete core, measured on the outside.
CORE_DEPTH = 20
CORE_WALL = 2           # Also the thickness of the core's top and bottom.

# ---------------------------------------------------------------------------------------------

HEIGHT = STOREYS * STOREY_HEIGHT
OUTPUT = Path(__file__).resolve().parent.parent / "assets/scenes/scene3.glb"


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
    if FLOOR_THICKNESS >= STOREY_HEIGHT:
        raise SystemExit("FLOOR_THICKNESS must be less than STOREY_HEIGHT")


def build():
    scene = Scene()
    ground = scene.material("ground", (0.214, 0.274, 0.196), 1.0)
    # The game draws any carvable shape with "concrete" in its material's name as concrete.
    concrete = scene.material("concrete", (0.42, 0.41, 0.39), 0.9)
    glass = scene.material("glass", (0.42, 0.66, 0.80), 0.1)

    def cuboid(name, size, bottom, look, x=0, z=0):
        """A box whose underside is at the given height."""
        scene.box(name, size, (x, bottom + size[1] / 2, z), look)

    cuboid("ground-colvis", (4000, 2, 4000), -2, ground)

    # The core, hollowed out by a second cuboid.
    cuboid("core-cuboid-sdf", (CORE_WIDTH, HEIGHT, CORE_DEPTH), 0, concrete)
    inside = [side - 2 * CORE_WALL for side in (CORE_WIDTH, HEIGHT, CORE_DEPTH)]
    cuboid("core-inside-cuboid-sdf-sub", inside, CORE_WALL, concrete)

    # The floors. The roof is one more, resting on top of the core.
    floor = (BUILDING_WIDTH, FLOOR_THICKNESS, BUILDING_DEPTH)
    for storey in range(STOREYS):
        cuboid(f"floor-{storey}-cuboid-sdf", floor, storey * STOREY_HEIGHT, concrete)
    cuboid("roof-cuboid-sdf", floor, HEIGHT, concrete)

    # Glass against the edges of the floors, from the ground to the top of the roof. The front and
    # back cover the edges of the sides.
    height = HEIGHT + FLOOR_THICKNESS
    front = (BUILDING_WIDTH + 2 * GLASS_THICKNESS, height, GLASS_THICKNESS)
    side = (GLASS_THICKNESS, height, BUILDING_DEPTH)
    x = (BUILDING_WIDTH + GLASS_THICKNESS) / 2
    z = (BUILDING_DEPTH + GLASS_THICKNESS) / 2
    cuboid("glass-front-cuboid-sdf", front, 0, glass, z=z)
    cuboid("glass-back-cuboid-sdf", front, 0, glass, z=-z)
    cuboid("glass-left-cuboid-sdf", side, 0, glass, x=-x)
    cuboid("glass-right-cuboid-sdf", side, 0, glass, x=x)

    # Where the player starts: off one corner, far enough away to see most of the building.
    away = max(HEIGHT, 3 * BUILDING_WIDTH, 3 * BUILDING_DEPTH)
    scene.camera("start", (-0.54 * away, 0.2 * away, 0.86 * away), (0, 0.43 * HEIGHT, 0))
    scene.save(OUTPUT)


check()
build()
print(f"{OUTPUT.name}: {STOREYS} storeys, {BUILDING_WIDTH} x {BUILDING_DEPTH} m, {HEIGHT} m high")
