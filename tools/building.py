"""Parts that the scene scripts share: a skyscraper with a concrete core, and a water tank.

Every part is a carvable shape, named as in docs/blender-naming.md. Parts that touch are joined.
Sizes are in metres, in steps of 0.5. y is up.
"""

import sys
from pathlib import Path

# The skyscraper is part of the addon for Blender, so that both make the same one. The addon as a whole
# only loads in Blender, so this takes just that file.
sys.path.append(str(Path(__file__).resolve().parent / "sdfify"))
import skyscraper  # noqa: E402

# Coarse grey noise where something is cut or broken, for towers that are glass only on the outside. The name says
# that it is noise, and the colour is that of its middle shade.
NOISE_INSIDE = {"inside_material": "coarse noise", "inside_color": [0.415, 0.415, 0.415]}


def add_materials(scene):
    """The looks that the parts below use."""
    return {
        "ground": scene.material("ground", (0.214, 0.274, 0.196), 1.0),
        # The game draws any carvable shape with "concrete" in its material's name as concrete.
        "concrete": scene.material("concrete", (0.42, 0.41, 0.39), 0.9),
        "glass": scene.material("glass", (0.42, 0.66, 0.80), 0.1),
        "water": scene.material("water", (0.05, 0.20, 0.25), 0.1),
    }


def add_ground(scene, looks):
    scene.box("ground-colvis", (4000, 2, 4000), (0, -1, 0), looks["ground"])


def add_skyscraper(scene, looks, *, x=0, z=0, prefix="", **settings):
    """A hollow core, floors, a roof, glass walls and pillars. `parts` in sdfify/skyscraper.py says what
    the settings are. Returns the height of the top of the roof."""
    for part in skyscraper.parts(**settings):
        middle = (x + part.middle[0], part.middle[1], z + part.middle[2])
        fine = {"cell_size": part.cell_size} if part.cell_size else {}
        scene.box(prefix + part.name, part.size, middle, looks[part.look], **fine)
    return settings["storeys"] * settings["storey_height"] + settings["floor_thickness"]


def add_tank(scene, looks, *, x=0, z=0, bottom, prefix="", diameter, height, wall, floor, gap):
    """A round concrete tank without a lid, filled with simple water to `gap` below its rim."""
    concrete = looks["concrete"]

    def cylinder(name, width, low, high, look):
        scene.cylinder(prefix + name, (width, high - low, width), (x, (low + high) / 2, z), look)

    rim = bottom + height
    cylinder("tank-cylinder-sdf", diameter, bottom, rim, concrete)
    # Reaches past the rim, so that the tank is open at the top.
    cylinder("tank-inside-cylinder-sdf-sub", diameter - 2 * wall, bottom + floor, rim + 1, concrete)
    # Water only fills the space that is left, so this may reach into the wall.
    cylinder("tank-water-simple", diameter - wall, bottom + floor, rim - gap, looks["water"])
