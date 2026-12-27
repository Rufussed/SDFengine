"""Makes assets/scenes/scene4.glb: three buildings with a tank of water on each roof.

Change the numbers below, then run: python3 tools/make_scene4.py
It needs only Python. On a phone, edit this file on github.com and commit it to main: the website
runs this script every time it is published.

Two are skyscrapers like the one in scene 3. The third, smaller one is a solid block of mirror glass,
like the towers of scene 1. How the parts fit together is in building.py.
"""

from pathlib import Path

from building import add_ground, add_materials, add_skyscraper, add_tank
from glb import Scene

# ---------------------------------------------------------------------------------------------
# Sizes are in metres.
# ---------------------------------------------------------------------------------------------

WIDTH = 50              # Of the two skyscrapers, both ways.
STOREYS = 20
STOREY_HEIGHT = 5       # Their height = STOREYS x STOREY_HEIGHT, here 100 m.
CORE_WIDTH = 14         # Their concrete core, both ways.
CORE_WALL = 2

GLASS_WIDTH = 18        # Of the glass tower, both ways. Its tank is as wide as its roof.
GLASS_HEIGHT = 96

TANK_DIAMETER = 30      # Of the tanks on the skyscrapers, measured on the outside.
TANK_HEIGHT = 8         # From the roof to the rim.
TANK_WALL = 2
TANK_FLOOR = 2
WATER_GAP = 0.5         # From the rim down to the water.
WATER_CELL_SIZE = 2     # Coarse, because this much water in smaller cells is too much for many devices.

# Where the buildings stand: left to right, and front to back.
SKYSCRAPERS = [(-45, 0), (45, 0)]
GLASS_TOWER = (0, -30)

# ---------------------------------------------------------------------------------------------

HEIGHT = STOREYS * STOREY_HEIGHT
OUTPUT = Path(__file__).resolve().parent.parent / "assets/scenes/scene4.glb"

scene = Scene()
looks = add_materials(scene)
add_ground(scene, looks)
tank = {
    "height": TANK_HEIGHT, "wall": TANK_WALL, "floor": TANK_FLOOR, "gap": WATER_GAP,
    "water_cell": WATER_CELL_SIZE,
}

for number, (x, z) in enumerate(SKYSCRAPERS, start=1):
    prefix = f"skyscraper-{number}-"
    roof = add_skyscraper(
        scene, looks, x=x, z=z, prefix=prefix, storeys=STOREYS, storey_height=STOREY_HEIGHT,
        width=WIDTH, depth=WIDTH, floor_thickness=1, glass_thickness=1,
        core_width=CORE_WIDTH, core_depth=CORE_WIDTH, core_wall=CORE_WALL,
    )
    add_tank(scene, looks, x=x, z=z, bottom=roof, prefix=prefix, diameter=TANK_DIAMETER, **tank)

x, z = GLASS_TOWER
scene.box("solid-cuboid-sdf", (GLASS_WIDTH, GLASS_HEIGHT, GLASS_WIDTH), (x, GLASS_HEIGHT / 2, z), looks["glass"])
add_tank(scene, looks, x=x, z=z, bottom=GLASS_HEIGHT, prefix="solid-", diameter=GLASS_WIDTH, **tank)

# High enough to look down into the tanks.
scene.camera("start", (0, 150, 215), (0, 85, -20))
scene.save(OUTPUT)
print(f"{OUTPUT.name}: {len(SKYSCRAPERS) + 1} buildings with tanks")
