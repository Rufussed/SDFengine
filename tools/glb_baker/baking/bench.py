"""Where the baking happens: a scene of its own, so that nothing in the user's scene is in the way or
gets changed. It bakes with Cycles, which is the only engine in Blender that can."""

import bpy
import numpy as np

from .channels import DEFAULTS

# The texture mapping that images are baked to.
UV_NAME = "Baked"


class Bench:
    """Use it as `with Bench() as bench:`, because it switches the window to another scene meanwhile."""

    def __init__(self, samples=8):
        self.samples = samples

    def __enter__(self):
        self.window = bpy.context.window
        self.before, self.layer = self.window.scene, self.window.view_layer
        self.scene = bpy.data.scenes.new("Baking")
        # Patterns can move with the frame.
        self.scene.frame_set(self.before.frame_current, subframe=self.before.frame_subframe)
        self.scene.render.engine = "CYCLES"
        cycles = self.scene.cycles
        cycles.device = self.before.cycles.device if hasattr(self.before, "cycles") else "CPU"
        cycles.samples = self.samples
        cycles.use_adaptive_sampling = False
        cycles.use_denoising = False
        self.scene.render.bake.view_from = "ABOVE_SURFACE"
        self.window.scene = self.scene
        self.things = []
        return self

    def __exit__(self, *_error):
        for thing in self.things:
            bpy.data.objects.remove(thing)
        self.window.scene = self.before
        self.window.view_layer = self.layer
        bpy.data.scenes.remove(self.scene)

    def put(self, mesh, like):
        """An object with this mesh, in the place of another."""
        thing = bpy.data.objects.new(like.name, mesh)
        thing.matrix_world = like.matrix_world
        thing.color, thing.pass_index = like.color, like.pass_index
        for key, value in like.items():
            if isinstance(value, (bool, int, float, str)):
                thing[key] = value
        self.scene.collection.objects.link(thing)
        self.things.append(thing)
        for one in self.things:
            one.select_set(one == thing)
            one.hide_render = one != thing
        self.window.view_layer.objects.active = thing
        self.window.view_layer.update()
        return thing

    def bake(self, thing, materials, key, width, height=None, margin=0):
        """The numbers of one channel as an array of rows from the bottom, and where the mesh covers it.
        `materials` are the Channels of each slot of the object."""
        height = height or width
        # As plain numbers, with more precision than an image file has.
        image = bpy.data.images.new("baking", width, height, alpha=True, float_buffer=True, is_data=True)
        try:
            for slot, one in zip(thing.material_slots, materials):
                one.show(key, image)
                slot.link = "OBJECT"
                slot.material = one.material
            self.window.view_layer.update()
            bpy.ops.object.bake(
                type="NORMAL" if key == "normal" else "EMIT", uv_layer=UV_NAME, use_clear=True,
                margin=margin, margin_type="EXTEND", normal_space="TANGENT", target="IMAGE_TEXTURES",
                save_mode="INTERNAL", use_selected_to_active=False)
            pixels = np.empty(width * height * 4, np.float32)
            image.pixels.foreach_get(pixels)
        finally:
            bpy.data.images.remove(image)
        pixels = pixels.reshape(height, width, 4)
        covered = pixels[..., 3] > 0.5
        wanted = 3 if key == "normal" or isinstance(DEFAULTS[key], tuple) else 1
        found = np.nan_to_num(pixels[..., :wanted], posinf=1.0, neginf=0.0)
        return found, covered
