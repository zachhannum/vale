"""Draws the vector layers of the sample world over the terrain of gen/terrain.py:
rivers that drain to the sea, the borders of the realms, and the cities.
It writes the globe, the flat map with the layers, and places.js with the cities and the realms.

Usage: python3 gen/vectors.py ASSET_DIR
"""
import heapq
import json
import os
import sys

import numpy as np
from PIL import Image, ImageDraw

sys.path.insert(0, os.path.dirname(__file__))
import terrain  # noqa: E402

CITY_NAMES = ["Tirmouth", "Varra", "Esk", "Hallowford", "Brannock", "Sel", "Corvane", "Ostrel", "Maddern", "Quell",
              "Ardane", "Penhollow", "Iskar", "Whitlow", "Durn", "Kesh", "Amberly", "Rook", "Saltmarch", "Velin",
              "Harrow", "Lisk", "Morrow", "Enna", "Calder", "Tull", "Orrin", "Fenwick", "Ysolde", "Brake",
              "Garrow", "Hesk", "Lanmoor", "Nyth", "Pellam", "Rhee", "Stannor", "Thale", "Ulm", "Wend",
              "Askel", "Bryn", "Cray", "Dunmore", "Elsing", "Faro", "Gile", "Hob"]
REALM_NAMES = ["Corvane March", "Esk", "The Hallows", "Varran Empire", "Brannock", "Selmere", "Ostrel Isles",
               "Quellish League", "Ardane", "Iskari Steppe", "Whitlow", "Kesh", "Saltmarch", "Velin Reach"]
REALM_COLORS = ["#c9a66b", "#9fb47a", "#b98a7a", "#c7b56f", "#8fa7a0", "#b49ac0", "#a3b6c9",
                "#c28f5d", "#8fb08a", "#d0b48a", "#a58f6f", "#b6a0a0", "#93a68f", "#c4a7c0"]


def flow(h):
    """Priority flood from the sea: each land cell gets a downstream neighbor, and the flow sums the area upstream."""
    hh, ww = h.shape
    lat = np.pi / 2 - (np.arange(hh) + .5) / hh * np.pi
    area = np.repeat(np.cos(lat)[:, None], ww, 1).ravel()
    flat = h.ravel()
    seen = np.zeros(hh * ww, bool)
    recv = np.full(hh * ww, -1, np.int64)
    order = []
    heap = []
    for i in np.flatnonzero(flat <= 0):
        seen[i] = True
    # Seed with the land cells next to the sea.
    land = h > 0
    coast = land & (~np.roll(land, 1, 0) | ~np.roll(land, -1, 0) | ~np.roll(land, 1, 1) | ~np.roll(land, -1, 1))
    for i in np.flatnonzero(coast.ravel()):
        y, x = divmod(i, ww)
        best = None
        for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            yy, xx = y + dy, (x + dx) % ww
            if 0 <= yy < hh and flat[yy * ww + xx] <= 0:
                best = yy * ww + xx
        recv[i] = best
        seen[i] = True
        heapq.heappush(heap, (flat[i], i))
    fill = flat.copy()
    while heap:
        z, i = heapq.heappop(heap)
        order.append(i)
        y, x = divmod(i, ww)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dy == 0 and dx == 0:
                    continue
                yy = y + dy
                if not 0 <= yy < hh:
                    continue
                j = yy * ww + (x + dx) % ww
                if seen[j]:
                    continue
                seen[j] = True
                recv[j] = i
                fill[j] = max(flat[j], z + 0.01)
                heapq.heappush(heap, (fill[j], j))
    acc = area.copy()
    for i in reversed(order):
        r = recv[i]
        if r >= 0:
            acc[r] += acc[i]
    return recv.reshape(hh, ww), acc.reshape(hh, ww)


def log(*a):
    print(*a, flush=True)


def main():
    out = sys.argv[1]
    h_full = np.load(f"{out}/height.npy")
    H, W = h_full.shape
    base = np.asarray(Image.open(f"{out}/world-flat.png").convert("RGB")).astype(np.float64)
    f = 4
    h = h_full.reshape(H // f, f, W // f, f).mean((1, 3))
    hh, ww = h.shape
    log('flow')
    recv, acc = flow(h)
    log('realms')
    rng = np.random.default_rng(3)

    # Realms: nearest seed on the sphere, with a warp so the borders wander.
    land = h > 0
    lat = np.pi / 2 - (np.arange(hh) + .5) / hh * np.pi
    lon = (np.arange(ww) + .5) / ww * 2 * np.pi - np.pi
    LON, LAT = np.meshgrid(lon, lat)
    P = np.stack([np.cos(LAT) * np.cos(LON), np.cos(LAT) * np.sin(LON), np.sin(LAT)])
    cand = np.flatnonzero((land & (np.abs(LAT) < 1.0) & (h < 1500)).ravel())
    seeds = []
    sep = 0.4
    while len(seeds) < len(REALM_NAMES):
        for _ in range(4000):
            c = rng.choice(cand)
            v = P[:, c // ww, c % ww]
            if all(np.dot(v, s) < np.cos(sep) for s in seeds):
                seeds.append(v)
                break
        else:
            sep *= 0.85
    warp = terrain.fbm(P * 4 + 3, 4, 91)
    d = np.stack([np.arccos(np.clip(np.tensordot(s, P, 1), -1, 1)) for s in seeds]) + 0.09 * warp[None]
    region = np.where(land, d.argmin(0), -1)

    log('draw')
    # The flat map with the realms, the borders, and the rivers, drawn at the full size.
    S = W / ww
    img = Image.fromarray(base.astype(np.uint8))
    border = (region != np.roll(region, 1, 1)) & (region >= 0) & (np.roll(region, 1, 1) >= 0)
    border |= (region != np.roll(region, 1, 0)) & (region >= 0) & (np.roll(region, 1, 0) >= 0)
    ov = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    dr = ImageDraw.Draw(ov)
    ys, xs = np.nonzero(border)
    for y, x in zip(ys, xs):
        if (x + y) % 3 != 0:  # a dash
            dr.rectangle([x * S, y * S, x * S + S * .55, y * S + S * .55], fill=(240, 232, 252, 190))
    th = np.percentile(acc[land], 98.6)
    ys, xs = np.nonzero(land & (acc > th))
    for y, x in zip(ys, xs):
        r = recv[y, x]
        ry, rx = divmod(r, ww)
        if abs(rx - x) > 2:
            continue
        wdt = max(2, min(9, int(np.log2(acc[y, x] / th) * 1.5 + 2)))
        dr.line([(x + .5) * S, (y + .5) * S, (rx + .5) * S, (ry + .5) * S], fill=(78, 138, 186, 235), width=wdt)

    # The flat map without the cities, for the atlas, which draws its own symbols.
    base_vec = Image.alpha_composite(img.convert("RGBA"), ov).convert("RGB")
    base_vec.save(f"{out}/world-flat-base.png")
    # The rivers as polylines from each source to the sea or to a larger river, for the maps that draw them as curves.
    river = land & (acc > th)
    has_up = np.zeros(river.shape, bool)
    ys, xs = np.nonzero(river)
    for y, x in zip(ys, xs):
        ry, rx = divmod(recv[y, x], ww)
        if river[ry, rx]:
            has_up[ry, rx] = True
    seen = np.zeros(river.shape, bool)
    chains = []
    for y, x in zip(*np.nonzero(river & ~has_up)):
        pts = []
        while True:
            pts.append((float(np.degrees(LAT[y, x])), float(np.degrees(LON[y, x])), float(acc[y, x] / th)))
            if seen[y, x]:
                break
            seen[y, x] = True
            r = recv[y, x]
            if r < 0:
                break
            ny, nx = divmod(r, ww)
            if abs(nx - x) > 2:
                break
            y, x = ny, nx
            if not river[y, x]:
                pts.append((float(np.degrees(LAT[y, x])), float(np.degrees(LON[y, x])), float(acc[y, x] / th)))
                break
        if len(pts) > 2:
            chains.append([[round(a, 3), round(b, 3), round(c, 2)] for a, b, c in pts])
    with open(f"{out}/rivers.json", "w") as fh:
        json.dump(chains, fh)
    # Cities: low land near a big river or the coast, far from each other.
    score = np.where(land & (h < 700) & (np.abs(LAT) < 1.1), np.log(acc + 1) + rng.random(h.shape) * 2, -1)
    cities = []
    for i in np.argsort(score.ravel())[::-1]:
        if len(cities) >= len(CITY_NAMES):
            break
        y, x = divmod(i, ww)
        v = P[:, y, x]
        if all(np.dot(v, c["v"]) < np.cos(0.06) for c in cities):
            cities.append({"v": v, "lat": float(np.degrees(LAT[y, x])), "lon": float(np.degrees(LON[y, x])),
                           "realm": int(region[y, x])})
    for k, c in enumerate(cities):
        c["name"] = CITY_NAMES[k]
        c["capital"] = k < 10
        x = (c["lon"] + 180) / 360 * W
        y = (90 - c["lat"]) / 180 * H
        r = 9 if c["capital"] else 7
        dr.ellipse([x - r, y - r, x + r, y + r], fill=(246, 240, 226, 255), outline=(20, 20, 22, 255), width=3)
        if c["capital"]:
            dr.ellipse([x - 3.5, y - 3.5, x + 3.5, y + 3.5], fill=(20, 20, 22, 255))
        del c["v"]

    log('globe')
    img = img.convert("RGBA")
    flatv = Image.alpha_composite(img, ov).convert("RGB")
    flatv.save(f"{out}/world-flat-vec.png")
    # The globe has no city symbols: the screens draw them, so they stay round near the limb.
    col = np.asarray(base_vec).astype(np.float64)
    terrain.globe(col, 1600, -32, 18).save(f"{out}/world-globe.png")
    # The realms as a tint, for the screens that select one.
    np.save(f"{out}/region.npy", region.astype(np.int8))
    realms = []
    for k, n in enumerate(REALM_NAMES):
        m = region == k
        area = float((np.cos(LAT) * m).sum() * (2 * np.pi * 6371 / ww) * (np.pi * 6371 / hh))
        cap = next((c["name"] for c in cities if c["realm"] == k and c["capital"]), next((c["name"] for c in cities if c["realm"] == k), ""))
        ys, xs = np.nonzero(m)
        realms.append({"name": n, "color": REALM_COLORS[k], "area_km2": round(area, -2), "seat": cap,
                       "lat": float(np.degrees(LAT[ys, xs].mean())) if len(ys) else 0,
                       "lon": float(np.degrees(LON[ys, xs].mean())) if len(ys) else 0})
    with open(f"{out}/places.js", "w") as fh:
        fh.write("const PLACES = " + json.dumps({"cities": cities, "realms": realms}) + ";\n")


if __name__ == "__main__":
    main()
