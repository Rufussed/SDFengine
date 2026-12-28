"""Bakes Blender materials into images, so that GLB files can carry them. No buttons in here, so that
other addons can use it.

- portable.py: which materials need it
- channels.py: takes a material apart into colour, roughness, normal and so on
- bench.py: a scene to bake in
- models.py: images that fit one object
- tiles.py: images that repeat without seams
- finish.py: the new material
"""

from .portable import trouble, warnings  # noqa: F401
