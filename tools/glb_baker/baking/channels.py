"""Takes a material apart into the channels that GLB has: colour, roughness, normal and so on.

Blender materials can mix several shaders, also inside node groups. GLB has one shader. This follows
the shader nodes from the output backwards, and for each channel builds nodes that work out what a
single shader would need there. Those can then be baked one at a time, without any light.
"""

import bpy

from .portable import output_node, source

# Each channel, and what it is where no shader says. Colours have three numbers.
DEFAULTS = {
    "color": (0.0, 0.0, 0.0), "alpha": 1.0, "metallic": 0.0, "roughness": 1.0, "transmission": 0.0,
    "coat": 0.0, "coat_roughness": 0.03, "emission": (0.0, 0.0, 0.0), "normal": None,
}

# The input of the Principled BSDF for each channel. Emission has two, so it isn't here.
PRINCIPLED = {
    "color": "Base Color", "alpha": "Alpha", "metallic": "Metallic", "roughness": "Roughness",
    "transmission": "Transmission Weight", "coat": "Coat Weight", "coat_roughness": "Coat Roughness",
    "normal": "Normal",
}

# For other shaders: names of inputs, or numbers.
MATT = {"color": "Color", "roughness": 1.0, "normal": "Normal"}
CLEAR = {"color": "Color", "roughness": "Roughness", "transmission": 1.0, "normal": "Normal"}
SHADERS = {
    "BSDF_PRINCIPLED": PRINCIPLED,
    "BSDF_DIFFUSE": MATT, "BSDF_TRANSLUCENT": MATT, "SUBSURFACE_SCATTERING": MATT, "BSDF_TOON": MATT,
    "BSDF_SHEEN": MATT, "BSDF_HAIR": MATT,
    "BSDF_GLOSSY": {"color": "Color", "roughness": "Roughness", "metallic": 1.0, "normal": "Normal"},
    "BSDF_METALLIC": {"color": "Base Color", "roughness": "Roughness", "metallic": 1.0, "normal": "Normal"},
    "EEVEE_SPECULAR": {"color": "Base Color", "roughness": "Roughness", "normal": "Normal"},
    "BSDF_GLASS": CLEAR, "BSDF_REFRACTION": CLEAR,
    "EMISSION": {"color": (0.0, 0.0, 0.0)}, "BACKGROUND": {"color": (0.0, 0.0, 0.0)},
    "BSDF_TRANSPARENT": {"alpha": 0.0}, "HOLDOUT": {"alpha": 0.0},
}

# There is no surface where these are, so what they are mixed with keeps its colour and so on.
NOTHING = {"BSDF_TRANSPARENT", "HOLDOUT"}

# The normal of a shader that has none of its own. That counts when it is mixed with one that has bumps.
SMOOTH = "smooth"


class Place:
    """A node tree, and for that of a group the node that it is in."""

    def __init__(self, tree, node=None, outer=None):
        self.tree, self.node, self.outer = tree, node, outer
        self.inner = {}


class Channels:
    """The channels of a material. Works on a copy, which `free` removes.

    `values` has a number, three numbers or an output of a node for each channel. None is a normal that
    is just that of the surface.
    """

    def __init__(self, material):
        self.original = material
        self.material = material.copy()
        self.material.name = f"{material.name} (baking)"
        self.groups = []
        self.main = None  # The first Principled BSDF, for the settings that aren't baked.
        self.top = Place(self.material.node_tree)
        output = output_node(self.material.node_tree)
        surface = source(output.inputs["Surface"])
        self.values = {}
        for key, default in DEFAULTS.items():
            found = self.channel(self.top, surface, key)
            self.values[key] = default if found is None or found is SMOOTH else found
        self.displacement = source(output.inputs["Displacement"])
        self._prepare()

    # Following the shaders.

    def channel(self, place, shader, key):
        """The value of one channel, for a shader that comes out of a node. None if it has no say in it."""
        if not shader:
            return None
        node = shader.node
        if node.type == "GROUP":
            return self.through_group(place, node, shader, key)
        if node.type == "GROUP_INPUT":
            return self.from_outside(place, node, shader, key)
        if node.type == "MIX_SHADER":
            one, other = (self.channel(place, source(node.inputs[i]), key) for i in (1, 2))
            return self.mix(place, self.value(node.inputs[0]), one, other)
        if node.type == "ADD_SHADER":
            one, other = (self.channel(place, source(node.inputs[i]), key) for i in (0, 1))
            if key in {"color", "emission"} and one is not None and other is not None:
                return self.combine(place, "ADD", one, other)
            return self.mix(place, 0.5, one, other)
        if node.type == "BSDF_PRINCIPLED" and not self.main:
            self.main = node
        if key == "emission":
            return self.glow(place, node)
        wanted = SHADERS.get(node.type, {}).get(key)
        if isinstance(wanted, str):
            socket = node.inputs.get(wanted)
            if key == "normal" and not (socket and source(socket)):
                return SMOOTH
            if not socket:
                return DEFAULTS[key]
            return self.value(socket)
        if wanted is None and node.type not in NOTHING:
            return SMOOTH if key == "normal" else DEFAULTS[key]
        return wanted

    def glow(self, place, node):
        if node.type == "BSDF_PRINCIPLED":
            color, strength = node.inputs["Emission Color"], node.inputs["Emission Strength"]
        elif node.type in {"EMISSION", "BACKGROUND"}:
            color, strength = node.inputs["Color"], node.inputs["Strength"]
        else:
            # Nothing glows here, which counts when it is mixed with something that does.
            return (0.0, 0.0, 0.0) if node.type not in NOTHING else None
        return self.combine(place, "MULTIPLY", self.value(color), self.value(strength))

    def through_group(self, place, node, shader, key):
        """Looks inside a group, and lets the result out through a new output."""
        if not node.node_tree:
            return None
        inside = place.inner.get(node.name)
        if not inside:
            # Others may use the group too.
            node.node_tree = node.node_tree.copy()
            self.groups.append(node.node_tree)
            inside = place.inner[node.name] = Place(node.node_tree, node, place)
        end = next((one for one in inside.tree.nodes if one.type == "GROUP_OUTPUT" and one.is_active_output), None)
        if not end:
            return None
        socket = next(one for one in end.inputs if one.identifier == shader.identifier)
        found = self.channel(inside, source(socket), key)
        if not isinstance(found, bpy.types.NodeSocket):
            return found
        new = inside.tree.interface.new_socket(key, in_out="OUTPUT", socket_type=_type(key)).identifier
        inside.tree.links.new(found, next(one for one in end.inputs if one.identifier == new))
        return next(one for one in node.outputs if one.identifier == new)

    def from_outside(self, place, node, shader, key):
        """The same the other way, for a shader that goes into a group."""
        socket = next(one for one in place.node.inputs if one.identifier == shader.identifier)
        found = self.channel(place.outer, source(socket), key)
        if not isinstance(found, bpy.types.NodeSocket):
            return found
        new = place.tree.interface.new_socket(key, in_out="INPUT", socket_type=_type(key)).identifier
        place.outer.tree.links.new(found, next(one for one in place.node.inputs if one.identifier == new))
        return next(one for one in node.outputs if one.identifier == new)

    # Calculating with nodes, or without where both sides are just numbers.

    @staticmethod
    def value(socket):
        found = source(socket)
        if found and found.node.type not in {"RGB", "VALUE"}:
            return found
        number = (found or socket).default_value
        return tuple(number)[:3] if hasattr(number, "__len__") else float(number)

    def mix(self, place, share, one, other):
        if one is None or other is None:
            return other if one is None else one
        if not isinstance(share, bpy.types.NodeSocket):
            share = min(max(share, 0.0), 1.0)
            if share in {0.0, 1.0}:
                return other if share else one
            if not _is_node(one) and not _is_node(other) and SMOOTH not in (one, other):
                each = [a * (1 - share) + b * share for a, b in zip(_three(one), _three(other))]
                return tuple(each) if isinstance(one, tuple) or isinstance(other, tuple) else each[0]
        if not _is_node(one) and one == other:
            return one
        if SMOOTH in (one, other):
            normal = place.tree.nodes.new("ShaderNodeNewGeometry").outputs["Normal"]
            one, other = (normal if value is SMOOTH else value for value in (one, other))
        node = place.tree.nodes.new("ShaderNodeMix")
        node.data_type = "RGBA"
        # Its sockets for other types have the same names.
        for socket, value in ((node.inputs[0], share), (node.inputs[6], one), (node.inputs[7], other)):
            self.put(place.tree, value, socket)
        return node.outputs[2]

    def combine(self, place, operation, one, other):
        """Adds or multiplies colours."""
        if not _is_node(one) and not _is_node(other):
            pairs = zip(_three(one), _three(other))
            return tuple(a + b if operation == "ADD" else a * b for a, b in pairs)
        if operation == "MULTIPLY" and any(not _is_node(v) and not any(_three(v)) for v in (one, other)):
            return (0.0, 0.0, 0.0)
        node = place.tree.nodes.new("ShaderNodeVectorMath")
        node.operation = operation
        self.put(place.tree, one, node.inputs[0])
        self.put(place.tree, other, node.inputs[1])
        return node.outputs[0]

    @staticmethod
    def put(tree, value, socket):
        if _is_node(value):
            tree.links.new(value, socket)
        elif hasattr(socket.default_value, "__len__"):
            each = _three(value)
            socket.default_value = (*each, 1.0) if len(socket.default_value) == 4 else each
        else:
            socket.default_value = value if isinstance(value, float) else sum(value) / 3

    # Baking.

    def _prepare(self):
        """Adds the nodes that show one channel at a time."""
        nodes, links = self.material.node_tree.nodes, self.material.node_tree.links
        self.end = nodes.new("ShaderNodeOutputMaterial")
        for node in nodes:
            if node.type == "OUTPUT_MATERIAL":
                node.is_active_output = node == self.end
        self.lamp = nodes.new("ShaderNodeEmission")
        self.number = nodes.new("ShaderNodeMath")  # Turns colours into a number, as an input for one does.
        self.number.operation = "ADD"
        self.number.inputs[1].default_value = 0.0
        self.matt = nodes.new("ShaderNodeBsdfDiffuse")
        if self.displacement:
            links.new(self.displacement, self.end.inputs["Displacement"])
            # GLB has no real displacement, so it becomes part of the normals.
            self.material.displacement_method = "BUMP"
        self.target = nodes.new("ShaderNodeTexImage")

    def show(self, key, image):
        """Makes the material glow with a channel, ready to be baked into the image."""
        tree = self.material.node_tree
        for socket in (self.lamp.inputs["Color"], self.number.inputs[0], self.matt.inputs["Normal"]):
            for link in list(socket.links):
                tree.links.remove(link)
        value = self.values[key]
        if key == "normal":
            if value is not None:
                tree.links.new(value, self.matt.inputs["Normal"])
            tree.links.new(self.matt.outputs[0], self.end.inputs["Surface"])
        else:
            if _is_node(value) and not isinstance(DEFAULTS[key], tuple):
                tree.links.new(value, self.number.inputs[0])
                value = self.number.outputs[0]
            self.put(tree, value, self.lamp.inputs["Color"])
            tree.links.new(self.lamp.outputs[0], self.end.inputs["Surface"])
        self.target.image = image
        tree.nodes.active = self.target

    def varies(self, key):
        """Whether a channel may differ from place to place, so that it needs baking."""
        return _is_node(self.values[key]) or (key == "normal" and self.displacement is not None)

    def free(self):
        bpy.data.materials.remove(self.material)
        for group in self.groups:
            bpy.data.node_groups.remove(group)


def to_bake(materials):
    """The channels that need baking for materials that share their images."""
    found = [key for key in DEFAULTS if any(one.varies(key) for one in materials)]
    if "alpha" in found and "color" not in found:
        found.insert(0, "color")  # They are in one image.
    return found


def _is_node(value):
    return isinstance(value, bpy.types.NodeSocket)


def _three(value):
    return tuple(value) if isinstance(value, tuple) else (value,) * 3


def _type(key):
    return "NodeSocketVector" if key == "normal" else "NodeSocketColor"
