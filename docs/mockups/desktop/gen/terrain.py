"""Draws the invented sample world of the desktop mockups: a height field on the sphere,
shaded with color bands and hillshade, on a globe and on a flat map.

Usage: python3 gen/terrain.py OUT_DIR
With TSEED=N and THUMB=LON,LAT, it writes only a small globe of the world of seed N.
Needs numpy and Pillow.
"""
import os
import sys

import numpy as np
from PIL import Image

W = int(os.environ.get("TW", 4096))
H = W // 2
SEED = int(os.environ.get("TSEED", 7))


def hash3(ix, iy, iz, seed):
    h = (ix * 73856093) ^ (iy * 19349663) ^ (iz * 83492791) ^ (seed * 2654435761)
    h = (h ^ (h >> 13)) * 1274126177
    h = h ^ (h >> 16)
    return (h & 0xFFFFFF).astype(np.float64) / 0xFFFFFF


def vnoise(p, seed):
    """Gradient noise in 3D with a quintic fade, about -1..1."""
    f = np.floor(p)
    t = p - f
    u = t * t * t * (t * (t * 6 - 15) + 10)
    i = f.astype(np.int64)
    out = 0
    for dx in (0, 1):
        for dy in (0, 1):
            for dz in (0, 1):
                a = hash3(i[0] + dx, i[1] + dy, i[2] + dz, seed) * 2 * np.pi
                b = np.arccos(hash3(i[0] + dx, i[1] + dy, i[2] + dz, seed + 977) * 2 - 1)
                g = (np.sin(b) * np.cos(a), np.sin(b) * np.sin(a), np.cos(b))
                d = g[0] * (t[0] - dx) + g[1] * (t[1] - dy) + g[2] * (t[2] - dz)
                w = (u[0] if dx else 1 - u[0]) * (u[1] if dy else 1 - u[1]) * (u[2] if dz else 1 - u[2])
                out = out + w * d
    return out * 1.9


def fbm(p, octaves, seed, lac=2.03, gain=0.5):
    s, a, n = 0, 1, 0
    for o in range(octaves):
        s = s + a * vnoise(p * (lac ** o), seed + o)
        n += a
        a *= gain
    return s / n


def ridged(p, octaves, seed):
    s, a, n, w = 0, 1, 0, 1
    for o in range(octaves):
        v = 1 - np.abs(vnoise(p * (2.1 ** o), seed + 50 + o))
        v = v * v * w
        w = np.clip(v * 1.6, 0, 1)
        s = s + a * v
        n += a
        a *= 0.55
    return s / n


def height_field():
    lon = (np.arange(W) + 0.5) / W * 2 * np.pi - np.pi
    lat = np.pi / 2 - (np.arange(H) + 0.5) / H * np.pi
    lon, lat = np.meshgrid(lon, lat)
    p = np.stack([np.cos(lat) * np.cos(lon), np.cos(lat) * np.sin(lon), np.sin(lat)])
    warp = np.stack([fbm(p * 1.6 + 11, 4, SEED + 1), fbm(p * 1.6 + 23, 4, SEED + 2), fbm(p * 1.6 + 37, 4, SEED + 3)])
    q = p + 0.35 * warp
    cont = fbm(q * 1.4, 8, SEED + 10) - 0.22 * np.abs(p[2]) ** 3 - 0.06
    mask = np.clip(cont * 7, -1, 1)
    land = np.clip(mask, 0, 1)
    belt = np.clip(1 - np.abs(fbm(q * 1.7 + 3, 4, SEED + 70)) * 3.2, 0, 1) ** 1.3
    mount = ridged(q * 3.2 + 5, 8, SEED + 20) * (0.25 + 0.75 * belt)
    detail = fbm(q * 7, 7, SEED + 30)
    hills = ridged(q * 11 + 2, 5, SEED + 80)
    rise = np.clip(cont * 4, 0, 1)
    h = np.where(mask > 0,
                 rise ** 0.9 * 700 + rise ** 0.7 * mount ** 1.8 * 5600 + (detail * 0.5 + 0.5) * 520 * rise ** 0.5 + hills ** 2 * 380 * rise,
                 -140 + np.minimum(cont * 7, 0) * 4600 + fbm(q * 6, 5, SEED + 40) * 90)
    # A mid-ocean ridge as a ridged band.
    h = np.where(mask < -0.3, h + (ridged(q * 3 + 9, 5, SEED + 60) ** 3) * 1600, h)
    return h, lat


STOPS = [  # height in m, color
    (-6000, (30, 50, 68)), (-3500, (40, 68, 90)), (-1500, (58, 94, 116)), (-400, (88, 128, 146)),
    (-60, (126, 168, 182)), (0, (150, 186, 190)),
    (1, (104, 132, 92)), (250, (128, 150, 100)), (600, (164, 170, 118)), (1100, (190, 180, 132)),
    (1800, (178, 150, 110)), (2700, (146, 118, 96)), (3500, (164, 152, 144)), (4300, (232, 230, 226)),
]


def tint(h):
    hs = np.array([s[0] for s in STOPS], float)
    cs = np.array([s[1] for s in STOPS], float)
    out = np.empty(h.shape + (3,))
    for c in range(3):
        out[..., c] = np.interp(h, hs, cs[:, c])
    return out


def shade(h, lat):
    dx = (np.roll(h, -1, 1) - np.roll(h, 1, 1)) / (2 * np.maximum(np.cos(lat), 0.05) * 9770)
    dy = (np.roll(h, 1, 0) - np.roll(h, -1, 0)) / (2 * 9770)
    dx, dy = dx * 22, dy * 22
    az, alt = np.radians(315), np.radians(42)
    lx, ly, lz = np.cos(alt) * np.sin(az), np.cos(alt) * np.cos(az), np.sin(alt)
    n = np.sqrt(dx * dx + dy * dy + 1)
    s = (-dx * lx - dy * ly + lz) / n
    return s


def colored():
    h, lat = height_field()
    col = tint(h)
    s = shade(np.maximum(h, -200) , lat)
    k = np.where(h > 0, 0.42 + 0.78 * s, 0.86 + 0.2 * s)
    col = np.clip(col * k[..., None], 0, 255)
    # A thin dark coast.
    land = h > 0
    edge = land ^ np.roll(land, 1, 0) | land ^ np.roll(land, 1, 1)
    col[edge] = col[edge] * 0.72
    return col, h


def globe(col, size, lon0, lat0, graticule=True):
    ss = 2
    n = size * ss
    y, x = np.mgrid[0:n, 0:n]
    u = (x + 0.5) / n * 2 - 1
    v = 1 - (y + 0.5) / n * 2
    r2 = u * u + v * v
    inside = r2 <= 1
    z = np.sqrt(np.clip(1 - r2, 0, 1))
    la0, lo0 = np.radians(lat0), np.radians(lon0)
    lat = np.arcsin(np.clip(z * np.sin(la0) + v * np.cos(la0), -1, 1))
    lon = lo0 + np.arctan2(u, z * np.cos(la0) - v * np.sin(la0))
    px = ((lon + np.pi) % (2 * np.pi)) / (2 * np.pi) * W
    py = (np.pi / 2 - lat) / np.pi * H
    c = col[np.clip(py.astype(int), 0, H - 1), np.clip(px.astype(int), 0, W - 1)]
    if graticule:
        d = 15
        glat = np.degrees(lat) / d
        glon = np.degrees(lon) / d
        fw = 0.02 * ss / (size / 600)
        line = (np.abs(glat - np.round(glat)) < fw) | ((np.abs(glon - np.round(glon)) < fw / np.maximum(np.cos(lat), .15)) & (np.abs(np.degrees(lat)) < 75))
        c = np.where(line[..., None], c * 0.955 + 255 * 0.045, c)
    # A soft edge: darker toward the limb.
    limb = 0.78 + 0.22 * z ** 0.45
    c = c * limb[..., None]
    a = np.clip((1 - np.sqrt(r2)) * n / 1.5, 0, 1) * 255
    img = np.dstack([np.clip(c, 0, 255), a]).astype(np.uint8)
    return Image.fromarray(img, "RGBA").resize((size, size), Image.LANCZOS)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "."
    os.makedirs(out, exist_ok=True)
    col, h = colored()
    if os.environ.get("THUMB"):
        # A card of the start screen: a small globe of another world.
        lon, lat = (float(v) for v in os.environ["THUMB"].split(","))
        globe(col, 480, lon, lat, graticule=False).save(f"{out}/thumb-{SEED}.png")
        return
    Image.fromarray(col.astype(np.uint8)).save(f"{out}/world-flat.png")
    globe(col, 1600, -32, 18).save(f"{out}/world-globe.png")
    np.save(f"{out}/height.npy", h.astype(np.float32))


if __name__ == "__main__":
    main()
