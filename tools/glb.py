"""Writes scenes made of boxes and cylinders as GLB files, with nothing but Python itself.

The files open in Blender too (File > Import > glTF). As in all GLB files, y is up, and everything is
in metres.
"""

import json
import math
import struct

# Sides of a cylinder.
SIDES = 48


class Scene:
    def __init__(self):
        self.materials = []
        self.meshes = []
        self.nodes = []
        self.cameras = []
        self.cylinders = {}  # The mesh of a cylinder of each material that has one.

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
        # Cylinders add meshes of their own.
        return len(self.meshes) - 1

    def box(self, name, size, centre, material, **properties):
        """`size` and `centre` are (x, y, z), with y up. Anything else is a custom property, such as
        cell_size=0.25. Returns the object, as it is written to the file."""
        node = {"name": name, "mesh": material, "scale": list(size), "translation": list(centre)}
        if properties:
            node["extras"] = properties
        self.nodes.append(node)
        return node

    def cylinder(self, name, size, centre, material, **properties):
        """An upright cylinder that fits in a box of this size."""
        if material not in self.cylinders:
            self.meshes.append({
                "name": self.meshes[material]["name"] + "-round",
                "primitives": [{
                    "attributes": {"POSITION": 2, "NORMAL": 3},
                    "material": self.meshes[material]["primitives"][0]["material"],
                }],
            })
            self.cylinders[material] = len(self.meshes) - 1
        return self.box(name, size, centre, self.cylinders[material], **properties)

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
        shapes = [unit_cube(), unit_cylinder()] if self.cylinders else [unit_cube()]
        data, accessors, views = b"", [], []
        for shape in shapes:
            for vectors, bounds in zip(shape, ({"min": [-0.5] * 3, "max": [0.5] * 3}, {})):
                packed = b"".join(struct.pack("<3f", *v) for v in vectors)
                accessors.append({
                    "bufferView": len(views), **bounds,
                    "componentType": 5126, "type": "VEC3", "count": len(vectors),
                })
                views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(packed)})
                data += packed
        document = {
            "asset": {"version": "2.0", "generator": "SDFengine tools/glb.py"},
            "scene": 0,
            "scenes": [{"nodes": list(range(len(self.nodes)))}],
            "nodes": self.nodes,
            "meshes": self.meshes,
            "materials": self.materials,
            "accessors": accessors,
            "bufferViews": views,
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


def unit_cylinder():
    """The same for an upright cylinder of diameter 1 and height 1."""
    positions, normals = [], []
    rim = [
        (0.5 * math.cos(math.tau * i / SIDES), 0.5 * math.sin(math.tau * i / SIDES))
        for i in range(SIDES + 1)
    ]
    for (x0, z0), (x1, z1) in zip(rim, rim[1:]):
        side = [(x0, -0.5, z0), (x1, 0.5, z1), (x1, -0.5, z1),
                (x0, -0.5, z0), (x0, 0.5, z0), (x1, 0.5, z1)]
        positions += side
        normals += [(x * 2, 0.0, z * 2) for x, _, z in side]
        positions += [(0.0, 0.5, 0.0), (x1, 0.5, z1), (x0, 0.5, z0)]
        normals += [(0.0, 1.0, 0.0)] * 3
        positions += [(0.0, -0.5, 0.0), (x0, -0.5, z0), (x1, -0.5, z1)]
        normals += [(0.0, -1.0, 0.0)] * 3
    return positions, normals
