"""Blender-only bridge. Rust compares the source and reimported poses."""

import json
import sys
from pathlib import Path

import bpy

request = json.loads(Path(sys.argv[-1]).read_text(encoding="utf8"))
out = Path(request["out"])
ops = bpy.ops


def reset():
    ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps = 60
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.scale_length = 0.01
    return scene


def sample(scene, arm, start, end):
    rows = []
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        pose = {}
        for bone in arm.pose.bones:
            mat = arm.matrix_world @ bone.matrix
            pose[bone.name] = [list(mat.translation), list(mat.to_quaternion())]
        rows.append(pose)
    return rows


def geometry(scene, meshes, start, end):
    deps = bpy.context.evaluated_depsgraph_get()
    with (out / "preview.jsonl").open("w") as fp:
        for frame in sorted({start, (start + end) // 2, end}):
            scene.frame_set(frame)
            polygons = []
            for i, obj in enumerate(meshes):
                evaluated = obj.evaluated_get(deps)
                data = evaluated.to_mesh()
                points = [list(evaluated.matrix_world @ v.co) for v in data.vertices]
                for face in data.polygons:
                    polygons.append([i, [points[k] for k in face.vertices]])
                evaluated.to_mesh_clear()
            fp.write(json.dumps(polygons) + "\n")


def export(cfg):
    if cfg["source"].lower().endswith(".blend"):
        ops.wm.open_mainfile(filepath=cfg["source"], load_ui=False, use_scripts=False)
        scene = bpy.context.scene
    else:
        scene = reset()
        ops.import_scene.gltf(filepath=cfg["source"])
    arm = bpy.data.objects[cfg["armature"]]
    group = bpy.data.collections[cfg["collection"]] if "collection" in cfg else scene.collection
    meshes = [o for o in group.all_objects if o.type == "MESH" and o.find_armature() == arm]
    arm.animation_data_create()
    act = bpy.data.actions[cfg["action"]]
    arm.animation_data.action = act
    start, end = map(int, act.frame_range)
    scene.frame_start, scene.frame_end = start, end
    source = dict(
        blender=bpy.app.version_string,
        fps=scene.render.fps / scene.render.fps_base,
        scale=scene.unit_settings.scale_length * 100,
        roots=[b.name for b in arm.data.bones if b.parent is None],
        weights={
            obj.name: sum(
                not any(g.weight > 0 and obj.vertex_groups[g.group].name in arm.data.bones
                        for g in vertex.groups)
                for vertex in obj.data.vertices
            ) for obj in meshes
        },
        poses=sample(scene, arm, start, end),
    )
    (out / "source.json").write_text(json.dumps(source))
    geometry(scene, meshes, start, end)
    scene.frame_set(start)
    ops.object.select_all(action="DESELECT")
    for obj in [arm, *meshes]:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = arm
    for name in ("mesh", "clip"):
        ops.export_scene.fbx(
            filepath=str(out / (name + ".fbx")),
            use_selection=True,
            object_types={"ARMATURE", "MESH"} if name == "mesh" else {"ARMATURE"},
            add_leaf_bones=False,
            bake_anim=name == "clip",
            bake_anim_use_all_actions=False,
            bake_anim_use_nla_strips=False,
            bake_anim_simplify_factor=0,
            path_mode="STRIP",
            axis_forward="-Y",
            axis_up="Z",
        )
    scene = reset()
    ops.import_scene.fbx(filepath=str(out / "mesh.fbx"))
    skins = [o.name for o in scene.objects if o.type == "MESH" and o.find_armature()]
    scene = reset()
    ops.import_scene.fbx(filepath=str(out / "clip.fbx"), anim_offset=1)
    arm = next(o for o in scene.objects if o.type == "ARMATURE")
    lo, hi = arm.animation_data.action.frame_range
    # Blender connects coincident joints on import, suppressing translations.
    bpy.context.view_layer.objects.active = arm
    ops.object.mode_set(mode="EDIT")
    for bone in arm.data.edit_bones:
        bone.use_connect = False
    ops.object.mode_set(mode="OBJECT")
    result = dict(skins=skins, poses=sample(scene, arm, round(lo), round(hi)))
    (out / "reimport.json").write_text(json.dumps(result))


export(request["rig"])
