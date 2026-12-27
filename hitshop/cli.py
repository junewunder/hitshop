"""Local human and automation entry point."""

import argparse
import json
import subprocess
import webbrowser
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

from .build import build, config, editor, exclusive, run
from .core import (
    Blocked,
    affected,
    case,
    check,
    digest,
    output,
    read,
    replay,
    slug,
    sources,
    workspace,
    write,
)
from .history import changes
from .images import compare, lossless, visibility
from .quality import assets, budget, costs, drill
from .tas import export as export_inputs


def command_line():
    p = argparse.ArgumentParser(description="Inspect and test Workshop character projects.")
    p.add_argument("--json", action="store_true", help="print structured results")
    sub = p.add_subparsers(dest="op", required=True)

    def add(name, help):
        return sub.add_parser(name, help=help)

    for op, help in [
        ("compare", "pair two PNG directories"),
        ("strip", "inspect one saved case"),
        ("inspect", "open a generated report"),
    ]:
        q = add(op, help)
        if op == "compare":
            q.add_argument("before", type=Path)
            q.add_argument("after", type=Path)
            q.add_argument("--trace", type=Path)
            q.add_argument("--layer", type=Path)
        if op == "strip":
            q.add_argument("character")
            q.add_argument("move")
        if op == "inspect":
            q.add_argument("report", type=Path)
        q.add_argument("--open", action="store_true")
    add("clip", "encode numbered PNGs and verify every frame").add_argument("images", type=Path)
    add("finish", "judge a manually returned editor capture").add_argument("folder", type=Path)
    q = add("inputs", "save a TASMaster script for manual playback")
    q.add_argument("path", type=Path)
    q.add_argument("palettes", nargs="+")
    q.add_argument("--start", type=int, default=120)
    add("new", "scaffold an empty character").add_argument("character")
    add("budget", "check declared article names and clip counts")
    add("cost", "summarize repeated timing samples").add_argument("path", type=Path)
    q = add("validate", "inspect installed attack and hurtbox assets")
    q.add_argument("character")
    q.add_argument("--saved", type=Path)
    add("list", "show detected characters and cases")
    add("changes", "show changes to tests, expectations and baselines").add_argument(
        "base", nargs="?", default="HEAD"
    )
    add("plan", "find affected characters").add_argument("paths", nargs="+")
    for op, help in [
        ("test", "replay recorded samples"),
        ("drill", "compare incremental and fresh rig readback"),
        ("build", "export and verify FBX"),
        ("sweep", "run all cases from scratch with the configured runtime"),
    ]:
        q = add(op, help)
        q.add_argument("characters", nargs="*")
        q.add_argument("--jobs", type=int, default=1)
        if op == "build":
            q.add_argument("--kit", action="store_true")
            q.add_argument("--force", action="store_true")
        if op == "test":
            q.add_argument("--move")
            q.add_argument("--trace", type=Path)
    q = add("particles", "judge visibility on isolated PNGs")
    q.add_argument("rule", type=Path)
    q.add_argument("images", type=Path)
    for op, help in [
        ("capture", "run one case with a local runtime"),
        ("isolate", "render a single effect"),
        ("export", "build by manifest path"),
        ("sheet", "inspect by case path"),
    ]:
        add(op, help).add_argument("path", type=Path)
    q = add("review", "record an explicit decision on a report")
    q.add_argument("report", type=Path)
    q.add_argument("decision", choices=["approve", "reject", "status"])
    q.add_argument("--note", default="")
    return p


def one_path(path, kind, roster):
    path = path.resolve().relative_to(Path.cwd())
    name = slug(path.parts[1])
    check(name in roster and path.parts[0] == "characters", "unknown character")
    root = Path("characters") / name
    check(
        path == (root / kind / (slug(path.stem) + ".toml") if kind else root / "character.toml"),
        "wrong target",
    )
    check(path.is_file(), f"missing {path}")
    return name, path


def capture(roster, name, path):
    cfg = config()
    if not (cfg.get("runtime") or cfg.get("kit") and "observe" in roster[name]):
        raise Blocked("Configure runtime in .local/config.toml to record fresh samples")
    c = case(path)
    folder = output(name, path.stem)
    inputs = sources(roster, name)
    write(
        folder / "request.json",
        dict(
            character=name,
            move=path.stem,
            case=c,
            inputs=inputs,
            observe=roster[name].get("observe"),
        ),
    )
    if not cfg.get("runtime"):
        editor(folder, "observe")
    else:
        with exclusive(
            Path(cfg["kit"]) / "Project/Saved/Hitshop" if cfg.get("kit") else Path(".local/runtime")
        ):
            run([*cfg["runtime"], str(folder.resolve())], folder, "runtime")
    return finish_capture(roster, name, path, folder, inputs)


def finish_capture(roster, name, path, folder, inputs):
    provenance = json.loads((folder / "capture.json").read_text())
    check(
        provenance.get("build") and provenance.get("adapter"),
        "capture requires build and adapter IDs",
    )
    result = replay(path, folder / "trace.json")
    result.update(mode="live", capture=provenance, inputs=inputs, folder=str(folder))
    if sources(roster, name) != inputs:
        result["status"] = "stale"
    if (folder / "images").exists():
        reference = path.parent.parent / "references" / path.stem
        if reference.is_dir():
            layer = folder / "isolated"
            compare(
                reference,
                folder / "images",
                folder,
                json.loads((folder / "trace.json").read_text()),
                f"{name} / {path.stem}",
                result,
                layer=layer if layer.is_dir() else None,
            )
    write(folder / "result.json", result)
    return result


def sheet(name, path, roster, folder):
    base = path.parent.parent
    move = path.stem
    trace = base / "traces" / (move + ".json")
    reference = base / "references" / move
    candidate = base / "captures" / move
    result = replay(path)
    return compare(
        reference,
        candidate,
        folder,
        json.loads(trace.read_text()) if trace.exists() else None,
        name + " / " + move,
        result,
    )


def finish_effect(folder, name, path, rule):
    if (folder / "isolate.json").exists():
        (folder / "images").mkdir(exist_ok=True)
        for raw in folder.glob("*.rgb"):
            Image.frombytes("RGB", (256, 256), raw.read_bytes()).save(
                folder / "images" / (raw.stem + ".png")
            )
    result = visibility(folder / "images", rule)
    if (folder / "isolate.json").exists():
        evidence = json.loads((folder / "isolate.json").read_text())
        result["capture"] = evidence
        if result["status"] == "fail" and not result["peak"]:
            result["reason"] = (
                "active but dark"
                if any(evidence.get("active", {}).values())
                else "no active component"
            )
    compare(
        folder / "images",
        folder / "images",
        folder,
        title=name + " / " + path.stem,
        verdict=result,
        single=True,
        trace=[dict(frame=f, lit_pixels=v) for f, v in result["counts"].items()],
    )
    return dict(result, folder=str(folder))


def execute(a):
    op = a.op
    if op == "changes":
        return changes(a.base)
    if op == "clip":
        return lossless(a.images, output("clip"))
    if op == "inputs":
        return export_inputs(a.path, a.palettes, a.start)
    if op == "new":
        root = Path("characters") / slug(a.character)
        root.mkdir(parents=True)
        for k in ("cases", "effects", "traces", "assets", "lua", "references", "captures"):
            (root / k).mkdir()
        (root / "character.toml").write_text(f'id = "{a.character}"\nshared = []\narticles = []\n')
        return dict(status="created", folder=str(root))
    if op == "review":
        report = a.report
        check(report.name == "report.json" and report.is_file(), "choose report.json")
        stamp = report.with_name("review.json")
        hashes = {
            str(p.relative_to(report.parent)): digest(p)
            for p in report.parent.rglob("*")
            if p.is_file() and p != stamp
        }
        if a.decision == "status":
            if not stamp.exists():
                return dict(status="awaiting review")
            old = json.loads(stamp.read_text())
            return old if old["evidence"] == hashes else dict(status="stale")
        result = dict(status=a.decision, evidence=hashes, note=a.note)
        write(stamp, result)
        return result
    if op == "cost":
        return costs(a.path)
    if op == "particles":
        return visibility(a.images, read(a.rule))
    if op in ("compare", "strip", "inspect", "sheet"):
        if op == "inspect":
            path = a.report / "index.html" if a.report.is_dir() else a.report
            check(path.is_file() and path.name == "index.html", "choose the inspector directory")
            data = json.loads(path.with_name("report.json").read_text())
        else:
            if op in ("strip", "sheet"):
                roster = workspace()
                path = (
                    a.path
                    if op == "sheet"
                    else Path("characters") / slug(a.character) / "cases" / (slug(a.move) + ".toml")
                )
                name, path = one_path(path, "cases", roster)
                folder = output(name, path.stem)
                data = sheet(name, path, roster, folder)
            else:
                folder = output(op)
                data = compare(
                    a.before,
                    a.after,
                    folder,
                    json.loads(a.trace.read_text()) if a.trace else None,
                    layer=a.layer,
                )
            path = folder / "index.html"
        if op == "inspect" or getattr(a, "open", False):
            webbrowser.open(path.resolve().as_uri())
        return dict(
            status="ready",
            inspector=str(path.resolve()),
            frames=len(data["frames"]),
            first_change=data["first_change"],
            verdict=data["verdict"],
        )
    roster = workspace()
    if op == "budget":
        return budget(roster)
    if op == "validate":
        return assets(slug(a.character), roster[a.character], a.saved)
    if op == "list":
        return {
            "characters": {
                n: [p.stem for p in sorted((Path("characters") / n / "cases").glob("*.toml"))]
                for n in roster
            }
        }
    if op == "plan":
        return dict(affected=affected(roster, a.paths))
    if op in ("export", "capture", "isolate"):
        name, path = one_path(
            a.path, dict(export="", capture="cases", isolate="effects")[op], roster
        )
        if op == "export":
            return build(roster, name)
        if op == "capture":
            return capture(roster, name, path)
        rule = read(path)
        folder = output(name, path.stem)
        write(folder / "request.json", rule)
        if rule.get("system") and rule.get("gpu") is not True:
            raise Blocked("Specify system and confirm gpu = true for GPU Niagara")
        check(
            bool(rule.get("system")) != bool(rule.get("mesh") and rule.get("animation")),
            "Choose a GPU system or a mesh and animation",
        )
        check(
            rule["frames"] == sorted(set(rule["frames"]))
            and all(type(f) is int for f in rule["frames"]),
            "ordered integer frames required",
        )
        if rule.get("mode") == "onset":
            check(rule["frames"][0] > 0, "onset requires a preceding frame")
        check(0 <= rule["frames"][0] <= rule["frames"][-1] <= 600, "invalid preview range")
        editor(folder, "isolate")
        return finish_effect(folder, name, path, rule)
    if op == "finish":
        folder = a.folder.resolve().relative_to(Path.cwd())
        check(
            len(folder.parts) == 4 and folder.parts[0] == "out",
            "choose an out/ character run folder",
        )
        name = slug(folder.parts[1])
        move = slug(folder.parts[2])
        request = json.loads((folder / "request.json").read_text())
        if (folder / "error.txt").exists():
            raise Blocked((folder / "error.txt").read_text())
        base = Path("characters") / name
        if "case" in request:
            return finish_capture(
                roster, name, base / "cases" / (move + ".toml"), folder, request["inputs"]
            )
        return finish_effect(folder, name, base / "effects" / (move + ".toml"), request)
    names = a.characters or list(roster)
    check(
        set(names) <= roster.keys() and len(set(names)) == len(names),
        "unknown or duplicate character",
    )
    if op == "test" and a.trace:
        check(len(names) == 1 and a.move, "--trace needs one character and --move")

    def do_process(name):
        if op == "drill":
            return [drill(roster, name)]
        if op == "build":
            return [build(roster, name, a.kit, a.force)]
        root = Path("characters") / name / "cases"
        paths = (
            [root / (slug(a.move) + ".toml")]
            if getattr(a, "move", None)
            else sorted(root.glob("*.toml"))
        )
        rows = []
        for p in paths:
            result = capture(roster, name, p) if op == "sweep" else replay(p, a.trace)
            rows.append(dict(result, character=name, move=p.stem))
        return rows or [dict(character=name, status="untested", reason="No cases")]

    def process(name):
        try:
            return do_process(name)
        except (
            Blocked,
            ValueError,
            TypeError,
            KeyError,
            OSError,
            subprocess.SubprocessError,
        ) as exc:
            return [
                dict(
                    character=name,
                    status="blocked" if isinstance(exc, Blocked) else "error",
                    reason=str(exc),
                )
            ]

    with ThreadPoolExecutor(
        max_workers=1 if op == "sweep" or getattr(a, "kit", False) else a.jobs
    ) as pool:
        rows = [row for group in pool.map(process, names) for row in group]
    result = dict(
        status="pass"
        if all(r["status"] == "pass" for r in rows)
        else "blocked"
        if any(r["status"] in ("blocked", "error") for r in rows)
        else "incomplete",
        results=rows,
    )
    folder = output(op)
    write(folder / "report.json", result)
    result["report"] = str(folder / "report.json")
    return result


def main():
    a = command_line().parse_args()
    try:
        r = execute(a)
    except (
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        OSError,
        Blocked,
        subprocess.SubprocessError,
    ) as e:
        r = dict(status="blocked" if isinstance(e, Blocked) else "error", reason=str(e))
    if a.json:
        print(json.dumps(r))
    elif "results" in r:
        for row in r["results"]:
            print(
                row["status"].upper(),
                row["character"],
                row.get("move", ""),
                row.get("folder", ""),
                row.get("reason", ""),
            )
            if row.get("failures"):
                err = row["failures"][0]
                print(
                    "  frame {frame} · {field} expected {expected}, observed {observed}".format(
                        **err
                    )
                )
            if row.get("missing"):
                print("  missing frames", row["missing"])
        print(r["report"])
    else:
        print(json.dumps(r, indent=2))
    if r.get("status") in ("blocked", "untested", "pending", "stale", "error"):
        return 2
    return int(r.get("status") in ("fail", "incomplete", "reject"))
