"""Runs inside Blender with --disable-autoexec."""

import json
import math
import sys
from pathlib import Path

import bpy

request = json.loads(Path(sys.argv[-1]).read_text())
out = Path(request["out"])
scene = bpy.context.scene
ops = bpy.ops


def reset():
    ops.wm.read_factory_settings(use_empty=True)
    global scene
    scene = bpy.context.scene
    scene.render.fps = 60
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.scale_length = 0.01


def sample(arm, start, count):
    result = []
    for f in range(start, start + count):
        scene.frame_set(f)
        result.append({b.name: arm.matrix_world @ b.matrix for b in arm.pose.bones})
    return result


def export():
    cfg = request["rig"]
    if cfg["source"].lower().endswith(".blend"):
        ops.wm.open_mainfile(filepath=cfg["source"], load_ui=False, use_scripts=False)
        global scene
        scene = bpy.context.scene
    else:
        reset()
        ops.import_scene.gltf(filepath=cfg["source"])
    arm = bpy.data.objects[cfg["armature"]]
    group = bpy.data.collections[cfg["collection"]] if "collection" in cfg else scene.collection
    meshes = [o for o in group.all_objects if o.type == "MESH" and o.find_armature() == arm]
    if not meshes or sum(b.parent is None for b in arm.data.bones) != 1:
        raise ValueError("Need skinned meshes and one root")
    if any(b not in arm.data.bones for b in cfg.get("required", [])):
        raise ValueError("Missing required bone")
    for obj in meshes:
        if not all(
            any(
                g.weight > 0 and obj.vertex_groups[g.group].name in arm.data.bones for g in v.groups
            )
            for v in obj.data.vertices
        ):
            raise ValueError("Unweighted vertices on " + obj.name)
    if not math.isclose(scene.render.fps / scene.render.fps_base, 60):
        raise ValueError("Source must be sampled at 60 Hz")
    arm.animation_data_create()
    act = bpy.data.actions[cfg["action"]]
    arm.animation_data.action = act
    start, end = map(int, act.frame_range)
    count = end - start + 1
    if count < 2:
        raise ValueError("Need at least two action samples")
    scene.frame_start, scene.frame_end = start, end
    truth = sample(arm, start, count)
    scene.frame_set(start)
    # Export a projection of the evaluated, skinned geometry for a quick offline preview.
    deps = bpy.context.evaluated_depsgraph_get()
    with (out / "preview.jsonl").open("w") as fp:
        for frame in sorted({start, (start + end) // 2, end}):
            scene.frame_set(frame)
            polygons = []
            for i, obj in enumerate(meshes):
                evaluated = obj.evaluated_get(deps)
                data = evaluated.to_mesh()
                points = [evaluated.matrix_world @ v.co for v in data.vertices]
                for face in data.polygons:
                    pts = [points[k] for k in face.vertices]
                    polygons.append(
                        (sum(v.y for v in pts) / len(pts), i, [[v.x, v.z] for v in pts])
                    )
                evaluated.to_mesh_clear()
            fp.write(json.dumps(sorted(polygons, reverse=True)) + "\n")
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
    source_scale = scene.unit_settings.scale_length * 100
    reset()
    ops.import_scene.fbx(filepath=str(out / "mesh.fbx"))
    if not any(o.type == "MESH" and o.find_armature() for o in scene.objects):
        raise ValueError("FBX lost skin binding")
    reset()
    ops.import_scene.fbx(filepath=str(out / "clip.fbx"), anim_offset=1)
    arm = next(o for o in scene.objects if o.type == "ARMATURE")
    lo, hi = arm.animation_data.action.frame_range
    if round(hi - lo) + 1 != count:
        raise ValueError(f"Changed clip length: {lo}..{hi}, expected {count}")
    # FBX import connects coincident joints, which suppresses animated translations.
    bpy.context.view_layer.objects.active = arm
    ops.object.mode_set(mode="EDIT")
    for b in arm.data.edit_bones:
        b.use_connect = False
    ops.object.mode_set(mode="OBJECT")
    actual = sample(arm, round(lo), count)
    worst = (0, "", 0)
    rotation = (0, "", 0)
    for f, (a, b) in enumerate(zip(truth, actual), 1):
        if a.keys() != b.keys():
            raise ValueError("Bone names changed")
        for bone in a:
            error = (a[bone].translation * source_scale - b[bone].translation).length
            worst = max(worst, (error, bone, f))
            angle = math.degrees(
                a[bone].to_quaternion().rotation_difference(b[bone].to_quaternion()).angle
            )
            rotation = max(rotation, (min(angle, 360 - angle), bone, f))
    positions = [
        {name: list(mat.translation * source_scale) for name, mat in row.items()} for row in truth
    ]
    report = dict(
        positions=positions,
        frames=count,
        fps=60,
        bones=list(truth[0]),
        worst_cm=worst,
        worst_degrees=rotation,
        blender=bpy.app.version_string,
    )
    (out / "rig.json").write_text(json.dumps(report, indent=2))
    if worst[0] > cfg.get("cm", 0.1) or rotation[0] > cfg.get("degrees", 1):
        raise ValueError(str(report))


export()
