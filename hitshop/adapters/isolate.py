"""Effect preview in a rendering editor. No level or content saves."""

import json
import sys
from pathlib import Path

import unreal as ue


def run(folder):
    rule = json.loads((folder / "request.json").read_text())
    system = None
    if rule.get("system"):
        if rule.get("gpu") is not True:
            raise RuntimeError("Use an explicitly verified GPU-only Niagara system")
        system = ue.load_asset(rule["system"])
        if not isinstance(system, ue.NiagaraSystem):
            raise RuntimeError("Not a Niagara system")
    else:
        mesh = ue.load_asset(rule["mesh"])
        clip = ue.load_asset(rule["animation"])
        if not isinstance(mesh, ue.SkeletalMesh) or not isinstance(clip, ue.AnimSequence):
            raise RuntimeError("Choose a skeletal mesh and an animation")
        if mesh.get_editor_property("skeleton") != clip.get_editor_property("skeleton"):
            raise RuntimeError("Animation uses a different skeleton")
        if rule["frames"][-1] > round(clip.get_play_length() * 60):
            raise RuntimeError("Frame outside the animation")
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

        def clear():
            for actor in reversed(spawned):
                actors.destroy_actor(actor)
            spawned.clear()

        frames = rule["frames"]
        first = frames[0] - (rule.get("mode") == "onset")
        state = {"frame": first, "wait": 3, "actor": None, "active": {}, "warming": True}

        def tick(dt):
            if state["wait"]:
                state["wait"] -= 1
                return
            try:
                f = state["frame"]
                if state["actor"] is None:
                    save("background")
                else:
                    if not state["warming"]:
                        save(f"{f:04d}")
                    actors.destroy_actor(state["actor"])
                    spawned.remove(state["actor"])
                    if state["warming"]:
                        state["warming"] = False
                    else:
                        f += 1
                    state["frame"] = f
                if f > frames[-1]:
                    result = dict(
                        system=rule.get("system"),
                        mesh=rule.get("mesh"),
                        animation=rule.get("animation"),
                        fps=60,
                        width_cm=cap.ortho_width,
                        active=state["active"],
                    )
                    clear()
                    (folder / "isolate.tmp").write_text(json.dumps(result))
                    (folder / "isolate.tmp").replace(folder / "isolate.json")
                    ue.unregister_slate_post_tick_callback(handle)
                    return
                if system:
                    actor = spawn(ue.NiagaraActor, center)
                    state["actor"] = actor
                    comp = actor.niagara_component
                    comp.set_asset(system)
                    comp.set_age_update_mode(ue.NiagaraAgeUpdateMode.TICK_DELTA_TIME)
                    comp.set_custom_time_dilation(0)
                    comp.activate(True)
                    comp.advance_simulation(f + 1, 1 / 60)
                    state["active"][f] = comp.is_active()
                else:
                    actor = spawn(ue.SkeletalMeshActor, center)
                    state["actor"] = actor
                    comp = actor.skeletal_mesh_component
                    comp.set_skinned_asset_and_update(mesh)
                    comp.set_update_animation_in_editor(True)
                    comp.set_editor_property("bounds_scale", 100.0)
                    comp.override_animation_data(clip, False, False, f / 60, 0.0)
                    state["active"][f] = True
                cap.clear_show_only_components()
                cap.show_only_actor_components(actor, False)
                state["wait"] = 15 if state["warming"] else 3
            except Exception as e:
                ue.unregister_slate_post_tick_callback(handle)
                clear()
                (folder / "error.txt").write_text(str(e))

        handle = ue.register_slate_post_tick_callback(tick)
    except Exception:
        for actor in reversed(spawned):
            actors.destroy_actor(actor)
        raise


run(Path(sys.argv[1]))
