"""The SDFify modifier: a group of geometry nodes that shows an object as the game will see it.

It turns the mesh into a grid of distances with the same cells as in the game, and back into a mesh. As in the
game, the box of whole cells around the object is exact: faces that lie in its sides keep their sharp edges.
The settings that don't change the shape are in the modifier too, so that everything is in one place.
"""

import bpy

GROUP = "SDFify"
# Goes up when the group changes, so that files with an older one get the new one.
VERSION = 8

BONDS = ("left", "right", "front", "back", "top", "bottom")

# Name, type, default, lowest, highest, description. A name alone starts a panel.
SETTINGS = (
    ("Cell Size", "Float", 0.25, 0.01, 2.0,
     "Distance between the points of the grid, in metres. Half the size takes 8 times the memory"),
    ("Preview", "Bool", True, None, None,
     "Show the shape as the game will see it. The game always gets the original mesh"),
    ("Show Cells", "Bool", False, None, None,
     "Show the box that the grid fills, with its cells"),
    ("Inside Material", "Material", None, None, None,
     "What shows where it is cut or broken. Left empty, that is up to the outside. With \"concrete\" "
     "or \"stone\" in its name it looks like that, or else it has the plain Base Color"),
    ("Breaking",),
    ("Own Strength", "Bool", False, None, None,
     "Set the strength here. Otherwise it is that of concrete, or of glass"),
    ("Strength", "Float", 300.0, 1.0, 1e6,
     "How much it can carry, as the height in metres of a pillar that would crush its own base. "
     "Concrete has 14000 and glass 350"),
    ("Own Crumble", "Bool", False, None, None,
     "Set here how it breaks. Otherwise it breaks like concrete, or like glass"),
    ("Crumble", "Float", 0.4, 0.0, 1.0,
     "0 is one clean break, and 1 is many small pieces. Concrete has 0.4 and glass 0.7"),
    ("Loose Block", "Bool", False, None, None,
     "It lies on others without being joined to them, like the stones of a dry wall"),
    ("Friction", "Float", 0.6, 0.0, 5.0,
     "The push it takes to slide a loose block, as a share of the weight on it"),
    ("Bonds",),
    *((f"Bond {side.title()}", "Bool", True, None, None,
       f"Whether its {side} side is joined to what it touches") for side in BONDS),
)
# These go last, so that the others keep the numbers that files know them by.
HOLES = "Holes"
OUTSIDE = "Outside Surface"
INSIDE = "Inside Surface"
# Up to version 6 there was one choice for both.
SURFACE = "Surface"
# The choices of these: what the game calls it, its name here, whether the preview is lit smoothly, and what it
# does. The first is what the game does if it isn't told.
OUTSIDE_STYLES = (
    ("smooth", "Smooth", True, "Light rolls over the surface. Good for round and worn things"),
    ("flat", "Flat Shaded", False,
     "Each cell is lit as if it were flat, like Blender's Shade Flat. Outlines stay smooth"),
    ("faceted", "Faceted", False,
     "Made of flat triangles about the size of a cell, outlines and shadows too. A little slower to draw"),
)
INSIDE_STYLES = (
    ("smooth", "Smooth", True, "Breaks as its material does, with lumps in concrete and teeth in glass, lit smoothly"),
    *OUTSIDE_STYLES[1:],
    ("chiselled", "Chiselled", True, "Cuts and cracks get big flat sides and sharp edges, whatever the material"),
    # New ones go at the end, so that the choices in older files stay what they are.
    ("jagged", "Jagged", True, "Cuts and cracks get pointed teeth, as in glass, whatever the material"),
)


# Those before the first panel.
SETTINGS_ON_TOP = SETTINGS[:next(n for n, (_, *rest) in enumerate(SETTINGS) if not rest)]


def is_outdated():
    """Whether the file still has the group of an older version."""
    return any(one.get("sdfify_version", VERSION) != VERSION for one in bpy.data.node_groups)


def group():
    """The node group, which all objects share."""
    found = bpy.data.node_groups.get(GROUP)
    if found and found.get("sdfify_version") == VERSION:
        return found
    made = bpy.data.node_groups.new(GROUP, "GeometryNodeTree")
    build(made)
    made["sdfify_version"] = VERSION
    made.is_modifier = True
    if found:
        chosen = _old_surfaces(found)
        found.user_remap(made)
        bpy.data.node_groups.remove(found)
        made.name = GROUP
        for one, label in chosen:
            drawn = label in (known for _, known, *_ in OUTSIDE_STYLES)
            socket(one, OUTSIDE).value = label if drawn else OUTSIDE_STYLES[0][1]
            socket(one, INSIDE).value = label
    return made


def socket(one, name):
    """One of the inputs of a modifier. Read or set its `value`."""
    for item in one.node_group.interface.items_tree:
        if item.item_type == "SOCKET" and item.in_out == "INPUT" and item.name == name:
            return getattr(one.properties.inputs, item.identifier)
    raise KeyError(name)


def _old_surfaces(found):
    """The modifiers of a group that has one choice for outside and inside, each with that choice."""
    if not any(item.name == SURFACE for item in found.interface.items_tree):
        return []
    using = [one for thing in bpy.data.objects if not thing.library for one in thing.modifiers
             if one.type == "NODES" and one.node_group == found]
    return [(one, label) for one in using if (label := socket(one, SURFACE).value)]


def add_sockets(tree):
    face = tree.interface
    face.new_socket("Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")
    face.new_socket("Geometry", in_out="INPUT", socket_type="NodeSocketGeometry")
    panel = None
    for name, *rest in SETTINGS:
        if not rest:
            panel = face.new_panel(name, default_closed=True)
            continue
        kind, default, lowest, highest, description = rest
        socket = face.new_socket(name, in_out="INPUT", socket_type=f"NodeSocket{kind}",
                                 parent=panel, description=description)
        if kind == "Float":
            socket.min_value, socket.max_value = lowest, highest
        if default is not None:
            socket.default_value = default
        if name == "Cell Size":
            socket.subtype = "DISTANCE"
    holes = face.new_socket(HOLES, in_out="INPUT", socket_type="NodeSocketCollection",
                            description="What is taken away from the shape. SDFify fills this in")
    outside = face.new_socket(OUTSIDE, in_out="INPUT", socket_type="NodeSocketMenu",
                              description="What the surface looks like where it isn't a plain side of a box")
    inside = face.new_socket(INSIDE, in_out="INPUT", socket_type="NodeSocketMenu",
                             description="What it looks like where it was cut or broken. Only shows in the game")
    for socket in (holes, inside, outside):
        face.move(socket, len(SETTINGS_ON_TOP) + 2)


class Builder:
    """Makes nodes and links them, with what goes into them by the names of the sockets."""

    def __init__(self, tree):
        self.tree = tree
        self.count = 0

    def add(self, kind, inputs=(), **settings):
        node = self.tree.nodes.new(kind)
        node.location = (self.count % 8 * 200, -(self.count // 8) * 320)
        self.count += 1
        for key, value in settings.items():
            setattr(node, key, value)
        for name, value in dict(inputs).items():
            socket = node.inputs[name]
            if isinstance(value, bpy.types.NodeSocket):
                self.tree.links.new(value, socket)
            else:
                socket.default_value = value
        return node

    def vector(self, operation, a, b=None):
        inputs = {0: a} if b is None else {0: a, 1: b}
        return self.add("ShaderNodeVectorMath", inputs, operation=operation).outputs[0]

    def switch(self, on, if_off, if_on):
        inputs = {"Switch": on, "True": if_on}
        if if_off:
            inputs["False"] = if_off
        return self.add("GeometryNodeSwitch", inputs, input_type="GEOMETRY").outputs[0]


def overlap(b, one, other):
    """Whether the boxes around two shapes overlap."""
    a, c = (b.add("GeometryNodeBoundBox", {"Geometry": shape}).outputs for shape in (one, other))
    checks = [b.add("FunctionNodeCompare", {"A": low, "B": high}, data_type="VECTOR", mode="ELEMENT",
                    operation="LESS_THAN").outputs[0]
              for low, high in ((a["Min"], c["Max"]), (c["Min"], a["Max"]), (c["Min"], c["Max"]))]
    both = b.add("FunctionNodeBooleanMath", {0: checks[0], 1: checks[1]}, operation="AND").outputs[0]
    return b.add("FunctionNodeBooleanMath", {0: both, 1: checks[2]}, operation="AND").outputs[0]


def only_near(b, holes, original):
    """The holes whose boxes overlap that of the original. The rest go, which saves nearly all the work in a
    scene with many holes, such as a castle."""
    box = b.add("GeometryNodeBoundBox", {"Geometry": original}).outputs
    island = b.add("GeometryNodeInputMeshIsland").outputs["Island Index"]
    position = b.add("GeometryNodeInputPosition").outputs[0]
    ends = b.add("GeometryNodeFieldMinAndMax", data_type="FLOAT_VECTOR", domain="POINT")
    b.tree.links.new(position, ends.inputs["Value"])
    b.tree.links.new(island, ends.inputs["Group ID"])
    beside = [b.add("FunctionNodeCompare", {"A": low, "B": high}, data_type="VECTOR", mode="ELEMENT",
                    operation="LESS_THAN").outputs[0]
              for low, high in ((ends.outputs["Min"], box["Max"]), (box["Min"], ends.outputs["Max"]))]
    both = b.add("FunctionNodeBooleanMath", {0: beside[0], 1: beside[1]}, operation="AND").outputs[0]
    away = b.add("FunctionNodeBooleanMath", {0: both}, operation="NOT").outputs[0]
    return b.add("GeometryNodeDeleteGeometry", {"Geometry": holes, "Selection": away}, domain="POINT").outputs[0]


def beyond(b, position, low, high):
    """For each of the six sides of a box, whether a position is on it or past it. With the way out."""
    here, *ends = [b.add("ShaderNodeSeparateXYZ", {0: corner}).outputs for corner in (position, low, high)]
    for axis in range(3):
        for end, sign, operation in ((ends[0], -1.0, "LESS_EQUAL"), (ends[1], 1.0, "GREATER_EQUAL")):
            out = tuple(sign * (axis == n) for n in range(3))
            yield b.add("FunctionNodeCompare", {"A": here[axis], "B": end[axis]}, data_type="FLOAT",
                        operation=operation).outputs[0], out


def reach_out(b, shape, low, high, cell, cells):
    """Pulls the faces in the sides of a box outwards by a few cells. The grid rounds edges off, but then it does so
    out there, and what is left after cutting off at the box is sharp. The game leaves those faces out of
    its grid, which comes to the same."""
    position = b.add("GeometryNodeInputPosition").outputs[0]
    far = b.add("ShaderNodeMath", {0: cell, 1: cells}, operation="MULTIPLY").outputs[0]
    for past, out in beyond(b, position, low, high):
        # Looked at for each corner, so that it takes all those of a face.
        corners = b.add("GeometryNodeFieldOnDomain", {"Value": past}, data_type="BOOLEAN", domain="POINT").outputs[0]
        shape = b.add("GeometryNodeExtrudeMesh", {
            "Mesh": shape, "Selection": corners, "Offset": out, "Offset Scale": far, "Individual": False},
            mode="FACES").outputs[0]
    return shape


def choices(b, surface, styles):
    """Whether the chosen style is smooth. The node for this also gives the menu its choices."""
    node = b.tree.nodes.new("GeometryNodeMenuSwitch")
    node.data_type = "BOOLEAN"
    node.enum_items.clear()
    for _, label, smooth, description in styles:
        node.enum_items.new(label).description = description
        node.inputs[label].default_value = smooth
    b.tree.links.new(surface, node.inputs["Menu"])
    return node.outputs[0]


def build(tree):
    add_sockets(tree)
    b = Builder(tree)
    given = b.add("NodeGroupInput").outputs
    original, cell = given["Geometry"], given["Cell Size"]

    # Cells are measured in the scene and not in the object, whose scale can stretch it.
    this = b.add("GeometryNodeSelfObject").outputs[0]
    scale = b.add("GeometryNodeObjectInfo", {"Object": this}).outputs["Scale"]
    scale = b.vector("ABSOLUTE", scale)
    back = b.vector("DIVIDE", (1.0, 1.0, 1.0), scale)
    scaled = b.add("GeometryNodeTransform", {"Geometry": original, "Scale": scale}).outputs[0]

    # What is cut out, as seen from this object. Most objects are nowhere near any of it.
    holes = b.add("GeometryNodeCollectionInfo", {"Collection": given[HOLES]},
                  transform_space="RELATIVE").outputs[0]
    holes = b.add("GeometryNodeRealizeInstances", {"Geometry": holes}).outputs[0]
    holes = only_near(b, holes, original)
    near = overlap(b, original, holes)
    # Without the preview, the hole is exact.
    drilled = b.add("GeometryNodeMeshBoolean", {"Mesh 1": original, "Mesh 2": holes, "Self Intersection": True},
                    operation="DIFFERENCE", solver="EXACT").outputs[0]
    # Its sides would have the material of what was cut out, and not of what is left.
    index = b.add("GeometryNodeInputMaterialIndex").outputs[0]
    # Objects can share their mesh, and with it what Blender looks this up in. That made Blender 5.3 crash
    # after exports, so each looks in a copy. Setting the positions, even to the same, makes one.
    same = b.vector("ADD", b.add("GeometryNodeInputPosition").outputs[0], (0.0, 0.0, 0.0))
    copy = b.add("GeometryNodeSetPosition", {"Geometry": original, "Position": same}).outputs[0]
    nearest = b.add("GeometryNodeSampleNearestSurface", {"Mesh": copy, "Value": index},
                    data_type="INT").outputs[0]
    drilled = b.add("GeometryNodeSetMaterialIndex", {"Geometry": drilled, "Material Index": nearest}).outputs[0]
    drilled = b.switch(near, original, drilled)

    # The box of whole cells around it.
    bounds = b.add("GeometryNodeBoundBox", {"Geometry": scaled}).outputs
    # Points that were snapped to the grid shouldn't add a cell because of rounding.
    low = b.vector("FLOOR", b.vector("ADD", b.vector("DIVIDE", bounds["Min"], cell), (0.002,) * 3))
    high = b.vector("CEIL", b.vector("SUBTRACT", b.vector("DIVIDE", bounds["Max"], cell), (0.002,) * 3))
    count = b.vector("SUBTRACT", high, low)
    size = b.vector("MULTIPLY", count, cell)
    middle = b.vector("MULTIPLY", b.vector("MULTIPLY", b.vector("ADD", high, low), (0.5,) * 3), cell)
    # The game's box is at least two cells thick. This one is a little smaller, to find what is in its sides.
    high = b.vector("MAXIMUM", high, b.vector("ADD", low, (2.0,) * 3))
    ends = [b.vector("MULTIPLY", end, cell) for end in (low, high)]
    sides = [b.vector("MULTIPLY", b.vector("ADD", end, (off,) * 3), cell) for end, off in ((low, 0.002), (high, -0.002))]

    # Into the grid and out again.
    scaled = reach_out(b, scaled, *sides, cell, 3.0)
    grid = b.add("GeometryNodeMeshToSDFGrid", {"Mesh": scaled, "Voxel Size": cell}).outputs[0]
    scaled_holes = b.add("GeometryNodeTransform", {"Geometry": holes, "Scale": scale}).outputs[0]
    # Further than the shape, or a film would be left over the hole.
    scaled_holes = reach_out(b, scaled_holes, *sides, cell, 6.0)
    hole_grid = b.add("GeometryNodeMeshToSDFGrid", {"Mesh": scaled_holes, "Voxel Size": cell}).outputs[0]
    cut = b.add("GeometryNodeSDFGridBoolean", {"Grid 1": grid, "Grid 2": hole_grid},
                operation="DIFFERENCE").outputs[0]
    grid = b.add("GeometryNodeSwitch", {"Switch": near, "False": grid, "True": cut},
                 input_type="FLOAT").outputs[0]
    # Points of the grid right on the surface are solid, whatever rounding makes of them. So it is a hair bigger.
    hair = b.add("ShaderNodeMath", {0: cell, 1: 0.001}, operation="MULTIPLY").outputs[0]
    seen = b.add("GeometryNodeGridToMesh", {"Grid": grid, "Threshold": hair}).outputs[0]
    # Cut off at the box, by pushing in what is past it. That leaves faces without any area, which go.
    inwards = b.vector("MINIMUM", b.vector("MAXIMUM", b.add("GeometryNodeInputPosition").outputs[0], ends[0]), ends[1])
    seen = b.add("GeometryNodeSetPosition", {"Geometry": seen, "Position": inwards}).outputs[0]
    near_enough = b.add("ShaderNodeMath", {0: cell, 1: 0.01}, operation="MULTIPLY").outputs[0]
    seen = b.add("GeometryNodeMergeByDistance", {"Geometry": seen, "Distance": near_enough}).outputs[0]
    seen = b.add("GeometryNodeTransform", {"Geometry": seen, "Scale": back}).outputs[0]

    # The new mesh has no materials. Joining it with the original brings those back, after which the
    # original can go. Every face gets the material of the original face that is nearest.
    marked = b.add("GeometryNodeStoreNamedAttribute",
                   {"Geometry": original, "Name": "sdfify_old", "Value": True},
                   data_type="BOOLEAN", domain="POINT").outputs[0]
    joined = b.add("GeometryNodeJoinGeometry")
    # What is linked last comes first, and the materials have to stay in their places.
    tree.links.new(seen, joined.inputs[0])
    tree.links.new(marked, joined.inputs[0])
    old = b.add("GeometryNodeInputNamedAttribute", {"Name": "sdfify_old"}, data_type="BOOLEAN").outputs[0]
    seen = b.add("GeometryNodeDeleteGeometry", {"Geometry": joined.outputs[0], "Selection": old},
                 domain="POINT").outputs[0]
    seen = b.add("GeometryNodeRemoveAttribute", {"Geometry": seen, "Name": "sdfify_old"}).outputs[0]
    seen = b.add("GeometryNodeSetMaterialIndex", {"Geometry": seen, "Material Index": nearest}).outputs[0]
    # The game always draws the sides of the box flat.
    flat = None
    for past, _ in beyond(b, b.vector("MULTIPLY", b.add("GeometryNodeInputPosition").outputs[0], scale), *sides):
        flat = b.add("FunctionNodeBooleanMath", {0: flat, 1: past}, operation="OR").outputs[0] if flat else past
    smooth = b.add("FunctionNodeBooleanMath", {0: choices(b, given[OUTSIDE], OUTSIDE_STYLES), 1: flat},
                   operation="NIMPLY").outputs[0]
    lit = b.add("GeometryNodeSetShadeSmooth", {0: seen, "Shade Smooth": smooth},
                domain="FACE").outputs[0]
    choices(b, given[INSIDE], INSIDE_STYLES)  # Nothing is broken here yet, so it only gives the choices.
    shown = b.switch(given["Preview"], drilled, lit)

    # The box as wires.
    each = b.add("ShaderNodeSeparateXYZ", {0: count}).outputs
    corners = [b.add("ShaderNodeMath", {0: n, 1: 1.0}, operation="ADD").outputs[0] for n in each]
    box = b.add("GeometryNodeMeshCube", {"Size": size, "Vertices X": corners[0],
                                         "Vertices Y": corners[1], "Vertices Z": corners[2]}).outputs[0]
    wires = b.add("GeometryNodeDeleteGeometry", {"Geometry": box, "Selection": True},
                  domain="FACE", mode="ONLY_FACE").outputs[0]
    wires = b.add("GeometryNodeTransform", {"Geometry": wires, "Translation": middle}).outputs[0]
    wires = b.add("GeometryNodeTransform", {"Geometry": wires, "Scale": back}).outputs[0]
    # A finer box would be nothing but lines, and slow.
    most = b.add("ShaderNodeVectorMath", {0: count, 1: (150.0,) * 3}, operation="MAXIMUM").outputs[0]
    few = b.add("FunctionNodeCompare", {"A": most, "B": (150.5,) * 3}, data_type="VECTOR",
                operation="LESS_EQUAL").outputs[0]
    both = b.add("FunctionNodeBooleanMath", {0: given["Show Cells"], 1: few}, operation="AND").outputs[0]
    wires = b.switch(both, None, wires)

    result = b.add("GeometryNodeJoinGeometry")
    tree.links.new(wires, result.inputs[0])
    tree.links.new(shown, result.inputs[0])
    out = b.add("NodeGroupOutput")
    tree.links.new(result.outputs[0], out.inputs[0])
    # Only now that they are linked do the menus have choices.
    for item in tree.interface.items_tree:
        if item.name in (OUTSIDE, INSIDE):
            item.default_value = OUTSIDE_STYLES[0][1]
