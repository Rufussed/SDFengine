"""Writes scenes made of boxes as GLB files, with nothing but Python itself.

The files open in Blender too (File > Import > glTF). As in all GLB files, y is up, and everything is
in metres.
"""

import json
import math
import struct


class Scene:
    def __init__(self):
        self.materials = []
        self.meshes = []
        self.nodes = []
        self.cameras = []

    def material(self, name, color, roughness):
        """A plain colour, in linear numbers as in Blender's own colour fields. Returns a number
        that stands for the material."""
        self.materials.append({
            "name": name,
            "pbrMetallicRoughness": {
                "baseColorFactor": [*color, 1.0], "metallicFactor": 0.0, "roughnessFactor": roughness,
            },
        })
        # Every box of this material is the same unit cube, scaled.
        self.meshes.append({
            "name": name,
            "primitives": [{
                "attributes": {"POSITION": 0, "NORMAL": 1}, "material": len(self.materials) - 1,
            }],
        })
        return len(self.meshes) - 1

    def box(self, name, size, centre, material):
        """`size` and `centre` are (x, y, z), with y up."""
        self.nodes.append({
            "name": name, "mesh": material, "scale": list(size), "translation": list(centre),
        })

    def camera(self, name, position, target):
        """A camera at `position` that looks at `target`."""
        x, y, z = (t - p for t, p in zip(target, position))
        # Turn left or right first, then tilt up or down. A camera looks along -z.
        turn = math.atan2(-x, -z) / 2
        tilt = math.atan2(y, math.hypot(x, z)) / 2
        rotation = [
            math.cos(turn) * math.sin(tilt), math.sin(turn) * math.cos(tilt),
            -math.sin(turn) * math.sin(tilt), math.cos(turn) * math.cos(tilt),
        ]
        self.cameras.append({
            "type": "perspective", "perspective": {"yfov": 0.8, "znear": 0.1, "zfar": 3000.0},
        })
        self.nodes.append({
            "name": name, "camera": len(self.cameras) - 1,
            "translation": list(position), "rotation": rotation,
        })

    def save(self, path):
        positions, normals = unit_cube()
        data = b"".join(struct.pack("<3f", *v) for v in positions + normals)
        half = len(data) // 2
        vectors = {"componentType": 5126, "type": "VEC3", "count": len(positions)}
        document = {
            "asset": {"version": "2.0", "generator": "SDFengine tools/glb.py"},
            "scene": 0,
            "scenes": [{"nodes": list(range(len(self.nodes)))}],
            "nodes": self.nodes,
            "meshes": self.meshes,
            "materials": self.materials,
            "accessors": [
                {"bufferView": 0, "min": [-0.5] * 3, "max": [0.5] * 3, **vectors},
                {"bufferView": 1, **vectors},
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": start, "byteLength": half} for start in (0, half)
            ],
            "buffers": [{"byteLength": len(data)}],
        }
        if self.cameras:
            document["cameras"] = self.cameras
        text = json.dumps(document, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        with open(path, "wb") as file:
            file.write(struct.pack("<4sII", b"glTF", 2, 12 + 8 + len(text) + 8 + len(data)))
            file.write(struct.pack("<I4s", len(text), b"JSON") + text)
            file.write(struct.pack("<I4s", len(data), b"BIN\0") + data)


def unit_cube():
    """The corners of 12 triangles, and the direction each corner's side faces."""
    positions, normals = [], []
    for axis in range(3):
        for side in (-1, 1):
            corners = []
            for u, v in ((-1, -1), (1, -1), (1, 1), (-1, -1), (1, 1), (-1, 1)):
                corner = [0.0] * 3
                corner[axis] = side * 0.5
                corner[(axis + 1) % 3] = u * 0.5 * side  # Keeps the corners counterclockwise.
                corner[(axis + 2) % 3] = v * 0.5
                corners.append(corner)
            normal = [0.0] * 3
            normal[axis] = float(side)
            positions += corners
            normals += [normal] * 6
    return positions, normals
