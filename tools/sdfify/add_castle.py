"""The button that adds a whole castle of loose stone blocks. castle.py works out its parts."""

import random

import bpy
from bpy.props import BoolProperty, FloatProperty, IntProperty
from mathutils import Matrix

from . import castle, materials, scene_settings, scenery, settings, substances

# Blocks come in a few shades of the same colour, as in the game's seventh scene.
STONE = (0.43, 0.39, 0.32)
SHADES = 6
# So that it takes several stones from the trebuchet to push a door all the way open.
HINGE_FRICTION = 30.0


def shade(n):
    """One of the shades of stone, and what it looks like inside. The game draws everything with "stone" in
    its material's name as that."""
    color = tuple(c * (0.84 + 0.06 * n) for c in STONE)
    return (materials.get("stone", name=f"stone-{n}", color=color),
            materials.get("stone", name=f"stone-{n} inside", color=materials.fresh_stone(color), inside=True))


class Stuff:
    """The substances of a castle. Each is defined when the first part asks for it."""

    def __init__(self, scene, friction):
        self.scene, self.friction, self.names = scene, friction, {}

    def _get(self, name, values, looks):
        if name not in self.names:
            self.names[name] = substances.ensure(self.scene, name, values, *looks).name
        return substances.named(self.scene, self.names[name])

    def stone(self, n):
        """The blocks. Each shade needs a substance of its own, as that has the materials."""
        return self._get(f"Castle Stone {n + 1}", {"breaks_like": "concrete", "friction": self.friction}, shade(n))

    def frame(self):
        """The frames and the floors, which are single pieces that hold others together."""
        return self._get("Castle Frame", {"breaks_like": "concrete", "friction": self.friction}, shade(SHADES - 1))

    def iron(self):
        looks = materials.get("iron"), materials.get("iron", inside=True)
        return self._get("Castle Iron", {"breaks_like": "iron"}, looks)


# ---------------------------------------------------------------------------------------------
# Meshes
# ---------------------------------------------------------------------------------------------

def is_foot(part, y):
    """Whether a point of an outline is where a part stands on something. There it has no bevel."""
    return part.upright and abs(y) < 1e-6


def shifted(part, inwards):
    """The outline of a part, with every side moved inwards."""
    outline = part.outline
    moved = []
    count = len(outline)
    for n in range(count):
        (ax, ay), (bx, by), (cx, cy) = outline[n - 1], outline[n], outline[(n + 1) % count]
        first, second = scenery.unit(bx - ax, by - ay), scenery.unit(cx - bx, cy - by)
        # To the left of both sides, far enough for each.
        x, y = -first[1] - second[1], first[0] + second[0]
        far = inwards / max(0.2, (x * -first[1] + y * first[0]))
        moved.append((bx + x * far, by if is_foot(part, by) else by + y * far))
    return moved


def with_corners_cut(part, by):
    """The outline of a part with its sharp corners cut off, `by` this far along both sides. Also says which corner each
    point comes from. Corners that point inwards and the slight ones of arcs stay."""
    outline = part.outline
    points, corners = [], []
    count = len(outline)
    for n in range(count):
        (ax, ay), (bx, by_), (cx, cy) = outline[n - 1], outline[n], outline[(n + 1) % count]
        first, second = scenery.unit(bx - ax, by_ - ay), scenery.unit(cx - bx, cy - by_)
        turn = first[0] * second[1] - first[1] * second[0]
        if not is_foot(part, by_) and (turn > 0.5 or (turn > 0 and first[0] * second[0] + first[1] * second[1] < 0)):
            points += [(bx - first[0] * by, by_ - first[1] * by), (bx + second[0] * by, by_ + second[1] * by)]
            corners += [n, n]
        else:
            points.append((bx, by_))
            corners.append(n)
    return points, corners


def solid_mesh(name, part, material):
    """The mesh of a part of a castle, with a straight bevel along all its edges, except where it stands on
    something: that would leave slivers of whatever it is set into."""
    outline, bevel = list(part.outline), part.bevel
    if bevel:
        around, corners = with_corners_cut(part, bevel)
        ends = shifted(part, bevel)
        # The two ends have the shape of the outline itself, only smaller, so cut corners end in a point.
        rings = [(ends, part.low), (around, part.low + bevel), (around, part.high - bevel), (ends, part.high)]
    else:
        corners = range(len(outline))
        rings = [(outline, part.low), (outline, part.high)]

    points, starts = [], []
    for ring, depth in rings:
        starts.append(len(points))
        # Seen from the front, the thickness goes away from the viewer.
        points += [(a, depth, b) if part.upright else (a, b, depth) for a, b in ring]

    def at(ring, n):
        """The number of a point, by its place in the ring with the most points."""
        is_end = bevel and ring in (0, len(rings) - 1)
        return starts[ring] + (corners[n] if is_end else n)

    count = len(corners)
    last = len(outline)
    faces = [tuple(reversed(range(last))), tuple(range(starts[-1], starts[-1] + last))]
    for ring in range(len(rings) - 1):
        for n in range(count):
            m = (n + 1) % count
            face = (at(ring, n), at(ring, m), at(ring + 1, m), at(ring + 1, n))
            faces.append(tuple(dict.fromkeys(face)))  # Without the points that are the same.
    if part.upright:
        faces = [face[::-1] for face in faces]
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(points, [], faces)
    mesh.materials.append(material)
    return mesh


# ---------------------------------------------------------------------------------------------
# Objects
# ---------------------------------------------------------------------------------------------

def is_box(part):
    """Whether it is a plain box, which the game cuts exactly."""
    (ax, ay), (bx, by), (cx, cy) = part.outline[:3]
    return not part.bevel and len(part.outline) == 4 and abs((bx - ax) * (cx - bx) + (by - ay) * (cy - by)) < 1e-6


def build(context, plan, friction, hinge_friction, seed):
    """Makes the objects of a castle at the 3D cursor. Returns how many blocks it has."""
    made = scenery.Building(context.scene, "castle", 5.0)
    known = {}  # The components. All blocks of the same shape and shade are instances of one.
    pick = random.Random(seed)
    blocks = 0
    stuff = Stuff(context.scene, friction)
    for n in range(SHADES):
        stuff.stone(n)  # So that they are listed in order.
    for part in castle.parts(plan):
        name = part.name
        shape = "cuboid" if is_box(part) else "cylinder" if part.look == "floor" else "mesh"
        if part.look == "hole":
            ending, substance = "-sub", None  # There is nothing of it.
        elif part.look in ("frame", "floor"):
            # Set into the blocks, which give way to it.
            ending, substance = "-inset", stuff.frame()
        elif part.look == "iron":
            ending, substance = "-colvis", stuff.iron()
        else:
            n = pick.randrange(SHADES)
            ending, substance = f"-{n + 1}", stuff.stone(n)
        material = substance.outside if substance else shade(0)[0]
        rounded = tuple((round(x, 4), round(y, 4)) for x, y in part.outline)
        key = (rounded, part.low, part.high, part.upright, part.look, material.name, part.hinge)
        if key not in known:
            # Without the numbers that say where one is, as it is for all of them.
            kind = "-".join(word for word in name.split("-") if word and not word.isdigit())
            marker = {"iron": ending, "stone": f"{ending}-{shape}-sdf"}.get(part.look, f"-{shape}-sdf{ending}")
            thing = known[key] = made.component(kind + marker, solid_mesh(kind, part, material))
            if part.hinge:
                # Nothing carves these, so they need no modifier.
                thing["hinge"], thing["hinge_friction"] = part.hinge, hinge_friction
                thing["cell_size"] = part.cell_size
            else:
                settings.add_modifier(thing, part.cell_size or plan["cell_size"], preview=False)
                settings.write(thing)
            if substance:
                substances.give(thing, substance)
        made.place(name, known[key], part.place, part.turn)
        blocks += bool(substance and substance.loose)
    made.finish(context, 2 * (plan["middle"] + plan["radius"]))
    return blocks


class SDFIFY_OT_castle(bpy.types.Operator):
    """Add a castle of loose stone blocks, with round towers, battlements and a gate. It stands at the 3D cursor"""
    bl_idname = "mesh.sdfify_castle"
    bl_label = "Castle"
    bl_options = {"REGISTER", "UNDO"}

    size: scenery.length("Size", 40, 20, 300, "From the outside of one wall to the outside of the opposite one, without the towers")
    courses: IntProperty(name="Outer Row", default=8, min=1, max=40, description="How many blocks high the outer row of the walls is")
    inner_courses: IntProperty(name="Inner Row", default=8, min=0, max=40, description="How many blocks high the row behind it is. 0 for none")
    battlements: BoolProperty(name="Battlements", default=True, description="Cubes and upright blocks in turn, on top of the outer row and the towers")
    gate: BoolProperty(name="Gate", default=True, description="A pointed arch in the front, with two iron doors that open inwards. Nothing breaks them, but heavy blows push them open")
    gate_width: scenery.length("Gate Width", 5, 2, 30, "Between the sides of the stone frame")
    gate_height: scenery.length("Gate Height", 8, 3, 60, "Up to the point of the arch")
    frame_width: scenery.length("Frame", 1.2, 0.6, 5, "How wide the stone frame around the gate is")
    tower_diameter: scenery.length("Towers", 10, 5, 60, "How wide the round towers are")
    tower_extra: IntProperty(name="Above the Walls", default=4, min=0, max=30, description="How many blocks the towers are higher than the walls")
    rooms: BoolProperty(name="Rooms", default=True, description="A stone floor in each tower, level with the walkways, and a doorway to each of the two that end there")
    tower_tops: BoolProperty(name="Tower Tops", default=True, description="A round stone floor at the top of each tower, which also holds the battlements there together")
    arrow_slits: BoolProperty(name="Arrow Slits", default=True, description="Two narrow openings in each tower room, facing outwards along the walls")
    windows: BoolProperty(name="Windows", default=True, description="Four pointed windows at the top of each tower")
    block_length: scenery.length("Block Length", 4, 1, 20, "Those of the towers get as close to this as makes a whole number")
    block_height: scenery.length("Block Height", 2, 0.5, 10, "How high a layer of blocks is")
    block_depth: scenery.length("Block Depth", 2, 0.5, 10, "How thick each row of blocks is. Half the length")
    cell_size: FloatProperty(name="Cell Size", default=0.2, min=0.05, max=1, precision=2, step=5, unit="LENGTH",
                             description="Of the grid of every block")
    bevel: IntProperty(name="Bevel", default=1, min=0, max=5, description="How many cells are cut off along every edge of a block")
    friction: FloatProperty(name="Friction", default=0.6, min=0, max=5, precision=2, step=5,
                            description="The push it takes to slide a block, as a share of the weight on it")
    hinge_friction: FloatProperty(name="Door Friction", default=HINGE_FRICTION, min=0, max=1000, precision=1, step=100,
                                  description="How hard the doors are to turn: the push it takes 1 m from the hinge, "
                                              "as a multiple of a door's weight")
    seed: IntProperty(name="Shades", default=1, min=0, description="Deals out the shades of the stones differently")
    surroundings: BoolProperty(
        name="Ground and Camera", default=True,
        description="Add ground if there is none here, and a camera if the scene has none. A camera "
                    "inside the castle moves outside, because that is where the player starts")

    PLAN = ("size", "courses", "inner_courses", "battlements", "gate", "gate_width", "gate_height", "frame_width",
            "tower_diameter", "tower_extra", "rooms", "tower_tops", "arrow_slits", "windows", "block_length", "block_height", "block_depth",
            "bevel")

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT"

    def invoke(self, context, _event):
        return context.window_manager.invoke_props_dialog(self, confirm_text="Add")

    def plan(self):
        # Without the noise of single precision, or sizes wouldn't be whole numbers of cells.
        values = {name: getattr(self, name) for name in (*self.PLAN, "cell_size")}
        return castle.plan(**{name: round(v, 4) if isinstance(v, float) else v for name, v in values.items()})

    def draw(self, _context):
        layout = self.layout
        layout.use_property_split = True
        for group in (("size", "courses", "inner_courses", "battlements"),
                      ("gate", "gate_width", "gate_height", "frame_width", "hinge_friction"),
                      ("tower_diameter", "tower_extra", "rooms", "tower_tops", "arrow_slits", "windows"),
                      ("block_length", "block_height", "block_depth", "cell_size", "bevel"),
                      ("friction", "seed", "surroundings")):
            column = layout.column(align=True)
            for name in group:
                row = column.row()
                row.enabled = self.gate or not name.startswith(("gate_", "frame_", "hinge_"))
                row.prop(self, name)
        plan = self.plan()
        around = 2 * 3.14159 * plan["radius"] / plan["tower_blocks"]
        layout.label(text=f"{plan['tower_blocks']} blocks of {around:.2f} m around each tower")
        for problem in castle.problems(plan):
            layout.label(text=problem, icon="ERROR")

    def execute(self, context):
        plan = self.plan()
        found = list(castle.problems(plan))
        if found:
            self.report({"ERROR"}, ". ".join(found))
            return {"CANCELLED"}
        scene = context.scene
        place = Matrix.Translation(scene.cursor.location)
        # Half a block, as in the castles of the game.
        half = plan["block_length"] * plan["block_height"] * plan["block_depth"] / 2
        scene_settings.suggest(scene, "fade_volume", round(half, 3))
        blocks = build(context, plan, self.friction, round(self.hinge_friction, 4), self.seed)
        done = [f"{blocks} blocks"]
        if self.surroundings:
            width = 2 * (plan["middle"] + plan["radius"])
            height = plan["tower_courses"] * plan["block_height"]
            # In front of the gate, a little to the side.
            done += scenery.add_surroundings(scene, place, (width, width, height),
                                             (0.4 * width, -1.35 * width, 0.75 * height), (0, 0, 0.35 * height))
        self.report({"INFO"}, "Castle: " + ", ".join(filter(None, done)))
        return {"FINISHED"}


def menu(self, _context):
    self.layout.operator(SDFIFY_OT_castle.bl_idname, icon="HOME")


def register():
    bpy.utils.register_class(SDFIFY_OT_castle)
    bpy.types.VIEW3D_MT_mesh_add.append(menu)


def unregister():
    bpy.types.VIEW3D_MT_mesh_add.remove(menu)
    bpy.utils.unregister_class(SDFIFY_OT_castle)
