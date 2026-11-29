"""Draws the globe and map pictures of the Isotherm mockups.

The terrain is the sample heightmap of the app. The climate fields are
synthetic: they come from latitude, height, land and sea, and the distance to
the coast, and they only need to look plausible. Needs numpy and Pillow.

    python3 docs/mockups/isotherm/gen/fields.py
"""
import json
import math
import os
import sys
import time

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
SRC = os.path.join(ROOT, "crates", "isotherm-app", "data", "earth.png")
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "..", "assets")

W, H = 1440, 720  # climate grid
FW, FH = 2880, 1440  # colour grid
R_KM = 6371.0
JUL, JAN = 6, 0
RNG = np.random.default_rng(7)
T0 = time.time()


def log(msg):
    print("%6.1fs  %s" % (time.time() - T0, msg), flush=True)


# ---------------------------------------------------------------- resampling


def cubic_matrix(n_in, n_out, wrap):
    """Catmull-Rom weights from n_in cell centres to n_out cell centres."""
    x = (np.arange(n_out) + 0.5) * n_in / n_out - 0.5
    i0 = np.floor(x).astype(int)
    t = x - i0
    w = [
        ((-t + 2) * t - 1) * t / 2,
        ((3 * t - 5) * t * t + 2) / 2,
        ((-3 * t + 4) * t + 1) * t / 2,
        (t - 1) * t * t / 2,
    ]
    m = np.zeros((n_out, n_in), np.float32)
    rows = np.arange(n_out)
    for k in range(4):
        idx = i0 + k - 1
        idx = idx % n_in if wrap else np.clip(idx, 0, n_in - 1)
        np.add.at(m, (rows, idx), w[k])
    return m


_MATS = {}


def resample(f, w2, h2):
    """Resamples an equirectangular field (H, W[, C]) to (h2, w2)."""
    h1, w1 = f.shape[:2]
    kx = (w1, w2, True)
    ky = (h1, h2, False)
    for k in (kx, ky):
        if k not in _MATS:
            _MATS[k] = cubic_matrix(*k)
    mx, my = _MATS[kx], _MATS[ky]
    if f.ndim == 2:
        return my @ (f.astype(np.float32) @ mx.T)
    return np.stack([resample(f[..., c], w2, h2) for c in range(f.shape[2])], -1)


def lat_lon(w, h):
    lat = 90 - (np.arange(h) + 0.5) * 180 / h
    lon = -180 + (np.arange(w) + 0.5) * 360 / w
    return lat, lon


# ---------------------------------------------------------------- filters


def box_rows(f, radius):
    """Box blur along x with wrap; radius is a fractional width, one per row."""
    r0 = np.floor(radius).astype(int)
    t = (radius - r0)[:, None].astype(np.float32)
    return box_rows_int(f, r0) * (1 - t) + box_rows_int(f, r0 + 1) * t


def box_rows_int(f, radius):
    h, w = f.shape
    rmax = int(radius.max())
    pad = np.concatenate([f[:, -rmax - 1:], f, f[:, :rmax]], 1)
    c = np.cumsum(pad, 1, dtype=np.float64)
    x = np.arange(w)[None, :] + rmax + 1
    r = radius[:, None]
    rows = np.arange(h)[:, None]
    return ((c[rows, x + r] - c[rows, x - r - 1]) / (2 * r + 1)).astype(np.float32)


def box_cols(f, r):
    pad = np.concatenate([np.repeat(f[:1], r + 1, 0), f, np.repeat(f[-1:], r, 0)], 0)
    c = np.cumsum(pad, 0, dtype=np.float64)
    h = f.shape[0]
    y = np.arange(h) + r + 1
    return ((c[y + r] - c[y - r - 1]) / (2 * r + 1)).astype(np.float32)


def blur_km(f, sigma_km):
    """Gaussian-like blur on the sphere: three box passes, wider in x near the poles."""
    h, w = f.shape
    lat, _ = lat_lon(w, h)
    px_km = 2 * math.pi * R_KM / w
    sy = sigma_km / px_km
    sx = sy / np.maximum(np.cos(np.radians(lat)), 0.05)
    ry = max(1, int(round(math.sqrt(12 * sy * sy / 3 + 1) / 2)))
    rx = np.clip(np.sqrt(12 * sx * sx / 3 + 1) / 2, 1, w // 3 - 1)
    for _ in range(3):
        f = box_rows(f, rx)
        f = box_cols(f, ry)
    return f


def upwind(f, length_km, wind, mode="mean"):
    """Exponential memory of f along the wind, per row; wind > 0 blows to the east."""
    h, w = f.shape
    lat, _ = lat_lon(w, h)
    dx = 2 * math.pi * R_KM / w * np.maximum(np.cos(np.radians(lat)), 0.05)
    a = np.exp(-dx / length_km).astype(np.float32)

    def run(g):
        y = g[:, 0].copy()
        out = np.empty_like(g)
        for _ in range(2):
            for x in range(w):
                if mode == "mean":
                    y = a * y + (1 - a) * g[:, x]
                else:
                    y = np.maximum(g[:, x], a * y)
                out[:, x] = y
        return out

    from_west = run(f)
    from_east = run(f[:, ::-1])[:, ::-1]
    k = ((wind + 1) / 2)[:, None]
    return k * from_west + (1 - k) * from_east


def upwind_y(f, length_km, from_south):
    """Exponential memory of f along the meridian, from the south or from the north."""
    h = f.shape[0]
    a = math.exp(-math.pi * R_KM / h / length_km)
    out = np.empty_like(f)
    rows = range(h - 1, -1, -1) if from_south else range(h)
    y = None
    for j in rows:
        y = f[j].copy() if y is None else a * y + (1 - a) * f[j]
        out[j] = y
    return out


def smoothstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0, 1)
    return t * t * (3 - 2 * t)


def value_noise_sphere(w, h, octaves, base_freq, seed):
    """Fractal value noise sampled on the unit sphere: no seam, no pole pinch."""
    lat, lon = lat_lon(w, h)
    la, lo = np.meshgrid(np.radians(lat), np.radians(lon), indexing="ij")
    p = np.stack([np.cos(la) * np.cos(lo), np.cos(la) * np.sin(lo), np.sin(la)], -1)
    rng = np.random.default_rng(seed)
    total = np.zeros((h, w), np.float32)
    amp, norm = 1.0, 0.0
    for o in range(octaves):
        freq = base_freq * 2 ** o
        n = int(freq * 2) + 3
        lattice = rng.random((n, n, n)).astype(np.float32)
        q = (p + 1) * freq
        i = np.floor(q).astype(int)
        t = q - i
        t = t * t * (3 - 2 * t)
        acc = 0
        for dx in (0, 1):
            for dy in (0, 1):
                for dz in (0, 1):
                    v = lattice[i[..., 0] + dx, i[..., 1] + dy, i[..., 2] + dz]
                    wgt = (t[..., 0] if dx else 1 - t[..., 0]) * (t[..., 1] if dy else 1 - t[..., 1]) * (
                        t[..., 2] if dz else 1 - t[..., 2])
                    acc = acc + v * wgt
        total += amp * acc
        norm += amp
        amp *= 0.5
    return total / norm


# ---------------------------------------------------------------- colour


def ramp(stops):
    xs = np.array([s[0] for s in stops], np.float32)
    cs = np.array([s[1] for s in stops], np.float32) / 255

    def f(v):
        v = np.asarray(v, np.float32)
        return np.stack([np.interp(v, xs, cs[:, c]) for c in range(3)], -1).astype(np.float32)

    return f


TEMP = ramp([
    (-40, (38, 34, 110)), (-30, (52, 92, 178)), (-20, (100, 150, 212)), (-10, (170, 204, 234)),
    (-4, (214, 228, 240)), (0, (244, 244, 240)), (6, (250, 245, 214)), (12, (252, 238, 178)),
    (18, (252, 226, 148)), (22, (250, 200, 112)), (26, (244, 162, 84)), (30, (232, 112, 60)),
    (35, (200, 58, 44)), (40, (128, 18, 32)),
])
PRECIP = ramp([
    (0, (216, 192, 146)), (20, (196, 178, 126)), (50, (150, 150, 88)), (85, (104, 138, 92)),
    (125, (52, 128, 128)), (180, (32, 98, 128)), (240, (26, 62, 104)), (300, (18, 34, 72)),
])
CHANGE = ramp([
    (-8, (84, 40, 120)), (-4, (150, 118, 184)), (-1, (226, 218, 234)), (0, (244, 243, 240)),
    (1, (242, 226, 200)), (3, (232, 186, 128)), (5.5, (204, 128, 62)), (8, (130, 66, 28)),
])
LAND = ramp([
    (0, (104, 158, 98)), (250, (128, 170, 104)), (700, (188, 186, 120)), (1300, (196, 160, 104)),
    (2200, (166, 122, 88)), (3200, (150, 120, 104)), (4300, (196, 190, 184)), (5600, (238, 238, 236)),
])
SEA = ramp([
    (-9000, (70, 92, 126)), (-5500, (92, 118, 152)), (-3500, (112, 140, 172)), (-1500, (136, 164, 194)),
    (-400, (162, 192, 218)), (-60, (184, 212, 230)), (0, (192, 218, 234)),
])

KOPPEN = [
    ("Af", (0, 0, 255), "Tropical rainforest"),
    ("Am", (0, 120, 255), "Tropical monsoon"),
    ("Aw", (70, 170, 250), "Tropical savanna"),
    ("BWh", (255, 0, 0), "Hot desert"),
    ("BWk", (255, 150, 150), "Cold desert"),
    ("BSh", (245, 165, 0), "Hot semi-arid"),
    ("BSk", (255, 220, 100), "Cold semi-arid"),
    ("Csa", (255, 255, 0), "Hot-summer Mediterranean"),
    ("Csb", (200, 200, 0), "Warm-summer Mediterranean"),
    ("Csc", (150, 150, 0), "Cold-summer Mediterranean"),
    ("Cwa", (150, 255, 150), "Monsoon humid subtropical"),
    ("Cwb", (100, 200, 100), "Subtropical highland"),
    ("Cwc", (50, 150, 50), "Cold subtropical highland"),
    ("Cfa", (200, 255, 80), "Humid subtropical"),
    ("Cfb", (100, 255, 80), "Temperate oceanic"),
    ("Cfc", (50, 200, 0), "Subpolar oceanic"),
    ("Dsa", (255, 0, 255), "Hot-summer Mediterranean continental"),
    ("Dsb", (200, 0, 200), "Warm-summer Mediterranean continental"),
    ("Dsc", (150, 50, 150), "Dry-summer subarctic"),
    ("Dsd", (150, 100, 150), "Dry-summer extremely cold subarctic"),
    ("Dwa", (170, 175, 255), "Monsoon hot-summer humid continental"),
    ("Dwb", (90, 120, 220), "Monsoon warm-summer humid continental"),
    ("Dwc", (75, 80, 180), "Monsoon subarctic"),
    ("Dwd", (50, 0, 135), "Monsoon extremely cold subarctic"),
    ("Dfa", (0, 255, 255), "Hot-summer humid continental"),
    ("Dfb", (55, 200, 255), "Warm-summer humid continental"),
    ("Dfc", (0, 125, 125), "Subarctic"),
    ("Dfd", (0, 70, 95), "Extremely cold subarctic"),
    ("ET", (178, 178, 178), "Tundra"),
    ("EF", (102, 102, 102), "Ice cap"),
]
K_INDEX = {k[0]: i for i, k in enumerate(KOPPEN)}
K_RGB = np.array([k[1] for k in KOPPEN], np.float32) / 255
OCEAN_SLATE = np.array([42, 53, 66], np.float32) / 255
SEA_ICE = np.array([108, 122, 138], np.float32) / 255
COAST_BLUE = np.array([150, 200, 236], np.float32) / 255


def desaturate(rgb, sat, bright):
    grey = (rgb * np.array([0.3, 0.59, 0.11], np.float32)).sum(-1, keepdims=True)
    return (grey + (rgb - grey) * sat) * bright


# ---------------------------------------------------------------- terrain


def load_heights():
    a = np.array(Image.open(SRC)).astype(np.float32) - 32768.0
    return a  # 512 x 1024, metres


def hillshade(h, w, hgt, exag):
    """Lambert shade of an equirectangular height grid, light from the north-west."""
    lat, _ = lat_lon(w, hgt)
    dy_m = math.pi * R_KM * 1000 / hgt
    dx_m = dy_m * np.maximum(np.cos(np.radians(lat)), 0.02)[:, None]
    gx = (np.roll(h, -1, 1) - np.roll(h, 1, 1)) / (2 * dx_m) * exag
    gy = np.zeros_like(h)
    gy[1:-1] = (h[:-2] - h[2:]) / (2 * dy_m) * exag  # positive = rises to the north
    n = np.stack([-gx, -gy, np.ones_like(h)], -1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)
    light = np.array([-0.5, 0.5, 0.7071], np.float32)
    light /= np.linalg.norm(light)
    flat = light[2]
    return (n @ light - flat).astype(np.float32)  # 0 on flat ground


# ---------------------------------------------------------------- climate


def wind_dir(lat):
    a = np.abs(lat)
    return np.tanh((a - 30) / 6) * np.tanh((65 - a) / 6)


def climate(h_m, sea=0.0, warm=0.0, wet=1.0, shift=0.0, locked=False, earth=False):
    """Synthetic monthly temperature (deg C) and precipitation (mm) on the climate grid."""
    h = h_m - sea
    lat, lon = lat_lon(W, H)
    LAT = np.repeat(lat[:, None], W, 1).astype(np.float32)
    LON = np.repeat(lon[None, :], H, 0).astype(np.float32)
    landf = np.clip(0.5 + h / 150, 0, 1).astype(np.float32)
    hl = np.maximum(h, 0).astype(np.float32)
    ht = np.maximum(h_m - max(sea, 0.0), 0).astype(np.float32)  # height for the lapse rate
    s = np.sin(np.radians(np.abs(LAT)))
    u = wind_dir(lat)

    iso = blur_km(landf, 900)
    up = upwind(landf, 1600, u)
    near = blur_km(landf, 250)
    c_raw = np.clip(0.35 * iso + 0.65 * up, 0, 1)
    cont = smoothstep(0.15, 0.95, c_raw) * (0.35 + 0.65 * near)
    lf_med = blur_km(landf, 1200)
    noise = value_noise_sphere(W, H, 4, 1.5, 3) - 0.5

    T = np.zeros((12, H, W), np.float32)
    P = np.zeros((12, H, W), np.float32)

    if locked:
        z = np.cos(np.radians(LAT)) * np.cos(np.radians(LON))
        Tb = np.interp(z, [-1, -0.3, 0, 0.15, 0.35, 0.55, 1], [-50, -36, -4, 6, 14, 22, 34]).astype(np.float32)
        Tb = Tb - 0.006 * ht + 3 * noise
        Pb = 8 + 300 * np.clip(z, 0, 1) ** 5 + 85 * np.exp(-((z - 0.25) / 0.18) ** 2)
        Pb *= np.where(z < 0, np.exp(z * 4), 1) * (0.7 + 0.3 * (1 - cont)) * (1 + 0.5 * noise)
        for m in range(12):
            T[m] = Tb + 0.6 * math.sin(2 * math.pi * m / 12)
            P[m] = np.maximum(Pb, 1)
        return T, P, landf

    # temperature
    nh = np.where(LAT > 0, 1.0, 0.45)
    west = np.clip((u + 0.2) / 1.2, 0, 1)[:, None]
    tann = 27 - 28 * s ** 2 - 18 * s ** 6 + warm * (1 + 1.6 * s ** 2)
    sea_w = 1 - upwind(landf, 2200, np.ones(H))
    tann += 4 * np.exp(-((np.abs(LAT) - 58) / 12) ** 2) * (1 - 0.6 * cont)
    tann += 9 * np.sqrt(sea_w) * s ** 2 * west * nh  # mild westerly coasts and seas
    cold_cur = landf_coast_west(landf, LAT)
    tann -= 4 * cold_cur
    tann -= 7 * cont * s ** 2
    tann += 6 * landf * np.exp(-((np.abs(LAT) - 20) / 13) ** 2)  # hot subtropical land
    tann -= 16 * s ** 8 * (LAT < 0)  # the cold south polar plateau
    tann += 2.0 * noise
    amp_sea = 1.0 + 3 * s + 16 * s ** 12
    amp_land = (2 + 22 * s ** 1.4) * np.where(LAT < 0, 0.8, 1.0)
    amp = amp_sea + (amp_land - amp_sea) * cont
    amp += 3.0 * landf * smoothstep(40, 50, np.abs(LAT)) * sea_w
    amp += 4.5 * landf * np.exp(-((np.abs(LAT) - 35) / 9) ** 2)  # hot summers, cool winters
    if warm:
        amp *= 1 - 0.015 * warm
    hemi = np.tanh(LAT / 8)
    peak = 6.4 + 0.7 * (1 - cont)
    for m in range(12):
        T[m] = tann + amp * hemi * np.cos(2 * math.pi * (m - peak) / 12) - 0.006 * ht

    # precipitation
    wgt = ((u + 1) / 2)[:, None]
    ocean_w = 1 - upwind(landf, 2200, np.ones(H))
    ocean_e = 1 - upwind(landf, 2200, -np.ones(H))
    avail = np.clip(0.2 + 0.55 * smoothstep(50, 62, np.abs(LAT)) + 0.7 * (wgt * ocean_w + (1 - wgt) * ocean_e) + 0.25 * (1 - iso), 0, 1)
    up_land_w = upwind(landf, 900, np.ones(H))
    east_side = up_land_w * (1 - upwind(landf, 900, -np.ones(H)))
    avail = np.clip(avail + 0.5 * east_side, 0, 1)
    ocean_eq = np.where(LAT > 0, 1 - upwind_y(landf, 1300, True), 1 - upwind_y(landf, 1300, False))
    monsoon = smoothstep(0.25, 0.6, lf_med) * smoothstep(0.15, 0.5, ocean_eq) * landf
    high = smoothstep(800, 2500, hl)
    high_pole = np.where(LAT > 0, upwind_y(high, 1500, False), upwind_y(high, 1500, True))
    monsoon *= 0.1 + 0.9 * smoothstep(0.04, 0.25, high_pole)  # a plateau poleward drives it
    avail = landf * avail + (1 - landf)
    barrier = upwind(hl, 700, u, mode="max")
    shadow = np.exp(-np.maximum(barrier - hl, 0) / 900)
    dhx = (np.roll(hl, -1, 1) - np.roll(hl, 1, 1)) / 2
    lift = np.clip(dhx * u[:, None] * -1, 0, None)  # rises against the wind
    lift = blur_km(np.minimum(lift, 400), 120)
    oro = 1 + np.clip(lift / 250, 0, 1.0)
    aridness = (1.0 / wet)
    for m in range(12):
        c = math.cos(2 * math.pi * (m - 6.8) / 12)
        summer = c * np.sign(LAT)
        cl = math.cos(2 * math.pi * (m - 6.3) / 12)
        itcz = 4.5 + 3.5 * c + lf_med * (-2 + (7.5 if cl > 0 else 11) * cl)
        p_itcz = 250 * np.exp(-((LAT - itcz) / (5.5 + 0.5 * lf_med)) ** 2)
        p_eq = 60 * np.exp(-(LAT / 9) ** 2) * (0.5 + 0.5 * ocean_e + 0.3 * landf)
        sub = 28 + shift + 6 * summer * (1 - 0.5 * lf_med)
        dry = 0.97 * np.exp(-((np.abs(LAT) - sub) / (8 + 4 * lf_med + 0.4 * shift)) ** 2)
        dry *= (1 - 0.8 * east_side) * (1 - 0.85 * monsoon * np.clip(summer, 0, 1))
        winter = (1 - summer) / 2
        storm = (35 + 65 * winter) * (1 + 0.8 * east_side) * np.exp(-((np.abs(LAT) - 46 - shift) / 13) ** 2)
        ecm = 380 * np.clip((summer + 0.6) / 1.6, 0, 1) ** 1.5 * np.exp(-((np.abs(LAT) - 27) / 12) ** 2) * east_side * landf
        p = (30 + storm) * avail + (p_itcz + p_eq) * avail ** 0.4
        p = p * (1 - dry * aridness ** 0.3) + ecm * (1 - 0.5 * dry)
        p += 300 * np.clip(summer, 0, 1) ** 1.5 * np.exp(-((np.abs(LAT) - 21) / 8) ** 2) * monsoon * (1 - 0.5 * dry)
        p *= 1 - 0.75 * np.clip(summer, 0, 1) * np.exp(-((np.abs(LAT) - 37) / 7) ** 2) * (1 - east_side)
        p *= 1 - 0.85 * cold_cur
        p *= np.clip(np.exp(0.045 * (T[m] - 12)), 0.3, 1.15)
        p *= oro * (0.15 + 0.85 * shadow) * wet * (1 + 0.35 * noise)
        P[m] = np.maximum(p, 1)
    for m in range(12):
        rec = 0.22 * blur_km(P[m], 1000) * landf * smoothstep(-5, 20, T[m])
        P[m] = blur_km(P[m] + rec * np.exp(-((np.abs(LAT) - 20) / 9) ** 2), 60)
    if earth:
        nudge(P, LAT, LON)
        nudge_winter(T, LAT, LON)
    return T, P, landf


def landf_coast_west(landf, LAT):
    """Cold currents: the sea to the west of a coast at 12 to 32 degrees cools and dries it."""
    sea_near = 1 - upwind(landf, 300, np.ones(landf.shape[0]))
    band = np.exp(-((np.abs(LAT) - 22) / 8) ** 2)
    return blur_km(np.clip(sea_near * 1.3, 0, 1) * band, 150) * landf


# Regional factors on precipitation for the sample Earth: latitude, longitude,
# radius in degrees, factor, and the months (None for all). They stand in for
# circulation that the simple rules above leave out.
EARTH_NUDGES = [
    (7, 46, 9, 0.2, None),  # Horn of Africa
    (-2, 38, 7, 0.35, None),  # East African plateau
    (6, 24, 7, 0.45, (0, 1, 2, 10, 11)),  # dry season north of the Congo
    (-1, 10, 5, 1.4, None),  # Gabon and the Gulf of Guinea coast
    (21, 46, 10, 0.25, None),  # Arabia
    (23, 8, 9, 0.12, None),  # central Sahara
    (-23, -60, 9, 2.4, None),  # Gran Chaco and the La Plata basin
    (-23, 14.5, 3, 0.4, None),  # Namib
    (-45, -68, 6, 0.35, None),  # Patagonia
    (22, 80, 9, 1.9, (5, 6, 7, 8)),  # Indian monsoon
    (28, 112, 9, 1.8, None),  # southern China
]


def nudge_winter(T, LAT, LON):
    """Milder winters where Atlantic air reaches far inland, over central and eastern Europe."""
    for la, lo, r, dt in ((52, 26, 10, 4.0),):
        d2 = (LAT - la) ** 2 + (((LON - lo + 180) % 360 - 180) * np.cos(np.radians(la))) ** 2
        w = np.exp(-d2 / (r * r))
        for m in range(12):
            T[m] += dt * w * (0.5 + 0.5 * math.cos(2 * math.pi * (m - 0.5) / 12))


def nudge(P, LAT, LON):
    for la, lo, r, f, months in EARTH_NUDGES:
        d2 = (LAT - la) ** 2 + (((LON - lo + 180) % 360 - 180) * np.cos(np.radians(la))) ** 2
        w = np.exp(-d2 / (r * r))
        for m in (months if months is not None else range(12)):
            P[m] *= f ** w


def aggregates(T, P, lat):
    """The monthly statistics that the Köppen classes need."""
    north = (lat > 0)[:, None]
    summer_mask = np.zeros((12, 1, 1), bool)
    summer_mask[3:9] = True
    smask = np.where(north[None], summer_mask, ~summer_mask)  # (12, H, W)
    big = 1e9
    Ps = np.where(smask, P, 0)
    Pw = np.where(~smask, P, 0)
    return {
        "tann": T.mean(0),
        "tcold": T.min(0),
        "thot": T.max(0),
        "t10": np.clip(T - 9.5, 0, 1).sum(0),  # months above 10 deg C, kept continuous
        "pann": P.sum(0),
        "pdry": P.min(0),
        "psum": Ps.sum(0),
        "pwin": Pw.sum(0),
        "psdry": np.where(smask, P, big).min(0),
        "pswet": Ps.max(0),
        "pwdry": np.where(~smask, P, big).min(0),
        "pwwet": Pw.max(0),
    }


def classify(a):
    tann, tcold, thot, t10 = a["tann"], a["tcold"], a["thot"], a["t10"]
    pann, pdry = a["pann"], a["pdry"]
    psdry, pswet, pwdry, pwwet = a["psdry"], a["pswet"], a["pwdry"], a["pwwet"]
    pth = np.where(a["pwin"] >= 0.7 * pann, 2 * tann,
                   np.where(a["psum"] >= 0.7 * pann, 2 * tann + 28, 2 * tann + 14))
    k = np.full(tann.shape, -1, np.int16)

    def put(cond, code):
        np.copyto(k, np.int16(K_INDEX[code]), where=cond & (k < 0))

    put(thot < 0, "EF")
    put(thot < 10, "ET")
    arid = pann < 10 * pth
    bw = pann < 5 * pth
    hot = tann >= 18
    put(arid & bw & hot, "BWh")
    put(arid & bw, "BWk")
    put(arid & hot, "BSh")
    put(arid, "BSk")
    put((tcold >= 18) & (pdry >= 60), "Af")
    put((tcold >= 18) & (pdry >= 100 - pann / 25), "Am")
    put(tcold >= 18, "Aw")
    dry_s = (psdry < 40) & (psdry < pwwet / 3) & (a["psum"] < a["pwin"])
    dry_w = pwdry < pswet / 10
    both = dry_s & dry_w
    dry_s = dry_s & ~(both & (a["psum"] > a["pwin"]))
    dry_w = dry_w & ~dry_s
    for grp, cond in (("C", tcold > 0), ("D", tcold <= 0)):
        for sec, sc in (("s", dry_s), ("w", dry_w), ("f", np.ones_like(dry_s))):
            base = cond & sc
            put(base & (thot >= 22), grp + sec + "a")
            put(base & (t10 >= 3.5), grp + sec + "b")
            if grp == "D":
                put(base & (tcold < -38), grp + sec + "d")
            put(base, grp + sec + "c")
    return k


def fine_classes(T, P):
    """The statistics of the Köppen classes on the colour grid, smoothly upsampled."""
    lat, _ = lat_lon(W, H)
    a = aggregates(T, P, lat)
    fa = {key: resample(v, FW, FH) for key, v in a.items()}
    return fa, a


# ---------------------------------------------------------------- projection


class View:
    """Pixel positions of a globe or flat map, with their latitude and longitude."""

    def __init__(self, size, kind, lon0=15.0, lat0=20.0, radius=0.46):
        self.kind = kind
        self._w = {}
        if kind == "flat":
            w, h = size
            self.shape = (h, w)
            lat, lon = lat_lon(w, h)
            la, lo = np.meshgrid(lat, lon, indexing="ij")
            self.mask = np.ones((h, w), bool)
            self.lat, self.lon = la.ravel(), lo.ravel()
            return
        n = size
        self.shape = (n, n)
        self.rpx = radius * n
        c = (np.arange(n) + 0.5 - n / 2) / self.rpx
        X, Y = np.meshgrid(c, -c)
        r = np.sqrt(X * X + Y * Y)
        self.r = r
        self.edge = np.clip((1 - r) * self.rpx + 0.5, 0, 1)
        self.mask = self.edge > 0
        x, y = X[self.mask], Y[self.mask]
        rr = np.minimum(r[self.mask], 1 - 1e-6)
        scale = np.where(r[self.mask] > rr, rr / np.maximum(r[self.mask], 1e-9), 1)
        x, y = x * scale, y * scale
        z = np.sqrt(np.maximum(1 - x * x - y * y, 0))
        self.z = z
        p0, l0 = math.radians(lat0), math.radians(lon0)
        lat = np.arcsin(np.clip(z * math.sin(p0) + y * math.cos(p0), -1, 1))
        lon = l0 + np.arctan2(x, z * math.cos(p0) - y * math.sin(p0))
        self.lat = np.degrees(lat)
        self.lon = (np.degrees(lon) + 180) % 360 - 180
        self._w = {}

    def weights(self, w, h):
        if (w, h) not in self._w:
            fx = (self.lon + 180) / 360 * w - 0.5
            fy = (90 - self.lat) / 180 * h - 0.5
            x0 = np.floor(fx).astype(np.int64)
            y0 = np.floor(fy).astype(np.int64)
            tx = (fx - x0).astype(np.float32)
            ty = (fy - y0).astype(np.float32)
            x1 = (x0 + 1) % w
            x0 = x0 % w
            y1 = np.clip(y0 + 1, 0, h - 1)
            y0 = np.clip(y0, 0, h - 1)
            self._w[(w, h)] = (x0, x1, y0, y1, tx, ty)
        return self._w[(w, h)]

    def sample(self, f):
        h, w = f.shape[:2]
        x0, x1, y0, y1, tx, ty = self.weights(w, h)
        if f.ndim == 3:
            tx, ty = tx[:, None], ty[:, None]
        top = f[y0, x0] * (1 - tx) + f[y0, x1] * tx
        bot = f[y1, x0] * (1 - tx) + f[y1, x1] * tx
        return top * (1 - ty) + bot * ty

    def full(self, v, fill=0.0):
        out = np.full(self.shape + v.shape[1:], fill, np.float32)
        out[self.mask] = v
        return out


def render(view, layer, hfine, sea=0.0):
    """Composites a layer for a view and returns an RGBA image."""
    hv = view.sample(hfine) - sea
    hf = view.full(hv)
    gy, gx = np.gradient(hf)
    g = np.sqrt(gx * gx + gy * gy)[view.mask] + 1e-3
    d = hv / g  # signed distance to the coast in pixels
    a = np.clip(0.5 + d, 0, 1)[:, None]
    if "classes" in layer:
        k = classify({key: view.sample(v) for key, v in layer["classes"].items()})
        land = K_RGB[k] * np.clip(1 + 0.7 * view.sample(layer["shade"]), 0.55, 1.3)[:, None]
    else:
        land = view.sample(layer["land"])
    rgb = land * a + view.sample(layer["sea"]) * (1 - a)
    if layer.get("coast") is not None:
        col, alpha, width = layer["coast"]
        line = np.clip(width / 2 + 0.5 - np.abs(d), 0, 1)[:, None] * alpha
        rgb = rgb * (1 - line) + col * line
    if layer.get("over") is not None:
        o = view.sample(layer["over"])
        rgb = rgb * (1 - o[:, 3:]) + o[:, :3] * o[:, 3:]
    if view.kind == "flat":
        img = view.full(rgb)
        alpha = np.ones(view.shape, np.float32)
    else:
        z = view.z[:, None]
        rgb = rgb * (0.92 + 0.08 * z ** 0.5)
        haze = 0.35 * (1 - smoothstep(0.0, 0.3, z))  # a thin rim at the limb only
        rgb = rgb * (1 - haze) + np.array([0.72, 0.77, 0.84], np.float32) * haze
        img = view.full(rgb)
        edge = view.edge
        glow_a = 0.5 * np.exp(-np.maximum(view.r - 1, 0) / 0.018) * (view.r > 0.98)
        glow = np.array([0.62, 0.68, 0.78], np.float32)
        alpha = edge + glow_a * (1 - edge)
        img = (img * edge[..., None] + glow * (glow_a * (1 - edge))[..., None]) / np.maximum(alpha, 1e-6)[..., None]
    out = np.concatenate([img, alpha[..., None]], -1)
    out = out * 255 + RNG.random(out.shape, dtype=np.float32) - 0.5
    return Image.fromarray(np.clip(out + 0.5, 0, 255).astype(np.uint8), "RGBA")


def save(img, name, size=None):
    # The globes render at 1600 px and ship at 1200 px, which covers the
    # largest globe on a screen at a pixel ratio of 2.
    if size is None and name.startswith("globe-"):
        size = (1200, 1200)
    if size and img.size != size:
        img = img.resize(size, Image.LANCZOS)
    img.save(os.path.join(OUT, name), optimize=True)
    log("wrote " + name)


# ---------------------------------------------------------------- layers


def shade_mult(hs, k):
    return np.clip(1 + k * hs, 0.55, 1.3)[..., None]


def terrain_layer(hfine, hs, sea=0.0):
    h = hfine - sea
    land = LAND(np.maximum(h, 0)) * shade_mult(hs, 1.1)
    seac = SEA(np.minimum(h, 0)) * shade_mult(hs, 0.35)
    return {"land": land, "sea": seac, "coast": None}


def class_layer(classes, hs):
    """Köppen classes, classified per output pixel so that their edges stay smooth."""
    ice = (1 - smoothstep(-24, -4, classes["tcold"]))[..., None] * 0.9
    sea = OCEAN_SLATE + (SEA_ICE - OCEAN_SLATE) * ice
    return {"classes": classes, "shade": hs, "sea": sea, "coast": (COAST_BLUE, 0.9, 2.2)}


def field_layer(field, fn, hs):
    f = resample(field, FW, FH)
    c = fn(f)
    land = c * shade_mult(hs, 0.4)
    sea = c
    return {"land": land, "sea": sea, "coast": (np.array([0.95, 0.97, 1.0], np.float32), 0.35, 1.0)}


def truecolor_layer(hfine, hs, T, P):
    pann = resample(P.sum(0), FW, FH)
    tann = resample(T.mean(0), FW, FH)
    thot = resample(T.max(0), FW, FH)
    tcold = resample(T.min(0), FW, FH)
    pet = np.clip(55 * (tann + 5), 300, 1800)
    moist = np.clip(pann / pet, 0, 2)
    forest = np.array([30, 62, 30], np.float32) / 255
    jungle = np.array([20, 58, 24], np.float32) / 255
    grass = np.array([104, 118, 58], np.float32) / 255
    steppe = np.array([158, 142, 92], np.float32) / 255
    desert = np.array([212, 180, 130], np.float32) / 255
    sand = np.array([226, 196, 146], np.float32) / 255
    tundra = np.array([112, 108, 88], np.float32) / 255
    ice = np.array([236, 242, 248], np.float32) / 255
    taiga = np.array([28, 50, 36], np.float32) / 255
    m = moist[..., None]
    green = jungle * smoothstep(18, 24, tcold)[..., None] + forest * (1 - smoothstep(18, 24, tcold)[..., None])
    green = green * smoothstep(-10, 2, tcold)[..., None] + taiga * (1 - smoothstep(-10, 2, tcold)[..., None])
    c = desert + (sand - desert) * smoothstep(22, 30, tann)[..., None]
    c = c + (steppe - c) * smoothstep(0.12, 0.35, m)
    c = c + (grass - c) * smoothstep(0.35, 0.7, m)
    c = c + (green - c) * smoothstep(0.65, 1.2, m)
    c = c + (tundra - c) * (1 - smoothstep(6, 14, thot))[..., None]
    c = c + (ice - c) * (1 - smoothstep(-2, 3, thot))[..., None]
    land = c * shade_mult(hs, 1.0)
    h = hfine
    deep = np.array([8, 26, 62], np.float32) / 255
    shelf = np.array([20, 64, 104], np.float32) / 255
    sea = deep + (shelf - deep) * smoothstep(-600, -40, h)[..., None]
    seaice = (1 - smoothstep(-9, -1, resample(T[2], FW, FH)))[..., None]
    sea = sea + (np.array([225, 235, 245], np.float32) / 255 - sea) * seaice * 0.95

    n1 = value_noise_sphere(FW // 2, FH // 2, 6, 4.0, 11)
    n2 = value_noise_sphere(FW, FH, 4, 16.0, 12)
    cl = np.kron(n1, np.ones((2, 2), np.float32)) * 0.65 + n2 * 0.35
    cl = blur_km(cl, 4)
    wet_now = 0.1 + 0.8 * smoothstep(10, 130, resample(P[JUL], FW, FH))
    v = (cl - 0.5) * 3.6 + (wet_now - 0.5) * 1.5
    alpha = smoothstep(0.08, 0.4, v) * 0.93
    over = np.concatenate([np.ones(alpha.shape + (3,), np.float32) * 0.97, alpha[..., None]], -1)
    return {"land": land, "sea": sea, "coast": None, "over": over}


# ---------------------------------------------------------------- data files


def hypsometry(src):
    lat, _ = lat_lon(src.shape[1], src.shape[0])
    wgt = np.repeat(np.cos(np.radians(lat))[:, None], src.shape[1], 1)
    lo = int(math.floor(src.min() / 100) * 100)
    hi = int(math.ceil(src.max() / 100) * 100)
    edges = np.arange(lo, hi + 100, 100)
    hist, _ = np.histogram(src, edges, weights=wgt)
    hist = hist / wgt.sum()
    return {
        "bin_m": 100,
        "low_m": lo,
        "high_m": hi,
        "bins": [{"low_m": int(edges[i]), "area": round(float(hist[i]), 6)} for i in range(len(hist))],
        "land_share_at_0": round(float(wgt[src > 0].sum() / wgt.sum()), 4),
        "note": "area is the share of the whole sphere in each 100 m bin, weighted by cos(lat)",
    }


def climographs(T, P, h, kgrid):
    pts = [("Temperate oceanic place", 51.5, 0.0), ("Hot desert", 23.0, 10.0), ("Tropical place", 0.0, 20.0)]
    out = []
    for label, la, lo in pts:
        j = int((90 - la) / 180 * H)
        i = int((lo + 180) / 360 * W)
        k = KOPPEN[int(kgrid[j, i])]
        out.append({
            "label": label, "lat": la, "lon": lo, "height_m": int(round(float(h[j, i]))),
            "koppen": k[0], "koppen_name": k[2],
            "temperature_c": [round(float(v), 1) for v in T[:, j, i]],
            "precipitation_mm": [int(round(float(v))) for v in P[:, j, i]],
        })
    return {"months": ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
            "points": out}


def legend(kgrid, landf):
    lat, _ = lat_lon(W, H)
    wgt = np.cos(np.radians(lat))[:, None] * (landf > 0.5) * (lat > -60)[:, None]  # no Antarctica
    total = wgt.sum()
    rows = []
    for i, (code, rgb, name) in enumerate(KOPPEN):
        share = float((wgt * (kgrid == i)).sum() / total)
        if share > 0.0005:
            rows.append({"code": code, "name": name, "color": "#%02X%02X%02X" % rgb, "share": round(share, 4)})
    rows.sort(key=lambda r: -r["share"])
    return {"classes": rows}


def write_json(obj, name):
    with open(os.path.join(OUT, name), "w") as f:
        json.dump(obj, f, indent=1)
    log("wrote " + name)


# ---------------------------------------------------------------- main


def warming(lat, landf):
    """Monthly warming from tripled CO2: strong in the Arctic winter, more over land, small over the Southern Ocean."""
    LAT = lat[:, None]
    land = blur_km(landf, 300)
    noise = value_noise_sphere(W, H, 3, 1.5, 31) - 0.5
    arctic = 9.6 * smoothstep(52, 84, LAT)
    south = -1.6 * smoothstep(35, 55, -LAT) * (1 - smoothstep(62, 72, -LAT)) + 7.5 * smoothstep(64, 84, -LAT)
    out = []
    for m in range(12):
        winter = 0.5 + 0.5 * math.cos(2 * math.pi * (m - 0.5) / 12)  # 1 in the northern winter
        ocean = 3.0 + 2.2 * smoothstep(22, 50, LAT) + south + arctic * (0.45 + 0.75 * winter)
        mult = 1 + land * (0.7 - 0.28 * smoothstep(25, 45, np.abs(LAT)) - 0.7 * smoothstep(50, 70, LAT))
        out.append(ocean * mult * (1 + 0.15 * noise))
    out = np.array(out, np.float32)
    return out


def ridged(w, h, freq, seed, octaves=4):
    """Ridged multifractal noise on the sphere: sharp crests for mountain chains."""
    total, amp, norm = 0, 1.0, 0
    for o in range(octaves):
        n = value_noise_sphere(w, h, 1, freq * 2 ** o, seed + o)
        r = 1 - np.abs(2 * n - 1)
        total = total + amp * r ** 2
        norm += amp
        amp *= 0.5
    return total / norm


def invented_heights(seed, land, cap=None, freq=1.1, w=1024, h=512):
    """A plausible invented heightmap: warped continents, chains of ridges, shelves, ocean ridges."""
    lat, lon = lat_lon(w, h)
    c = value_noise_sphere(w, h, 6, freq, seed) + 0.35 * (value_noise_sphere(w, h, 4, 3 * freq, seed + 1) - 0.5)
    if cap is not None:  # pull land toward one centre for a supercontinent
        la, lo, r = cap
        la0, lo0 = np.radians(la), np.radians(lo)
        LA, LO = np.meshgrid(np.radians(lat), np.radians(lon), indexing="ij")
        cosd = np.sin(LA) * np.sin(la0) + np.cos(LA) * np.cos(la0) * np.cos(LO - lo0)
        c = c + 0.45 * smoothstep(math.cos(math.radians(r)), 1, cosd)
    wgt = np.cos(np.radians(lat))[:, None] * np.ones_like(c)
    order = np.argsort(c, axis=None)
    cum = np.cumsum(wgt.ravel()[order])
    thr = c.ravel()[order][np.searchsorted(cum, cum[-1] * (1 - land))]
    e = c - thr
    belt = 1 - np.abs(2 * value_noise_sphere(w, h, 3, 1.6, seed + 2) - 1)
    belt = smoothstep(0.55, 0.95, belt)
    rid = ridged(w, h, 5.0, seed + 10)
    hills = value_noise_sphere(w, h, 5, 8.0, seed + 3)
    inland = smoothstep(0.0, 0.12, e)
    land_h = 30 + 500 * inland + 600 * (hills - 0.5) * inland + 4200 * belt * rid ** 2.5 * smoothstep(0.0, 0.05, e)
    shelf = smoothstep(-0.05, 0.0, e)
    ocean_ridge = 1 - np.abs(2 * value_noise_sphere(w, h, 3, 1.3, seed + 4) - 1)
    deep = -4300 + 1800 * smoothstep(0.85, 1.0, ocean_ridge) * (0.6 + 0.4 * rid) + 400 * (hills - 0.5)
    sea_h = deep + (-90 - deep) * shelf ** 1.5
    hgt = np.where(e > 0, np.maximum(land_h, 5), np.minimum(sea_h, -5))
    return blur_km(hgt.astype(np.float32), 25)


def kareth_heights():
    """The heightmap of the invented world of the Vale mockups, from docs/mockups/gen/world.py."""
    path = os.path.join(ROOT, "docs", "mockups", "gen", "world.py")
    src = open(path).read()
    src = src[: src.index("def bands(")]
    env = {"__name__": "kareth"}
    argv = sys.argv
    sys.argv = ["world.py", "/tmp"]
    try:
        exec(compile(src, path, "exec"), env)
    finally:
        sys.argv = argv
    return np.array(env["E"], np.float32).reshape(env["H"], env["W"])


def land_view(src, size=960):
    """A globe view centred on the most land of a heightmap."""
    h, w = src.shape
    f = blur_km((src > 0).astype(np.float32), 1500)
    j, i = np.unravel_index(np.argmax(f), f.shape)
    lat, lon = lat_lon(w, h)
    return View(size, "globe", lon0=float(lon[i]), lat0=float(np.clip(lat[j], -30, 30)))


class World:
    """One terrain with its grids and hillshade."""

    def __init__(self, src):
        self.src = src
        self.hgrid = resample(src, W, H)
        self.hfine = resample(src, FW, FH)
        self.hs = blur_km(hillshade(self.hfine, FW, FH, 18.0), 6)

    def classes(self, **kw):
        T, P, _ = climate(self.hgrid, **kw)
        return class_layer(fine_classes(T, P)[0], self.hs)


def main():
    os.makedirs(OUT, exist_ok=True)
    src = load_heights()
    earth = World(src)
    hgrid, hfine, hs = earth.hgrid, earth.hfine, earth.hs
    write_json(hypsometry(src), "hypsometry.json")

    globe = View(1600, "globe")
    flat = View((2000, 1000), "flat")
    thumb = View(960, "globe")
    globe2 = View(3200, "globe")  # class layers render at twice the size
    flat2 = View((4000, 2000), "flat")
    locked_view = View(960, "globe", lon0=50.0, lat0=15.0)
    log("views ready")

    T, P, landf = climate(hgrid, earth=True)
    kfine, agg = fine_classes(T, P)
    kgrid = classify(agg)
    log("earth climate")
    write_json(climographs(T, P, hgrid, kgrid), "climograph.json")
    write_json(legend(kgrid, landf), "legend.json")

    terr = terrain_layer(hfine, hs)
    save(render(globe, terr, hfine), "globe-terrain.png")
    dim = dict(terr, land=desaturate(terr["land"], 0.25, 0.45), sea=desaturate(terr["sea"], 0.25, 0.45))
    save(render(globe, dim, hfine), "globe-terrain-dim.png")
    save(render(flat, terr, hfine), "flat-terrain.png")
    save(render(thumb, terr, hfine), "thumb-norun.png", (480, 480))

    kl = class_layer(kfine, hs)
    save(render(globe2, kl, hfine), "globe-koppen.png", (1600, 1600))
    save(render(flat2, kl, hfine), "flat-koppen.png", (2000, 1000))
    earth_thumb = render(thumb, kl, hfine)
    save(earth_thumb, "thumb-earth.png", (480, 480))
    save(earth_thumb, "preset-earth.png", (480, 480))

    tj = field_layer(T[JUL], TEMP, hs)
    save(render(globe, tj, hfine), "globe-temp-jul.png")
    save(render(flat, tj, hfine), "flat-temp-jul.png")
    stale = dict(tj, land=desaturate(tj["land"], 0.6, 0.62), sea=desaturate(tj["sea"], 0.6, 0.62))
    save(render(globe, stale, hfine), "globe-temp-jul-stale.png")
    save(render(globe, field_layer(T[JAN], TEMP, hs), hfine), "globe-temp-jan.png")
    save(render(globe, field_layer(T.mean(0), TEMP, hs), hfine), "globe-temp-year.png")
    save(render(globe, field_layer(P[JUL], PRECIP, hs), hfine), "globe-precip-jul.png")
    save(render(globe, truecolor_layer(hfine, hs, T, P), hfine), "globe-truecolor.png")

    lat, _ = lat_lon(W, H)
    dT = warming(lat, landf)
    wgt = np.cos(np.radians(lat))[:, None]
    log("warming: global mean %.2f" % ((dT.mean(0) * wgt).mean() / wgt.mean()))
    save(render(globe, field_layer(dT.mean(0), CHANGE, hs), hfine), "globe-change-temp.png")
    save(render(globe, field_layer(T[JUL] + dT[JUL], TEMP, hs), hfine), "globe-temp-jul-hot.png")

    save(render(globe2, earth.classes(warm=5.0, shift=5.0, wet=0.9, earth=True), hfine),
         "globe-koppen-shifted.png", (1600, 1600))

    for name, kw, sea in (("thumb-arid.png", dict(sea=-2500.0, wet=0.45, warm=2.0), -2500.0),
                          ("thumb-ocean.png", dict(sea=650.0, wet=1.4, warm=3.0), 650.0)):
        save(render(thumb, earth.classes(**kw), hfine, sea), name, (480, 480))

    locked = render(locked_view, earth.classes(locked=True), hfine)
    save(locked, "thumb-locked.png", (480, 480))
    save(locked, "preset-locked.png", (480, 480))

    presets = (
        ("preset-arid.png", dict(wet=0.4, warm=1.5, earth=True)),
        ("preset-humid.png", dict(wet=1.7, warm=2.0, earth=True)),
        ("preset-cold.png", dict(warm=-5.5, shift=-3.0, wet=0.8, earth=True)),
        ("preset-hothouse.png", dict(warm=13.0, shift=7.0, wet=1.2, earth=True)),
    )
    for name, kw in presets:
        save(render(thumb, earth.classes(**kw), hfine), name, (480, 480))
    log("presets")

    view_w = View(960, "globe", lon0=20.0, lat0=22.0)
    kareth = World(kareth_heights())
    save(render(view_w, kareth.classes(), kareth.hfine), "world-kareth.png", (480, 480))
    thal = World(invented_heights(101, 0.13, freq=2.4))
    save(render(land_view(thal.src), thal.classes(warm=3.0, wet=1.4), thal.hfine), "world-thalassa.png", (480, 480))
    dune = World(invented_heights(202, 0.42, cap=(15, 20, 70)))
    save(render(view_w, dune.classes(warm=3.0, wet=0.55), dune.hfine), "world-dune.png", (480, 480))
    umbra = World(invented_heights(303, 0.3))
    Tu, _, _ = climate(umbra.hgrid, locked=True)
    save(render(locked_view, field_layer(Tu.mean(0), TEMP, umbra.hs), umbra.hfine), "world-umbra.png", (480, 480))
    new = World(invented_heights(404, 0.33))
    save(render(land_view(new.src), terrain_layer(new.hfine, new.hs), new.hfine), "world-new.png", (480, 480))


if __name__ == "__main__":
    main()
