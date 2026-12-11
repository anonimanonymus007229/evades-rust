#!/usr/bin/env python3
"""Import authored format-2 maps as a reference for the legacy protocol.

The bridge package is a separate snapshot, not the live legacy server.
No Luau is executed.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path

def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def bounds(rects):
    x = min(r[0] for r in rects)
    y = min(r[1] for r in rects)
    return [x, y, max(r[0] + r[2] for r in rects) - x,
            max(r[1] + r[3] for r in rects) - y]


def rectangle(shape, origin):
    return [shape["x"] - origin[0], shape["y"] - origin[1],
            shape["width"], shape["height"]]


def enemy_name(name):
    assert name.endswith("Enemy"), name
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name[:-5]).lower()


def convert(path, area_ids):
    entities = {e["id"]: e["components"] for e in read(path)["entities"]}
    region = next(c["Region"] for c in entities.values() if "Region" in c)
    areas = [entities[i] for i in region["areas"]]
    first = bounds([rectangle(entities[i]["Shape"], [0, 0])
                    for i in areas[0]["Area"]["zones"]])
    origin = first[:2]
    properties = {k: v for k, v in region.items() if k not in ("name", "areas")}
    properties["authored_origin"] = origin
    properties["authored_source"] = path.name
    # Convert authored fixed placement coordinates into region-local coordinates.
    def placement(value, axis):
        v = dict(value)
        for k in ("at", "from", "to"):
            if k in v:
                v[k] -= origin[axis]
        if "choices" in v:
            v["choices"] = [x - origin[axis] for x in v["choices"]]
        return v
    result = []
    for i, components in enumerate(areas):
        a = components["Area"]
        ap = {k: v for k, v in a.items() if k not in ("zones", "assets", "name", "boss")}
        ap["authored"] = True
        if "VoidArea" in components:
            rule = components["VoidArea"]
            target, index = area_ids[rule["target"]]
            ap["void_destination"] = {"region": target, "index": index,
                                      "returning": rule.get("returning", False)}
        ap["discovery_experience"] = a.get("discovery_experience", i * 12)
        ap["map_exp_multiplier"] = a.get("map_exp_multiplier", region.get("map_exp_multiplier", 1))
        # Source-derived data only; keep requirements and unsupported settings.
        if "ProceduralRegion" in entities[region["areas"][i]] or "EndlessEchoArea" in components:
            ap["procedural"] = True
        zones = []
        for z_id in a["zones"]:
            z = entities[z_id]
            zp = dict(z["Zone"])
            kind = zp.pop("zone_type").lower()
            rect = rectangle(z["Shape"], origin)
            spawners = []
            for s_id in zp.pop("spawners", []):
                s = dict(entities[s_id]["Enemies"])
                s["types"] = [enemy_name(t) for t in s["types"]]
                s["radius"] = s.pop("size")
                # Existing catalog velocity units are distance per legacy 30Hz tick.
                s["speed"] /= 30
                s["authored"] = True
                for axis, key in enumerate(("x", "y")):
                    if key in s:
                        s["position_" + key] = placement(s.pop(key), axis)
                spawners.append(s)
            dest = None
            if "destination_x" in zp and "destination_y" in zp:
                dest = [zp.pop("destination_x"), zp.pop("destination_y")]
            for k in ("minimum_speed", "maximum_speed"):
                if k in zp:
                    zp[k] /= 30
            zones.append({"rect": rect, "type": kind, "spawner": spawners,
                          "properties": zp, "destination": dest})
        assets = []
        for aid in a.get("assets", []):
            asset = entities[aid]
            assets.append({"rect": rectangle(asset["Shape"], origin),
                           "components": {k: v for k, v in asset.items() if k != "Shape"}})
        rect = bounds([z["rect"] for z in zones])
        result.append({"rect": rect, "origin": rect[:2], "name": a.get("name") or None,
                       "boss": a.get("boss", False), "properties": ap, "zones": zones,
                       "assets": assets})
    return {"name": region["name"], "properties": properties, "areas": result}


def generate(source):
    regions = {}
    digest = hashlib.sha256()
    paths = sorted((source / "regions").glob("*.json"))
    if not paths:
        raise ValueError("no authored region files found")
    area_ids = {}
    for path in paths:
        region = next(e["components"]["Region"] for e in read(path)["entities"]
                      if "Region" in e["components"])
        for i, area_id in enumerate(region["areas"]):
            area_ids[area_id] = (region["name"], i)
    names = set()
    for path in paths:
        r = convert(path, area_ids)
        if r["name"] in names:
            raise ValueError(f"duplicate region name: {r['name']}")
        names.add(r["name"])
        regions[path.stem] = r
        digest.update(path.name.encode())
        digest.update(path.read_bytes())
    print(f"{len(regions)} authored regions; {sum(len(r['areas']) for r in regions.values())} areas")
    return {"format": 1, "source": "Evades playtest bridge map format 2 (2.4.0 reference)",
            "sha256": digest.hexdigest(),
            "license": "Evades map reference: original rights holders.",
            "regions": regions}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=Path("evades-playtest/extracted-luau/bridge/map"))
    parser.add_argument("--output", type=Path, default=Path("data/regions.json"))
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    text = json.dumps(generate(args.source), ensure_ascii=False,
                      separators=(",", ":"), allow_nan=False) + "\n"
    if args.check:
        if args.output.read_text(encoding="utf-8") != text:
            raise SystemExit("generated region catalog differs")
    else:
        args.output.write_text(text, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
