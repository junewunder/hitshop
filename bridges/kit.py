"""Unreal Python entry point. Only creates transient imports in a fresh namespace."""

import json
import sys
from pathlib import Path

import unreal as ue


def properties(obj, **values):
    for key, value in values.items():
        obj.set_editor_property(key, value)
    return obj


def load_fbx(dest, path, kind, skeleton=None):
    is_mesh = skeleton is None
    types = ue.FBXImportType
    settings = properties(
        ue.FbxImportUI(),
        automated_import_should_detect_type=False,
        mesh_type_to_import=types.FBXIT_SKELETAL_MESH if is_mesh else types.FBXIT_ANIMATION,
        import_as_skeletal=True,
        import_mesh=is_mesh,
        import_animations=not is_mesh,
        import_textures=False,
        import_materials=False,
        create_physics_asset=False,
    )
    if skeleton:
        settings.set_editor_property("skeleton", skeleton)
        properties(
            settings.get_editor_property("anim_sequence_import_data"),
            custom_sample_rate=60,
            use_default_sample_rate=False,
            import_bone_tracks=True,
            animation_length=ue.FBXAnimationLengthImportType.FBXALIT_EXPORTED_TIME,
        )
    task = properties(
        ue.AssetImportTask(),
        automated=True,
        replace_existing=False,
        save=False,
        destination_path=dest,
        filename=str(path),
        options=settings,
    )
    ue.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])
    assets = [ue.load_asset(p) for p in task.imported_object_paths]
    matches = [obj for obj in assets if isinstance(obj, kind)]
    if len(matches) != 1:
        raise RuntimeError(f"Expected one {kind} from {path}, got {assets}")
    return matches[0]


def run(folder):
    dest = json.loads((folder / "request.json").read_text(encoding="utf-8"))["namespace"]
    mesh = load_fbx(dest, folder / "mesh.fbx", ue.SkeletalMesh)
    skeleton = mesh.get_editor_property("skeleton")
    pose = ue.AnimPoseExtensions.get_reference_pose(skeleton)
    names = [str(n) for n in ue.AnimPoseExtensions.get_bone_names(pose)]
    clip = load_fbx(dest, folder / "clip.fbx", ue.AnimSequence, skeleton)
    ticks = ue.AnimationLibrary.get_num_frames(clip)
    seconds = clip.get_play_length()
    samples = []
    poses = ue.AnimPoseExtensions
    for f in range(ticks + 1):
        sample = poses.get_anim_pose_at_frame(clip, f, ue.AnimPoseEvaluationOptions())
        row = {}
        for bone in names:
            v = poses.get_bone_pose(sample, bone, ue.AnimPoseSpaces.WORLD).translation
            row[bone] = [v.x, v.y, v.z]
        samples.append(row)
    return dict(
        samples=samples,
        bones=names,
        intervals=ticks,
        seconds=seconds,
        namespace=dest,
    )


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    (folder / "kit.json").write_text(json.dumps(run(folder), indent=2))
