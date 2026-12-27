"""Translate authored controller input into a TASMaster script for manual playback."""

from .core import case, check, output, write

BUTTONS = {
    "attack": "A",
    "strong": "B",
    "jump": "Y",
    "special": "X",
    "grab": "RB",
    "parry": "LB",
    "shield": "LT",
}


def script(c, palettes, start):
    check(
        1 <= len(palettes) <= 3 and all(p.strip() for p in palettes),
        "give one to three palette IDs in player order",
    )
    check(start >= 0, "negative start frame")
    lanes = [
        dict(palette={"assetName": p}, control="TAS", cpuLevel=1, bMuted=False, inputs=[])
        for p in palettes
    ]
    for row in c.get("input", []):
        index = row.get("player", 1) - 1
        check(index < len(lanes), f"missing palette for player {index + 1}")
        cards = lanes[index]["inputs"]
        tick = start + row["frame"] - 1
        if cards:
            check(
                cards[-1]["startFrame"] + cards[-1]["holdFrames"] <= tick,
                "split overlapping holds into consecutive combined inputs",
            )
        buttons = [BUTTONS.get(b, b) for b in row.get("buttons", [])]
        check(set(buttons) <= set(BUTTONS.values()), "unknown button")
        entry = dict(
            startFrame=tick,
            kind="Hold",
            holdFrames=row.get("hold", 1),
            buttons=[b for b in buttons if b != "LT"],
            note="",
        )
        if "LT" in buttons:
            entry["leftTrigger"] = 1.0
        if "stick" in row:
            x, y = row["stick"]
            entry.update(bLeftStick=True, leftStick={"x": x, "y": y})
        check(buttons or "stick" in row, "empty input")
        cards.append(entry)
    for i, lane in enumerate(lanes):
        check(lane["inputs"], f"no input for player {i + 1}")
    setup = dict(
        map="/Game/Maps/GameplayLevels/DebugRoom/DebugRoom.DebugRoom",
        mode="Versus",
        stocks=3,
        bDoubles=False,
        bTeamAttack=True,
    )
    return dict(version=1, setup=setup, players=lanes)


def export(path, palettes, start):
    data = script(case(path), palettes, start)
    dest = output("inputs") / (path.stem + ".tas.json")
    write(dest, data)
    return dict(status="ready", script=str(dest))
