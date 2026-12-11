"""Convert Ravel's static maps.js object literals to one data/regions.json.

No JavaScript execution or runtime dependency. Relative coordinates are kept
in the source data and resolved into explicit world-unit rectangles.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path

TOKEN = re.compile(
    r'"(?:\\.|[^"\\])*"|[A-Za-z_$][\w$]*\s*(?=:)|(?<![\w.])(-?\.\d+)|,(?=\s*[}\]])|![01]'
)
ASSIGN = re.compile(r"\b(\w+)\s*=\s*\{")
EXPR = re.compile(r"^(var [xy]|last_(?:x|y|left|top|right|bottom|width|height))(?:\s*([+-])\s*(\d+(?:\.\d+)?))?$")


def parse_maps(source):
    def replace(match):
        token = match.group()
        if token.startswith('"'):
            return token
        if token == ",":
            return ""
        if token in ("!0", "!1"):
            return "true" if token == "!0" else "false"
        if match.group(1):
            return token.replace(".", "0.", 1)
        return json.dumps(token.strip())

    source = TOKEN.sub(replace, source)
    decoder = json.JSONDecoder()
    maps = {}
    end = 0
    for match in ASSIGN.finditer(source):
        if match.start() < end:
            continue
        gap = source[end:match.start()]
        if not re.fullmatch(r"[\s,;]*(?:(?:const|let|var)\s+)?", gap):
            raise ValueError(f"unexpected map declaration prefix: {gap[:80]!r}")
        obj, end = decoder.raw_decode(source, match.end() - 1)
        if match.group(1) in maps or not isinstance(obj.get("areas"), list):
            raise ValueError(f"invalid map declaration {match.group(1)}")
        maps[match.group(1)] = obj
    if not maps or source[end:].strip(" \t\r\n;"):
        raise ValueError("unexpected maps.js suffix")
    return maps


def coordinate(value, previous, base=0):
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return value - base
    match = EXPR.fullmatch(str(value))
    if not match:
        # Ravel accepts numeric coordinates represented as strings.
        return float(value)
    key, sign, offset = match.groups()
    result = 0 if key.startswith("var ") else previous[key[5:]]
    return result + (-1 if sign == "-" else 1) * float(offset or 0)


def resolve(region):
    areas = region["areas"]
    base_x = areas[0]["x"] if isinstance(areas[0]["x"], (int, float)) else 0
    base_y = areas[0]["y"] if isinstance(areas[0]["y"], (int, float)) else 0
    last_area = dict(x=0, y=0, right=0, bottom=0)
    last = dict(x=0, y=0, left=0, top=0, right=0, bottom=0, width=0, height=0)
    for area in areas:
        ax = coordinate(area["x"], last_area, base_x)
        ay = coordinate(area["y"], last_area, base_y)
        right = bottom = 0
        for zone in area["zones"]:
            # A historical Elongating Escalators zone has spawns but no type.
            if "type" not in zone and zone.get("spawner"):
                zone["type"] = "active"
            # Ravel's last_right/bottom are absolute; last_x/y are local.
            relative = dict(last, right=last["right"]-ax, bottom=last["bottom"]-ay)
            x = coordinate(zone["x"], relative)
            y = coordinate(zone["y"], relative)
            w = coordinate(zone["width"], relative)
            h = coordinate(zone["height"], relative)
            if w < 0 or h < 0:
                raise ValueError(f"invalid rectangle {region.get('name')} {zone}")
            zone["rect"] = [ax+x, ay+y, w, h]
            right = max(right, ax+x+w)
            bottom = max(bottom, ay+y+h)
            last = dict(x=x, y=y, left=x, top=y, right=ax+x+w, bottom=ay+y+h, width=w, height=h)
        last_area = dict(x=ax, y=ay, right=right, bottom=bottom)
        if not area["zones"]:
            raise ValueError("empty area")
        x = min(z["rect"][0] for z in area["zones"])
        y = min(z["rect"][1] for z in area["zones"])
        area["rect"] = [x, y, max(z["rect"][0]+z["rect"][2] for z in area["zones"])-x,
                        max(z["rect"][1]+z["rect"][3] for z in area["zones"])-y]
        area["origin"] = [ax, ay]
    return region


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=Path("ravel/maps.js"))
    parser.add_argument("--output", type=Path, default=Path("data/regions.json"))
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    raw = args.source.read_bytes()
    maps = parse_maps(raw.decode("utf-8-sig"))
    result = {"format": 1, "source": "Ravel maps.js", "sha256": hashlib.sha256(raw).hexdigest(),
              "license": "MIT; Copyright (c) 2024 Pifary-dev; see data/RAVEL-LICENSE.txt",
              "regions": {key: resolve(value) for key, value in maps.items()}}
    data = json.dumps(result, ensure_ascii=False, separators=(",", ":"), allow_nan=False) + "\n"
    if args.check:
        if args.output.read_text(encoding="utf-8") != data:
            raise SystemExit("generated region catalog differs")
    else:
        args.output.write_text(data, encoding="utf-8", newline="\n")
    print(f"{len(maps)} maps, {sum(len(m['areas']) for m in maps.values())} areas")


if __name__ == "__main__":
    main()
