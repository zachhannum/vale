"""Cuts the regional map of the Atlas screen from the flat map of gen/vectors.py, with a light tint for each realm.

Usage: python3 gen/atlas.py ASSET_DIR
Writes atlas-map.png, the page pictures page-*.png, and the flat view flat-select.png.
"""
import sys

import numpy as np
from PIL import Image

# The extent of the map frame: longitude and latitude in degrees.
EXTENT = (-78.0, 2.0, 14.0, 64.0)
REALM_COLORS = ["#c9a66b", "#9fb47a", "#b98a7a", "#c7b56f", "#8fa7a0", "#b49ac0", "#a3b6c9",
                "#c28f5d", "#8fb08a", "#d0b48a", "#a58f6f", "#b6a0a0", "#93a68f", "#c4a7c0"]


def crop(img, ext, out_w, aspect_lat):
    W, H = img.size
    lo0, lo1, la0, la1 = ext
    box = ((lo0 + 180) / 360 * W, (90 - la1) / 180 * H, (lo1 + 180) / 360 * W, (90 - la0) / 180 * H)
    # A plain stretch by the cosine of the middle latitude stands in for a conic projection.
    k = np.cos(np.radians(aspect_lat))
    out_h = int(out_w * (box[3] - box[1]) / ((box[2] - box[0]) * k))
    return img.resize((out_w, out_h), Image.LANCZOS, box=box)


# The flat view of the World workspace: its extent, and the realm that the screen selects.
FLAT_EXTENT = (-112.0, 48.0, -14.0, 70.0)
SELECTED = 9


def flat_view(out, flat, region):
    """The flat view with the Realms layer shown, and one realm selected."""
    W, H = flat.size
    tint = np.zeros(region.shape + (4,), np.uint8)
    for k, c in enumerate(REALM_COLORS):
        tint[region == k] = (*(int(c[i:i + 2], 16) for i in (1, 3, 5)), 135)
    sel = (region == SELECTED).astype(np.uint8) * 255
    tint = Image.fromarray(tint, "RGBA").resize((W, H), Image.NEAREST)
    img = Image.alpha_composite(flat.convert("RGBA"), tint)
    # A smooth outline of the selected realm, in the accent color.
    m = np.asarray(Image.fromarray(sel).resize((W, H), Image.BILINEAR)) > 127
    edge = m ^ np.roll(m, 2, 0) | m ^ np.roll(m, 2, 1) | m ^ np.roll(m, -2, 0) | m ^ np.roll(m, -2, 1)
    fill = np.zeros((H, W, 4), np.uint8)
    fill[m] = (60, 140, 244, 46)
    fill[edge] = (90, 160, 255, 255)
    img = Image.alpha_composite(img, Image.fromarray(fill, "RGBA")).convert("RGB")
    lo0, lo1, la0, la1 = FLAT_EXTENT
    box = ((lo0 + 180) / 360 * W, (90 - la1) / 180 * H, (lo1 + 180) / 360 * W, (90 - la0) / 180 * H)
    img.resize((2168, int(2168 * (box[3] - box[1]) / (box[2] - box[0]))), Image.LANCZOS, box=box).save(f"{out}/flat-select.png")


def main():
    out = sys.argv[1]
    flat = Image.open(f"{out}/world-flat-base.png").convert("RGB")
    region = np.load(f"{out}/region.npy")
    tint = np.zeros(region.shape + (4,), np.uint8)
    for k, c in enumerate(REALM_COLORS):
        tint[region == k] = (*(int(c[i:i + 2], 16) for i in (1, 3, 5)), 70)
    tint = Image.fromarray(tint, "RGBA").resize(flat.size, Image.BILINEAR)
    lit = Image.alpha_composite(flat.convert("RGBA"), tint).convert("RGB")
    # Paper: lift the colors a little, as ink on paper.
    a = np.asarray(lit).astype(float)
    a = a * 0.9 + 255 * 0.1
    lit = Image.fromarray(a.astype(np.uint8))
    crop(lit, EXTENT, 1400, 36).save(f"{out}/atlas-map.png")
    flat_view(out, flat, region)
    # The inset frame: the delta around Hallowford and Tirmouth.
    crop(lit, (-46.0, -28.0, 24.5, 38.0), 700, 31).save(f"{out}/atlas-inset.png")
    # Small pages for the page list.
    crop(lit, (-180, 180, -70, 80), 300, 0).save(f"{out}/page-1.png")
    crop(lit, (-62, -14, 22, 52), 300, 36).save(f"{out}/page-3.png")
    crop(lit, (-70, 10, -55, -10), 300, -30).save(f"{out}/page-4.png")


if __name__ == "__main__":
    main()
