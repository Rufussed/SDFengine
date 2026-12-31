"""Puts the scenes of the game on hexagonal platforms that float in the air, in place of their endless ground.

    python3 tools/hexagon.py my-level.glb --radius 60       changes that file
    python3 tools/hexagon.py my-level.glb --radius 60 --middle 0 5 --turn 30

It replaces the mesh of the object called `ground-colvis`, or of the one that --ground names, and changes nothing else:
not its material, and none of the other objects. It needs only Python. The file has to be a GLB, as exported by Blender.

The radius is the distance from the middle to a corner, in metres. Without --turn, two corners are on the z axis (y in
Blender), as on the floors that DungeonBuilder makes. The middle is x and z.
"""

import argparse
import json
import math
import struct
from pathlib import Path

# How thick a platform is, compared to its radius. The same as for the floor in the quiver tree's scene.
THICKNESS = 0.25


def prism(radius, turn=0.0, middle=(0.0, 0.0), top=0.0):
    """The corners of the triangles of a platform, the direction that each corner's side faces, and where each is on an
    image that covers one square metre. `turn` is about the upright axis, in degrees."""
    x0, z0 = middle
    bottom = top - radius * THICKNESS
    angles = [math.radians(turn + 60 * n) for n in range(7)]
    rim = [(x0 + radius * math.sin(a), z0 + radius * math.cos(a)) for a in angles]
    positions, normals, uvs = [], [], []

    def add(corners, normal, uv):
        positions.extend(corners)
        normals.extend([normal] * 3)
        uvs.extend(uv(*corner) for corner in corners)

    for n, ((xa, za), (xb, zb)) in enumerate(zip(rim, rim[1:])):
        add([(x0, top, z0), (xa, top, za), (xb, top, zb)], (0.0, 1.0, 0.0), lambda x, y, z: (x, z))
        add([(x0, bottom, z0), (xb, bottom, zb), (xa, bottom, za)], (0.0, -1.0, 0.0), lambda x, y, z: (x, -z))
        out = (angles[n] + angles[n + 1]) / 2
        normal = (math.sin(out), 0.0, math.cos(out))

        def along(x, y, z):
            return (x * math.cos(out) - z * math.sin(out), top - y)

        add([(xa, top, za), (xa, bottom, za), (xb, bottom, zb)], normal, along)
        add([(xa, top, za), (xb, bottom, zb), (xb, top, zb)], normal, along)
    return positions, normals, uvs


def read(path):
    data = path.read_bytes()
    magic, _, _, length, kind = struct.unpack_from("<4sIII4s", data)
    if (magic, kind) != (b"glTF", b"JSON"):
        raise SystemExit(f"{path} is not a GLB file")
    start = 20 + length
    size = struct.unpack_from("<I", data, start)[0]
    return json.loads(data[20:start]), data[start + 8:start + 8 + size]


def write(path, document, data):
    text = json.dumps(document, separators=(",", ":"), ensure_ascii=False).encode()
    text += b" " * (-len(text) % 4)
    data += b"\0" * (-len(data) % 4)
    path.write_bytes(
        struct.pack("<4sII", b"glTF", 2, 12 + 8 + len(text) + 8 + len(data))
        + struct.pack("<I4s", len(text), b"JSON") + text
        + struct.pack("<I4s", len(data), b"BIN\0") + data)


def put_on_platform(path, radius, middle=(0.0, 0.0), turn=0.0, ground="ground-colvis", tile=None):
    """Changes the file. An image on the ground is repeated every `tile` metres, or as often as before without that."""
    document, data = read(path)
    found = [node for node in document["nodes"] if node.get("name") == ground and "mesh" in node]
    if len(found) != 1:
        raise SystemExit(f"{path} has {len(found)} objects called {ground}, and it takes one")
    node = found[0]
    if any(node in (document["nodes"][n] for n in other.get("children", [])) for other in document["nodes"]):
        raise SystemExit(f"{ground} is parented to something. Clear that in Blender first")
    old = document["meshes"][node["mesh"]]["primitives"][0]

    positions, normals, uvs = prism(radius, turn, middle)
    vectors = {"POSITION": positions, "NORMAL": normals}
    if "TEXCOORD_0" in old["attributes"]:
        tile = tile or 1.0
        vectors["TEXCOORD_0"] = [(u / tile, v / tile) for u, v in uvs]
    attributes = {}
    for name, values in vectors.items():
        data += b"\0" * (-len(data) % 4)
        packed = b"".join(struct.pack(f"<{len(v)}f", *v) for v in values)
        accessor = {
            "bufferView": len(document["bufferViews"]), "componentType": 5126, "count": len(values),
            "type": f"VEC{len(values[0])}",
        }
        if name == "POSITION":
            # As they are stored, since a rounded limit could be on the wrong side.
            stored = list(struct.iter_unpack("<3f", packed))
            accessor.update({key: [pick(axis) for axis in zip(*stored)] for key, pick in (("min", min), ("max", max))})
        document["bufferViews"].append({"buffer": 0, "byteOffset": len(data), "byteLength": len(packed)})
        attributes[name] = len(document["accessors"])
        document["accessors"].append(accessor)
        data += packed
    document["buffers"][0]["byteLength"] = len(data)

    primitive = {"attributes": attributes}
    if "material" in old:
        primitive["material"] = old["material"]
    document["meshes"].append({"name": "platform", "primitives": [primitive]})
    node["mesh"] = len(document["meshes"]) - 1
    for key in ("translation", "rotation", "scale", "matrix"):
        node.pop(key, None)
    write(path, document, data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("file", type=Path)
    parser.add_argument("--radius", type=float, default=75.0)
    parser.add_argument("--middle", type=float, nargs=2, default=(0.0, 0.0), metavar=("X", "Z"))
    parser.add_argument("--turn", type=float, default=0.0)
    parser.add_argument("--ground", default="ground-colvis")
    parser.add_argument("--tile", type=float, help="how often an image on the ground repeats, in metres")
    asked = parser.parse_args()
    put_on_platform(asked.file, asked.radius, asked.middle, asked.turn, asked.ground, asked.tile)
    print(f"{asked.file.name}: a platform with a radius of {asked.radius:g} m")
