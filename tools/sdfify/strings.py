"""Strings: objects made of edges without faces, each of which is a stretchy thread in the game.

The mesh stays as simple as it was drawn, as the game puts in the points that a thread bends at. The modifier here shows
about how they will hang, and how thick they are. It has no settings of its own: `show` hands it those that count.

Those are, in this order: the custom properties of the object, its substance, and what the game takes otherwise.
"""

import bpy

from . import names, nodes, ready_made

GROUP = "SDFify String"
# Goes up when the group changes, so that files with an older one get the new one.
VERSION = 1
MARK = "sdfify_string_version"

# The custom properties of an object that say how its threads hang, with the field of a substance for each, what the
# modifier calls it, and its limits as in crates/sdfengine-core/src/properties.rs.
SHAPE = {
    "string_diameter": ("string_diameter", "Diameter", 0.002, 1.0),
    "string_slack": ("string_slack", "Slack", -0.5, 3.0),
    "cell_size": ("string_section", "Bends Every", 0.02, 2.0),
}
# All that an object can say about its threads.
KEYS = (*SHAPE, "elastic", "tears_at", "stickiness", "density")
# How far a thread sags if it is longer than the way between its ends: this times the root of the difference between the
# squares of the two. That fits a parabola that sags little.
SAG = 0.433


def can_be(thing):
    """Whether an object consists of edges only."""
    return thing.type == "MESH" and len(thing.data.edges) > 0 and not len(thing.data.polygons)


def is_string(thing):
    return thing.type == "MESH" and names.is_string(thing.name)


def modifier(thing):
    for one in getattr(thing, "modifiers", ()):
        if one.type == "NODES" and one.node_group and MARK in one.node_group:
            return one
    return None


def make(thing):
    """Turns an object into strings."""
    if not names.is_string(thing.name):
        thing.name = names.string(thing.name)
    if not modifier(thing):
        one = thing.modifiers.new("SDFify String", "NODES")
        one.node_group = group()


def number(thing, substance, key):
    """What counts for an object."""
    field, _, low, high = SHAPE[key]
    own = thing.get(key)
    if isinstance(own, (int, float)):
        return min(max(float(own), low), high)
    return getattr(substance, field) if substance and substance.type == "string" else ready_made.STRING[key]


def show(thing, substance):
    """Brings the preview of an object up to date."""
    one = modifier(thing)
    if not one:
        return
    for key, (_, label, *_) in SHAPE.items():
        socket = nodes.socket(one, label)
        wanted = number(thing, substance, key)
        if abs(socket.value - wanted) > 1e-6:
            socket.value = wanted
            thing.update_tag()


def group():
    """The node group, which all strings share."""
    found = bpy.data.node_groups.get(GROUP)
    if found and found.get(MARK) == VERSION:
        return found
    made = bpy.data.node_groups.new(GROUP, "GeometryNodeTree")
    build(made)
    made[MARK] = VERSION
    made.is_modifier = True
    if found:
        found.user_remap(made)
        bpy.data.node_groups.remove(found)
        made.name = GROUP
    return made


def bring_up_to_date():
    if any(one.get(MARK, VERSION) != VERSION for one in bpy.data.node_groups):
        group()


def build(tree):
    face = tree.interface
    face.new_socket("Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")
    face.new_socket("Geometry", in_out="INPUT", socket_type="NodeSocketGeometry")
    for key, (_, label, low, high) in SHAPE.items():
        socket = face.new_socket(label, in_out="INPUT", socket_type="NodeSocketFloat")
        socket.min_value, socket.max_value, socket.default_value = low, high, ready_made.STRING[key]
        # They are set in the sidebar. A change here would be replaced at once.
        socket.hide_in_modifier = True
    b = nodes.Builder(tree)
    given = b.add("NodeGroupInput").outputs

    def math(operation, *values):
        return b.add("ShaderNodeMath", dict(enumerate(values)), operation=operation).outputs[0]

    def moved(shape, matrix):
        here = b.add("GeometryNodeInputPosition").outputs[0]
        there = b.add("FunctionNodeTransformPoint", {"Vector": here, "Transform": matrix}).outputs[0]
        return b.add("GeometryNodeSetPosition", {"Geometry": shape, "Position": there}).outputs[0]

    # In the scene, and not as the object sees it, because threads hang down and are as thick however it is turned
    # and scaled.
    this = b.add("GeometryNodeSelfObject").outputs[0]
    place = b.add("GeometryNodeObjectInfo", {"Object": this}).outputs["Transform"]
    original = given["Geometry"]
    edges = b.add("GeometryNodeSplitEdges", {"Mesh": moved(original, place)}).outputs[0]
    threads = b.add("GeometryNodeMeshToCurve", {"Mesh": edges}).outputs[0]
    # As many sections as in the game.
    length = b.add("GeometryNodeSplineLength").outputs["Length"]
    count = math("ADD", math("MAXIMUM", math("CEIL", math("DIVIDE", length, given["Bends Every"])), 1.0), 1.0)
    threads = b.add("GeometryNodeResampleCurve", {"Curve": threads, "Count": count}).outputs[0]
    # An arc, lowest in the middle. What is pulled tight stays straight.
    along = b.add("GeometryNodeSplineParameter").outputs["Factor"]
    longer = math("MULTIPLY", length, math("ADD", given["Slack"], 1.0))
    more = math("MAXIMUM", math("SUBTRACT", math("MULTIPLY", longer, longer), math("MULTIPLY", length, length)), 0.0)
    lowest = math("MULTIPLY", math("SQRT", more), -4.0 * SAG)
    down = math("MULTIPLY", lowest, math("MULTIPLY", along, math("SUBTRACT", 1.0, along)))
    offset = b.add("ShaderNodeCombineXYZ", {"Z": down}).outputs[0]
    threads = b.add("GeometryNodeSetPosition", {"Geometry": threads, "Offset": offset}).outputs[0]
    radius = math("MULTIPLY", given["Diameter"], 0.5)
    round_ = b.add("GeometryNodeCurvePrimitiveCircle", {"Resolution": 8, "Radius": radius}).outputs[0]
    seen = b.add("GeometryNodeCurveToMesh", {"Curve": threads, "Profile Curve": round_, "Fill Caps": True}).outputs[0]
    back = b.add("FunctionNodeInvertMatrix", {"Matrix": place}).outputs[0]
    seen = moved(seen, back)

    # With the original, as that has the material. The one that is linked last comes first, and so do its materials.
    joined = b.add("GeometryNodeJoinGeometry")
    tree.links.new(seen, joined.inputs[0])
    tree.links.new(original, joined.inputs[0])
    # The tubes came without one, which makes that an empty second slot for them.
    dressed = b.add("GeometryNodeSetMaterialIndex", {"Geometry": joined.outputs[0], "Material Index": 0}).outputs[0]
    out = b.add("NodeGroupOutput")
    tree.links.new(dressed, out.inputs[0])


# Whether the export has loose edges only because of strings. Other objects shouldn't get any then.
_only_strings = False


def include_edges(export_settings):
    """Lets Blender's glTF exporter write edges without faces, if there are strings."""
    global _only_strings
    wanted = any(is_string(thing) for thing in bpy.data.objects)
    _only_strings = wanted and not export_settings.get("gltf_loose_edges")
    if wanted:
        export_settings["gltf_loose_edges"] = True


def drop_edges(made, thing):
    """Takes them out of an object in the file again that isn't made of strings."""
    if not _only_strings or not made.mesh or is_string(thing):
        return
    LINES = 1
    faces = [part for part in made.mesh.primitives if part.mode != LINES]
    if faces:
        made.mesh.primitives = faces
    else:
        made.mesh = None


def held(points, things, depsgraph):
    """For each of these places in the scene, whether something solid holds on to a thread there, or another of these
    things made of strings. As in crates/sdfengine-core/src/strings.rs."""
    WITHIN, SAME = 0.05, 0.002
    found = [False] * len(points)
    for thing in things:
        corners = [thing.matrix_world @ corner.co for corner in thing.data.vertices]
        for n, point in enumerate(points):
            found[n] = found[n] or any((corner - point).length < SAME for corner in corners)
    for seen in depsgraph.object_instances:
        thing = seen.object
        if thing.type != "MESH" or not (names.is_solid(thing.name) or names.use(thing.name) in ("solid", "inset")):
            continue
        place = seen.matrix_world.copy()
        if abs(place.determinant()) < 1e-12 or not len(thing.data.polygons):
            continue
        back, least = place.inverted(), min(abs(s) for s in place.to_scale())
        box = [[corner[axis] for corner in thing.bound_box] for axis in range(3)]
        for n, point in enumerate(points):
            here = back @ point
            if found[n] or any(not min(side) - WITHIN / least <= x <= max(side) + WITHIN / least
                               for x, side in zip(here, box)):
                continue
            done, near, normal, _ = thing.closest_point_on_mesh(here)
            found[n] = done and ((place @ near - point).length <= WITHIN or (here - near).dot(normal) < 0)
    return found
