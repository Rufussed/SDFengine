"""Parts that the scene scripts share: a skyscraper with a concrete core, and a water tank.

Every part is a carvable shape, named as in docs/blender-naming.md. Parts that touch are joined.
Sizes are in metres, in steps of 0.5. y is up.
"""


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


def pillar_lines(length, pillar, spacing):
    """Where rows of pillars stand along one side: at both ends, and every `spacing` metres from the
    middle, except where that is closer to an end than half the spacing."""
    end = (length - pillar) / 2
    count = int((end - spacing / 2) // spacing) if end > spacing / 2 else -1
    return [-end, *(n * spacing for n in range(-count, count + 1)), end]


def add_skyscraper(scene, looks, *, x=0, z=0, prefix="", storeys, storey_height, width, depth,
                   floor_thickness, glass_thickness, core_width, core_depth, core_wall,
                   pillar_width=0, pillar_spacing=20):
    """A hollow core, floors, a roof, glass walls and, if they have a width, square pillars. Returns
    the height of the top of the roof."""
    concrete, glass = looks["concrete"], looks["glass"]
    height = storeys * storey_height

    def cuboid(name, size, bottom, look, dx=0, dz=0):
        """A box whose underside is at the given height."""
        scene.box(prefix + name, size, (x + dx, bottom + size[1] / 2, z + dz), look)

    # The core, hollowed out by a second cuboid.
    cuboid("core-cuboid-sdf", (core_width, height, core_depth), 0, concrete)
    inside = [side - 2 * core_wall for side in (core_width, height, core_depth)]
    cuboid("core-inside-cuboid-sdf-sub", inside, core_wall, concrete)

    # The pillars run through all the floors, so there is one per spot and not one per storey.
    if pillar_width:
        rows = pillar_lines(depth, pillar_width, pillar_spacing)
        columns = pillar_lines(width, pillar_width, pillar_spacing)
        spots = [
            (dx, dz) for dz in rows for dx in columns
            if abs(dx) >= (core_width + pillar_width) / 2 or abs(dz) >= (core_depth + pillar_width) / 2
        ]
        for number, (dx, dz) in enumerate(spots):
            size = (pillar_width, height, pillar_width)
            cuboid(f"pillar-{number}-cuboid-sdf", size, 0, concrete, dx, dz)

    # The floors. The roof is one more, resting on top of the core.
    floor = (width, floor_thickness, depth)
    for storey in range(storeys):
        cuboid(f"floor-{storey}-cuboid-sdf", floor, storey * storey_height, concrete)
    cuboid("roof-cuboid-sdf", floor, height, concrete)

    # Glass against the edges of the floors, from the ground to the top of the roof. The front and
    # back cover the edges of the sides.
    top = height + floor_thickness
    front = (width + 2 * glass_thickness, top, glass_thickness)
    side = (glass_thickness, top, depth)
    dx = (width + glass_thickness) / 2
    dz = (depth + glass_thickness) / 2
    cuboid("glass-front-cuboid-sdf", front, 0, glass, dz=dz)
    cuboid("glass-back-cuboid-sdf", front, 0, glass, dz=-dz)
    cuboid("glass-left-cuboid-sdf", side, 0, glass, dx=-dx)
    cuboid("glass-right-cuboid-sdf", side, 0, glass, dx=dx)
    return top


def add_tank(scene, looks, *, x=0, z=0, bottom, prefix="", diameter, height, wall, floor, gap, water_cell):
    """A round concrete tank without a lid, filled with water to `gap` below its rim, which
    is simulated in cells of `water_cell`."""
    concrete = looks["concrete"]

    def cylinder(name, width, low, high, look, **properties):
        size, centre = (width, high - low, width), (x, (low + high) / 2, z)
        scene.cylinder(prefix + name, size, centre, look, **properties)

    rim = bottom + height
    cylinder("tank-cylinder-sdf", diameter, bottom, rim, concrete)
    # Reaches past the rim, so that the tank is open at the top.
    cylinder("tank-inside-cylinder-sdf-sub", diameter - 2 * wall, bottom + floor, rim + 1, concrete)
    # Water only fills the space that is left, so this may reach into the wall.
    cylinder("tank-water", diameter - wall, bottom + floor, rim - gap, looks["water"],
        cell_size=water_cell)
