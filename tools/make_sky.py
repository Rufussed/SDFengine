"""Packs a Radiance .hdr panorama into assets/sky.jpg, keeping its high dynamic range.

    python3 tools/make_sky.py kloofendal_48d_partly_cloudy_puresky_4k.hdr

Only the half above the horizon is kept. Brightness is stored on a log scale, which src/sky.wesl
undoes, so MAX and SCALE must match the constants there. Needs numpy and Pillow.
"""

import sys

import numpy as np
from PIL import Image

MAX = 32.0
SCALE = 4.0


def read_hdr(path):
    with open(path, "rb") as f:
        data = f.read()
    start = data.index(b"\n-Y ") + 1
    end = data.index(b"\n", start)
    _, height, _, width = data[start:end].split()
    height, width = int(height), int(width)
    rows = np.empty((height, 4, width), np.uint8)
    at = end + 1
    for row in rows:
        assert data[at : at + 2] == b"\x02\x02", "expected run-length encoded rows"
        at += 4
        for channel in row:
            x = 0
            while x < width:
                count = data[at]
                if count > 128:
                    count -= 128
                    channel[x : x + count] = data[at + 1]
                    at += 2
                else:
                    channel[x : x + count] = np.frombuffer(data, np.uint8, count, at + 1)
                    at += 1 + count
                x += count
    exponent = rows[:, 3].astype(np.int32) - 136
    return rows[:, :3].transpose(0, 2, 1) * np.ldexp(np.float32(1), exponent)[..., None]


panorama = read_hdr(sys.argv[1])
height, width, _ = panorama.shape
brightness = panorama.mean(axis=2)
y, x = np.unravel_index(brightness.argmax(), brightness.shape)
print(f"sun at u = {(x + 0.5) / width:.4f}, {90 - 180 * (y + 0.5) / height:.1f} degrees up")
print("average colour at the horizon:", panorama[height // 2 - height // 90 : height // 2].mean(axis=(0, 1)))

sky = panorama[: height // 2]
packed = np.log2(1 + np.minimum(sky, MAX) * SCALE) / np.log2(1 + MAX * SCALE)
Image.fromarray((packed * 255 + 0.5).astype(np.uint8)).save(
    "assets/sky.jpg", quality=88, subsampling=0
)
