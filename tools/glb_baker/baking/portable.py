"""Decides whether a GLB file can carry a material as it is.

GLB knows one kind of material: that of the Principled BSDF, with a number or an image for each input.
Blender's exporter silently leaves out everything else. So this is strict: what it doesn't
recognise counts as something to bake, which is slower but never wrong.
"""

# Inputs that hold one number, and that the exporter can take from a channel of an image.
SCALARS = {
    "Metallic", "Roughness", "Transmission Weight", "Coat Weight", "Coat Roughness", "Specular IOR Level",
    "Sheen Roughness", "Thin Film Thickness",
}
COLORS = {"Base Color", "Emission Color", "Specular Tint", "Sheen Tint"}
NORMALS = {"Normal", "Coat Normal"}


def output_node(tree):
    """The Material Output that counts."""
    return tree.get_output_node("CYCLES") or tree.get_output_node("ALL")


def source(socket):
    """The output that feeds an input, past reroutes and nodes that are switched off. None if nothing does."""
    while socket and socket.links:
        link = next((one for one in socket.links if not one.is_muted), None)
        if not link:
            return None
        node, output = link.from_node, link.from_socket
        if node.type == "REROUTE":
            socket = node.inputs[0]
        elif node.mute:
            socket = next((inner.from_socket for inner in node.internal_links if inner.to_socket == output), None)
        else:
            return output
    return None


def trouble(material):
    """Why a GLB can't carry this material, in a few words for the user, or None if it can."""
    tree = material and material.node_tree
    output = tree and output_node(tree)
    if not output:
        return None
    if source(output.inputs["Displacement"]):
        return "displacement"
    surface = source(output.inputs["Surface"])
    if not surface:
        return None
    shader = surface.node
    if shader.type == "EMISSION":
        # Goes into the file as a material that light doesn't change.
        plain = not source(shader.inputs["Strength"]) and shader.inputs["Strength"].default_value == 1
        return _color(shader.inputs["Color"]) if plain else "Emission shader"
    if shader.type != "BSDF_PRINCIPLED":
        return f"{shader.bl_label} shader"
    for socket in shader.inputs:
        if source(socket) is None:
            continue
        if socket.name in COLORS:
            reason = _color(socket)
        elif socket.name in SCALARS:
            reason = _scalar(socket)
        elif socket.name == "Alpha":
            reason = _alpha(socket)
        elif socket.name in NORMALS:
            reason = _normal(socket)
        else:
            reason = f"nodes on {socket.name}"
        if reason:
            return reason
    return None


def _color(socket):
    found = source(socket)
    if found and found.node.type == "MIX" and found.node.data_type == "RGBA":
        # An image that is tinted with one colour.
        mix = found.node
        if mix.blend_type != "MULTIPLY" or source(mix.inputs[0]) or mix.inputs[0].default_value != 1:
            return mix.bl_label
        sides = [source(mix.inputs[6]), source(mix.inputs[7])]
        if all(sides):
            return "Mix of two patterns"
        found = sides[0] or sides[1]
    if not found or found.node.type in {"RGB", "VERTEX_COLOR"}:
        return None
    return _image(found, "Color", data=False)


def _scalar(socket):
    found = source(socket)
    if found.node.type == "VALUE":
        return None
    if found.node.type == "SEPARATE_COLOR" and found.node.mode == "RGB":
        found = source(found.node.inputs[0])
        if not found:
            return None
    return _image(found, "Color", data=True)


def _alpha(socket):
    found = source(socket)
    if found.node.type == "VALUE":
        return None
    if found.node.type == "MATH" and found.node.operation == "ROUND":
        found = source(found.node.inputs[0])
        if not found:
            return None
    return _image(found, "Alpha")


def _normal(socket):
    node = source(socket).node
    if node.type != "NORMAL_MAP":
        return node.bl_label
    if node.space != "TANGENT" or source(node.inputs["Strength"]):
        return "Normal Map with special settings"
    found = source(node.inputs["Color"])
    return _image(found, "Color", data=True) if found else None


def _image(output, wanted, data=None):
    """Whether this is simply an image on the object's own texture mapping."""
    node = output.node
    if node.type != "TEX_IMAGE":
        return node.bl_label
    if output.name != wanted:
        return f"{output.name} of an image used as something else"
    image = node.image
    if not image:
        return None
    if image.source in {"MOVIE", "SEQUENCE", "TILED"}:
        return "moving or tiled image"
    if node.projection != "FLAT" or node.extension == "CLIP":
        return "image that isn't laid on flat"
    if data is not None and image.colorspace_settings.is_data != data:
        # The exporter copies the numbers without converting them, so it would look different.
        return f"image with the colour space {image.colorspace_settings.name}"
    place = source(node.inputs["Vector"])
    if place and place.node.type == "MAPPING":
        mapping = place.node
        turned = mapping.inputs["Rotation"].default_value
        if mapping.vector_type not in {"POINT", "TEXTURE"} or turned[0] or turned[1] or any(
                source(one) for one in mapping.inputs if one.name != "Vector"):
            return "Mapping with special settings"
        place = source(mapping.inputs["Vector"])
        if not place:
            return "image without texture mapping"
    if place and not (place.node.type == "UVMAP" or place.node.type == "TEX_COORD" and place.name == "UV"):
        return f"image placed by {place.node.bl_label}"
    return None


def all_nodes(tree, _seen=None):
    """Every node of a material, those inside groups too."""
    seen = set() if _seen is None else _seen
    if not tree or tree in seen:
        return
    seen.add(tree)
    for node in tree.nodes:
        if node.type == "GROUP":
            yield from all_nodes(node.node_tree, seen)
        else:
            yield node


def used(node, *names):
    return any(output.is_linked for output in node.outputs if output.name in names)


def differs_by_object(material):
    """Whether two objects with the same mesh can look different in it."""
    for node in all_nodes(material and material.node_tree):
        if (node.type in {"OBJECT_INFO", "PARTICLE_INFO", "VECT_TRANSFORM", "AMBIENT_OCCLUSION", "BEVEL"}
                or node.type == "ATTRIBUTE" and node.attribute_type != "GEOMETRY"
                or node.type == "TEX_COORD" and node.object
                or node.type == "NEW_GEOMETRY" and used(node, "Position", "Normal", "True Normal", "Incoming")):
            return True
    return False


def has_bumps(material):
    """Bumps have a height in metres, so they look different on a stretched object."""
    return any(node.type in {"BUMP", "DISPLACEMENT"} for node in all_nodes(material and material.node_tree))


def warnings(material):
    """What can't be baked faithfully, in words for the user."""
    found = set()
    for node in all_nodes(material and material.node_tree):
        if (node.type in {"FRESNEL", "LAYER_WEIGHT", "CAMERA", "LIGHT_PATH"}
                or node.type == "TEX_COORD" and used(node, "Camera", "Window", "Reflection")
                or node.type == "NEW_GEOMETRY" and used(node, "Incoming")):
            found.add("depends on where you look from, so it is baked as seen from straight ahead")
        elif node.type == "SHADERTORGB":
            found.add("uses Shader to RGB, which can't be baked")
        elif node.bl_idname == "ShaderNodeTexImage" and node.image and node.image.source in {"MOVIE", "SEQUENCE"}:
            found.add("has a moving image, so only the current frame is baked")
    return sorted(found)
