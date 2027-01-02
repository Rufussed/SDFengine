"""Materials that look in Blender as the game draws them: concrete, glass, stone, wood, iron and noise, each with one
for the outside and one for where it is cut or broken.

The game doesn't take these from the file, as it does other materials. It goes by the names, and has its own patterns in
src/piece.wesl. The nodes here follow those, so change the two together. All that the game gets is
the colour that a pattern starts from, which is the input "Color" of its node.

    materials.get("stone")                                       the usual stone
    materials.get("stone", inside=True)                          for the setting Inside Material
    materials.get("stone", name="stone 2", color=(0.4, 0.4, 0.4))  another shade

To add a kind, write a function that makes its pattern, and add it to KINDS.
"""

import re
from typing import Callable, NamedTuple

import bpy

from . import components, names, strings
from .nodes import Builder
from .scene_settings import FOLLOWS, GIVEN_INSIDE, GIVEN_OUTSIDE, SUBSTANCES

PREFIX = "SDFengine "
# Where the material of the inside hangs on its object in a GLB file, so that it gets into the file.
INSIDE = "SDFENGINE_inside"
# Goes up when a pattern changes, so that files with an older one get the new one.
VERSION = 2


class Tools(Builder):
    """Makes the nodes of a pattern. Sizes are in metres and z is up. As in the game, patterns are
    measured from the lowest corner of the object's box, so that joints begin at its edge."""

    def __init__(self, tree):
        super().__init__(tree)
        self.color = self.add("NodeGroupInput").outputs["Color"]
        # The size of the object. In shaders, attributes of objects can be any of their properties.
        self.size = self.add("ShaderNodeAttribute", attribute_type="OBJECT",
                             attribute_name="dimensions").outputs["Vector"]
        places = self.add("ShaderNodeTexCoord").outputs
        # From 0 to 1 across the box. The game counts from the back to the front.
        share = self.vector("MULTIPLY_ADD", places["Generated"], (1, -1, 1), (0, 1, 0))
        self.at = self.vector("MULTIPLY", share, self.size)
        self.normal = self.vector("ABSOLUTE", places["Normal"])
        self.facing = self.split(self.normal)

    def vector(self, operation, *inputs):
        return self.add("ShaderNodeVectorMath", dict(enumerate(inputs)), operation=operation).outputs[0]

    def math(self, operation, *inputs):
        return self.add("ShaderNodeMath", dict(enumerate(inputs)), operation=operation).outputs[0]

    def split(self, vector):
        return self.add("ShaderNodeSeparateXYZ", {0: vector}).outputs[:3]

    def between(self, share, low, high):
        """From one number to another, by a share from 0 to 1."""
        return self.add("ShaderNodeMapRange", {"Value": share, "To Min": low, "To Max": high}).outputs[0]

    def smooth(self, value, start, end):
        """From 0 to 1 between two numbers, as smoothstep does."""
        return self.add("ShaderNodeMapRange", {"Value": value, "From Min": start, "From Max": end},
                        interpolation_type="SMOOTHSTEP").outputs[0]

    def mix(self, share, one, other):
        """Between two colours."""
        node = self.add("ShaderNodeMix", data_type="RGBA")
        # Its sockets for other types have the same names.
        for socket, value in ((node.inputs[0], share), (node.inputs[6], one), (node.inputs[7], other)):
            if isinstance(value, bpy.types.NodeSocket):
                self.tree.links.new(value, socket)
            else:
                socket.default_value = value
        return node.outputs[2]

    def scale(self, vector, by):
        return self.add("ShaderNodeVectorMath", {0: vector, "Scale": by}, operation="SCALE").outputs[0]

    def noise(self, at, frequency, moved=0.0):
        """Smooth random numbers from 0 to 1. `frequency` is one for all axes, or one for each."""
        each = frequency if isinstance(frequency, tuple) else (frequency,) * 3
        place = self.vector("MULTIPLY_ADD", at, each, (moved,) * 3)
        found = self.add("ShaderNodeTexNoise", {"Vector": place, "Scale": 1.0, "Detail": 0.0}).outputs[0]
        # Blender's stays closer to the middle than the game's.
        wider = self.math("MULTIPLY_ADD", found, 1.7, -0.35)
        return self.add("ShaderNodeClamp", {0: wider}).outputs[0]

    def noises(self, at, first, second, share, moved=0.0):
        """Two noises on top of each other."""
        rest = self.math("MULTIPLY", self.noise(at, second, moved), 1 - share)
        return self.math("MULTIPLY_ADD", self.noise(at, first), share, rest)

    def on_face(self):
        """How far across and how far up a side of the box."""
        x, y, z = self.split(self.at)
        across = self.between(self.math("GREATER_THAN", self.facing[0], 0.5), x, y)
        up = self.between(self.math("GREATER_THAN", self.facing[2], 0.5), z, y)
        return across, up

    def lines(self, along, apart, width):
        """1 on lines of this width, and 0 between them."""
        moved = self.math("DIVIDE", along, apart)
        nearest = self.math("PINGPONG", moved, 0.5)
        return self.math("LESS_THAN", nearest, 0.5 * width / apart)


# Each of these makes the pattern of one kind, and returns what goes into the Principled BSDF.

def concrete(t, inside):
    """Cast in panels of 5 x 2.5 m with four small holes in each, with stains and streaks of rain."""
    stains = t.noises(t.at, 0.13, 0.6, 0.6, moved=31.0)
    streaks = t.noise(t.at, (1.3, 1.3, 0.05), 7.0)
    grain = t.noises(t.at, 5.0, 13.0, 0.6)
    shade = t.math("ADD", t.between(stains, 0.72, 1.0), t.between(streaks, -0.06, 0.06))
    if inside:
        return {"Color": t.scale(t.color, t.math("MULTIPLY", shade, t.between(grain, 0.62, 1.32)))}
    shade = t.math("MULTIPLY", shade, t.between(grain, 0.93, 1.07))
    across, up = t.on_face()
    joints = t.math("MAXIMUM", t.lines(across, 5.0, 0.05), t.lines(up, 2.5, 0.05))
    # Folded over twice, the four holes of a panel are in the same place.
    place = t.add("ShaderNodeCombineXYZ", {0: t.math("PINGPONG", across, 2.5), 1: t.math("PINGPONG", up, 1.25)})
    from_hole = t.add("ShaderNodeVectorMath", {0: place.outputs[0], 1: (1.0, 0.5, 0.0)},
                      operation="DISTANCE").outputs["Value"]
    marks = t.math("MULTIPLY", t.between(joints, 1.0, 0.6), t.between(t.smooth(from_hole, 0.05, 0.07), 0.5, 1.0))
    # Curved concrete was cast in one go.
    x, y, z = t.facing
    flat = t.math("GREATER_THAN", t.math("MAXIMUM", x, t.math("MAXIMUM", y, z)), 0.999)
    return {"Color": t.scale(t.color, t.math("MULTIPLY", shade, t.between(flat, 1.0, marks)))}


def glass(t, inside):
    """A tinted mirror that shows what is behind it, in panels of 1 x 2 m with dark frames. Where it is
    broken it is dark and dull, as metal is, and nothing shows through."""
    if inside:
        greyer = t.mix(0.5, t.color, (0.6, 0.6, 0.6, 1.0))
        return {"Color": t.vector("MULTIPLY", greyer, (0.34, 0.50, 0.47)), "Metallic": 1.0, "Roughness": 0.5}
    tint = t.mix(0.3, t.color, (1.0, 1.0, 1.0, 1.0))
    # The thicker it is, and the flatter it is seen, the less shows through.
    thick = t.add("ShaderNodeVectorMath", {0: t.normal, 1: t.size}, operation="DOT_PRODUCT").outputs["Value"]
    murk = t.math("EXPONENT", t.math("MULTIPLY", thick, -0.2))
    away = t.add("ShaderNodeLayerWeight", {"Blend": 0.5}).outputs["Facing"]
    clear = t.math("MULTIPLY", t.between(t.math("POWER", away, 5.0), 0.82, 0.0), murk)
    across, up = t.on_face()
    frame = t.math("MAXIMUM", t.lines(across, 1.0, 0.09), t.lines(up, 2.0, 0.09))
    mirror = t.math("SUBTRACT", 1.0, frame)
    return {"Color": t.mix(frame, tint, (0.035, 0.037, 0.042, 1.0)), "Metallic": mirror,
            "Alpha": t.math("SUBTRACT", 1.0, t.math("MULTIPLY", clear, mirror))}


def stone(t, inside):
    """A cut block with patches, and worn edges that leave dark gaps between blocks."""
    # Blocks of another shade have the patches elsewhere.
    red = t.split(t.color)[0]
    moved = t.math("MULTIPLY", t.math("FLOOR", t.math("MULTIPLY", red, 1000.0)), 1.7)
    shift = t.add("ShaderNodeCombineXYZ", {0: moved, 1: moved, 2: moved}).outputs[0]
    at = t.vector("ADD", t.at, shift)
    grain = t.noises(at, 6.0, 17.0, 0.6)
    if inside:
        return {"Color": t.scale(t.color, t.between(grain, 0.7, 1.3))}
    patches = t.noises(at, 0.7, 2.1, 0.6, moved=31.0)
    shade = t.math("MULTIPLY", t.between(patches, 0.68, 1.08), t.between(grain, 0.8, 1.2))
    to_sides = t.vector("MINIMUM", t.at, t.vector("SUBTRACT", t.size, t.at))
    # The side that this is on doesn't count.
    to_sides = [t.math("ADD", side, t.math("MULTIPLY", t.math("GREATER_THAN", facing, 0.5), 100.0))
                for side, facing in zip(t.split(to_sides), t.facing)]
    to_edge = t.math("MINIMUM", to_sides[0], t.math("MINIMUM", to_sides[1], to_sides[2]))
    gap = t.between(t.noise(at, 3.0), 0.05, 0.10)
    worn = t.between(t.smooth(to_edge, gap, t.math("ADD", gap, 0.08)), 0.3, 1.0)
    return {"Color": t.scale(t.color, t.math("MULTIPLY", shade, worn))}


def wood(t, inside):
    """Upright planks with dark gaps, and iron bands across them. The ends of the planks are plain."""
    # The grain runs up the planks.
    fine = t.math("MULTIPLY", t.noise(t.at, (31.0, 31.0, 1.7)), 0.4)
    grain = t.math("MULTIPLY_ADD", t.noise(t.at, (9.0, 9.0, 0.6)), 0.6, fine)
    if inside:
        return {"Color": t.scale(t.color, t.between(grain, 0.55, 1.35))}
    plain = t.scale(t.color, t.between(grain, 0.6, 1.4))
    across, up = t.on_face()
    number = t.math("FLOOR", t.math("DIVIDE", across, 0.3))
    own = t.add("ShaderNodeTexWhiteNoise", {"W": number}, noise_dimensions="1D").outputs["Value"]
    shade = t.math("MULTIPLY", t.between(own, 0.75, 1.1), t.between(t.lines(across, 0.3, 0.025), 1.0, 0.2))
    iron = t.scale((0.03, 0.031, 0.034), t.between(grain, 0.7, 1.3))
    banded = t.mix(t.lines(t.math("SUBTRACT", up, 0.9), 2.2, 0.18), t.scale(plain, shade), iron)
    return {"Color": t.mix(t.math("LESS_THAN", t.facing[2], 0.5), plain, banded)}


def iron(t, inside):
    """Plates with riveted straps over their joints, a little rusty."""
    grain = t.noise(t.at, 23.0)
    if inside:
        return {"Color": t.scale(t.color, t.between(grain, 0.9, 1.3))}
    rust = t.smooth(t.math("ADD", t.math("MULTIPLY", t.noise(t.at, (1.9, 1.9, 0.7)), 0.7),
                           t.math("MULTIPLY", t.noise(t.at, 7.0), 0.3)), 0.55, 0.85)
    rusty = t.mix(t.math("MULTIPLY", rust, 0.55), t.color, (0.16, 0.062, 0.028, 1.0))
    metal = t.scale(rusty, t.between(grain, 0.8, 1.2))
    across, up = t.on_face()
    # How far it is from the middle of the nearest upright strap, and of the nearest level one.
    off = [t.math("PINGPONG", along, plate / 2) for along, plate in ((across, 1.2), (up, 1.5))]
    nearest = t.math("MINIMUM", *off)
    strap = t.math("LESS_THAN", nearest, 0.1)
    edge = t.math("ABSOLUTE", t.math("SUBTRACT", nearest, 0.1))
    # Rivets go along each strap.
    along = t.between(t.math("LESS_THAN", off[0], off[1]), across, up)
    from_next = t.math("SUBTRACT", 0.15, t.math("PINGPONG", along, 0.15))
    from_rivet = t.math("SQRT", t.math("ADD", t.math("POWER", nearest, 2.0), t.math("POWER", from_next, 2.0)))
    shade = t.math("MULTIPLY", t.between(strap, 1.0, 1.35),
                   t.math("MULTIPLY", t.between(t.smooth(edge, 0.012, 0.03), 0.4, 1.0),
                          t.between(t.smooth(from_rivet, 0.06, 0.085), 0.45, 1.0)))
    shade = t.between(t.math("LESS_THAN", from_rivet, 0.05), shade, 2.2)
    return {"Color": t.mix(t.math("LESS_THAN", t.facing[2], 0.5), metal, t.scale(metal, shade))}


def noise(t, inside):
    """Coarse spots from nearly black to pale. The same on the outside."""
    grain = t.noises(t.at, 1.0, 3.0, 0.6, moved=17.0)
    return {"Color": t.scale(t.color, t.between(t.smooth(grain, 0.2, 0.8), 0.2, 1.8))}


def paler(color, pale, share):
    return tuple(c * (1 - share) + p * share for c, p in zip(color, pale))


def fresh_stone(color):
    """Stone is paler where it broke."""
    return paler(color, (0.62, 0.59, 0.54), 0.45)


def fresh_wood(color):
    """So is wood."""
    return paler(color, (0.55, 0.38, 0.20), 0.5)


class Kind(NamedTuple):
    pattern: Callable
    color: tuple  # Base Color, unless another is asked for.
    roughness: float
    see_through: float = 1.0  # The alpha in Solid view, which has no patterns.
    inner_color: Callable = tuple  # That of the inside, from that of the outside.


KINDS = {
    "concrete": Kind(concrete, (0.42, 0.41, 0.39), 0.9),
    "glass": Kind(glass, (0.42, 0.66, 0.80), 0.03, see_through=0.35),
    "stone": Kind(stone, (0.50, 0.46, 0.38), 0.95, inner_color=fresh_stone),
    "wood": Kind(wood, (0.23, 0.13, 0.065), 0.8, inner_color=fresh_wood),
    "iron": Kind(iron, (0.085, 0.088, 0.095), 0.6),
    "noise": Kind(noise, (0.415, 0.415, 0.415), 1.0),
}


def pattern_group(kind, inside):
    """The node with the pattern, which all shades share."""
    name = f"{PREFIX}{kind}{' inside' if inside else ''}"
    found = bpy.data.node_groups.get(name)
    if found and found.get("sdfify_pattern") == VERSION:
        return found
    tree = bpy.data.node_groups.new(name, "ShaderNodeTree")
    tree["sdfify_pattern"] = VERSION
    tree.interface.new_socket("Color", in_out="INPUT", socket_type="NodeSocketColor",
                              description="The colour that the game gets")
    made = KINDS[kind].pattern(Tools(tree), inside)
    for key in made:
        tree.interface.new_socket(key, in_out="OUTPUT",
                                  socket_type="NodeSocketColor" if key == "Color" else "NodeSocketFloat")
    Builder(tree).add("NodeGroupOutput", made)
    if found:
        found.user_remap(tree)
        bpy.data.node_groups.remove(found)
        tree.name = name
    return tree


def kind_of(name):
    """The kind that the game sees in the name of a material, or None. As `Finish::named` in
    crates/sdfengine-core/src/level.rs."""
    name = name.lower()
    words = re.split(r"[\W\d_]+", name)
    for kind in ("iron", "noise"):
        if kind in words:  # As words of their own, or iron would be in "environment" too.
            return kind
    return next((kind for kind in ("stone", "concrete", "glass", "wood") if kind in name), None)


def inside_name(thing):
    """The name of the material that the game shows inside an object: its own, or that of its substance."""
    if "inside_material" in thing or "inside_color" in thing:
        return thing.get("inside_material")
    known = bpy.context.scene.get(SUBSTANCES)
    substance = known.get(str(thing.get("substance", ""))) if hasattr(known, "to_dict") else None
    return substance.get("inside_material") if hasattr(substance, "to_dict") else None


def shader_of(material):
    nodes = material.node_tree.nodes if material.node_tree else ()
    return next((node for node in nodes if node.type == "BSDF_PRINCIPLED"), None)


def pattern_node(material):
    """The node of ours that a material gets its colour from, or None."""
    shader = shader_of(material)
    links = shader.inputs["Base Color"].links if shader else ()
    node = links[0].from_node if links else None
    ours = node and node.type == "GROUP" and node.node_tree and "sdfify_pattern" in node.node_tree
    return node if ours else None


def base_color(material):
    """The colour that the game gets: the Base Color, or what our pattern starts from."""
    node, shader = pattern_node(material), shader_of(material)
    if node:
        return tuple(node.inputs["Color"].default_value)[:3]
    return tuple(shader.inputs["Base Color"].default_value if shader else material.diffuse_color)[:3]


def dress(material, kind, inside=False):
    """Puts the pattern of a kind on a material, which keeps its colour."""
    color, shader = base_color(material), shader_of(material)
    tree = material.node_tree
    node = tree.nodes.new("ShaderNodeGroup")
    node.node_tree = pattern_group(kind, inside)
    node.location = shader.location.x - 250, shader.location.y
    node.inputs["Color"].default_value = (*color, 1.0)
    for output in node.outputs:
        tree.links.new(output, shader.inputs["Base Color" if output.name == "Color" else output.name])
    shader.inputs["Roughness"].default_value = KINDS[kind].roughness
    see_through = 1.0 if inside else KINDS[kind].see_through
    material.diffuse_color = (*color, see_through)
    if see_through < 1:
        # Otherwise the view draws it as a pattern of dots.
        material.surface_render_method = "BLENDED"


def get(kind, *, inside=False, name=None, color=None):
    """The material of a kind, made if there is none of its name yet. One that somebody changed stays as
    it is. The name has to contain the kind, because that is what the game goes by."""
    name = name or (f"{kind} inside" if inside else kind)
    if color is None:
        color = KINDS[kind].inner_color(KINDS[kind].color) if inside else KINDS[kind].color
    found = bpy.data.materials.get(name)
    if not found:
        found = bpy.data.materials.new(name)
        found.use_nodes = True
        shader_of(found).inputs["Base Color"].default_value = (*color, 1.0)
    if is_plain(found, color):
        dress(found, kind, inside)
    elif pattern_node(found):
        pattern_group(kind, inside)  # In case it is an older one.
    return found


def colored(name, color, roughness=1.0):
    """A material that is nothing but this colour. The one with this name, if it has the same."""
    found = bpy.data.materials.get(name)
    if found and all(abs(a - b) < 1e-4 for a, b in zip(base_color(found), color)):
        return found
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    shader = shader_of(made)
    shader.inputs["Base Color"].default_value = made.diffuse_color = (*color, 1.0)
    shader.inputs["Roughness"].default_value = roughness
    return made


def is_plain(material, color):
    """Whether it is nothing but this colour, as SDFify 1.2 made them."""
    shader = shader_of(material)
    return bool(shader) and not any(socket.is_linked for socket in shader.inputs) and all(
        abs(a - b) < 1e-4 for a, b in zip(base_color(material), color))


def _images(material):
    """The places where a material of the exporter uses an image."""
    if not material:
        return
    extensions = [one.extension for one in (material.extensions or {}).values() if hasattr(one, "extension")]
    values = [value for one in extensions if isinstance(one, dict) for value in one.values()]
    for part in (material, material.pbr_metallic_roughness):
        values += vars(part).values() if part else ()
    yield from (value for value in values if hasattr(value, "tex_coord"))


class glTF2ExportUserExtension:
    """Blender's glTF exporter calls this for every material and object. It can't store patterns, so the
    file would have white instead. And it leaves out materials that no face has, such as those of the
    inside."""

    def gather_material_hook(self, made, material, _export_settings):
        surface = made.pbr_metallic_roughness
        if surface and pattern_node(material):
            surface.base_color_factor = [*base_color(material), 1.0]
            surface.metallic_factor = 0.0
            made.alpha_mode = None

    def gather_mesh_hook(self, made, *_):
        """On a mesh without a texture mapping, Blender numbers that of an image -1. The whole file is unreadable
        then. The game lays the images of carvable objects on by position, so any other number will do."""
        for part in made.primitives or []:
            for image in _images(part.material):
                if image.tex_coord == -1:
                    image.tex_coord = None

    def gather_scene_hook(self, made, scene, _export_settings):
        """The game starts at the first camera in the file, so that should be the active one."""
        for key in ("sdfengine_substances", "sdfengine_substance_index"):
            (made.extras or {}).pop(key, None)  # Only Blender needs these. The game has its own list.
        # Only the instances of components are part of the level.
        idle = {thing.name for thing in components.of_scene(scene)}
        made.nodes = [node for node in made.nodes or [] if node.name not in idle]
        camera = scene.camera
        while camera and camera.parent:
            camera = camera.parent
        if camera and made.nodes:
            made.nodes.sort(key=lambda node: node.name != camera.name)

    def gather_node_hook(self, made, thing, export_settings):
        # Blender puts the collection mesh and the instance's children side by side.
        # With an identity component transform they can keep their local coordinates
        # under the solid, where the engine will find the right attachment point.
        if isinstance(thing, bpy.types.Object) and components.is_instance(thing) and len(made.children or []) > 1:
            master = components.behind(thing)
            solid = next((child for child in made.children if child.name == master.name and child.mesh is not None), None)
            if (solid and master != thing and names.use(master.name) == "solid"
                    and not any((solid.matrix, solid.rotation, solid.translation, solid.scale))):
                solid.children = (solid.children or []) + [child for child in made.children if child is not solid]
                made.children = [solid]
        if isinstance(thing, bpy.types.Object):
            strings.drop_edges(made, thing)
        if made.extras:
            for name in (FOLLOWS, GIVEN_OUTSIDE, GIVEN_INSIDE):
                made.extras.pop(name, None)  # Only Blender needs them.
            made.extras = made.extras or None
        name = inside_name(thing) if isinstance(thing, bpy.types.Object) else None
        material = bpy.data.materials.get(name) if isinstance(name, str) else None
        if not material:
            return
        # These belong to the exporter, and are only there while it runs.
        from io_scene_gltf2.blender.exp.material.materials import gather_material
        from io_scene_gltf2.io.com.gltf2_io_extensions import Extension
        export_settings["current_paths"] = {}
        inside = gather_material(material, export_settings)[1]
        if inside:
            made.extensions = made.extensions or {}
            made.extensions[INSIDE] = Extension(INSIDE, {"material": inside}, required=False)
