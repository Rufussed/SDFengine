"""Settings of the whole scene, such as which debris fades.

Each one is a custom property of the scene, which is where the game reads it. The panel shows the default until
somebody changes it, and only then is it written. So a scene that the game has its own numbers for keeps those.

To add a setting, add it to SETTINGS and let the game read it (`crates/sdfengine-core/src/properties.rs`). The
panel, the reset button and the export need nothing else.
"""

import bpy
from bpy.props import FloatProperty, StringProperty

# By the name of the custom property: the label, the default, and what else Blender should know. The defaults
# are those of the game, so change the two together.
SETTINGS = {
    # `CELL` in crates/sdfengine-core/src/piece.rs. Objects can have their own instead, see settings.py.
    "cell_size": ("Cell Size", 0.5, dict(
        min=0.01, max=2, precision=3, step=5, unit="LENGTH",
        description="Size of the grid's cells in every carvable object that doesn't have its own. "
                    "Half the size takes 8 times the memory")),
    # `SPRING_CELL` in crates/sdfengine-core/src/level.rs. Without a water source, the game takes 1 m.
    "water_cell_size": ("Water Cell Size", 0.1, dict(
        min=0.01, max=2, precision=3, step=1, unit="LENGTH",
        description="Size of the cells that water is simulated in, in scenes with a water source. Smaller ones show "
                    "finer streams, but reach less far: 0.1 m is good for about 13 x 10 x 10 m")),
    # `FadeRule::USUAL` in crates/sdfengine-core/src/fade.rs.
    "fade_volume": ("Fade Below", 2.0, dict(
        min=0, max=1e6, soft_max=50, precision=2, step=50, unit="VOLUME",
        description="Loose bits that broke off and have less material than this shrink away. 0 keeps them all")),
    "fade_seconds": ("Fade Time", 6.0, dict(
        min=0.1, max=3600, soft_max=60, precision=1, step=50,
        description="How many seconds it takes them to shrink to nothing")),
    "patch_radius": ("Patch Radius", 3.0, dict(
        min=0.5, max=20, precision=1, step=50, unit="LENGTH",
        description="A patch of the patchGun gets at most twice this wide, across the hole")),
    "patch_depth": ("Patch Depth", 2.2, dict(
        min=0.5, max=20, precision=2, step=10, unit="LENGTH",
        description="How deep a patch gets at most, along the hole, with the part that bulges out")),
}

# The field of an object that holds the cell size it got from the scene. 0 if it has its own. See settings.py.
FOLLOWS = "sdfengine_follows"
# The materials that an object got from its substance. As with FOLLOWS, any other that it has was picked by
# somebody. It is the object's own then, and counts for more than the substance.
GIVEN_OUTSIDE, GIVEN_INSIDE = "sdfengine_given_outside", "sdfengine_given_inside"

# The custom property of a scene that has its substances. See substances.py.
SUBSTANCES = "substances"

# Functions that are called with the scene after one of its settings changed.
listeners = []


def attribute(key):
    """What Blender calls the field in the panel. It holds nothing itself, but shows the custom property."""
    return f"sdfengine_{key}"


def is_set(scene, key):
    return key in scene


def suggest(scene, key, value):
    """Sets something that suits what was just added to the scene, unless there is a value already."""
    if not is_set(scene, key):
        scene[key] = value


def value(scene, key):
    """What counts for a scene: its own value or the default."""
    _, default, options = SETTINGS[key]
    try:
        return min(max(float(scene.get(key, default)), options["min"]), options["max"])
    except (TypeError, ValueError):
        return default  # Somebody typed a word there. The game reports that.


def changed(scene):
    for listener in listeners:
        listener(scene)


def field(key):
    label, _, options = SETTINGS[key]

    def set_(scene, new):
        # Blender doesn't keep to the limits itself for fields like this.
        scene[key] = round(min(max(new, options["min"]), options["max"]), 5)
        changed(scene)

    return FloatProperty(name=label, get=lambda scene: value(scene, key), set=set_, **options)


class SDFIFY_OT_reset_setting(bpy.types.Operator):
    """Go back to the default. If the game has its own number for this scene, that counts again"""
    bl_idname = "scene.sdfify_reset_setting"
    bl_label = "Reset"
    bl_options = {"REGISTER", "UNDO"}

    key: StringProperty(options={"HIDDEN"})

    def execute(self, context):
        if self.key not in SETTINGS or not is_set(context.scene, self.key):
            return {"CANCELLED"}
        del context.scene[self.key]
        changed(context.scene)
        return {"FINISHED"}


class SDFIFY_PT_scene(bpy.types.Panel):
    bl_label = "Scene Settings"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "SDFengine"

    def draw(self, context):
        column = self.layout.column()
        for key, (label, _, _) in SETTINGS.items():
            row = column.row(align=True)
            shown = row.row(align=True)
            # Defaults are greyed out, but can be changed all the same.
            shown.active = is_set(context.scene, key)
            shown.prop(context.scene, attribute(key), text=label)
            if is_set(context.scene, key):
                row.operator(SDFIFY_OT_reset_setting.bl_idname, text="", icon="LOOP_BACK").key = key
        column.label(text="Grey: default, not exported", icon="INFO")


def register():
    for key in SETTINGS:
        setattr(bpy.types.Scene, attribute(key), field(key))
    bpy.utils.register_class(SDFIFY_OT_reset_setting)
    bpy.utils.register_class(SDFIFY_PT_scene)


def unregister():
    bpy.utils.unregister_class(SDFIFY_PT_scene)
    bpy.utils.unregister_class(SDFIFY_OT_reset_setting)
    for key in SETTINGS:
        delattr(bpy.types.Scene, attribute(key))
