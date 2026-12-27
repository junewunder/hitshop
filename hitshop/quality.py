"""Check Kit readback, roster limits and normalized repeatability."""

import json
from pathlib import Path
from statistics import median

from .build import build, editor
from .core import check, digest, output, read, write


def validate(rows, spec):
    issues = []
    for path, row in sorted(rows.items()):
        name = path.rsplit("/", 1)[-1]
        if "error" in row:
            issues.append(f"{name}: {row['error']}")
            continue
        if "bodies" in row:
            if not row["bodies"]:
                issues.append(f"{name}: no bodies")
            for b in row["bodies"]:
                if b["shapes"] != ["SphylElems"]:
                    issues.append(f"{name}: {b['bone']} needs capsule shapes")
            continue
        for slot, clip in row["clips"].items():
            if clip["seconds"] <= 0 or abs(clip["frames"] / clip["seconds"] - 60) > 0.01:
                issues.append(f"{name}: {slot} expected 60 Hz")
        windows = row["windows"]
        if not windows:
            issues.append(f"{name}: no attack windows")
        for w in windows:
            if w["length"] < 0:
                issues.append(f"{name}: negative length in {w['key']}")
        if name not in spec:
            continue
        rule = spec[name]
        by_key = {w["key"]: w for w in windows}
        route = rule.get(
            "route", [w["key"] for w in windows if "STRONG_RELEASED" not in w["cancels"]]
        )
        if len(by_key) != len(windows) or not set(route) <= by_key.keys():
            issues.append(f"{name}: missing or ambiguous window")
            continue
        total = sum(by_key[k]["length"] for k in route)
        if total != rule["frames"]:
            issues.append(f"{name}: route plays {total} frames, expected {rule['frames']}")
        for slot, end in rule.get("last_frame", {}).items():
            if slot not in row["clips"] or row["clips"][slot]["frames"] < end:
                issues.append(f"{name}: {slot} cannot reach {end}")
    for name in set(spec) - {k.rsplit("/", 1)[-1] for k in rows}:
        issues.append(f"{name}: missing asset")
    return dict(
        status="untested" if not rows else "fail" if issues else "pass",
        assets=len(rows),
        issues=issues,
    )


def assets(name, cfg, saved):
    folder = output(name, "validation")
    if saved:
        rows = json.loads(saved.read_text())
    else:
        check(str(cfg.get("mod", "")).isdigit(), "Set mod in character.toml")
        write(folder / "request.json", dict(mod=str(cfg["mod"])))
        rows = editor(folder, "assets")
    result = validate(rows, cfg.get("attacks", {}))
    result["evidence"] = digest(saved or folder / "assets.json")
    write(folder / "report.json", result)
    return dict(result, folder=str(folder))


def budget(roster):
    limits = read(Path("limits.toml")) if Path("limits.toml").exists() else {}
    articles = {}
    errors = []
    warnings = []
    missing = []
    for name, c in roster.items():
        if "articles" not in c:
            missing.append(name)
        for a in c.get("articles", []):
            key = a.casefold()
            if key in articles:
                errors.append(f"{name}: {a} also declared by {articles[key]}")
            articles[key] = name
        if "clip_warning" in limits and c.get("clips", 0) > limits["clip_warning"]:
            warnings.append(f"{name}: {c['clips']} declared clips")
    if "article_limit" in limits and len(articles) > limits["article_limit"]:
        errors.append("Article name budget exceeded")
    return dict(
        status="fail" if errors else "incomplete" if missing else "pass",
        article_names=len(articles),
        missing=missing,
        warnings=warnings,
        errors=errors,
    )


def drill(roster, name):
    baseline = build(roster, name)
    fresh = build(roster, name, force=True)
    equal = baseline["inputs"] == fresh["inputs"] and baseline["rig"] == fresh["rig"]
    return dict(
        character=name,
        status="pass" if equal and baseline["status"] == fresh["status"] == "pass" else "fail",
        previous=baseline["folder"],
        fresh=fresh["folder"],
    )


def costs(path):
    data = json.loads(path.read_text())
    check(
        data
        and all(
            len(v) >= 3 and all(type(t) in (float, int) and 0 <= t < float("inf") for t in v)
            for v in data.values()
        ),
        "supply at least three nonnegative milliseconds per scope",
    )
    return {
        name: dict(samples=len(samples), median_ms=median(samples), peak_ms=max(samples))
        for name, samples in data.items()
    }
