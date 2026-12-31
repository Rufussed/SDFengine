"""Where the scripts that make scenes write them.

The files in assets/scenes are the scenes of the game, and may have been changed in Blender since a script made
them. So nothing replaces one unless it is asked to:

    python3 tools/make_skyscraper.py my-tower.glb    writes another file
    python3 tools/make_skyscraper.py --replace       replaces the scene of the game
"""

import sys
from pathlib import Path

SCENES = Path(__file__).resolve().parent.parent / "assets/scenes"


def scene_file(name):
    """The file to write, by what follows the script on the command line. `name` is the game's own."""
    asked = sys.argv[1:]
    if len(asked) == 1 and not asked[0].startswith("-"):
        return Path(asked[0]).resolve()
    own = SCENES / name
    if asked == ["--replace"] or not (asked or own.exists()):
        return own
    raise SystemExit(
        f"{own} is there already, and may have been changed in Blender. Name another file to write, "
        "or add --replace to lose what is in it.")
