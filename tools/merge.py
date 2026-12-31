"""Puts everything that is in one GLB file into another one, for scripts that make scenes. It needs only Python."""

import copy

from hexagon import read, write

# What refers to things in other lists by their number, and which list that is.
REFERENCES = {
    "bufferView": "bufferViews", "mesh": "meshes", "material": "materials", "source": "images", "sampler": "samplers",
    "indices": "accessors",
}
LISTS = ("bufferViews", "accessors", "images", "samplers", "textures", "materials", "meshes", "nodes")


def put_into(path, other, at=(0.0, 0.0, 0.0), turn=(0.0, 0.0, 0.0, 1.0)):
    """Adds the objects of the GLB file `other` to the one at `path`, `at` this place. Skins and animations stay out."""
    document, data = read(path)
    added, more = read(other)
    data += b"\0" * (-len(data) % 4)
    first = {key: len(document.get(key, [])) for key in LISTS}

    def moved(thing, key=None):
        if isinstance(thing, dict):
            if key == "attributes":
                return {name: number + first["accessors"] for name, number in thing.items()}
            # Every place where a material names an image has a number called `index`.
            return {k: v + first["textures"] if k == "index" else moved(v, k) for k, v in thing.items()}
        if key == "children":
            return [number + first["nodes"] for number in thing]
        if isinstance(thing, list):
            return [moved(one) for one in thing]
        return thing + first[REFERENCES[key]] if key in REFERENCES else thing

    for key in LISTS:
        for thing in added.get(key, []):
            thing = copy.deepcopy(thing)
            extras = thing.pop("extras", None)
            thing.pop("skin", None)
            thing = moved(thing)
            if extras is not None:
                thing["extras"] = extras
            if key == "bufferViews":
                thing["byteOffset"] = thing.get("byteOffset", 0) + len(data)
            document.setdefault(key, []).append(thing)
    roots = [number + first["nodes"] for number in added["scenes"][added.get("scene", 0)]["nodes"]]
    document["nodes"].append({"name": "placed", "translation": list(at), "rotation": list(turn), "children": roots})
    document["scenes"][document.get("scene", 0)]["nodes"].append(len(document["nodes"]) - 1)
    used = set(document.get("extensionsUsed", [])) | set(added.get("extensionsUsed", []))
    if used:
        document["extensionsUsed"] = sorted(used)
    data += more
    document["buffers"][0]["byteLength"] = len(data)
    write(path, document, data)
