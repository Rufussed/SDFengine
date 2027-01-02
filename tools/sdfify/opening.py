"""Opens levels: what Blender imports from a GLB file of the game can be edited like what was made here.

Blender's own importer does most of the work. It calls the class at the end, however the import was started,
and this file adds what it doesn't know about:

- Carvable objects get the SDFify modifier, with the settings from their custom properties.
- The materials of their insides are made. No face has those, so Blender leaves them out.
- The game's own concrete, glass, stone, wood, iron and noise get their patterns, as only their colour is in the file.
- The substances that the level defines are added to those of the scene.
- Strings get the modifier that shows how thick they are.
- Holes are cut out in the preview, and the level's camera becomes that of the scene.
"""

from collections import defaultdict

import bmesh
import bpy
from bpy.props import StringProperty
from bpy_extras.io_utils import ImportHelper

from . import holes, materials, names, settings, strings, substances
from .scene_settings import SUBSTANCES


class glTF2ImportUserExtension:
    """Blender's glTF importer makes one of these for every import, and calls it along the way."""

    def __init__(self):
        self.things = []  # Each imported object with the node it came from.

    def gather_import_node_after_hook(self, _vnode, node, thing, _gltf):
        if node and thing:
            self.things.append((thing, node))

    def gather_import_scene_after_animation_hook(self, gltf_scene, scene, gltf):
        carvable = [(thing, node) for thing, node in self.things
                    if thing.type == "MESH" and thing.data.vertices and settings.is_carvable(thing)]
        cameras = [thing for thing, _ in self.things if thing.type == "CAMERA"]
        threads = [(thing, node) for thing, node in self.things if strings.is_string(thing) and strings.can_be(thing)]
        if not carvable and not threads and not any(names.water_role(thing.name) for thing, _ in self.things):
            return  # Not a level, but something else that was saved as GLB.
        for thing, _ in self.things:
            if names.water_role(thing.name) in ("source", "remover"):
                thing.display_type = "WIRE"  # The game doesn't show them either.
        if cameras:
            scene.camera = cameras[0]
        insides = [inside_material(thing, node, gltf) for thing, node in carvable]
        defined = (gltf_scene.extras or {}).get(SUBSTANCES)
        defined = substances.merge(scene, defined if isinstance(defined, dict) else {},
                                   [thing for thing, _ in carvable + threads], MaterialFinder(gltf))
        dress_all([thing for thing, _ in self.things], insides + [one.inside for one in defined])
        weld_all(carvable + threads)
        for thing, _ in threads:
            strings.make(thing)
            strings.show(thing, substances.of(thing, scene))
        for (thing, _), inside in zip(carvable, insides):
            if settings.modifier(thing):
                continue
            exact = names.carvable_shape(thing.name) in ("cuboid", "cylinder")
            settings.add_modifier(thing, preview=not exact, inside=inside)
            if substances.of(thing, scene):
                substances.show(thing, substances.of(thing, scene))
            settings.write(thing)  # The material can have got another name, if there was one of that name.
            if names.use(thing.name) == "hole":
                thing.display_type = "WIRE"
        holes.sync()


def inside_material(thing, node, gltf):
    """The material that an imported object asks for on its inside, or None."""
    name = thing.get("inside_material")
    if not isinstance(name, str) or not name:
        return None
    known = gltf.data.materials or []
    link = (node.extensions or {}).get(materials.INSIDE)
    index = link.get("material") if isinstance(link, dict) else None
    if not isinstance(index, int) or not 0 <= index < len(known):
        # Files from before SDFify 1.5 only have the name.
        index = next((n for n, one in enumerate(known) if one.name == name), None)
    if index is not None:
        return imported_material(gltf, index)
    return colored_material(name, thing.get("inside_color"))


class MaterialFinder:
    """Finds a material by the name that it has in a file. Its name in Blender can be another."""

    def __init__(self, gltf):
        self.gltf = gltf

    def __call__(self, name, color=None):
        if not isinstance(name, str) or not name:
            return None
        known = self.gltf.data.materials or []
        index = next((n for n, one in enumerate(known) if one.name == name), None)
        if index is not None:
            return imported_material(self.gltf, index)
        return colored_material(name, color) if color else None


def imported_material(gltf, index):
    """A material of the file, made now if no face has it."""
    # This belongs to the importer, and is only there while it runs.
    from io_scene_gltf2.blender.imp.material import BlenderMaterial
    made = gltf.data.materials[index].blender_material
    if not made:
        BlenderMaterial.create(gltf, index, None)
    return bpy.data.materials[next(iter(made.values()))]


def colored_material(name, color):
    """A material for a file that has no more of it than a name and a colour. All objects share it."""
    color = tuple(color) if hasattr(color, "__len__") and len(color) == 3 else (0.8, 0.8, 0.8)
    return materials.colored(name, color)  # As rough as the game takes it to be then.


def dress_all(things, insides):
    """Gives the game's own materials their patterns. Those with images are drawn as they are."""
    outside = {slot.material for thing in things if settings.is_carvable(thing)
               for slot in thing.material_slots if slot.material}
    for material in outside | set(insides) - {None}:
        kind = materials.kind_of(material.name)
        if kind and materials.is_plain(material, materials.base_color(material)):
            materials.dress(material, kind, inside=material not in outside)


def weld_all(carvable):
    """A GLB has a corner of its own for each face that meets there, so nothing hangs together. For
    editing, and for the check for gaps, it should."""
    for mesh in {thing.data for thing, _ in carvable}:
        normals = [tuple(normal.vector) for normal in mesh.corner_normals]
        spots = [corner.co for corner in mesh.vertices]
        near = 1e-6 * max(max(spot[axis] for spot in spots) - min(spot[axis] for spot in spots) for axis in range(3))
        welded = bmesh.new()
        welded.from_mesh(mesh)
        drop_folds(welded)
        bmesh.ops.remove_doubles(welded, verts=welded.verts, dist=near)
        welded.to_mesh(mesh)
        welded.free()
        # They are stored as angles to what the corners were before. Faces that went change the count, and
        # then Blender works out new ones.
        if normals and len(mesh.loops) == len(normals):
            mesh.normals_split_custom_set(normals)


def drop_folds(mesh):
    """Blender's exporter can fold the triangles of a concave face, such as a door frame, so that two of
    them lie on each other where there should be none. Welding would leave one, and with it a gap."""
    same = defaultdict(list)
    for face in mesh.faces:
        same[frozenset(tuple(round(c, 5) for c in corner.co) for corner in face.verts)].append(face)
    folded = [face for faces in same.values() if len(faces) % 2 == 0 for face in faces]
    if folded:
        bmesh.ops.delete(mesh, geom=folded, context="FACES")


def is_untouched(scene):
    """Whether it is what Blender starts with: a cube, a camera and a light."""
    cube = scene.objects.get("Cube")
    return (not bpy.data.filepath and {thing.name for thing in scene.objects} == {"Cube", "Camera", "Light"}
            and cube.type == "MESH" and len(cube.data.vertices) == 8 and not cube.modifiers)


class SDFIFY_OT_open(bpy.types.Operator, ImportHelper):
    """Add the level in a GLB file to the scene, ready to edit. If the scene is still the one that Blender starts with, its cube, camera and light make way"""
    bl_idname = "import_scene.sdfengine"
    bl_label = "Open SDFengine Level"
    bl_options = {"REGISTER", "UNDO"}

    filename_ext = ".glb"
    filter_glob: StringProperty(default="*.glb;*.gltf", options={"HIDDEN"})

    @classmethod
    def poll(cls, context):
        return context.mode == "OBJECT"

    def execute(self, context):
        old = list(context.scene.objects) if is_untouched(context.scene) else []
        done = bpy.ops.import_scene.gltf(filepath=self.filepath)
        if "FINISHED" in done:
            for thing in old:
                bpy.data.objects.remove(thing)
        return done


def register():
    bpy.utils.register_class(SDFIFY_OT_open)


def unregister():
    bpy.utils.unregister_class(SDFIFY_OT_open)
