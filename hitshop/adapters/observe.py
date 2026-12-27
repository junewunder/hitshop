"""Record reflected character fields during an existing Play in Editor session."""

import json
import re
import sys
from pathlib import Path

import unreal as ue


def start(folder):
    request = json.loads((folder / "request.json").read_text())
    config = request["observe"]

    def world(o):
        m = re.search(r"UEDPIE_(\d+)_", o.get_path_name())
        return int(m[1]) if m else -1

    sessions = [s for s in ue.ObjectIterator(ue.RivalsGameStateEntity) if world(s) >= 0]
    if not sessions:
        raise RuntimeError("Start Play in Editor first")
    server = max(sessions, key=world)
    players = [p for p in ue.ObjectIterator(ue.RivalsCharacterEntity) if world(p) == world(server)]
    if not 1 <= len(config["players"]) <= 3 or len(set(config["players"])) != len(
        config["players"]
    ):
        raise ValueError("Name one to three distinct players")
    chosen = []
    for label in config["players"]:
        matches = [
            p for p in players if str(p.get_editor_property("last_applied_character_name")) == label
        ]
        if len(matches) != 1:
            raise RuntimeError("Expected one player named " + label)
        chosen.append(matches[0])

    def value(obj, key):
        return obj.get_editor_property(key).get_editor_property("value")

    def tick_number():
        return int(value(server.get_editor_property("gameplay_session"), "gameplay_frame"))

    origin = tick_number() + config.get("lead", 120)
    buffer = []

    def sample(dt):
        try:
            tick = tick_number()
            f = tick - origin + 1
            if f < 1 or buffer and f == buffer[-1]["frame"]:
                return
            if f <= request["case"]["frames"]:
                row = dict(frame=f, sim_tick=tick)
                for i, player in enumerate(chosen):
                    pos = player.get_actor_location()
                    v = value(player, "velocity")
                    props = dict(
                        state=str(value(player, "state")),
                        attack=str(value(player.get_editor_property("hit_data"), "attack")),
                        shield=float(value(player, "shield_hp")),
                        window=int(value(player, "window")),
                        clip_frame=float(value(player, "animation_pos")) * 60,
                        clip=value(player, "frame_start_animation")
                        .export_text()
                        .rsplit(".", 1)[-1],
                        hurtbox=str(value(player, "global_hurtbox_state")),
                        grounded=bool(value(player, "grounded")),
                        facing=int(value(player, "facing_direction")),
                        x=pos.x,
                        z=pos.z,
                        vx=v.x,
                        vz=v.y,
                        hitpause=int(value(player, "hitpause_remaining")),
                    )
                    row.update({("" if i == 0 else f"p{i + 1}.") + k: x for k, x in props.items()})
                buffer.append(row)
            if f >= request["case"]["frames"]:
                ue.unregister_slate_post_tick_callback(handle)
                (folder / "trace.json").write_text(json.dumps(buffer))
                (folder / "capture.tmp").write_text(
                    json.dumps(
                        dict(
                            adapter="manual-pie",
                            build=config["build"],
                            origin=origin,
                            players=config["players"],
                        )
                    )
                )
                (folder / "capture.tmp").replace(folder / "capture.json")
        except Exception as e:
            ue.unregister_slate_post_tick_callback(handle)
            (folder / "error.txt").write_text(str(e))

    handle = ue.register_slate_post_tick_callback(sample)
    print("Hitshop recording starts on simulation tick", origin)


start(Path(sys.argv[1]))
