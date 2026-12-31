"""Makes assets/scenes/scene11-stairs.glb: three flights of stairs side by side, to walk and run up and down.

The game shows that file as it is, and nothing runs this script by itself. To start over from here,
change the numbers below and run: python3 tools/make_stairs.py --replace
That loses whatever was changed in Blender. It needs only Python.

The game puts the player and two ragdolls in it, see `furnish_stairs` in the engine's rapier/lab.rs.
"""

from glb import Scene
from hexagon import put_on_platform
from output import scene_file

# ---------------------------------------------------------------------------------------------
# Sizes are in metres, with y up. The stairs go up towards -z, where the player looks at first.
# ---------------------------------------------------------------------------------------------

# How high and deep a stair is, how many there are, and the colour.
FLIGHTS = [
    (0.20, 0.30, 15, (0.62, 0.55, 0.42)),
    (0.26, 0.30, 12, (0.35, 0.42, 0.55)),
    (0.40, 0.50, 8, (0.50, 0.30, 0.24)),
]
WIDTH = 4
GAP = 1.5
LANDING = 4

# ---------------------------------------------------------------------------------------------

OUTPUT = scene_file("scene11-stairs.glb")

scene = Scene()
ground = scene.material("ground", (0.30, 0.36, 0.28), 1.0)
scene.box("ground-colvis", (1000, 1, 1000), (0, -0.5, 0), ground)

for n, (rise, depth, count, colour) in enumerate(FLIGHTS):
    look = scene.material(f"stairs-{n + 1}", colour, 0.9)
    x = (n - (len(FLIGHTS) - 1) / 2) * (WIDTH + GAP)
    top = rise * count
    # Up to the landing, and down again behind it.
    run = depth * (count - 1)
    scene.box(f"landing-{n + 1}-colvis", (WIDTH, top, LANDING), (x, top / 2, -run - LANDING / 2), look)
    for step in range(1, count):
        high = rise * step
        away = depth * (step - 0.5)
        for name, z in (("up", -away), ("down", -2 * run - LANDING + away)):
            scene.box(f"stair-{n + 1}-{name}-{step}-colvis", (WIDTH, high, depth), (x, high / 2, z), look)

scene.camera("start", (7.5, 5.0, 11.0), (0, 1.2, -2))
scene.save(OUTPUT)
put_on_platform(OUTPUT, 36)
print(f"wrote {OUTPUT}")
