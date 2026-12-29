"""Makes assets/scenes/scene4.glb: three buildings with a tank of water on each roof.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_scene4.py --replace
That loses whatever was changed in Blender. It needs only Python.

Two are skyscrapers like the one in scene 3. The third, smaller one is a solid block with mirror glass
on the outside, like the towers of scene 1. How the parts fit together is in building.py.
"""

from building import NOISE_INSIDE, add_ground, add_materials, add_skyscraper, add_tank
from glb import Scene
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres. Simple water moves in cells of 1 m, so whole numbers work best.
# ---------------------------------------------------------------------------------------------

WIDTH = 40              # Of the two skyscrapers, both ways.
STOREYS = 12
STOREY_HEIGHT = 5       # Their height = STOREYS x STOREY_HEIGHT, here 60 m.
CORE_WIDTH = 8          # Their concrete core, both ways.
CORE_WALL = 2
GLASS_THICKNESS = 0.5   # Of their glass walls.
PILLAR_WIDTH = 3        # Of the pillars at their corners.

GLASS_WIDTH = 18        # Of the glass tower, both ways. Its tank is as wide as its roof.
GLASS_HEIGHT = 96

TANK_DIAMETER = 30      # Of the tanks on the skyscrapers, measured on the outside.
TANK_HEIGHT = 8         # From the roof to the rim.
TANK_WALL = 2
TANK_FLOOR = 2
WATER_GAP = 0.5         # From the rim down to the water.

# Where the buildings stand: left to right, and front to back.
SKYSCRAPERS = [(-40, 0), (40, 0)]
GLASS_TOWER = (0, -30)

# ---------------------------------------------------------------------------------------------

HEIGHT = STOREYS * STOREY_HEIGHT
OUTPUT = scene_file("scene4.glb")

scene = Scene()
looks = add_materials(scene)
add_ground(scene, looks)
tank = {
    "height": TANK_HEIGHT, "wall": TANK_WALL, "floor": TANK_FLOOR, "gap": WATER_GAP,
}

for number, (x, z) in enumerate(SKYSCRAPERS, start=1):
    prefix = f"skyscraper-{number}-"
    roof = add_skyscraper(
        scene, looks, x=x, z=z, prefix=prefix, storeys=STOREYS, storey_height=STOREY_HEIGHT,
        width=WIDTH, depth=WIDTH, floor_thickness=1, glass_thickness=GLASS_THICKNESS,
        core_width=CORE_WIDTH, core_depth=CORE_WIDTH, core_wall=CORE_WALL,
        # As far apart as the building is wide, so only at the corners.
        pillar_width=PILLAR_WIDTH, pillar_spacing=WIDTH,
    )
    add_tank(scene, looks, x=x, z=z, bottom=roof, prefix=prefix, diameter=TANK_DIAMETER, **tank)

x, z = GLASS_TOWER
scene.box("solid-cuboid-sdf", (GLASS_WIDTH, GLASS_HEIGHT, GLASS_WIDTH), (x, GLASS_HEIGHT / 2, z), looks["glass"],
          **NOISE_INSIDE)
add_tank(scene, looks, x=x, z=z, bottom=GLASS_HEIGHT, prefix="solid-", diameter=GLASS_WIDTH, **tank)

# High enough to look down into the tanks.
scene.camera("start", (0, 125, 185), (0, 55, -15))
scene.save(OUTPUT)
print(f"{OUTPUT.name}: {len(SKYSCRAPERS) + 1} buildings with tanks")
