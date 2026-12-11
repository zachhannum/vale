"""Draws the regional maps of the Atlas screen and of the flat view, from the terrain of gen/terrain.py and the
rivers and realms of gen/vectors.py. The rivers and the borders are drawn at the size of the output, so they stay smooth.

Usage: python3 gen/atlas.py ASSET_DIR
Writes atlas-map.png, atlas-inset.png, the page pictures page-*.png, the flat view flat-select.png with its selection mask,
and labels.js with the places of the labels of the realms and the seas.
"""
import json
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

REALM_NAMES = ["Corvane March", "Esk", "The Hallows", "Varran Empire", "Brannock", "Selmere", "Ostrel Isles",
               "Quellish League", "Ardane", "Iskari Steppe", "Whitlow", "Kesh", "Saltmarch", "Velin Reach"]
REALM_COLORS = ["#c9a66b", "#9fb47a", "#b98a7a", "#c7b56f", "#8fa7a0", "#b49ac0", "#a3b6c9",
                "#c28f5d", "#8fb08a", "#d0b48a", "#a58f6f", "#b6a0a0", "#93a68f", "#c4a7c0"]
SS = 2  # supersampling of the lines


def rgb(c):
    return tuple(int(c[i:i + 2], 16) for i in (1, 3, 5))


class Map:
    """A crop of the equirectangular world, stretched by the cosine of a latitude as a stand-in for a conic projection."""

    def __init__(self, ext, out_w, lat0):
        self.lo0, self.lo1, self.la0, self.la1 = ext
        k = np.cos(np.radians(lat0))
        self.w = out_w
        self.h = int(out_w * (self.la1 - self.la0) / ((self.lo1 - self.lo0) * k))

    def px(self, lat, lon):
        return ((lon - self.lo0) / (self.lo1 - self.lo0) * self.w, (self.la1 - lat) / (self.la1 - self.la0) * self.h)

    def crop(self, img):
        W, H = img.size
        box = ((self.lo0 + 180) / 360 * W, (90 - self.la1) / 180 * H, (self.lo1 + 180) / 360 * W, (90 - self.la0) / 180 * H)
        return img.resize((self.w, self.h), Image.LANCZOS, box=box)


def realms(m, region):
    """The realm of each pixel of the map, with smooth edges: each realm mask is scaled up and blurred, and the largest wins."""
    best = np.full((m.h, m.w), -1, np.int16)
    score = np.full((m.h, m.w), 0.5, np.float32)
    for k in range(len(REALM_COLORS)):
        mask = Image.fromarray(((region == k) * 255).astype(np.uint8))
        up = np.asarray(m.crop(mask).filter(ImageFilter.GaussianBlur(m.w / 900)), np.float32) / 255
        win = up > score
        best[win] = k
        score[win] = up[win]
    return best


def chaikin(pts, n=3):
    for _ in range(n):
        out = [pts[0]]
        for a, b in zip(pts, pts[1:]):
            out += [(a[0] * .75 + b[0] * .25, a[1] * .75 + b[1] * .25), (a[0] * .25 + b[0] * .75, a[1] * .25 + b[1] * .75)]
        out.append(pts[-1])
        pts = out
    return pts


def depth(mask, f=4, n=80):
    """How far each cell of a mask lies from its edge, in steps of f pixels, by repeated erosion."""
    m = mask[::f, ::f].copy()
    d = np.zeros(m.shape, np.int32)
    for _ in range(n):
        if not m.any():
            break
        d += m
        e = m.copy()
        e[1:] &= m[:-1]; e[:-1] &= m[1:]; e[:, 1:] &= m[:, :-1]; e[:, :-1] &= m[:, 1:]
        e[0] = e[-1] = False; e[:, 0] = e[:, -1] = False
        m = e
    return d, f


def label_places(best, m, names):
    """The places of the labels, as fractions of the map: the deepest point of each realm, and of two open seas."""
    places = {"realms": [], "water": []}
    for k, n in enumerate(names):
        d, f = depth(best == k)
        if d.max() < 4:
            continue
        y, x = np.unravel_index(d.argmax(), d.shape)
        places["realms"].append([n, round(x * f / m.w, 4), round(y * f / m.h, 4), int(d.max())])
    d, f = depth(best < 0)
    for _ in range(2):
        if d.max() < 6:
            break
        y, x = np.unravel_index(d.argmax(), d.shape)
        places["water"].append([round(x * f / m.w, 4), round(y * f / m.h, 4)])
        yy, xx = np.ogrid[:d.shape[0], :d.shape[1]]
        d[(yy - y) ** 2 + (xx - x) ** 2 < (d.shape[1] * .3) ** 2] = 0
    return places


def draw(out, base, region, rivers, ext, out_w, lat0, name, line_scale=1.0, selected=None, tint=46):
    m = Map(ext, out_w, lat0)
    img = m.crop(base).convert("RGBA")
    best = realms(m, region)
    t = np.zeros((m.h, m.w, 4), np.uint8)
    for k, c in enumerate(REALM_COLORS):
        t[best == k] = (*rgb(c), tint)
    img = Image.alpha_composite(img, Image.fromarray(t, "RGBA"))
    lines = Image.new("RGBA", (m.w * SS, m.h * SS), (0, 0, 0, 0))
    dr = ImageDraw.Draw(lines)
    # Borders: the edges between two realms, as light dashes over a soft dark casing, as in the layer list.
    edge = (best != np.roll(best, 1, 1)) & (best >= 0) & (np.roll(best, 1, 1) >= 0)
    edge |= (best != np.roll(best, 1, 0)) & (best >= 0) & (np.roll(best, 1, 0) >= 0)
    edge[:2] = edge[-2:] = False
    edge[:, :2] = edge[:, -2:] = False
    ys, xs = np.nonzero(edge)
    rc, rd = 1.5 * line_scale * SS, 0.85 * line_scale * SS
    period = max(3, int(5 * line_scale))
    for y, x in zip(ys, xs):
        dr.ellipse([x * SS - rc, y * SS - rc, x * SS + rc, y * SS + rc], fill=(40, 36, 52, 60))
    for y, x in zip(ys, xs):
        if ((x + y) // period) % 2 == 0:
            dr.ellipse([x * SS - rd, y * SS - rd, x * SS + rd, y * SS + rd], fill=(242, 236, 252, 235))
    # Rivers: each chain as a smooth curve that grows wider downstream.
    for ch in rivers:
        pts = [m.px(a, b) for a, b, _ in ch]
        if not any(-20 < x < m.w + 20 and -20 < y < m.h + 20 for x, y in pts):
            continue
        sm = chaikin(pts)
        flows = np.interp(np.linspace(0, 1, len(sm)), np.linspace(0, 1, len(ch)), [c for _, _, c in ch])
        for (x0, y0), (x1, y1), f in zip(sm, sm[1:], flows):
            w = (0.7 + 0.55 * np.log2(max(f, 1))) * line_scale * SS
            dr.line([x0 * SS, y0 * SS, x1 * SS, y1 * SS], fill=(62, 118, 168, 235), width=max(1, int(round(w))))
            dr.ellipse([x1 * SS - w / 2, y1 * SS - w / 2, x1 * SS + w / 2, y1 * SS + w / 2], fill=(62, 118, 168, 235))
    if selected is not None:
        # The selection is a mask of its own, so the screen can draw it in the accent of its theme.
        sel = best == selected
        e = sel ^ np.roll(sel, 1, 0) | sel ^ np.roll(sel, 1, 1)
        mask = Image.new("L", (m.w * SS, m.h * SS), 0)
        md = ImageDraw.Draw(mask)
        ys, xs = np.nonzero(e)
        for y, x in zip(ys, xs):
            md.ellipse([x * SS - 3, y * SS - 3, x * SS + 3, y * SS + 3], fill=255)
        fill = Image.fromarray((sel * 40).astype(np.uint8)).resize((m.w * SS, m.h * SS))
        a = np.maximum(np.asarray(mask), np.asarray(fill))
        # One picture for each theme, in its accent, with a halo so it reads on any terrain.
        halo = np.asarray(Image.fromarray(np.asarray(mask)).filter(ImageFilter.MaxFilter(7)))
        for theme, col, hal in (("stone", (222, 238, 210), (0, 0, 0)), ("fog", (31, 42, 28), (255, 255, 255))):
            rgbc = np.zeros(a.shape + (4,), np.uint8)
            rgbc[...] = (*hal, 0)
            rgbc[..., 3] = (halo * .8).astype(np.uint8)
            on = a > 0
            rgbc[on, :3] = col
            rgbc[on, 3] = np.maximum(a[on], rgbc[on, 3])
            Image.fromarray(rgbc, "RGBA").resize((m.w, m.h), Image.LANCZOS).save(f"{out}/{name.replace('.png', f'-sel-{theme}.png')}")
    img = Image.alpha_composite(img, lines.resize((m.w, m.h), Image.LANCZOS))
    img.convert("RGB").save(f"{out}/{name}")
    return label_places(best, m, REALM_NAMES)


def main():
    out = sys.argv[1]
    base = Image.open(f"{out}/world-flat.png").convert("RGB")
    a = np.asarray(base).astype(float) * 0.92 + 255 * 0.08  # ink on paper
    base = Image.fromarray(a.astype(np.uint8))
    region = np.load(f"{out}/region.npy")
    rivers = json.load(open(f"{out}/rivers.json"))
    labels = {
        "atlas-map": draw(out, base, region, rivers, (-78.0, 2.0, 14.0, 64.0), 1400, 36, "atlas-map.png", 1.3),
        "atlas-inset": draw(out, base, region, rivers, (-41.0, -26.0, 21.0, 32.5), 700, 27, "atlas-inset.png", 1.6),
        "flat-select": draw(out, base, region, rivers, (-112.0, 48.0, -14.0, 70.0), 2168, 0, "flat-select.png", 1.2, selected=9, tint=95),
    }
    with open(f"{out}/labels.js", "w") as fh:
        fh.write("const MAP_LABELS = " + json.dumps(labels) + ";\n")
    for name, ext, lat0 in [("page-1.png", (-180, 180, -70, 80), 0), ("page-3.png", (-62, -14, 22, 52), 36), ("page-4.png", (-70, 10, -55, -10), -30)]:
        draw(out, base, region, rivers, ext, 300, lat0, name, 0.6)


if __name__ == "__main__":
    main()
