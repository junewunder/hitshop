"""Read workspace information without importing the build or editor adapters."""

import json
import sys
from pathlib import Path

root = Path.cwd()
if sys.argv[1] == "list":
    for p in sorted(Path("characters").glob("*/character.toml")):
        print(p.parent.name, *(f.stem for f in sorted((p.parent / "cases").glob("*.toml"))))
else:
    path = Path(json.load(sys.stdin)["report"]).resolve()
    if not path.is_relative_to(root / "out") or path.name not in {"report.json", "result.json"}:
        sys.exit("choose an out/ report")
    if not path.is_file():
        sys.exit("no report")
    data = json.loads(path.read_text())
    for row in data.get("results", [data.get("verdict") or data]):
        print(
            json.dumps(
                {
                    k: row[k]
                    for k in ("character", "move", "reason", "status", "context")
                    if k in row
                }
            )
        )
        if row.get("failures"):
            print(json.dumps(row["failures"][0]))
