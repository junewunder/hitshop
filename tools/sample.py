import json
import re
import sys
from pathlib import Path

request = json.load(sys.stdin)


def slug(key):
    name = request[key]
    if not re.fullmatch("[a-z][a-z0-9_-]{0,47}", name):
        sys.exit("invalid ID")
    return name


path = Path("characters") / slug("character") / "traces" / (slug("move") + ".json")
if not path.resolve().is_relative_to(Path.cwd()) or not path.is_file():
    sys.exit("no recording")
rows = [r for r in json.loads(path.read_text()) if r["frame"] == request["frame"]]
if len(rows) != 1:
    sys.exit("missing or ambiguous sample")
print(json.dumps(rows[0]))
