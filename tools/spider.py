"""The spiderCreature for scripts that make scenes. She comes straight from DungeonBuilder, so this needs Blender's
module: pip install bpy
"""


def make_her(path, neck_pieces, neck_length):
    """Has DungeonBuilder make her, and writes her to a GLB file."""
    import bpy
    for thing in list(bpy.data.objects):
        bpy.data.objects.remove(thing)
    import dungeon_builder
    dungeon_builder.register()
    assert bpy.ops.dungeon.enemy() == {"FINISHED"}
    root = dungeon_builder.enemy_root(bpy.context.object)
    root.dungeon_enemy.neck_pieces = neck_pieces
    root.dungeon_enemy.neck = neck_length
    dungeon_builder.update_enemies()
    assert bpy.ops.dungeon.export_enemy(filepath=str(path)) == {"FINISHED"}
