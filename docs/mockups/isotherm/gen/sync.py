"""Copies the numbers of assets/*.json into the data block of common.js.

Run it after gen/fields.py: python3 gen/sync.py
"""
import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)


def load(name):
    with open(os.path.join(ROOT, "assets", name)) as f:
        return json.load(f)


def main():
    c, l, h = load("climograph.json"), load("legend.json"), load("hypsometry.json")
    pts = [dict(lat=p["lat"], lon=p["lon"], h=p["height_m"], code=p["koppen"], name=p["koppen_name"],
                t=p["temperature_c"], p=p["precipitation_mm"]) for p in c["points"]]
    block = ("/*DATA-BEGIN*/\n"
             "const HYPSO = " + json.dumps([round(b["area"] * 1e3, 3) for b in h["bins"]]) + ";\n"
             f"const H_LOW = {h['low_m']}, H_HIGH = {h['high_m']}, LAND_AT_0 = {h['land_share_at_0']};\n"
             "const CLIMO = " + json.dumps(pts) + ";\n"
             "const LEGEND_ALL = " + json.dumps(l["classes"]) + ";\n"
             "/*DATA-END*/")
    path = os.path.join(ROOT, "common.js")
    with open(path) as f:
        s = f.read()
    s, n = re.subn(r"/\*DATA-BEGIN\*/.*?/\*DATA-END\*/", lambda m: block, s, flags=re.S)
    if n != 1:
        raise SystemExit("common.js has no data block")
    with open(path, "w") as f:
        f.write(s)
    print("synced common.js")


if __name__ == "__main__":
    main()
