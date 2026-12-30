"""Water in the sidebar: spaces that are full of it, sources that keep it coming, and removers.

A source is any object. The game reads these custom properties of it, and docs/blender-naming.md explains them:
`water_source` (litres per minute), `water_speed` and `water_side`. Without SDFify, the object gets an ending that
says that it isn't there itself, only the water that comes out of it.
"""

import bpy
from bpy.props import BoolProperty, EnumProperty, FloatProperty

from . import names, panel, scene_settings, settings

FLUIDS = {"water": (1.0, 1.0), "oil": (100.0, 0.9), "honey": (5000.0, 1.4), "lava": (100000.0, 2.7)}

# As in crates/sdfengine-core/src/springs.rs and flip.rs.
USUAL_FLOW = 1000.0
PARTICLES_PER_CELL = 8
# With fewer particles per second than this, a source only drips.
LEAST_PARTICLES = 60

SIDES = (("all", "Whole Surface", "Water comes out all over the surface, along its normals"),
         *((side, side.title(), f"Water comes out of the {side} only, straight away from it")
           for side in ("top", "bottom", "front", "back", "left", "right")))
SOURCE_KEYS = ("water_source", "water_speed", "water_side")

# What Blender should know about the numbers.
NUMBERS = {
    "water_source": dict(min=1.0, max=1e7, soft_max=60000.0, step=100.0, precision=0,
                         description="Litres of water that come out per minute"),
    "water_speed": dict(min=0.1, max=30.0, soft_max=10.0, precision=1,
                        description="How fast the water comes out, in metres per second. Upwards, 3 m/s gets it about "
                                    "half a metre high, and 6 m/s nearly 2 m"),
}


def is_source(thing):
    return names.water_role(thing.name) == "source" or "water_source" in thing


def cell_size(scene):
    """The size of the water's cells in the game, in metres. As in crates/sdfengine-core/src/level.rs, except that
    this assumes that there is a source."""
    own = [float(thing["cell_size"]) for thing in scene.objects
           if "cell_size" in thing and names.water_role(thing.name) in ("fluid", "source")]
    return own[-1] if own else scene_settings.value(scene, "water_cell_size")


def least_flow(cell):
    """The litres per minute below which a source only drips."""
    return LEAST_PARTICLES * 60 * 1000 * cell ** 3 / PARTICLES_PER_CELL


def set_number(thing, key, value):
    thing[key] = float(value)
    thing.id_properties_ui(key).update(**NUMBERS[key])


def side_field():
    """The side as a menu. It holds nothing itself, but shows the custom property."""
    keys = [key for key, *_ in SIDES]

    def get(thing):
        side = str(thing.get("water_side", keys[0]))
        return keys.index(side) if side in keys else 0

    def set_(thing, index):
        thing["water_side"] = keys[index]

    return EnumProperty(name="Flows From", items=SIDES, get=get, set=set_, description="Where the water comes out")


class SDFIFY_OT_fluid(panel.NeedsMesh, bpy.types.Operator):
    """Make the selected objects spaces that are full of a fluid when the scene starts"""
    bl_idname = "object.sdfify_fluid"
    bl_label = "Fill with Fluid"

    fluid: EnumProperty(name="Fluid", items=[(key, key.title(), "") for key in FLUIDS])
    simple: BoolProperty(
        name="Simple", description="Move by a few rules instead of a real simulation. For big scenes")

    def invoke(self, context, _event):
        return context.window_manager.invoke_props_dialog(self)

    def execute(self, context):
        for thing in panel.meshes(context):
            if settings.modifier(thing):
                self.report({"WARNING"}, f"{thing.name} is carvable. Undo SDFify first")
                continue
            thing.name = names.fluid(thing.name, self.simple)
            thing["fluid"] = self.fluid
            for key, value, description in zip(
                    ("viscosity", "density"), FLUIDS[self.fluid],
                    ("How many times thicker than water", "How many times heavier than water")):
                thing[key] = value
                low, high = (0.01, 1e9) if key == "viscosity" else (0.01, 20.0)
                thing.id_properties_ui(key).update(min=low, max=high, description=description)
            if not self.simple and "cell_size" not in thing:
                thing["cell_size"] = 1.0
                thing.id_properties_ui("cell_size").update(
                    min=0.01, max=2.0, description="Size of the cells it is simulated in, in metres")
            elif self.simple and "cell_size" in thing:
                del thing["cell_size"]
        return {"FINISHED"}


class SDFIFY_OT_water_source(panel.NeedsMesh, bpy.types.Operator):
    """Let water come out of the selected objects all the time. Carvable ones stay what they are, and stop when they are destroyed. Of others, only the water is there in the game"""
    bl_idname = "object.sdfify_water_source"
    bl_label = "Water Source"

    flow: FloatProperty(name="Litres per Minute", default=USUAL_FLOW, min=1, max=1e7, soft_max=60000, precision=0)
    speed: FloatProperty(name="Speed", default=1.0, min=0.1, max=30, precision=1, description="In metres per second")
    side: EnumProperty(name="Flows From", items=SIDES, description="Where the water comes out")

    def invoke(self, context, _event):
        return context.window_manager.invoke_props_dialog(self)

    def execute(self, context):
        for thing in panel.meshes(context):
            if not settings.is_carvable(thing) and not names.is_solid(thing.name):
                thing.name = names.water(thing.name, "source")
                thing.display_type = "WIRE"
            set_number(thing, "water_source", self.flow)
            set_number(thing, "water_speed", self.speed)
            thing["water_side"] = self.side
        return {"FINISHED"}


class SDFIFY_OT_water_remover(panel.NeedsMesh, bpy.types.Operator):
    """Let the selected objects take away all water that touches their surface. They can have any shape, also a flat one, and aren't seen in the game"""
    bl_idname = "object.sdfify_water_remover"
    bl_label = "Water Remover"

    def execute(self, context):
        for thing in panel.meshes(context):
            if settings.modifier(thing):
                self.report({"WARNING"}, f"{thing.name} is carvable. Undo SDFify first")
                continue
            for key in SOURCE_KEYS:
                if key in thing:
                    del thing[key]
            thing.name = names.water(thing.name, "remover")
            thing.display_type = "WIRE"
        return {"FINISHED"}


class SDFIFY_OT_no_water(panel.NeedsMesh, bpy.types.Operator):
    """Make the selected objects something without water again: no source, no remover, and not full of any"""
    bl_idname = "object.sdfify_no_water"
    bl_label = "Undo Water"

    def execute(self, context):
        for thing in panel.meshes(context):
            role = names.water_role(thing.name)
            # Carvable objects can have a cell size and a density that have nothing to do with water.
            more = ("fluid", "viscosity", "density", "cell_size") if role else ()
            for key in SOURCE_KEYS + more:
                if key in thing:
                    del thing[key]
            if role:
                thing.name = names.without_markers(thing.name)
                thing.display_type = "TEXTURED"
        return {"FINISHED"}


class SDFIFY_PT_water(bpy.types.Panel):
    bl_label = "Water"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "SDFengine"
    bl_order = 2
    bl_options = {"DEFAULT_CLOSED"}

    def draw(self, context):
        layout = self.layout
        column = layout.column(align=True)
        column.operator(SDFIFY_OT_fluid.bl_idname, icon="MOD_FLUIDSIM")
        column.operator(SDFIFY_OT_water_source.bl_idname, icon="ADD")
        column.operator(SDFIFY_OT_water_remover.bl_idname, icon="REMOVE")
        thing = panel.active(context)
        role = names.water_role(thing.name) if thing else None
        if thing and is_source(thing):
            self.draw_source(layout, context, thing)
        elif role == "fluid":
            for key in ("fluid", "viscosity", "density", "cell_size"):
                if key in thing:
                    layout.prop(thing, f'["{key}"]', text=key.replace("_", " ").title())
            layout.label(text="All fluids still flow like water", icon="INFO")
        elif role == "remover":
            layout.label(text="Takes away water that touches it", icon="INFO")
        else:
            return
        layout.operator(SDFIFY_OT_no_water.bl_idname, icon="X")

    @staticmethod
    def draw_source(layout, context, thing):
        column = layout.column()
        column.use_property_split = True
        for key, label in (("water_source", "Litres per Minute"), ("water_speed", "Speed")):
            if key in thing:
                column.prop(thing, f'["{key}"]', text=label)
        column.prop(thing, "sdfengine_water_side")
        for is_problem, line in advice(thing, context.scene):
            layout.label(text=line, icon="ERROR" if is_problem else "INFO")


def advice(thing, scene):
    """Lines about a source, each with whether it is a problem. Short, because labels don't wrap."""
    cell = cell_size(scene)
    flow = float(thing.get("water_source", USUAL_FLOW))
    least = least_flow(cell)
    if flow < least:
        yield True, f"Will only drip with {cell:.2g} m cells"
        yield True, f"Use at least {least:.0f} l/min,"
        yield True, "or a smaller Water Cell Size"
    else:
        yield False, f"Water cells: {cell:.2g} m"


CLASSES = (SDFIFY_OT_fluid, SDFIFY_OT_water_source, SDFIFY_OT_water_remover, SDFIFY_OT_no_water, SDFIFY_PT_water)


def register():
    bpy.types.Object.sdfengine_water_side = side_field()
    for one in CLASSES:
        bpy.utils.register_class(one)


def unregister():
    for one in reversed(CLASSES):
        bpy.utils.unregister_class(one)
    del bpy.types.Object.sdfengine_water_side
