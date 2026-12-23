"""Writes `assets/lab/world.json`: the sample world as it stands on the lab's Tuesday.

Run after the words or pictures in `crates/akash-fs/seed` change.
"""

import json
from datetime import datetime, timedelta, timezone
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SEED = ROOT / "crates" / "akash-fs" / "seed"
OUT = ROOT / "crates" / "akash-surface" / "assets" / "lab" / "world.json"
TODAY = datetime(2026, 2, 3, tzinfo=timezone.utc)
DAY_MS = 86_400_000


def at(day, time):
    hours, minutes = map(int, time.split(":"))
    moment = TODAY + timedelta(days=day, hours=hours, minutes=minutes)
    return int(moment.timestamp() * 1000)


def resolve(value):
    if isinstance(value, list):
        return [resolve(v) for v in value]
    if not isinstance(value, dict):
        return value
    out = {}
    for name, field in value.items():
        if isinstance(field, dict) and {"day", "time"} <= field.keys():
            out[f"{name}_ms"] = at(field["day"], field["time"])
        else:
            out[name] = resolve(field)
    return out


def finish(item):
    item = resolve(item)
    body = item["body"]
    if daily := body.pop("daily", None):
        first = 1 - len(daily)
        body["points"] = [{"at_ms": at(first + i, "00:00"), "value": v} for i, v in enumerate(daily)]
        body["step_ms"] = DAY_MS
    if body["kind"] == "media":
        with Image.open(SEED / "media" / body["blob"]) as picture:
            body["width"], body["height"] = picture.size
            small = picture.convert("RGB").resize((96, 96)).quantize(5, kmeans=2)
        colours = small.getpalette()[:15]
        order = [n for _, n in sorted(small.getcolors(), reverse=True)]
        body["palette"] = ["#%02x%02x%02x" % tuple(colours[n * 3 : n * 3 + 3]) for n in order]
    return item


items = []
for name in ["emails", "todos", "notes", "files", "media", "events", "metrics"]:
    seeds = json.loads((SEED / "world" / f"{name}.json").read_text(encoding="utf-8"))
    items += [finish(seed) for seed in seeds]
OUT.parent.mkdir(exist_ok=True)
lines = ",\n".join(json.dumps(i, ensure_ascii=False, separators=(",", ":")) for i in items)
OUT.write_text(f"[\n{lines}\n]\n", encoding="utf-8", newline="\n")
print(f"{len(items)} items, {OUT.stat().st_size / 1024:.0f} KB")
