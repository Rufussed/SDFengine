"""Bakes a material into a square that repeats without seams.

This is for objects that lose their texture mapping, like those that get carved in SDFengine, and for
big surfaces that would need huge images. The material is baked on a flat piece that is cut through
the pattern where the object is. The piece is a little too big, and the extra part is joined to
the opposite side along a cut where the two look alike.

That works for noise, stone or wood, but it would show in bricks. So first the size of the tile is
moved to where the pattern comes round again, if it does. A tile of 4 m may become 4.05 x 3.9 m.
"""

import bpy
import numpy as np

from .bench import UV_NAME, Bench
from .channels import Channels, to_bake
from .finish import Baked

# The part of a tile that overlaps the other side.
BLEND = 0.25
# How far the size may move to fit the pattern, down and up.
DOWN, UP = 0.3, 0.25
PROBE = 256  # Pixels along a tile when looking for the pattern.

# Which way the flat piece faces. For each, the axes that go right and up in the image, the one it faces,
# and whether that is its positive side.
FACES = {"FRONT": (0, 2, 1, False), "SIDE": (1, 2, 0, True), "TOP": (0, 1, 2, True)}


def bake(material, thing, size=4.0, pixels=512, storage="SMALL", samples=8, facing="AUTO", inside=False):
    """Returns a new material with images that repeat. Its custom property `tile_size` says how many
    metres they cover, across and up.

    `thing` is an object that has the material, because patterns can depend on its size and place.
    With `inside` the piece goes through its middle instead of along its surface.
    """
    if facing == "AUTO":
        facing = _main_side(thing)
    channels = Channels(material)
    pieces = []
    try:
        with Bench(samples) as bench:
            varying = to_bake([channels])
            tile = [size, size]
            if varying:
                area = 1 + UP + BLEND
                piece = _piece(bench, pieces, thing, facing, inside, (size * area, size * area))
                probes = [
                    bench.bake(piece, [channels], key, round(PROBE * area))[0] for key in varying]
                tile = [size * fit for fit in _fit(np.concatenate(probes, axis=2))]
            piece = _piece(bench, pieces, thing, facing, inside, [length * (1 + BLEND) for length in tile])
            wide = round(pixels * (1 + BLEND))
            found = {key: bench.bake(piece, [channels], key, wide)[0] for key in varying}
            if found:
                found = seamless(found, pixels)
        baked = Baked(f"{material.name} tile", found, np.ones((pixels, pixels), bool), storage)
        # Tiles go onto whatever texture mapping there is.
        made = baked.material(channels, uv_name="")
    finally:
        channels.free()
        for mesh in pieces:
            bpy.data.meshes.remove(mesh)
    made.name = f"{material.name} tile"
    made["tile_size"] = [float(length) for length in tile]
    return made


def seamless(channels, size):
    """Cuts off what sticks out on the right and on top, and puts it over the left and the bottom. Takes
    and returns an array for each channel.

    A straight fade between two unrelated patterns shows both as ghosts. So this looks for a winding cut
    where the two look alike, and only blends close to it. All channels get the same cut.
    """
    pixels = np.concatenate(list(channels.values()), axis=2)
    spread = np.maximum(pixels.std(axis=(0, 1)), 1e-4)
    for axis in (1, 0):
        lines = np.moveaxis(pixels, axis, 0)
        extra = len(lines) - size
        first, beyond = lines[:extra], lines[size:]
        off = (((first - beyond) / spread) ** 2).mean(axis=2)
        # The second cut goes across what is seamless by now, so its ends have to meet.
        soft = max(2, size // 32)
        cut = soft + _cheapest_path(off[soft:extra - soft], closed=axis == 0)
        share = np.clip((np.arange(extra)[:, None] - cut) / (2 * soft) + 0.5, 0, 1)
        share = (share * share * (3 - 2 * share))[..., None].astype(np.float32)
        mixed = first * share + beyond * (1 - share)
        pixels = np.moveaxis(np.concatenate([mixed, lines[extra:size]]), 0, axis)
    found, start = {}, 0
    for key, old in channels.items():
        found[key] = pixels[..., start:start + old.shape[2]]
        start += old.shape[2]
    if "normal" in found:
        arrows = found["normal"] * 2 - 1
        found["normal"] = arrows / np.maximum(np.linalg.norm(arrows, axis=2, keepdims=True), 1e-6) / 2 + 0.5
    return found


def _cheapest_path(cost, closed):
    """The way from the first column to the last with the lowest sum, moving by one row at most each time.
    Returns the row in each column."""
    rows, columns = cost.shape
    total = cost[:, 0].copy()
    if closed:
        # Starts and ends in the row that is the best for both ends.
        ends = int(np.argmin(cost[:, 0] + cost[:, -1]))
        total[:] = np.inf
        total[ends] = 0
    came = np.zeros((rows, columns), np.int32)
    here = np.arange(rows)
    for column in range(1, columns):
        around = np.full((3, rows), np.inf)
        around[0, 1:], around[1], around[2, :-1] = total[:-1], total, total[1:]
        step = around.argmin(axis=0)
        came[:, column] = here + step - 1
        total = around[step, here] + cost[:, column]
    row = ends if closed else int(np.argmin(total))
    path = np.empty(columns, np.int32)
    for column in range(columns - 1, -1, -1):
        path[column] = row
        row = came[row, column]
    return path


def _fit(pixels):
    """How many times the wanted size a tile should be, across and up, for the pattern to come round."""
    found = []
    for axis in (1, 0):
        lines = np.moveaxis(pixels, axis, 0)
        spread = np.maximum(lines.std(axis=(0, 1)), 1e-6)
        lines = (lines / spread).reshape(len(lines), -1)
        band = round(PROBE * BLEND)
        lags = np.arange(round(PROBE * (1 - DOWN)), round(PROBE * (1 + UP)) + 1)
        # 0 where the pattern repeats exactly, and about 1 where it has nothing to do with itself.
        off = np.array([((lines[lag:lag + band] - lines[:band]) ** 2).mean() / 2 for lag in lags])
        # Without a reason to move, it stays as big as was asked.
        best = int(np.argmin(off + 0.6 * np.abs(lags / PROBE - 1)))
        lag = float(lags[best])
        if 0 < best < len(lags) - 1:
            # Between two pixels, by laying a curve through three.
            before, here, after = off[best - 1:best + 2]
            bend = before - 2 * here + after
            if bend > 1e-9 and here <= min(before, after):
                lag += 0.5 * (before - after) / bend
        found.append(lag / PROBE)
    return found


def _main_side(thing):
    """Which way most of the object's surface faces."""
    mesh = thing.data
    normals = np.empty(len(mesh.polygons) * 3, np.float32)
    areas = np.empty(len(mesh.polygons), np.float32)
    mesh.polygons.foreach_get("normal", normals)
    mesh.polygons.foreach_get("area", areas)
    # Of the object as it is stretched: a side grows with the two axes along it.
    scale = np.abs(np.array(thing.matrix_world.to_scale()))
    x, y, z = (np.abs(normals.reshape(-1, 3)) * areas[:, None]).sum(axis=0) * scale.prod() / np.maximum(scale, 1e-9)
    if z > x + y:
        return "TOP"
    return "SIDE" if x > y else "FRONT"


def _piece(bench, pieces, thing, facing, inside, size):
    """A flat piece of this size in metres, in the object's own space, so that patterns come out as on it."""
    right, up, out, positive = FACES[facing]
    old = thing.data
    corners = np.empty(len(old.vertices) * 3, np.float32)
    old.vertices.foreach_get("co", corners)
    corners = corners.reshape(-1, 3)
    low, high = corners.min(axis=0), corners.max(axis=0)
    scale = np.maximum(np.abs(np.array(thing.matrix_world.to_scale())), 1e-9)
    start = low.copy()
    start[out] = (low[out] + high[out]) / 2 if inside else high[out] if positive else low[out]
    places, uv = [], ((0, 0), (1, 0), (1, 1), (0, 1))
    for u, v in uv:
        place = start.copy()
        place[right] += u * size[0] / scale[right]
        place[up] += v * size[1] / scale[up]
        places.append(tuple(map(float, place)))
    mesh = bpy.data.meshes.new("tile")
    pieces.append(mesh)
    mesh.from_pydata(places, [], [(0, 1, 2, 3)])
    # Patterns that are measured from the box around the object.
    mesh.use_auto_texspace = False
    mesh.texspace_location, mesh.texspace_size = old.texspace_location, old.texspace_size
    mesh.uv_layers.new(name=UV_NAME).uv.foreach_set("vector", np.array(uv, np.float32).ravel())
    # The object's own texture mapping, at about the same scale.
    for layer in list(old.uv_layers)[:7]:
        if layer.name == UV_NAME:
            continue
        each = _uv_per_metre(old, layer, scale)
        new = mesh.uv_layers.new(name=layer.name)
        new.uv.foreach_set("vector", (np.array(uv, np.float32) * np.array(size, np.float32) * each).ravel())
        new.active_render = layer.active_render
    mesh.materials.append(None)
    return bench.put(mesh, thing)


def _uv_per_metre(mesh, layer, scale):
    mesh.calc_loop_triangles()
    count = len(mesh.loop_triangles)
    loops, vertices = np.empty(count * 3, np.int32), np.empty(count * 3, np.int32)
    mesh.loop_triangles.foreach_get("loops", loops)
    mesh.loop_triangles.foreach_get("vertices", vertices)
    uv, places = np.empty(len(mesh.loops) * 2, np.float32), np.empty(len(mesh.vertices) * 3, np.float32)
    layer.uv.foreach_get("vector", uv)
    mesh.vertices.foreach_get("co", places)
    a, b, c = uv.reshape(-1, 2)[loops.reshape(-1, 3)].transpose(1, 0, 2)
    in_uv = np.abs((b - a)[:, 0] * (c - a)[:, 1] - (b - a)[:, 1] * (c - a)[:, 0]).sum()
    a, b, c = (places.reshape(-1, 3) * scale)[vertices.reshape(-1, 3)].transpose(1, 0, 2)
    in_metres = np.linalg.norm(np.cross(b - a, c - a), axis=1).sum()
    return float(np.sqrt(in_uv / in_metres)) if in_uv > 0 and in_metres > 0 else 1.0
