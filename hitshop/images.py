import base64
import json
import re
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

from .core import check, digest, write


def frames(root):
    result = {}
    for p in sorted(root.glob("*.png")):
        if p.name == "background.png":
            continue
        m = re.search(r"(\d+)$", p.stem)
        check(m, f"{p}: end filenames with a frame number")
        n = int(m[1])
        check(n not in result, f"duplicate frame {n}")
        result[n] = p
    check(result, f"no numbered PNG files in {root}")
    return dict(sorted(result.items()))


def rgba(p):
    with Image.open(p, formats=["PNG"]) as im:
        return im.convert("RGBA")


def delta(a, b):
    check(a.size == b.size, f"image dimensions differ: {a.size} vs {b.size}")
    channels = ImageChops.difference(a, b).split()
    mask = channels[0]
    for ch in channels[1:]:
        mask = ImageChops.lighter(mask, ch)
    return mask


def embed(im):
    buf = BytesIO()
    im.save(buf, format="PNG")
    return "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()


def compare(
    before, after, out, trace=None, title="Frame comparison", verdict=None, layer=None, single=False
):
    a, b = frames(before), frames(after)
    fx = frames(layer) if layer else {}
    if fx:
        check(fx.keys() == b.keys(), "unpaired isolated layer")
    check(a.keys() == b.keys(), f"unpaired frames {sorted(a.keys() ^ b.keys())}")
    samples = {r["frame"]: r for r in trace or []}
    check(len(samples) == len(trace or []), "duplicate sample")
    rows = []
    assets = []
    pages = []
    for i, f in enumerate(a):
        left, right = rgba(a[f]), rgba(b[f])
        if not i:
            size = left.size
        check(left.size == size, f"frame {f}: canvas size changed")
        mask = delta(left, right)
        diff = Image.merge(
            "RGB", (mask, mask.point(lambda p: int(p * 0.46)), mask.point(lambda p: int(p * 0.24)))
        )
        count = mask.width * mask.height - mask.histogram()[0]
        rows.append(
            dict(
                frame=f,
                changed=count,
                bounds=mask.getbbox(),
                reference=digest(a[f]),
                candidate=digest(b[f]),
                sample=samples.get(f),
            )
        )
        images = [embed(im) for im in (left, right, diff)]
        if fx:
            effect = rgba(fx[f])
            check(effect.size == size, "isolated layer has different canvas size")
            images.append(embed(effect))
            rows[-1]["isolated"] = digest(fx[f])
        assets.append(images)
        if i % 24 == 0:
            page = Image.new("RGB", (960, 6 * 170), "#14191c")
            pages.append(page)
        x, y = (i % 4) * 240, (i % 24 // 4) * 170
        tile = right.copy()
        tile.thumbnail((232, 144))
        page.paste(tile, (x + 120 - tile.width // 2, y + 18), tile)
        ImageDraw.Draw(page).text(
            (x + 8, y + 3), f"F{f}  {count} px", fill="#ff9063" if count else "#b8ffc3"
        )
    for i, page in enumerate(pages):
        height = 170 * ((len(rows) - 24 * i + 3) // 4) if i == len(pages) - 1 else page.height
        page.crop((0, 0, page.width, height)).save(out / f"strip-{i + 1:03}.png")
    result = dict(
        title=title,
        size=size,
        frames=rows,
        first_change=next((r["frame"] for r in rows if r["changed"]), None),
        verdict=verdict,
        single=single,
        layer=bool(fx),
        alignment="image only"
        if not samples
        else "partial trace"
        if not set(b) <= samples.keys()
        else "paired by frame ID",
        gaps=[[x, y] for x, y in zip(a, list(a)[1:]) if y != x + 1],
    )
    write(out / "report.json", result)
    data = json.dumps(dict(result, assets=assets), allow_nan=False).replace("<", "\\u003c")
    template = Path(__file__).with_name("viewer.html").read_text()
    (out / "index.html").write_text(template.replace("__REPORT__", data), encoding="utf8")
    return result


def visibility(root, rule):
    paths = frames(root)
    wanted = rule["frames"]
    check(
        wanted and all(type(n) is int and n >= 0 for n in wanted) and wanted == sorted(set(wanted)),
        "frames must be ordered and unique",
    )
    floor = rule.get("floor", 12)
    minimum = rule.get("min_pixels", 8)
    check(
        type(minimum) is int and minimum > 0 and type(floor) is int and 0 <= floor < 255,
        "bad pixel threshold",
    )
    bg = rgba(root / "background.png") if (root / "background.png").exists() else None
    counts = {}
    for f, p in paths.items():
        im = rgba(p)
        base = bg if bg is not None else Image.new("RGBA", im.size, "black")

        def project(im):
            return Image.alpha_composite(Image.new("RGBA", im.size, "black"), im)

        counts[f] = sum(delta(project(im), project(base)).histogram()[floor + 1 :])
    lit = [f for f, v in counts.items() if v >= minimum]
    missing = sorted(set(wanted) - paths.keys())
    mode = rule.get("mode", "any")
    check(mode in ("any", "all", "onset"), "mode must be any, all or onset")
    good = any(f in lit for f in wanted) if mode == "any" else all(f in lit for f in wanted)
    if mode == "onset":
        check(wanted[0] > 0, "onset requires a preceding frame")
        missing = sorted(set(range(wanted[0] - 1, wanted[-1] + 1)) - paths.keys())
        good = wanted[0] in lit and wanted[0] - 1 not in lit
    status = "blocked" if missing and not (mode == "any" and good) else "pass" if good else "fail"
    return dict(
        status=status,
        missing=missing,
        first=lit[0] if lit else None,
        last=lit[-1] if lit else None,
        peak=max(counts.values()),
        next_lit=next((f for f in lit if f > wanted[-1]), None),
        counts=counts,
    )


def preview(folder):
    shots = [json.loads(line) for line in (folder / "preview.jsonl").read_text().splitlines()]
    points = [pt for shot in shots for _, _, poly in shot for pt in poly]
    xs, zs = zip(*points)
    scale = min(280 / max(0.001, max(xs) - min(xs)), 240 / max(0.001, max(zs) - min(zs)))
    left, bottom = min(xs), min(zs)
    canvas = Image.new("RGB", (320 * len(shots), 280), "#13181f")
    draw = ImageDraw.Draw(canvas)
    for j, shot in enumerate(shots):
        for _, i, poly in shot:
            pts = [(j * 320 + 20 + (x - left) * scale, 260 - (z - bottom) * scale) for x, z in poly]
            draw.polygon(pts, ["#baf774", "#99a9bd", "#f9c15d", "#b39aff"][i % 4], "#17252d")
    canvas.save(folder / "preview.png")
    (folder / "preview.jsonl").unlink()


def lossless(root, folder):
    import hashlib
    import subprocess

    paths = frames(root)
    check(
        max(paths) - min(paths) + 1 == len(paths),
        "lossless export needs consecutive frame numbers",
    )
    raw = folder / "frames.raw"
    movie = folder / "clip.mkv"
    try:
        with raw.open("wb") as fp:
            for i, path in enumerate(paths.values()):
                im = rgba(path)
                if not i:
                    size = im.size
                check(im.size == size, "canvas size changed")
                fp.write(im.tobytes())
        ff = ["ffmpeg", "-nostdin", "-v", "error"]
        subprocess.run(
            [
                *ff,
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-s",
                f"{size[0]}x{size[1]}",
                "-framerate",
                "60",
                "-i",
                raw,
                "-c:v",
                "ffv1",
                movie,
            ],
            check=True,
        )
        with subprocess.Popen(
            [*ff, "-i", movie, "-f", "rawvideo", "-pix_fmt", "rgba", "-"], stdout=subprocess.PIPE
        ) as proc:
            actual = hashlib.file_digest(proc.stdout, "sha256").hexdigest()
            check(
                proc.wait() == 0 and actual == digest(raw),
                "clip decode changed a frame or its order",
            )
        return dict(status="pass", path=str(movie), frames=len(paths), rgba_sha256=actual)
    finally:
        raw.unlink(missing_ok=True)
