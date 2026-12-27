import json
import os
import shutil
import subprocess
import time
from contextlib import contextmanager
from pathlib import Path

from .core import Blocked, check, digest, inside, output, read, sources, write

SCRIPTS = Path(__file__).with_name("adapters")


def config():
    path = Path(".local/config.toml")
    return read(path) if path.exists() else {}


@contextmanager
def exclusive(root):
    root.mkdir(parents=True, exist_ok=True)
    lock = root / ".hitshop-lock"
    try:
        lock.mkdir()
    except FileExistsError:
        raise Blocked(f"Busy: {lock}. Check for a running job before removing a stale lock.")
    try:
        yield
    finally:
        lock.rmdir()


def run(command, folder, label, limit=900):
    log = folder / (label + ".log")
    with log.open("w") as f:
        r = subprocess.run(command, stdout=f, stderr=subprocess.STDOUT, timeout=limit)
    check(r.returncode == 0, f"{label} failed. Read {log}")


def editor(folder, mode):
    cfg = config()
    root = Path(cfg.get("kit", ""))
    if not (root / "Project/Rivals2.uproject").is_file():
        raise Blocked("Set kit in .local/config.toml to your Mod Kit folder")
    script = SCRIPTS / (mode + ".py")
    runner = cfg.get("gui_runner" if mode in ("observe", "isolate") else "editor_runner")
    if mode in ("isolate", "observe") and not runner:
        boot = folder / "run_in_editor.py"
        boot.write_text(
            "import sys,runpy\n"
            + f"sys.argv={[str(script.resolve()), str(folder.resolve())]!r}\nrunpy.run_path(sys.argv[0],run_name='__main__')\n"
        )
        raise Blocked(
            f"Run {boot.resolve()} with the Mod Kit's Execute Python Script command. Then run hitshop finish {folder}"
        )
    with exclusive(root / "Project/Saved/Hitshop"):
        if runner:
            run([*runner, str(script.resolve()), str(folder.resolve())], folder, mode)
            if mode in ("observe", "isolate"):
                request = json.loads((folder / "request.json").read_text())
                timeout = 60 + request["case"]["frames"] / 20 if mode == "observe" else 900
                deadline = time.monotonic() + timeout
                report = folder / ("capture.json" if mode == "observe" else "isolate.json")
                while not report.exists():
                    if (folder / "error.txt").exists():
                        raise Blocked((folder / "error.txt").read_text())
                    if time.monotonic() > deadline:
                        raise Blocked("Editor capture timed out")
                    time.sleep(0.1)
                return json.loads(report.read_text())
        elif os.name == "nt" and mode in ("kit", "assets"):
            boot = folder / "boot.py"
            boot.write_text(
                f"import sys,runpy\nsys.argv={[str(script.resolve()), str(folder.resolve())]!r}\nrunpy.run_path(sys.argv[0],run_name='__main__')\n"
            )
            run(
                [
                    root / "Engine/Binaries/Win64/UnrealEditor-Cmd.exe",
                    root / "Project/Rivals2.uproject",
                    "-run=pythonscript",
                    f"-script={boot.resolve()}",
                    "-unattended",
                    "-nullrhi",
                    "-nosteam",
                ],
                folder,
                mode,
            )
        else:
            raise Blocked("Configure editor_runner for this platform and operation")
    return json.loads((folder / (mode + ".json")).read_text())


def build(roster, name, kit=False, force=False):
    start = time.monotonic()
    cfg = roster[name]
    blender = shutil.which(config().get("blender", "blender"))
    if not blender:
        raise Blocked("Install Blender or set blender in .local/config.toml")
    if "rig" not in cfg:
        raise Blocked(f"{name}: configure rig in character.toml")
    rig = read(inside(Path("shared"), cfg["rig"]))
    original = sources(roster, name)
    inputs = original.copy()
    inputs["adapter"] = digest(SCRIPTS / "rig.py")
    inputs["blender"] = digest(blender)
    source = inside(Path("."), rig["source"])
    rig["source"] = str(source)
    inputs["source"] = digest(source)
    inputs["rig"] = digest(inside(Path("shared"), cfg["rig"]))
    root = Path("out") / name / "build"
    with exclusive(root):
        pointer = root / "latest.json"
        if pointer.exists() and not force and not kit:
            previous = json.loads(pointer.read_text())
            if previous["inputs"] == inputs and all(
                (root / previous["run"] / k).is_file() and digest(root / previous["run"] / k) == v
                for k, v in previous["outputs"].items()
            ):
                return dict(previous, cached=True)
        folder = output(name, "build")

        def invoke(op):
            path = folder / (op + ".json")
            write(path, dict(operation=op, out=str(folder.resolve()), rig=rig))
            run(
                [
                    blender,
                    "-b",
                    "--factory-startup",
                    "--disable-autoexec",
                    "--python-exit-code",
                    "1",
                    "-P",
                    SCRIPTS / "rig.py",
                    "--",
                    path.resolve(),
                ],
                folder,
                op,
            )

        invoke("export")
        if (folder / "preview.jsonl").is_file():
            from .images import preview

            preview(folder)
        info = json.loads((folder / "rig.json").read_text())
        result = dict(
            status="pass",
            character=name,
            run=folder.name,
            folder=str(folder),
            inputs=inputs,
            rig=info,
            outputs={
                p: digest(folder / p)
                for p in ("mesh.fbx", "clip.fbx", "rig.json", "preview.png")
                if (folder / p).exists()
            },
        )
        if kit:
            result["kit"] = editor(folder, "kit")
            result["status"] = result["kit"]["status"]
        result["seconds"] = round(time.monotonic() - start, 2)
        if sources(roster, name) != original or digest(source) != inputs["source"]:
            result["status"] = "stale"
        write(folder / "report.json", result)
        if result["status"] == "pass":
            write(folder / "latest.tmp", result)
            (folder / "latest.tmp").replace(pointer)
        return result
