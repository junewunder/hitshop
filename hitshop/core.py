"""Contracts for authored cases, captured observations and project dependencies."""

import hashlib
import json
import math
import re
import tomllib
import uuid
from pathlib import Path


class Blocked(Exception):
    pass


def read(path):
    return tomllib.loads(Path(path).read_text(encoding="utf8"))


def digest(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def write(path, data):
    path.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf8")


def check(ok, why):
    if not ok:
        raise ValueError(why)


def slug(value):
    check(
        isinstance(value, str) and re.fullmatch("[a-z][a-z0-9_-]{0,47}", value),
        f"invalid ID {value!r}",
    )
    return value


def inside(root, name):
    path = (root / name).resolve()
    check(path.is_relative_to(root.resolve()), f"path outside {root}: {name}")
    return path


def output(*parts):
    root = Path("out").joinpath(*(slug(x) for x in parts), uuid.uuid4().hex[:12])
    root.mkdir(parents=True)
    return root


def workspace():
    roster = {}
    mods = set()
    for path in sorted(Path("characters").glob("*/character.toml")):
        name = slug(path.parent.name)
        conf = read(path)
        check(conf.get("id") == name, f"{path}: ID must match directory")
        mod = conf.get("mod")
        if mod is not None:
            check(
                str(mod).isdigit() and str(mod) not in mods, f"{path}: duplicate or invalid mod ID"
            )
            mods.add(str(mod))
        if "rig" in conf:
            check(conf["rig"] in conf.get("shared", []), f"{name}: include rig in shared")
        for source in conf.get("shared", []):
            check(inside(Path("shared"), source).exists(), f"{name}: missing shared/{source}")
        roster[name] = conf
    check(roster, "No characters. Run hitshop new NAME")
    for name, c in roster.items():
        for dep in c.get("depends", []):
            check(dep in roster, f"{name}: missing opponent {dep}")
    return roster


def closure(roster, name):
    todo = [name]
    seen = set()
    while todo:
        n = todo.pop()
        if n not in seen:
            seen.add(n)
            todo.extend(roster[n].get("depends", []))
    return sorted(seen)


def sources(roster, name):
    files = set()
    for dep in closure(roster, name):
        for root in [
            Path("characters") / dep,
            *[Path("shared") / p for p in roster[dep].get("shared", [])],
        ]:
            for p in [root] if root.is_file() else root.rglob("*"):
                if p.is_file() and not re.search(r"\.blend\d+$", p.name):
                    inside(Path("."), p)
                    files.add(p)
    return {p.as_posix(): digest(p) for p in sorted(files)}


def affected(roster, paths):
    result = set()
    for path in paths:
        p = Path(path)
        matched = False
        for n in roster:
            for dep in closure(roster, n):
                roots = [
                    Path("characters") / dep,
                    *[Path("shared") / s for s in roster[dep].get("shared", [])],
                ]
                if any(p.is_relative_to(r) or r.is_relative_to(p) for r in roots):
                    result.add(n)
                    matched = True
        if not matched:
            return sorted(roster)
    return sorted(result)


def number(x):
    return type(x) in (int, float) and math.isfinite(x)


FIELDS = set(
    "state attack window hit grounded x z vx vz damage shield hitpause hitstun facing clip clip_frame pose sim_tick alpha capture article sound effect flash hurtbox grab ledge reflected collision input held visible scale bone lifetime".split()
)


def fields(row):
    for key, val in row.items():
        if key in ("frame", "to", "tol", "note"):
            continue
        check(re.sub(r"^p[23]\.", "", key) in FIELDS, f"unknown field {key}")
        check(isinstance(val, (bool, str)) or number(val), f"invalid value for {key}")
        yield key, val


def case(path):
    c = read(path)
    check(
        not set(c) - set("title frames fps input expect at pending rationale facing seed".split()),
        f"{path}: unknown case key",
    )
    for section in ("input", "expect", "at"):
        check(
            isinstance(c.get(section, []), list)
            and all(isinstance(r, dict) for r in c.get(section, [])),
            f"{section} must be an array of tables",
        )
    n = c.get("frames")
    check(type(n) is int and 1 <= n <= 36000, "frames must be 1..36000")
    check(c.get("fps", 60) == 60, "use 60 Hz samples")
    check(c.get("expect") or c.get("at"), "no assertions")
    for key in ("input", "expect", "at"):
        prev = 0
        for r in c.get(key, []):
            f = r["frame"]
            check(type(f) is int and 1 <= f <= n and f >= prev, f"{key}: invalid frame {f}")
            if key == "input":
                check(not set(r) - {"frame", "hold", "buttons", "stick", "player"}, "unknown input")
                hold = r.get("hold", 1)
                check(type(hold) is int and 1 <= hold <= n - f + 1, "invalid hold")
                stick = r.get("stick", [0, 0])
                check(
                    len(stick) == 2 and all(number(v) and abs(v) <= 1 for v in stick),
                    "invalid stick",
                )
                check(
                    type(r.get("player", 1)) is int
                    and r.get("player", 1) in (1, 2, 3)
                    and isinstance(r.get("buttons", []), list)
                    and all(isinstance(v, str) for v in r.get("buttons", [])),
                    "invalid controller",
                )
            else:
                check(list(fields(r)), "empty assertion")
                check(number(r.get("tol", 0)) and r.get("tol", 0) >= 0, "invalid tolerance")
                if key == "expect":
                    check(f > prev and "to" not in r, "use the next span to end an expectation")
                else:
                    check("to" not in r, "at checks one frame")
            prev = f
    return c


def judge(c, trace):
    check(isinstance(trace, list), "trace must be an array")
    seen = {}
    for row in trace:
        check(isinstance(row, dict), "expected object per frame")
        f = row["frame"]
        check(
            type(f) is int and 1 <= f <= c["frames"] and f not in seen,
            "duplicate or out of range sample",
        )
        seen[f] = row
    missing = sorted(set(range(1, c["frames"] + 1)) - seen.keys())
    mismatches = []
    spans = c.get("expect", [])
    for i, r in enumerate(spans + c.get("at", [])):
        end = (
            (spans[i + 1]["frame"] - 1 if i + 1 < len(spans) else c["frames"])
            if i < len(spans)
            else r["frame"]
        )
        for f in range(r["frame"], end + 1):
            if f not in seen:
                continue
            for k, want in fields(r):
                got = seen[f].get(k)
                equal = (
                    (number(got) and abs(want - got) <= r.get("tol", 0))
                    if number(want)
                    else type(want) is type(got) and got == want
                )
                if not equal:
                    mismatches.append(dict(frame=f, field=k, expected=want, observed=got))
    mismatches.sort(key=lambda m: m["frame"])
    context = []
    if mismatches:
        first = mismatches[0]["frame"]
        context = [seen[f] for f in range(first - 1, first + 2) if f in seen]
    status = "blocked" if missing else "fail" if mismatches else "pass"
    return dict(
        status="pending" if c.get("pending") else status,
        missing=missing,
        failures=mismatches,
        context=context,
    )


def replay(path, trace=None):
    c = case(path)
    trace = trace or path.parent.parent / "traces" / (path.stem + ".json")
    if not trace.exists():
        return dict(status="untested", reason=f"Missing {trace}")
    data = json.loads(trace.read_text())
    result = judge(c, data)
    metadata = trace.with_suffix(".meta.json")
    if metadata.is_file():
        info = json.loads(metadata.read_text())
        if info.get("case") != digest(path) or info.get("trace") != digest(trace):
            result.update(status="stale", reason="The case or trace changed since recording")
    return dict(result, case=digest(path), trace=digest(trace), mode="recorded")
