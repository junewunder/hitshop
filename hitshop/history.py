"""Make expectation edits and missing coverage visible to reviewers."""

import subprocess
import tomllib
from pathlib import Path

from .core import check


def changes(base):
    check(not base.startswith("-"), "Expected a commit or branch")

    def git(*args):
        return subprocess.run(["git", *args], capture_output=True, check=True).stdout

    commit = git("rev-parse", "--verify", base + "^{commit}").decode().strip()
    paths = set(
        git(
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            commit,
            "--",
            "characters",
            "shared",
            "wf.toml",
            "hitshop",
            "tests",
        )
        .decode()
        .split("\0")
    )
    paths.update(
        git(
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            "characters",
            "shared",
            "tests",
            "hitshop",
        )
        .decode()
        .split("\0")
    )
    result = []
    for path in sorted(paths - {""}):
        p = Path(path)
        if not p.exists():
            result.append(dict(path=path, change="removed"))
            continue
        if "/cases/" in path and path.endswith(".toml"):
            try:
                old = tomllib.loads(git("show", commit + ":" + path).decode())
            except subprocess.CalledProcessError:
                old = {}
            new = tomllib.loads(p.read_text())
            reasons = []
            for key in ("at", "expect"):
                before, after = old.get(key, []), new.get(key, [])
                if len(after) < len(before):
                    reasons.append(f"fewer {key} rows")
                for a, b in zip(before, after):
                    if b.get("tol", 0) > a.get("tol", 0):
                        reasons.append(f"wider tolerance at {b.get('frame')}")
                    for field in sorted(a.keys() - b.keys() - {"note", "tol"}):
                        reasons.append(f"removed {field} at {a.get('frame')}")
            if new.get("pending") and not old.get("pending"):
                reasons.append("marked pending")
            result.append(
                dict(path=path, change="case edited" if old else "case added", review=reasons)
            )
        else:
            kind = (
                "evidence"
                if any(s in path for s in ("/references/", "/traces/", "/effects/"))
                else "source"
            )
            result.append(dict(path=path, change=kind))
    return dict(base=commit, changes=result)
