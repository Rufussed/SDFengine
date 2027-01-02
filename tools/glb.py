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
        # The meshes of other shapes, by the shape and the material.
        self.others = {}
        # Shapes that only one scene has: the corners of their triangles, and where each corner's side faces.
        self.own = []
        # Meshes of edges: their corners, and the numbers of the two at the ends of each.
        self.edges = []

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

    def box(self, name, size, centre, material, turn=0.0, **properties):
        """`size` and `centre` are (x, y, z), with y up. `turn` is about the upright axis, in radians, and
        counterclockwise from above. Anything else is a custom property, such as
        cell_size=0.25. Returns the object, as it is written to the file."""
        node = {"name": name, "mesh": material, "scale": list(size), "translation": list(centre)}
        if turn:
            node["rotation"] = [0.0, math.sin(turn / 2), 0.0, math.cos(turn / 2)]
        if properties:
            node["extras"] = properties
        self.nodes.append(node)
        return node

    def cylinder(self, name, size, centre, material, **properties):
        """An upright cylinder that fits in a box of this size."""
        return self.box(name, size, centre, self.other("round", material), **properties)

    def cone(self, name, size, centre, material, **properties):
        """An upright cone that fits in a box of this size."""
        return self.box(name, size, centre, self.other("cone", material), **properties)

    def plane(self, name, width, depth, centre, material, **properties):
        """A level rectangle that faces up. Glass doesn't take it for a box when it mirrors things."""
        return self.box(name, (width, 1, depth), centre, self.other("flat", material), **properties)

    def other(self, shape, material):
        """The mesh of a shape from OTHERS with this material, which is made the first time."""
        if (shape, material) not in self.others:
            first = 2 + 2 * list(OTHERS).index(shape)
            self.meshes.append({
                "name": f"{self.meshes[material]['name']}-{shape}",
                "primitives": [{
                    "attributes": {"POSITION": first, "NORMAL": first + 1},
                    "material": self.meshes[material]["primitives"][0]["material"],
                }],
            })
            self.others[shape, material] = len(self.meshes) - 1
        return self.others[shape, material]

    def mesh(self, positions, normals, material):
        """A mesh of its own, from the corners of its triangles, for `box`. Its size is then (1, 1, 1)."""
        self.own.append((positions, normals))
        self.meshes.append({
            "name": f"{self.meshes[material]['name']}-mesh",
            "primitives": [{
                # The numbers are known once all shapes are, see `save`.
                "attributes": {"POSITION": ("own", len(self.own) - 1, 0), "NORMAL": ("own", len(self.own) - 1, 1)},
                "material": self.meshes[material]["primitives"][0]["material"],
            }],
        })
        return len(self.meshes) - 1

    def strings(self, name, edges, material, **properties):
        """Strings, as edges without faces: each is a pair of places, (x, y, z) with y up. Returns the object."""
        points = []
        for edge in edges:
            points += [point for point in edge if point not in points]
        numbers = {point: n for n, point in enumerate(points)}
        self.edges.append((points, [numbers[point] for edge in edges for point in edge]))
        self.meshes.append({
            "name": name,
            "primitives": [{
                # The numbers are known in the end, see `save`.
                "attributes": {"POSITION": ("edges", len(self.edges) - 1)}, "mode": 1,
                "material": self.meshes[material]["primitives"][0]["material"],
            }],
        })
        node = {"name": name, "mesh": len(self.meshes) - 1}
        if properties:
            node["extras"] = properties
        self.nodes.append(node)
        return node

    def hang(self, node, on):
        """Parents an object to another one, which must not be turned. It stays where it is."""
        node["translation"] = [
            (a - b) / size for a, b, size in zip(node["translation"], on["translation"], on["scale"])]
        node["scale"] = [a / b for a, b in zip(node["scale"], on["scale"])]
        on.setdefault("children", []).append(self.nodes.index(node))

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
        # Up to the last one that is used, so that each keeps its number.
        used = [list(OTHERS).index(shape) + 1 for shape, _ in self.others]
        shapes = [unit_cube(), *(make() for make in list(OTHERS.values())[:max(used, default=0)])]
        first_own = 2 * len(shapes)
        shapes += self.own
        for mesh in self.meshes:
            attributes = mesh["primitives"][0]["attributes"]
            for key, number in attributes.items():
                if isinstance(number, tuple) and number[0] == "own":
                    attributes[key] = first_own + 2 * number[1] + number[2]
        data, accessors, views = b"", [], []
        for shape in shapes:
            low, high = ([edge(axis) for axis in zip(*shape[0])] for edge in (min, max))
            for vectors, bounds in zip(shape, ({"min": low, "max": high}, {})):
                packed = b"".join(struct.pack("<3f", *v) for v in vectors)
                accessors.append({
                    "bufferView": len(views), **bounds,
                    "componentType": 5126, "type": "VEC3", "count": len(vectors),
                })
                views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(packed)})
                data += packed
        for mesh in self.meshes:
            primitive = mesh["primitives"][0]
            place = primitive["attributes"]["POSITION"]
            if not isinstance(place, tuple):
                continue
            points, order = self.edges[place[1]]
            low, high = ([edge(axis) for axis in zip(*points)] for edge in (min, max))
            primitive["attributes"]["POSITION"] = len(accessors)
            primitive["indices"] = len(accessors) + 1
            for packed, about in (
                (b"".join(struct.pack("<3f", *p) for p in points),
                 {"componentType": 5126, "type": "VEC3", "count": len(points), "min": low, "max": high}),
                (struct.pack(f"<{len(order)}I", *order), {"componentType": 5125, "type": "SCALAR", "count": len(order)}),
            ):
                accessors.append({"bufferView": len(views), **about})
                views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(packed)})
                data += packed
        held = {child for node in self.nodes for child in node.get("children", [])}
        document = {
            "asset": {"version": "2.0", "generator": "SDFengine tools/glb.py"},
            "scene": 0,
            "scenes": [{"nodes": [n for n in range(len(self.nodes)) if n not in held]}],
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


def unit_plane():
    """The same for a level square with sides of 1, seen from above."""
    corners = [(-0.5, 0.0, -0.5), (0.5, 0.0, 0.5), (0.5, 0.0, -0.5),
               (-0.5, 0.0, -0.5), (-0.5, 0.0, 0.5), (0.5, 0.0, 0.5)]
    return corners, [(0.0, 1.0, 0.0)] * 6


def unit_cone():
    """The same for an upright cone of diameter 1 and height 1."""
    positions, normals = [], []
    rim = [
        (0.5 * math.cos(math.tau * i / SIDES), 0.5 * math.sin(math.tau * i / SIDES))
        for i in range(SIDES + 1)
    ]
    # The side is as steep as from the middle of the rim to the tip.
    out, up = 2 / math.sqrt(1.25), 0.5 / math.sqrt(1.25)
    for (x0, z0), (x1, z1) in zip(rim, rim[1:]):
        positions += [(0.0, 0.5, 0.0), (x1, -0.5, z1), (x0, -0.5, z0)]
        normals += [(x * out, up, z * out) for x, z in ((x0 / 2 + x1 / 2, z0 / 2 + z1 / 2), (x1, z1), (x0, z0))]
        positions += [(0.0, -0.5, 0.0), (x0, -0.5, z0), (x1, -0.5, z1)]
        normals += [(0.0, -1.0, 0.0)] * 3
    return positions, normals


# Shapes besides the cube. New ones go at the end.
OTHERS = {"round": unit_cylinder, "flat": unit_plane, "cone": unit_cone}
