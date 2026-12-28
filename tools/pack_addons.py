"""Makes the zips of the Blender addons, as Blender installs them.

python tools/pack_addons.py [folder to put them in]
"""

import os
import sys
import zipfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parent


def pack(name, target):
    """Zips one addon. Follows links, because SDFify shares the folder `baking` with GLB Baker."""
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as file:
        for folder, _, names in sorted(os.walk(TOOLS / name, followlinks=True)):
            for one in sorted(names):
                if "__pycache__" not in folder:
                    path = Path(folder) / one
                    file.write(path, path.relative_to(TOOLS))


if __name__ == "__main__":
    target = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    for name in ("sdfify", "glb_baker"):
        pack(name, target / f"{name}.zip")
        print(target / f"{name}.zip")
