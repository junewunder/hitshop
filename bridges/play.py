"""Drive Workshop characters in a fresh local Play in Editor session."""

import json
import re
import sys
import tempfile
import time
from contextlib import ExitStack
from pathlib import Path

import unreal as ue


# The CPU hook only writes controller values. Game logic consumes presses,
# selects the attack and resolves interactions as usual.
DRIVER = """
do
    local inputs = {CARDS}
    function CLASS:ShouldCpuRecover() return true end
    function CLASS:UpdateCpuInputsRecovery()
        local tick = self:GetGameplaySession():GetGameplayFrame() - ORIGIN + 1
        local pad, x, y = self.InputHistory, 0, 0
        for i = 0, MAX_ACTION do pad:SetActionDown(i, false) end
        for _, c in ipairs(inputs[self:GetPlayerIndex() + 1] or {}) do
            if tick >= c[1] and tick <= c[2] then
                for _, button in ipairs(c[3]) do pad:SetActionDown(button, true) end
                if c[4] then x, y = c[4]/127, c[5]/127 end
            end
        end
        pad:SetJoystickPosition(Vector2D.new(x, y))
    end
end
"""


def driver(play):
    actions = ue.RivalsBufferedInputAction
    maximum = max(getattr(actions, k).value for k in dir(actions) if k.isupper())
    controllers = []
    for player in play["players"]:
        rows = []
        for card in player["cards"]:
            buttons = ",".join(str(getattr(actions, key).value) for key in card["buttons"])
            stick = card["stick"]
            xy = ",%d,%d" % tuple(stick) if stick else ""
            rows.append("{%d,%d,{%s}%s}" % (card["first"], card["last"], buttons, xy))
        controllers.append("{" + ",".join(rows) + "}")
    return (DRIVER.replace("CARDS", ",".join(controllers)).replace("ORIGIN", str(int(play["origin"])))
            .replace("MAX_ACTION", str(maximum)))


def override(stack, obj, name, value):
    # Never dirty the package, and restore the original class default even
    # if a capture fails. Containers returned by get_editor_property are views.
    quiet = ue.PropertyAccessChangeNotifyMode.NEVER
    previous = obj.get_editor_property(name)
    if isinstance(previous, ue.Array):
        previous = list(previous)
    stack.callback(obj.set_editor_property, name, previous, quiet)
    obj.set_editor_property(name, value, quiet)


def prepare(stack, play):
    settings = ue.find_object(None, "/Script/Rivals2.Default__RivalsDeveloperSettings")
    root = Path(ue.Paths.convert_relative_path_to_full(ue.Paths.project_content_dir())) / "ModContent"
    hook = driver(play)
    palettes, staged = [], set()
    for p in play["players"]:
        palette = ue.EquipmentAssetRef()
        palette.import_text('(AssetName="' + p["palette"] + '")')
        palettes.append(palette)
        if p["data"] in staged:
            continue
        staged.add(p["data"])
        data = ue.get_default_object(ue.load_asset(p["data"]).generated_class())
        name = str(data.lua_metatable_name)
        source = root / str(data.lua_script_path)
        scripts = root / p["mod"] / "Scripts"
        if not (re.fullmatch(r"[A-Za-z_]\w*", name) and source.resolve().is_relative_to(scripts.resolve())
                and source.suffix.lower() == ".lua"):
            raise RuntimeError("Expected a Workshop Lua character under the selected mod's Scripts folder")
        with tempfile.NamedTemporaryFile(dir=scripts, prefix="Hitshop_", suffix=".lua", delete=False) as file:
            copy = Path(file.name)
            stack.callback(copy.unlink, missing_ok=True)
            file.write(source.read_bytes())
            file.write(hook.replace("CLASS", name).encode())
        override(stack, data, "lua_script_path", copy.relative_to(root).as_posix())
    override(stack, settings, "PaletteChoices", palettes)
    override(stack, settings, "CpuLevel", [0] * len(palettes))


def value(obj, key):
    return obj.get_editor_property(key).get_editor_property("value")


def sample(e):
    pos, vel = e.get_actor_location(), value(e, "velocity")
    return dict(state=ue.RivalsCharacterState.cast(value(e, "state")).name,
                attack=ue.RivalsCharacterAttack.cast(value(e.hit_data, "attack")).name,
                state_frame=value(e, "state_timer"), window=value(e, "window"),
                window_frame=value(e, "window_timer"), grounded=value(e, "grounded"),
                facing=value(e, "facing_direction"), hitpause=value(e, "hitpause_remaining"),
                damage=value(e.hit_data, "damage"), hitstun=value(e.hit_data, "hitstun_duration"),
                shield=value(e, "shield_hp"), clip_frame=round(value(e, "animation_pos") * 60, 4),
                x=round(pos.x, 4), z=round(pos.z, 4), vx=round(vel.x, 4), vz=round(vel.y, 4))


def screenshot(world, entities, options, folder, frame):
    """Keep the simulation on this tick while Unreal writes the viewport."""
    path = folder / "stills"
    path.mkdir(exist_ok=True)
    target = path / f"{frame:03}.png"
    if any(k in target.as_posix() for k in ('"', '|', '\n', '\r')):
        raise RuntimeError("Unsupported screenshot path")
    with ExitStack() as stack:
        if options["hitboxes"] != options["hurtboxes"]:
            # Switching to the server at the end of the countdown replaces
            # the renderers. Look them up again by entity index.
            actors = {a.entity_renderer_component.entity_index: a for a in
                      ue.GameplayStatics.get_all_actors_of_class(world, ue.RivalsCharacterRenderer)}
            for entity in entities:
                actor = actors[entity.get_component_by_class(ue.SnapNetEntityComponent).entity_index]
                # Rivals allocates one component per body definition first,
                # then the active attack pool. Ignore unrelated actor meshes.
                meshes = [c for c in actor.get_components_by_class(ue.PoseableMeshComponent)
                          if c.get_outer() == actor.hurtbox_renderer_component]
                bodies = len(entity.hurtbox_definitions)
                slots = sorted((int(c.get_name().rsplit("_", 1)[1]), c) for c in meshes)
                if len(slots) < bodies or [i for i, _ in slots] != list(range(len(slots))):
                    raise RuntimeError("Unrecognized Kit debug mesh layout")
                for i, component in slots:
                    if component.is_visible() and (i < bodies) == options["hitboxes"]:
                        stack.callback(component.set_hidden_in_game, False, False)
                        component.set_hidden_in_game(True, False)
        yield
        ue.SystemLibrary.execute_console_command(world, f'Shot filename="{target.as_posix()}"')
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            yield
            for png in path.glob(target.stem + "*.png"):
                if png.stat().st_size and png.read_bytes().endswith(b"IEND\xaeB`\x82"):
                    if png != target:
                        png.rename(target)
                    return
        raise RuntimeError(f"No Kit screenshot on frame {frame}")


def record(folder, request):
    level = ue.get_editor_subsystem(ue.LevelEditorSubsystem)
    editor = ue.get_editor_subsystem(ue.UnrealEditorSubsystem)
    if level.is_in_play_in_editor() or editor.get_game_world():
        raise RuntimeError("Stop Play in Editor before running an input case")
    if editor.get_editor_world().get_name() != "TrainingRoom":
        raise RuntimeError("Open the Training Room in the test Kit before running an input case")
    play = request["play"]
    players, origin, frames = play["players"], play["origin"], request["case"]["frames"]
    options = request["stills"]
    deadline = time.monotonic() + 240 + frames / 15
    source = None
    rows = []
    with ExitStack() as stack:
        prepare(stack, play)
        level.editor_request_begin_play()
        try:
            while True:
                yield
                if time.monotonic() > deadline:
                    raise RuntimeError("Waiting for the local server and the requested Workshop players timed out")
                world = editor.get_game_world()
                if not world:
                    continue
                actors = ue.GameplayStatics.get_all_actors_of_class(world, ue.RivalsCharacterRenderer)
                if len(actors) != len(players):
                    continue
                net = ue.SnapNetSubsystem.get(world)
                if not net.get_server() or not net.get_server().get_simulation():
                    continue
                simulation = net.get_server().get_simulation()
                pairs = [(simulation.get_entity(a.entity_renderer_component.entity_index), a) for a in actors]
                if not all(isinstance(e, ue.RivalsCharacterEntity) for e, _ in pairs):
                    continue
                pairs.sort(key=lambda pair: pair[0].get_component_by_class(ue.SnapNetEntityComponent).get_owner_player_index())
                entities = [e for e, _ in pairs]
                states = ue.GameplayStatics.get_all_actors_of_class(entities[0], ue.RivalsGameStateEntity)
                if len(states) != 1:
                    continue
                state = states[0]
                if value(state.gameplay_session, "gameplay_frame") < 120:
                    continue
                for (_, renderer), p in zip(pairs, players):
                    if not renderer.get_class().get_path_name().startswith("/Game/ModContent/" + p["mod"] + "/"):
                        raise RuntimeError("The Kit loaded a different character")
                break
            # Lua is already loaded for this match. Restore the project
            # before taking any samples, even if the GPU subsequently fails.
            stack.close()
            net.set_single_frame_advance_enabled(True)
            if options["frames"]:
                # Load normally, then show the server during frame advance.
                # Reverting with live renderers can crash the Kit on DX11.
                source = ue.SystemLibrary.get_console_variable_int_value("SnapNet.RenderSource")
                ue.SystemLibrary.execute_console_command(world, "SnapNet.RenderSource 2")
                ue.GameplayStatics.get_game_instance(world).set_debug_draw_hitboxes(
                    options["hitboxes"] or options["hurtboxes"])
            while len(rows) < frames:
                if time.monotonic() > deadline:
                    raise RuntimeError("Timed out advancing the playtest")
                tick = value(state.gameplay_session, "gameplay_frame")
                if tick >= origin and (not rows or tick != rows[-1]["sim_tick"]):
                    if tick != origin + len(rows):
                        raise RuntimeError("Missed server tick " + str(origin + len(rows)))
                    row = dict(frame=len(rows) + 1, sim_tick=tick)
                    for index, entity in enumerate(entities):
                        prefix = f"p{index+1}." if index else ""
                        row.update({prefix + k: v for k, v in sample(entity).items()})
                    rows.append(row)
                    if row["frame"] in options["frames"]:
                        yield from screenshot(world, entities, options, folder, row["frame"])
                        if tick != value(state.gameplay_session, "gameplay_frame"):
                            raise RuntimeError("Simulation advanced during a screenshot")
                if len(rows) < frames:
                    net.request_frame_advance()
                    yield
        finally:
            if level.is_in_play_in_editor():
                level.editor_request_end_play()
                while level.is_in_play_in_editor():
                    yield
            if source is not None:
                ue.SystemLibrary.execute_console_command(editor.get_editor_world(), f"SnapNet.RenderSource {source}")
    (folder / "trace.json").write_bytes((json.dumps(rows, indent=2) + "\n").encode())
    receipt = dict(adapter="workshop-cpu", build=play["build"], players=request["case"]["players"],
                   origin=origin, frames=len(rows), stills=options)
    (folder / "capture.tmp").write_text(json.dumps(receipt), encoding="utf-8")
    (folder / "capture.tmp").replace(folder / "capture.json")


def start(folder):
    task = record(folder, json.loads((folder / "request.json").read_text(encoding="utf-8")))

    def tick(dt):
        try:
            next(task)
            return
        except StopIteration:
            pass
        except Exception as error:
            (folder / "error.txt").write_text(str(error), encoding="utf-8")
        ue.unregister_slate_post_tick_callback(handle)

    handle = ue.register_slate_post_tick_callback(tick)


start(Path(sys.argv[1]))
