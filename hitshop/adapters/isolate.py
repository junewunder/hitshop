"""GPU Niagara preview in a rendering editor. No level or content saves."""

import json
import sys
from pathlib import Path

import unreal as ue


def run(folder):
    rule = json.loads((folder / "request.json").read_text())
    if rule.get("gpu") is not True:
        raise RuntimeError("Use an explicitly verified GPU-only Niagara system")
    system = ue.load_asset(rule["system"])
    if not isinstance(system, ue.NiagaraSystem):
        raise RuntimeError("Not a Niagara system")
    actors = ue.get_editor_subsystem(ue.EditorActorSubsystem)
    world = ue.get_editor_subsystem(ue.UnrealEditorSubsystem).get_editor_world()
    spawned = []

    def spawn(kind, location, rotation=ue.Rotator()):
        actor = actors.spawn_actor_from_class(kind, location, rotation, transient=True)
        spawned.append(actor)
        return actor

    try:
        center = ue.Vector(0, 0, 5000)
        camera = spawn(ue.SceneCapture2D, center + ue.Vector(0, 500, 0), ue.Rotator(0, 0, -90))
        cap = camera.capture_component2d
        cap.projection_type = ue.CameraProjectionMode.ORTHOGRAPHIC
        cap.ortho_width = float(rule.get("width_cm", 240))
        cap.capture_every_frame = False
        cap.capture_on_movement = False
        cap.capture_source = ue.SceneCaptureSource.SCS_SCENE_COLOR_HDR
        cap.primitive_render_mode = ue.SceneCapturePrimitiveRenderMode.PRM_USE_SHOW_ONLY_LIST
        rt = ue.RenderingLibrary.create_render_target2d(
            world, 256, 256, ue.TextureRenderTargetFormat.RTF_RGBA32F, ue.LinearColor(0, 0, 0, 1)
        )
        cap.texture_target = rt

        def save(name):
            cap.capture_scene()
            pixels = ue.RenderingLibrary.read_render_target_raw(world, rt, False)
            if len(pixels) != 65536:
                raise RuntimeError("Rendering unavailable")
            raw = bytearray()
            for px in pixels:
                raw.extend(round(255 * max(0, min(1, v)) ** (1 / 2.2)) for v in (px.r, px.g, px.b))
            (folder / (name + ".rgb")).write_bytes(raw)

        save("background")
        frames = rule["frames"]
        first = frames[0] - (rule.get("mode") == "onset")
        for f in range(first, frames[-1] + 1):
            actor = spawn(ue.NiagaraActor, center)
            comp = actor.niagara_component
            comp.set_auto_activate(False)
            comp.set_asset(system)
            comp.set_custom_time_dilation(0)
            comp.activate(True)
            comp.advance_simulation(f + 1, 1 / 60)
            cap.clear_show_only_components()
            cap.show_only_actor_components(actor, False)
            save(f"{f:04d}")
            actors.destroy_actor(actor)
            spawned.remove(actor)
        (folder / "isolate.json").write_text(
            json.dumps(dict(system=rule["system"], fps=60, width_cm=cap.ortho_width))
        )
    finally:
        for actor in reversed(spawned):
            actors.destroy_actor(actor)


run(Path(sys.argv[1]))
