"""Turns baked channels into images, and those into a material that a GLB can carry."""

import os
import tempfile

import bpy
import numpy as np

from .bench import UV_NAME
from .channels import DEFAULTS

# Channels that differ by less than this from place to place are stored as one number.
SAME = 1.5 / 255
FLAT = np.array((0.5, 0.5, 1.0), np.float32)

# How images are stored: which of them as JPEG, which is smaller but not exact.
JPEG = {"SMALL": {"color", "surface", "normal", "emission", "coat", "transmission"}, "MIXED": {"color", "emission"},
        "EXACT": set()}


class Baked:
    """The channels of one or more materials that share their images.

    `pixels` holds the array of each channel that was baked, and `covered` where the mesh is on it.
    """

    def __init__(self, name, pixels, covered, storage="MIXED"):
        self.name, self.pixels, self.covered, self.storage = name, pixels, covered, storage
        self.images = {}

    def value(self, channels, key, where=None):
        """The one number that a channel comes down to, or None if it needs its image."""
        if not channels.varies(key):
            return channels.values[key] if key != "normal" else True
        found = self.pixels[key][self.covered if where is None else where]
        if not len(found):
            return True if key == "normal" else DEFAULTS[key]
        if key == "normal":
            return True if np.abs(found - FLAT).max() < SAME else None
        if np.ptp(found, axis=0).max() > SAME:
            return None
        middle = np.clip(found.mean(axis=0), 0, None)
        return tuple(map(float, middle)) if len(middle) == 3 else float(min(middle[0], 1.0))

    # The images, each made when a material first needs it.

    def image(self, kind):
        if kind not in self.images:
            self.images[kind] = getattr(self, f"_{kind}")()
        return self.images[kind]

    def filled(self, key):
        """A channel with numbers from 0 to 1. Channels that no material varies aren't baked."""
        return np.clip(self.pixels[key], 0, 1)

    def _color(self):
        color = to_srgb(self.filled("color"))
        alpha = self.filled("alpha") if "alpha" in self.pixels else None
        return self.save("color", color, alpha)

    def _surface(self):
        """Roughness is in green and metalness in blue, as GLB wants it."""
        some = next(self.pixels[key] for key in ("roughness", "metallic") if key in self.pixels)
        parts = [self.filled(key) if key in self.pixels else np.ones_like(some) for key in ("roughness", "metallic")]
        return self.save("surface", np.concatenate([np.ones_like(some), *parts], axis=2))

    def _coat(self):
        some = next(self.pixels[key] for key in ("coat", "coat_roughness") if key in self.pixels)
        parts = [self.filled(key) if key in self.pixels else np.ones_like(some) for key in ("coat", "coat_roughness")]
        return self.save("coat", np.concatenate([*parts, np.zeros_like(some)], axis=2))

    def _transmission(self):
        return self.save("transmission", np.repeat(self.filled("transmission"), 3, axis=2))

    def _normal(self):
        return self.save("normal", self.filled("normal"))

    def _emission(self):
        return self.save("emission", to_srgb(np.clip(self.pixels["emission"] / self.brightest(), 0, 1)))

    def brightest(self):
        """Images stop at 1, so what is brighter goes into the strength."""
        seen = self.pixels["emission"][self.covered]
        return max(float(seen.max()) if len(seen) else 1.0, 1e-6)

    def save(self, kind, rgb, alpha=None):
        """An image inside the blend file. Compressed here, so that the exporter copies it as it is."""
        height, width = rgb.shape[:2]
        data = kind not in {"color", "emission"}
        image = bpy.data.images.new(f"{self.name} {kind}", width, height, alpha=alpha is not None, is_data=data)
        pixels = np.ones((height, width, 4), np.float32)
        pixels[..., :3] = rgb
        if alpha is not None:
            pixels[..., 3] = alpha[..., 0]
        image.pixels.foreach_set(pixels.ravel())
        jpeg = alpha is None and kind in JPEG[self.storage]
        image.file_format = "JPEG" if jpeg else "PNG"
        path = os.path.join(tempfile.mkdtemp(), f"image.{'jpg' if jpeg else 'png'}")
        image.save(filepath=path, quality=90 if jpeg else 100)
        bpy.data.images.remove(image)
        image = bpy.data.images.load(path)
        image.name = f"{self.name} {kind}"
        image.colorspace_settings.name = "Non-Color" if data else "sRGB"
        image.pack()
        os.remove(path)
        os.rmdir(os.path.dirname(path))
        return image

    # The material.

    def material(self, channels, where=None, uv_name=UV_NAME):
        """A material that looks like the original and only has what a GLB can carry."""
        original = channels.original
        made = bpy.data.materials.new(f"{original.name} baked")
        for key, value in original.items():
            if isinstance(value, (bool, int, float, str)):
                made[key] = value
        made.use_backface_culling = original.use_backface_culling
        made.diffuse_color, made.roughness, made.metallic = (
            original.diffuse_color, original.roughness, original.metallic)
        tree = made.node_tree
        shader = next(node for node in tree.nodes if node.type == "BSDF_PRINCIPLED")
        if channels.main:
            for old, new in zip(channels.main.inputs, shader.inputs):
                if not old.is_linked and hasattr(old, "default_value"):
                    new.default_value = old.default_value
        build = Build(tree, shader, uv_name)

        def put(kind, key, name, output="Color", channel=None):
            value = self.value(channels, key, where)
            if value is None or kind == "color" and self.value(channels, "alpha", where) is None:
                build.image(self.image(kind), name, output, channel)
            else:
                socket = shader.inputs[name]
                socket.default_value = (*value, 1.0) if isinstance(value, tuple) else value

        put("color", "color", "Base Color")
        put("surface", "roughness", "Roughness", channel="Green")
        put("surface", "metallic", "Metallic", channel="Blue")
        put("coat", "coat", "Coat Weight", channel="Red")
        put("coat", "coat_roughness", "Coat Roughness", channel="Green")
        put("transmission", "transmission", "Transmission Weight", channel="Red")
        self._put_emission(channels, where, build)
        self._put_alpha(channels, where, build, made)
        if self.value(channels, "normal", where) is None:
            build.normal(self.image("normal"))
        return made

    def _put_emission(self, channels, where, build):
        value = self.value(channels, "emission", where)
        color, strength = build.shader.inputs["Emission Color"], build.shader.inputs["Emission Strength"]
        if value is None:
            build.image(self.image("emission"), "Emission Color")
            strength.default_value = self.brightest()
        else:
            strength.default_value = max(value)
            color.default_value = (*(v / max(value) for v in value), 1.0) if max(value) > 0 else (0, 0, 0, 1)

    def _put_alpha(self, channels, where, build, made):
        value = self.value(channels, "alpha", where)
        if value is None:
            alpha = self.pixels["alpha"][self.covered if where is None else where]
            # Leaves and fences are either there or not. Drawn as such they need no sorting.
            cut_out = ((alpha < 0.05) | (alpha > 0.95)).mean() > 0.9
            build.image(self.image("color"), "Alpha", "Alpha", rounded=cut_out)
            made.surface_render_method = "DITHERED" if cut_out else "BLENDED"
        else:
            build.shader.inputs["Alpha"].default_value = value
            made.surface_render_method = "BLENDED" if value < 1 else "DITHERED"


class Build:
    """Adds the few nodes that Blender's exporter understands."""

    def __init__(self, tree, shader, uv_name):
        self.tree, self.shader = tree, shader
        self.place = tree.nodes.new("ShaderNodeUVMap")
        self.place.uv_map = uv_name
        self.place.location = shader.location.x - 900, shader.location.y
        self.nodes = {}

    def texture(self, image):
        if image not in self.nodes:
            node = self.nodes[image] = self.tree.nodes.new("ShaderNodeTexImage")
            node.image = image
            node.location = self.shader.location.x - 650, self.shader.location.y + 300 - 300 * len(self.nodes)
            self.tree.links.new(self.place.outputs[0], node.inputs["Vector"])
        return self.nodes[image]

    def between(self, kind, image):
        """A node between an image and the shader."""
        key = (kind, image)
        if key not in self.nodes:
            node = self.nodes[key] = self.tree.nodes.new(kind)
            node.location = self.shader.location.x - 250, self.texture(image).location.y
        return self.nodes[key]

    def image(self, image, name, output="Color", channel=None, rounded=False):
        found = self.texture(image).outputs[output]
        if channel:
            parts = self.between("ShaderNodeSeparateColor", image)
            self.tree.links.new(found, parts.inputs[0])
            found = parts.outputs[channel]
        if rounded:
            step = self.between("ShaderNodeMath", image)
            step.operation = "ROUND"
            self.tree.links.new(found, step.inputs[0])
            found = step.outputs[0]
        self.tree.links.new(found, self.shader.inputs[name])

    def normal(self, image):
        node = self.between("ShaderNodeNormalMap", image)
        node.uv_map = self.place.uv_map
        self.tree.links.new(self.texture(image).outputs["Color"], node.inputs["Color"])
        self.tree.links.new(node.outputs[0], self.shader.inputs["Normal"])


def to_srgb(linear):
    return np.where(linear <= 0.0031308, linear * 12.92, 1.055 * np.maximum(linear, 0.0031308) ** (1 / 2.4) - 0.055)
