"""Orthographic readbacks in a rendering editor. No level or content saves."""

import json
from array import array
import sys
from pathlib import Path

import unreal as ue


def attack_data(path):
    """Read the authored windows and attachment points. Rust judges the route."""
    data = ue.get_default_object(ue.load_asset(path).generated_class())
    windows = []
    for window in data.get_editor_property("windows"):
        get = window.get_editor_property
        boxes = []
        for box in get("hitbox_windows"):
            field = box.get_editor_property
            boxes.append(dict(name=str(field("hitbox_name")), start=field("start_frame"),
                              length=field("length_in_frames")))
        windows.append(dict(key=str(get("string_table_key")), length=get("window_length_frames"),
                            start=get("animation_start_frame"), span=get("animation_length_frames"),
                            next=str(get("next_window_string_table_key")), boxes=boxes))
    properties = {str(row.name): row.advanced_on_hit_properties
                  for row in data.get_editor_property("hitbox_on_hit_properties")}
    shapes = []
    for shape in data.get_editor_property("hitbox_attributes"):
        get = shape.get_editor_property
        offset = get("offset")
        on_hit = properties.get(str(get("on_hit_properties_name")))
        shapes.append(dict(name=str(get("name")), bone=str(get("bone_name")), radius=get("radius"),
                           interpolation=get("initial_interpolation_mode").name,
                           current_frame=get("use_current_frame_for_interpolation"),
                           hit_response=get("hit_response").name,
                           special_effect=on_hit.special_effect.name if on_hit else "NONE",
                           projectile_interaction=on_hit.projectile_interaction.name if on_hit else "DEFAULT",
                           offset=[offset.x, offset.y, offset.z], offset_bone=str(get("offset_bone_name"))))
    return data, dict(windows=windows, shapes=shapes, positions={})


def check_pair(mesh, clip, last):
    if not isinstance(mesh, ue.SkeletalMesh) or not isinstance(clip, ue.AnimSequence):
        raise RuntimeError("Choose a skeletal mesh and an animation")
    if mesh.get_editor_property("skeleton") != clip.get_editor_property("skeleton"):
        raise RuntimeError("Animation uses a different skeleton")
    if last > round(clip.get_play_length() * 60):
        raise RuntimeError("Frame outside the animation")


def run(folder):
    rule = json.loads((folder / "request.json").read_text(encoding="utf-8"))
    system = preview = flipbook = layer = None
    first, last = rule["first_frame"], rule["last_frame"]
    width = height = 256
    x = z = 0
    if rule.get("kind") == "pose":
        width, height = 512, 320
        x, z = rule["center_cm"]
        data, preview = attack_data(rule["attack"])
        if rule.get("flipbook"):
            flipbook = ue.load_asset(rule["flipbook"])
            if not isinstance(flipbook, ue.PaperFlipbook):
                raise RuntimeError("Choose a Paper2D flipbook")
            last = flipbook.get_num_frames() - 1
            if not 0 <= last <= 600:
                raise RuntimeError("Invalid flipbook frame count")
            preview["clip"] = flipbook.get_name()
        else:
            mesh = ue.load_asset(rule["mesh"])
            clip = data.get_editor_property(rule["slot"])
            check_pair(mesh, clip, last)
            preview["clip"] = clip.get_name()
            preview["frames"] = ue.AnimationLibrary.get_num_frames(clip)
            preview["seconds"] = clip.get_play_length()
            if rule.get("layer_mesh"):
                layer = ue.load_asset(rule["layer_mesh"])
                layer_clip = ue.load_asset(rule["layer_animation"])
                check_pair(layer, layer_clip, last)
    elif rule.get("system"):
        if rule.get("gpu") is not True:
            raise RuntimeError("Use an explicitly verified GPU-only Niagara system")
        system = ue.load_asset(rule["system"])
        if not isinstance(system, ue.NiagaraSystem):
            raise RuntimeError("Not a Niagara system")
    else:
        mesh = ue.load_asset(rule["mesh"])
        clip = ue.load_asset(rule["animation"])
        check_pair(mesh, clip, last)
    actors = ue.get_editor_subsystem(ue.EditorActorSubsystem)
    world = ue.get_editor_subsystem(ue.UnrealEditorSubsystem).get_editor_world()
    spawned = []

    def spawn(kind, location, rotation=ue.Rotator()):
        actor = actors.spawn_actor_from_class(kind, location, rotation, transient=True)
        spawned.append(actor)
        return actor

    try:
        center = ue.Vector(0, 0, 5000)
        camera = spawn(ue.SceneCapture2D, center + ue.Vector(x, 500, z), ue.Rotator(0, 0, -90))
        cap = camera.capture_component2d
        cap.projection_type = ue.CameraProjectionMode.ORTHOGRAPHIC
        cap.ortho_width = float(rule.get("width_cm", 240))
        cap.capture_every_frame = False
        cap.capture_on_movement = False
        cap.capture_source = ue.SceneCaptureSource.SCS_SCENE_COLOR_HDR
        cap.primitive_render_mode = ue.SceneCapturePrimitiveRenderMode.PRM_USE_SHOW_ONLY_LIST
        rt = ue.RenderingLibrary.create_render_target2d(
            world, width, height, ue.TextureRenderTargetFormat.RTF_RGBA32F, ue.LinearColor(0, 0, 0, 1)
        )
        cap.texture_target = rt

        def save(name):
            cap.capture_scene()
            pixels = ue.RenderingLibrary.read_render_target_raw(world, rt, False)
            if len(pixels) != width * height:
                raise RuntimeError("Rendering unavailable")
            # SceneColor HDR stores inverse opacity in A. Keep that channel
            # for the measured backdrop without changing effect readbacks.
            if preview:
                raw = array("f", (v for px in pixels for v in (px.r, px.g, px.b, px.a)))
            else:
                raw = array("f", (v for px in pixels for v in (px.r, px.g, px.b)))
            if sys.byteorder != "little":
                raw.byteswap()
            (folder / (name + ".f32")).write_bytes(raw.tobytes())

        def clear():
            for actor in reversed(spawned):
                actors.destroy_actor(actor)
            spawned.clear()

        def skeletal(asset, animation, frame):
            actor = spawn(ue.SkeletalMeshActor, center)
            comp = actor.skeletal_mesh_component
            comp.set_skinned_asset_and_update(asset)
            comp.set_update_animation_in_editor(True)
            comp.set_editor_property("bounds_scale", 100.0)
            comp.override_animation_data(animation, False, False, frame / 60, 0.0)
            return actor

        state = {"frame": first, "wait": 3, "actor": None, "layer": None, "active": {}, "warming": True}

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
                        if preview and not flipbook:
                            comp = state["actor"].skeletal_mesh_component
                            joints = {}
                            for shape in preview["shapes"]:
                                bone = shape["bone"]
                                if bone != "None" and comp.does_socket_exist(bone):
                                    point = comp.get_socket_location(bone) - center
                                    joints[bone] = [point.x, point.z]
                            preview["positions"][f] = joints
                        if layer:
                            cap.clear_show_only_components()
                            cap.show_only_actor_components(state["layer"], False)
                            save(f"layer-{f:04d}")
                    for actor in (state["actor"], state["layer"]):
                        if actor:
                            actors.destroy_actor(actor)
                            spawned.remove(actor)
                    if state["warming"]:
                        state["warming"] = False
                    else:
                        f += 1
                    state["frame"] = f
                if f > last:
                    result = dict(
                        system=rule.get("system"),
                        mesh=rule.get("mesh"),
                        animation=rule.get("animation"),
                        fps=60,
                        width_cm=cap.ortho_width,
                        active=state["active"],
                    )
                    if preview:
                        result["preview"] = preview
                    clear()
                    (folder / "isolate.tmp").write_text(json.dumps(result))
                    (folder / "isolate.tmp").replace(folder / "isolate.json")
                    ue.unregister_slate_post_tick_callback(handle)
                    return
                if system:
                    actor = spawn(ue.NiagaraActor, center)
                    comp = actor.niagara_component
                    comp.set_asset(system)
                    comp.set_age_update_mode(ue.NiagaraAgeUpdateMode.TICK_DELTA_TIME)
                    comp.set_custom_time_dilation(0)
                    comp.activate(True)
                    comp.advance_simulation(f + 1, 1 / 60)
                    state["active"][f] = comp.is_active()
                elif flipbook:
                    actor = spawn(ue.PaperFlipbookActor, center)
                    actor.set_actor_scale3d(ue.Vector(*([rule["scale"]] * 3)))
                    comp = actor.render_component
                    comp.set_flipbook(flipbook)
                    comp.stop()
                    # Sampling a key boundary can return the preceding sprite.
                    comp.set_playback_position((f + 0.5) / flipbook.frames_per_second, False)
                    state["active"][f] = True
                else:
                    actor = skeletal(mesh, clip, f)
                    state["active"][f] = True
                state["actor"] = actor
                cap.clear_show_only_components()
                cap.show_only_actor_components(actor, False)
                if layer:
                    state["layer"] = skeletal(layer, layer_clip, f)
                    cap.show_only_actor_components(state["layer"], False)
                state["wait"] = 15 if state["warming"] else 3
            except Exception as e:
                ue.unregister_slate_post_tick_callback(handle)
                clear()
                (folder / "error.txt").write_text(str(e), encoding="utf-8")

        handle = ue.register_slate_post_tick_callback(tick)
    except Exception:
        for actor in reversed(spawned):
            actors.destroy_actor(actor)
        raise


directory = Path(sys.argv[1])
try:
    run(directory)
except Exception as error:
    (directory / "error.txt").write_text(str(error), encoding="utf-8")
    raise
