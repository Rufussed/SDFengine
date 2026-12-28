"""Works out the parts of a castle. It knows nothing about Blender: add_castle.py makes the objects.

A square of dry-stacked walls with a round tower at each corner. The walls have an outer row of blocks
with battlements, and a row behind it that is no higher, whose top is a walkway. The front has a gate:
an opening with a pointed arch, framed by a single piece of stone, and two iron doors on hinges. Each
tower has a room with a stone floor, level with the walkways, and a doorway to each of the two that end
there. Another floor is at the top.

The towers are centred on the line of the inner row, so that doorways, arrow slits and windows all face
along the walls and can be the same everywhere.

Every part is a flat outline with a thickness, see `Part`. Sizes are in metres. As in Blender, z is up,
x goes right and y goes back, so the gate faces -y.
"""

import math
from typing import NamedTuple

# Sides of an arc are about this long.
ARC_STEP = 0.5
# The frame of the gate sticks out of the wall by this much on both sides.
PROUD = 0.2
# Doors are thinner than blocks, so they need finer cells. They are kept off the frame and the ground.
DOOR_CELL = 0.1
DOOR_THICKNESS = 0.4
DOOR_GAP = 0.1
# The stone frames of the doorways in the towers, and how thick they are.
DOORWAY_WIDTH = 2.0
DOORWAY_HEIGHT = 3.0
DOORWAY_FRAME = 0.4
DOORSTEP = 0.1
# The floors of the tower rooms, and how far they reach into the blocks that carry them.
FLOOR_THICKNESS = 1.0
FLOOR_LEDGE = 0.6
# Arrow slits.
SLIT_WIDTH = 0.4
SLIT_HEIGHT = 2.0
# The windows at the top of the towers.
WINDOW_WIDTH = 1.2
WINDOW_HEIGHT = 2.6
WINDOW_SILL = 0.4


class Part(NamedTuple):
    """An outline, given a thickness from `low` to `high`. The outline lies flat, as (x, y), or if it is
    `upright` it is seen from the front, as (x, z), and the thickness goes along y. All that is relative
    to `place`, around which the part is turned about the vertical axis."""
    name: str
    outline: tuple
    low: float
    high: float
    place: tuple
    turn: float = 0.0
    upright: bool = False
    look: str = "stone"
    bevel: float = 0.0
    cell_size: float | None = None  # None is that of the blocks.
    loose: bool = True              # Whether it is a block, held only by weight and friction.
    hinge: str | None = None        # The side that a door hangs on.


# ---------------------------------------------------------------------------------------------
# Outlines
# ---------------------------------------------------------------------------------------------

def rectangle(x0, y0, x1, y1):
    return ((x0, y0), (x1, y0), (x1, y1), (x0, y1))


def arc(middle, radius, start, end):
    """Points on a circle, both ends included."""
    count = max(1, math.ceil(abs(end - start) * radius / ARC_STEP))
    angles = (start + (end - start) * n / count for n in range(count + 1))
    return [(middle[0] + radius * math.cos(a), middle[1] + radius * math.sin(a)) for a in angles]


def pointed_arch(half, spring, grow=0.0):
    """An opening `half` as wide, whose sides go straight up to the height `spring`. There each bends
    over along a circle around the foot of the other, so that they meet in a point. `grow` makes it
    wider all around, but not lower. Goes around anticlockwise from the bottom left."""
    radius = 2 * half + grow
    top = math.acos(half / radius)  # The angle at which an arc is above the middle.
    right = arc((-half, spring), radius, 0, top)
    left = arc((half, spring), radius, math.pi - top, math.pi)
    return ((-half - grow, 0.0), (half + grow, 0.0), *right, *left[1:])


def arch_height(half, spring, grow=0.0):
    return spring + math.sqrt((2 * half + grow) ** 2 - half ** 2)


def is_inside(point, outline):
    """Whether a point is in an outline without dents, that goes around anticlockwise."""
    x, y = point
    pairs = zip(outline, (*outline[1:], outline[0]))
    return all((bx - ax) * (y - ay) - (by - ay) * (x - ax) >= -1e-6 for (ax, ay), (bx, by) in pairs)


# ---------------------------------------------------------------------------------------------
# Walls
# ---------------------------------------------------------------------------------------------

def to_tower(plan, v):
    """How far a wall reaches from its middle until it meets the round side of a tower. `v` is the
    distance from the line that runs from tower to tower."""
    return plan["middle"] - math.sqrt(plan["radius"] ** 2 - v ** 2)


def course(plan, v0, v1, pitch, shift):
    """The outlines of a row of blocks from tower to tower, each `pitch` long. The last ones are cut to
    fit against the towers. Yields the number of each, its middle and its outline around that."""
    nearest = 0.0 if v0 <= 0 <= v1 else min(abs(v0), abs(v1))
    reach = to_tower(plan, nearest)
    # What is left at the end is added to the last block if it would be too short by itself.
    last = math.floor((reach - 0.3 * pitch - shift) / pitch)
    first = -math.floor((reach - 0.3 * pitch + shift) / pitch)
    for n in range(first, last):
        half = pitch / 2
        yield n, ((n + 0.5) * pitch + shift, (v0 + v1) / 2), rectangle(-half, (v0 - v1) / 2, half, (v1 - v0) / 2)

    steps = max(2, math.ceil((v1 - v0) / ARC_STEP))
    curve = [v0 + (v1 - v0) * n / steps for n in range(steps + 1)]
    for number, sign, edge in ((last, 1, last * pitch + shift), (first - 1, -1, first * pitch + shift)):
        # Around a point on the grid of the straight ones, so that the straight sides stay exact.
        x, y = edge + sign * pitch / 2, (v0 + v1) / 2
        outline = [(edge, v0), *((sign * to_tower(plan, v), v) for v in curve), (edge, v1)]
        yield number, (x, y), tuple((a - x, b - y) for a, b in outline[::sign])


def wall_parts(plan, side):
    """One of the four walls. Number 0 is the front, with the gate."""
    turn = side * math.pi / 2
    height, length, depth = plan["block_height"], plan["block_length"], plan["block_depth"]
    outside = plan["outside"]
    frame = pointed_arch(plan["gate_width"] / 2, plan["gate_spring"], plan["frame_width"])
    made = []

    def add(name, at, outline, bottom, high):
        x, y = at
        if side == 0 and plan["gate"]:
            # Nothing would be left of these.
            ends = (min(p[0] for p in outline) + x, max(p[0] for p in outline) + x)
            if all(is_inside((u, z), frame) for u in ends for z in (bottom, bottom + high)):
                return
        made.append(Part(name, outline, -high / 2, high / 2, (x, y, bottom + high / 2), bevel=plan["bevel"]))

    for row, courses in enumerate((plan["courses"], plan["inner_courses"])):
        v0 = outside + row * depth
        for k in range(courses):
            # Every block lies across the gap between two below, and the two rows take turns.
            shift = 0.0 if (k + row) % 2 == 0 else length / 2
            for n, at, outline in course(plan, v0, v0 + depth, length, shift):
                add(f"wall-{side}-{row}-{k}-{n}", at, outline, k * height, height)

    if plan["battlements"]:
        # Blocks standing on end, with cubes in between.
        for n, at, outline in course(plan, outside, outside + depth, depth, -depth / 2):
            high = length if n % 2 == 0 else height
            add(f"battlement-{side}-{n}", at, outline, plan["courses"] * height, high)

    move = (0.0, -plan["middle"], 0.0)
    return [placed(part, move, turn) for part in made]


def placed(part, move, turn):
    """A part moved, and then turned about the middle of the castle."""
    x, y, z = (a + b for a, b in zip(part.place, move))
    cos, sin = round(math.cos(turn), 9), round(math.sin(turn), 9)
    return part._replace(place=(x * cos - y * sin, x * sin + y * cos, z), turn=part.turn + turn)


# ---------------------------------------------------------------------------------------------
# The gate
# ---------------------------------------------------------------------------------------------

def gate_parts(plan):
    half, spring, width = plan["gate_width"] / 2, plan["gate_spring"], plan["frame_width"]
    # The middle of both rows together.
    y = -plan["middle"] + plan["outside"] + plan["thickness"] / 2
    deep = plan["thickness"] / 2 + PROUD
    inner, outer = pointed_arch(half, spring), pointed_arch(half, spring, width)
    # Up along the outside and back down along the inside.
    frame = (*outer[1:], outer[0], inner[0], *reversed(inner[1:]))
    yield Part("gate-frame", frame, -deep, deep, (0, y, 0), upright=True, bevel=plan["bevel"], look="frame")
    # From a little below the ground, or a sliver of the blocks would be left there.
    opening = tuple((x, y_ if y_ > 0 else -0.5) for x, y_ in inner)
    yield Part("gate-opening", opening, -deep - 1, deep + 1, (0, y, 0), upright=True, look="hole")

    # Two doors, in the inner end of the opening, so that they have room to swing into the yard.
    arch = pointed_arch(half - DOOR_GAP, spring)
    top = max(z for _, z in arch)
    edge = half - DOOR_GAP
    for side, sign in (("right", 1), ("left", -1)):
        curve = [(x, z) for x, z in arch if sign * x > 1e-6 and z > DOOR_GAP]
        curve.sort(key=lambda p: p[1])
        leaf = [(sign * DOOR_GAP / 2, DOOR_GAP), (sign * edge, DOOR_GAP), *curve, (sign * DOOR_GAP / 2, top - DOOR_GAP)]
        # Around the middle of its foot.
        x = sign * edge / 2
        leaf = tuple((a - x, b - DOOR_GAP) for a, b in leaf[::sign])
        yield Part(f"gate-door-{side}", leaf, -DOOR_THICKNESS / 2, DOOR_THICKNESS / 2,
                   (x, y + deep - DOOR_THICKNESS / 2, DOOR_GAP), upright=True, look="iron",
                   cell_size=DOOR_CELL, loose=False, hinge=side)


# ---------------------------------------------------------------------------------------------
# Towers
# ---------------------------------------------------------------------------------------------

def room_level(plan):
    """How many courses are below the floor of a tower room. It is level with the walkways, if there are any."""
    return plan["inner_courses"] or plan["courses"] // 2


def window_level(plan):
    """How many courses are below the windows. They are above the walls, the doorways and the arrow slits."""
    return max(plan["courses"] + 1, room_level(plan) + 2)


def tower_parts(plan, corner):
    """One of the four towers. Corner 0 is at the front right, and they go round from there."""
    outwards = corner * math.pi / 2  # Of the two walls that end here, this is the way out along the first.
    x, y = plan["middle"], -plan["middle"]
    cos, sin = round(math.cos(outwards)), round(math.sin(outwards))
    middle = (x * cos - y * sin, x * sin + y * cos)
    height, count, outer = plan["block_height"], plan["tower_blocks"], plan["radius"]
    inner = outer - plan["block_depth"]
    ring = (inner + outer) / 2
    step = 2 * math.pi / count
    # Things that go right through the ring reach this far from its middle.
    deep = plan["block_depth"] / 2 + 0.5

    def placing(angle, z):
        """Where something in the ring is, whose own y axis points out of the tower."""
        return (middle[0] + ring * math.cos(angle), middle[1] + ring * math.sin(angle), z), angle - math.pi / 2

    def segment(share):
        """The outline of a part of the ring, around its own middle."""
        half = share / 2
        return (*arc((0, -ring), outer, math.pi / 2 - half, math.pi / 2 + half),
                *arc((0, -ring), inner, math.pi / 2 + half, math.pi / 2 - half))

    block, merlon = segment(step), segment(step / 2)
    for k in range(plan["tower_courses"]):
        for n in range(count):
            place, turn = placing((n + k % 2 / 2) * step, (k + 0.5) * height)
            yield Part(f"tower-{corner}-{k}-{n}", block, -height / 2, height / 2, place, turn, bevel=plan["bevel"])
    if plan["battlements"]:
        for n in range(2 * count):
            high = plan["block_length"] if n % 2 == 0 else height
            place, turn = placing((n + 0.5) * step / 2, plan["tower_courses"] * height + high / 2)
            yield Part(f"tower-{corner}-battlement-{n}", merlon, -high / 2, high / 2, place, turn, bevel=plan["bevel"])

    def disk(name, top):
        """A round floor, whose edge lies in the blocks around it."""
        return Part(f"tower-{corner}-{name}", tuple(arc((0, 0), inner + FLOOR_LEDGE, 0, 2 * math.pi)[:-1]),
                    -FLOOR_THICKNESS / 2, FLOOR_THICKNESS / 2, (*middle, top - FLOOR_THICKNESS / 2), look="floor")

    if plan["tower_tops"]:
        # It lies on the last ring and holds the feet of the battlements, which look out over it. Without
        # those it is level with the top of the ring.
        above = FLOOR_THICKNESS if plan["battlements"] else 0
        yield disk("top", plan["tower_courses"] * height + above)

    # The room, level with the walkways if there are any.
    level = room_level(plan)
    floor = level * height
    if plan["rooms"]:
        yield disk("floor", floor)
        if plan["inner_courses"]:
            # Back along the first wall, and along the second.
            for n, angle in enumerate((outwards + math.pi, outwards + math.pi / 2)):
                place, turn = placing(angle, floor)
                yield from doorway_parts(f"tower-{corner}-doorway-{n}", plan, place, turn, deep)
    if plan["arrow_slits"]:
        # The two ways that face out. Half in one course and half in the next, so no block is cut in two.
        for n, angle in enumerate((outwards, outwards - math.pi / 2)):
            place, turn = placing(angle, (level + 1) * height)
            half = SLIT_WIDTH / 2
            yield Part(f"tower-{corner}-slit-{n}", rectangle(-half, -deep, half, deep),
                       -SLIT_HEIGHT / 2, SLIT_HEIGHT / 2, place, turn, look="hole")
    if plan["windows"]:
        half = WINDOW_WIDTH / 2
        window = pointed_arch(half, WINDOW_HEIGHT - arch_height(half, 0))
        for n in range(4):
            place, turn = placing(n * math.pi / 2, window_level(plan) * height + WINDOW_SILL)
            yield Part(f"tower-{corner}-window-{n}", window, -deep, deep, place, turn, upright=True, look="hole")


def doorway_parts(name, plan, place, turn, deep):
    """A frame as deep as the blocks of a tower, and the opening in it. They stand on `place`."""
    half, top, side = DOORWAY_WIDTH / 2, DOORWAY_HEIGHT, DOORWAY_FRAME
    frame = ((half - side, 0), (half, 0), (half, top), (-half, top), (-half, 0), (side - half, 0),
             (side - half, top - side), (half - side, top - side))
    depth = plan["block_depth"] / 2
    yield Part(f"{name}-frame", frame, -depth, depth, place, turn, upright=True, look="frame", bevel=plan["bevel"])
    x, y, z = place
    # From a little below the floor, or a sliver of the blocks would be left on it.
    high = top - side + DOORSTEP
    yield Part(f"{name}-opening", rectangle(side - half, -deep, half - side, deep), -high / 2, high / 2,
               (x, y, z - DOORSTEP + high / 2), turn, look="hole")


# ---------------------------------------------------------------------------------------------
# All of it
# ---------------------------------------------------------------------------------------------

def parts(plan):
    """All parts of a castle, as made by `plan`, around its middle on the ground."""
    made = []
    for side in range(4):
        made += wall_parts(plan, side)
    if plan["gate"]:
        made += gate_parts(plan)
    for corner in range(4):
        made += tower_parts(plan, corner)
    return made


def plan(*, size=40.0, courses=8, inner_courses=8, battlements=True, gate=True, gate_width=5.0, gate_height=8.0,
         frame_width=1.2, tower_diameter=10.0, tower_extra=4, rooms=True, tower_tops=True, arrow_slits=True, windows=True,
         block_length=4.0, block_height=2.0, block_depth=2.0, cell_size=0.2, bevel=1):
    """Turns wishes into settings for `parts`. `size` is from the outside of one wall to that of the other,
    `courses` counts layers of blocks, and `bevel` is in cells."""
    thickness = block_depth * (2 if inner_courses else 1)
    radius = tower_diameter / 2
    return {
        "courses": courses, "inner_courses": inner_courses, "battlements": battlements,
        "gate": gate, "gate_width": gate_width, "frame_width": frame_width,
        # The height is that of the point.
        "gate_spring": gate_height - arch_height(gate_width / 2, 0), "gate_height": gate_height,
        "radius": radius, "tower_courses": courses + tower_extra,
        # As close to the length of the other blocks as can be, with one facing along each wall.
        "tower_blocks": 4 * max(1, round(2 * math.pi * radius / block_length / 4)),
        "rooms": rooms, "tower_tops": tower_tops, "arrow_slits": arrow_slits, "windows": windows,
        "block_length": block_length, "block_height": block_height, "block_depth": block_depth,
        "cell_size": cell_size, "bevel": bevel * cell_size,
        "thickness": thickness,
        # From the middle of the castle to the line between two towers, and from there to the outside of the
        # wall. That line is the middle of the inner row, or of the only one.
        "middle": size / 2 - thickness + block_depth / 2,
        "outside": block_depth / 2 - thickness,
    }


def problems(plan):
    """Why these settings don't make a castle, in words."""
    cell = plan["cell_size"]
    for name in ("length", "height", "depth"):
        side = plan[f"block_{name}"]
        if abs(side / cell - round(side / cell)) > 1e-3:
            yield f"The {name} of a block, {side:g} m, isn't a whole number of cells of {cell:g} m"
        if side < 4 * cell + 2 * plan["bevel"]:
            yield f"Cells of {cell:g} m are too big for the {name} of a block"
    if abs(plan["block_length"] - 2 * plan["block_depth"]) > 1e-6:
        yield "Blocks have to be twice as long as they are deep"
    if plan["radius"] < plan["block_depth"] + 1:
        yield f"The towers have no room inside. Make them at least {2 * plan['block_depth'] + 2:g} m across"
        return
    if plan["radius"] <= -plan["outside"] + 0.5:
        yield "The towers are too narrow for walls this thick"
        return
    room = 2 * to_tower(plan, 0)
    if room < 3 * plan["block_length"]:
        yield "The towers leave no room for the walls"
    if plan["inner_courses"] > plan["courses"]:
        yield "The inner row is higher than the outer one"
    if plan["rooms"] and plan["inner_courses"]:
        # There has to be a block over the doorways.
        if (plan["tower_courses"] - plan["inner_courses"]) * plan["block_height"] < DOORWAY_HEIGHT + 1:
            yield "The towers are too low for doorways to the walkways"
        if plan["block_depth"] < DOORWAY_WIDTH or plan["tower_blocks"] < 8:
            yield "The blocks are too small for the doorways of the towers, or there are too few around each"
    if plan["windows"]:
        top = window_level(plan) * plan["block_height"] + WINDOW_SILL + WINDOW_HEIGHT
        if top + 0.5 > plan["tower_courses"] * plan["block_height"]:
            yield "The towers are too low for windows"
    if plan["gate"]:
        top = arch_height(plan["gate_width"] / 2, plan["gate_spring"], plan["frame_width"])
        if plan["gate_spring"] < 1:
            yield "The gate is too wide for its height"
        if room < plan["gate_width"] + 2 * plan["frame_width"] + plan["block_length"]:
            yield "The gate is too wide for the wall"
        lowest = min(filter(None, (plan["courses"], plan["inner_courses"]))) * plan["block_height"]
        if top + 0.5 > lowest:
            yield f"The gate and its frame are {top:.1f} m high, too high for walls of {lowest:g} m"
