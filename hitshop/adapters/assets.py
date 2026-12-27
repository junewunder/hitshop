"""Read attack defaults and physics bodies from installed Workshop assets."""

import json
import re
import sys
from pathlib import Path

import unreal as ue


def physics(asset, path):
    task = ue.AssetExportTask()
    task.object = asset
    task.filename = str(path)
    task.automated = True
    task.prompt = False
    if not ue.Exporter.run_asset_export_task(task):
        raise RuntimeError("Physics export failed")
    bodies = []
    stack = []
    for line in path.read_text(errors="replace").splitlines():
        token = line.strip()
        if token.startswith("Begin Object"):
            stack.append({"shapes": []})
        elif token.startswith("End Object") and stack:
            obj = stack.pop()
            if "bone" in obj:
                bodies.append(obj)
        elif stack and token.startswith("BoneName="):
            stack[-1]["bone"] = token.partition("=")[2].strip('"')
        elif stack and token.startswith("AggGeom="):
            stack[-1]["shapes"] = sorted(set(re.findall(r"(\w+Elems)=\(", token)))
    path.unlink()
    return {"bodies": bodies}


def attack(asset):
    defaults = ue.get_default_object(asset.generated_class())
    clips = {}
    for mode in ("grounded_animation", "aerial_animation"):
        clip = defaults.get_editor_property(mode)
        if clip:
            clips[mode] = dict(
                path=clip.get_path_name(),
                frames=ue.AnimationLibrary.get_num_frames(clip),
                seconds=clip.get_play_length(),
            )
    windows = []
    for w in defaults.get_editor_property("windows"):
        windows.append(
            dict(
                key=str(w.get_editor_property("string_table_key")),
                length=w.get_editor_property("window_length_frames"),
                cancels=[
                    str(c.get_editor_property("window_cancel_type").name)
                    for c in w.get_editor_property("window_cancels")
                ],
            )
        )
    return dict(clips=clips, windows=windows)


def collect(folder):
    id = json.loads((folder / "request.json").read_text())["mod"]
    if not str(id).isdigit():
        raise ValueError("Invalid mod ID")
    root = "/Game/ModContent/" + str(id)
    registry = ue.AssetRegistryHelpers.get_asset_registry()
    rows = {}
    for item in registry.get_assets_by_path(root, recursive=True):
        name = str(item.asset_name)
        if not name.startswith(("ATT_", "HB_")):
            continue
        key = str(item.package_name)
        try:
            asset = ue.load_asset(key)
            if not asset:
                raise RuntimeError("load failed")
            rows[key] = (
                physics(asset, folder / f"body-{len(rows)}.t3d")
                if name.startswith("HB_")
                else attack(asset)
            )
        except Exception as e:
            rows[key] = dict(error=str(e))
    (folder / "assets.json").write_text(json.dumps(rows, indent=2))


collect(Path(sys.argv[1]))
