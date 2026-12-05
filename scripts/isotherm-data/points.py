"""Writes the yearly mean surface air temperature and the mean height of
each land point of the 1° climatology of Beck et al. (2023), without
Antarctica, for the check of the Earth preset at the resolution of the
terrain. The height is the mean of ETOPO 2022 over the land of the point.

    points.py DATA_DIR OUT
"""

import os
import sys
import zipfile

import numpy as np
import xarray as xr

# The southern limit of the points, in degrees, so that Antarctica is not
# in them.
ANTARCTICA_DEG = -60.0
# The ETOPO texels along one side of a point.
TEXELS = 60


def beck(data):
    """The yearly mean temperature of each 1° pixel in °C and its yearly
    mean precipitation in mm/day, NaN where the climatology has no land,
    with the latitude and the longitude of each row and column."""
    member = "1991_2020/ensemble_mean_1p0.nc"
    path = os.path.join(data, "beck_ensemble_mean_1p0.nc")
    if not os.path.exists(path):
        with zipfile.ZipFile(os.path.join(data, "climate_data_1p0.zip")) as z:
            with z.open(member) as src, open(path, "wb") as out:
                out.write(src.read())
    with xr.open_dataset(path) as ds:
        t = ds["air_temperature"].transpose("time", "lat", "lon").values.astype(np.float64)
        p = ds["precipitation"].transpose("time", "lat", "lon").values.astype(np.float64)
        lat, lon = ds["lat"].values, ds["lon"].values
    if t.shape[0] != 12:
        sys.exit(f"{path}: {t.shape[0]} months")
    # The precipitation of each month is in mm, so the year is their sum.
    return t.mean(axis=0), p.sum(axis=0) / 365.0, lat, lon


def heights(data):
    """The mean height of the land of each 1° pixel in m, with the rows
    from the south, and 0 where ETOPO has no land."""
    path = os.path.join(data, "ETOPO_2022_v1_60s_N90W180_surface.nc")
    with xr.open_dataset(path) as ds:
        z = ds["z"].values.astype(np.float32)
        lat = ds["lat"].values
    if lat[0] > lat[-1]:
        z = z[::-1]
    rows, cols = z.shape
    if rows != 180 * TEXELS or cols != 360 * TEXELS:
        sys.exit(f"{path}: {rows} by {cols} texels")
    blocks = z.reshape(180, TEXELS, 360, TEXELS)
    land = blocks > 0
    count = land.sum(axis=(1, 3))
    total = np.where(land, blocks, 0).sum(axis=(1, 3), dtype=np.float64)
    return np.where(count > 0, total / np.maximum(count, 1), 0.0)


def main(data, out):
    t, p, lat, lon = beck(data)
    h = heights(data)
    lines = [
        "# The land points of the Earth preset for the check at the resolution",
        "# of the terrain. Written by scripts/isotherm-data/points.py. Do not edit.",
        "#",
        "# Temperature and precipitation: the 1° climatology of 1991 to 2020 of",
        "# Beck et al. (2023),",
        "# https://doi.org/10.6084/m9.figshare.21789074, CC BY 4.0. Height: the",
        "# mean of ETOPO 2022 over the land of each point (NOAA National Centers",
        "# for Environmental Information, 2022), https://doi.org/10.25921/fd45-gt74,",
        "# public domain. The values are averages of these data sets, made by the",
        "# Isotherm project.",
        "#",
        "# A row: the latitude and the longitude of the point, the mean height of",
        "# its land in m, the yearly mean surface air temperature in °C, and the",
        "# yearly mean precipitation in mm/day.",
    ]
    count = 0
    for i, la in enumerate(lat):
        if la < ANTARCTICA_DEG:
            continue
        row = int(np.floor(la + 90.0))
        for j, lo in enumerate(lon):
            if not np.isfinite(t[i, j]):
                continue
            col = int(np.floor(lo + 180.0)) % 360
            lines.append(
                f"point {la:.2f} {lo:.2f} {h[row, col]:.0f} {t[i, j]:.2f} {p[i, j]:.3f}"
            )
            count += 1
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with open(out, "w") as f:
        f.write("\n".join(lines) + "\n")
    print(f"wrote {out}: {count} land points")


if __name__ == "__main__":
    main(*sys.argv[1:])
