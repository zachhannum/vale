"""Averages the observations of the Earth preset onto the cells of a cube
grid, by area, and writes the reference file of the checks.

Over land, the surface air temperature is the 0.5° climatology of Beck et
al. (2023) for 1991 to 2020. Over the sea, it is the ERA5 2 m temperature,
and the sea ice is the ERA5 sea-ice cover, as monthly means of 1991 to 2020.

    observations.py DATA_DIR FACE_SIZE OUT
"""

import glob
import os
import sys
import zipfile

import numpy as np
import xarray as xr

# The share of a cell that the observations must cover for the cell to
# count as land or as sea.
HALF = 0.5
# The share of a cell under sea ice that counts toward the extent.
EXTENT_COVER = 0.15
# The radius of the Earth preset, in km.
RADIUS_KM = 6371.0
# The subdivisions of each side of a pixel of Beck et al. for the area
# weights.
SUB = 5


def cells_of(lat, lon, n):
    """The cell of an equal-angle cube grid of face size `n` that holds each
    point, with the face order and the face coordinates of
    `isotherm_sim::grid`."""
    lat, lon = np.radians(lat), np.radians(lon)
    d = np.stack([np.cos(lat) * np.cos(lon), np.cos(lat) * np.sin(lon), np.sin(lat)])
    a = np.abs(d)
    axis = np.where((a[0] >= a[1]) & (a[0] >= a[2]), 0, np.where(a[1] >= a[2], 1, 2))
    pick = lambda k: np.take_along_axis(d, ((axis + k) % 3)[None], 0)[0]
    major = pick(0)
    face = 2 * axis + (major < 0)
    index = lambda f: np.clip(
        np.floor((np.arctan(f) / (np.pi / 4) + 1) / 2 * n), 0, n - 1
    ).astype(np.int64)
    x = index(pick(1) / np.abs(major))
    y = index(pick(2) / np.abs(major))
    return face * n * n + y * n + x


def centers(n):
    """The latitude and the longitude of each cell center, in degrees."""
    mid = np.tan(((np.arange(n) + 0.5) / n * 2 - 1) * np.pi / 4)
    out = []
    for face in range(6):
        axis = face // 2
        for y in range(n):
            for x in range(n):
                d = np.zeros(3)
                d[axis] = 1.0 if face % 2 == 0 else -1.0
                d[(axis + 1) % 3] = mid[x]
                d[(axis + 2) % 3] = mid[y]
                d /= np.linalg.norm(d)
                out.append((np.degrees(np.arcsin(d[2])), np.degrees(np.arctan2(d[1], d[0]))))
    return np.array(out)


def cell_areas(n):
    """The solid angle of each cell."""
    bound = np.tan((np.arange(n + 1) / n * 2 - 1) * np.pi / 4)
    corner = lambda a, b: np.arctan(a * b / np.sqrt(1 + a * a + b * b))
    a0, a1 = bound[:-1][None, :], bound[1:][None, :]
    b0, b1 = bound[:-1][:, None], bound[1:][:, None]
    face = corner(a1, b1) - corner(a0, b1) - corner(a1, b0) + corner(a0, b0)
    return np.tile(face.ravel(), 6)


def weighted_mean(cells, weights, values, count):
    """The weighted mean of `values` in each cell, and the weight of each
    cell. `values` has the months first."""
    weight = np.bincount(cells, weights, count)
    sums = np.stack([np.bincount(cells, weights * v, count) for v in values])
    with np.errstate(invalid="ignore", divide="ignore"):
        return sums / weight, weight


def beck(data, n):
    """The monthly land temperature of each cell, and the share of each
    cell that the climatology covers."""
    member = "1991_2020/ensemble_mean_0p5.nc"
    path = os.path.join(data, "beck_ensemble_mean_0p5.nc")
    if not os.path.exists(path):
        with zipfile.ZipFile(os.path.join(data, "climate_data_0p5.zip")) as z:
            with z.open(member) as src, open(path, "wb") as out:
                out.write(src.read())
    with xr.open_dataset(path) as ds:
        t = ds["air_temperature"].transpose("time", "lat", "lon").values.astype(np.float64)
        lat, lon = ds["lat"].values, ds["lon"].values
    # Each pixel of 0.5° splits into SUB by SUB points with its value.
    step = 0.5 / SUB
    offsets = (np.arange(SUB) + 0.5) * step - 0.25
    flat = lambda v: np.repeat(np.repeat(v, SUB, axis=-2), SUB, axis=-1)
    sub_lat = (lat[:, None] + offsets[None, :]).ravel()
    sub_lon = (lon[:, None] + offsets[None, :]).ravel()
    glat, glon = np.meshgrid(sub_lat, sub_lon, indexing="ij")
    cells = cells_of(glat.ravel(), glon.ravel(), n)
    w = np.cos(np.radians(glat.ravel()))
    count = 6 * n * n
    total = np.bincount(cells, w, count)
    t = flat(t).reshape(12, -1)
    valid = np.isfinite(t).all(axis=0)
    mean, weight = weighted_mean(cells[valid], w[valid], t[:, valid], count)
    return mean, weight / total


def era5_paths(data, var):
    paths = sorted(glob.glob(os.path.join(data, "era5", f"e5.moda.an.sfc.{var}.*.nc")))
    years = sorted({os.path.basename(p).split(".")[6][:4] for p in paths})
    if years != [str(y) for y in range(1991, 2021)]:
        sys.exit(f"ERA5 {var}: years {years[:1]} to {years[-1:]}, need 1991 to 2020")
    return paths


def climatology(paths, name):
    """The mean of each month over the files, with the months first."""
    total = None
    for p in paths:
        with xr.open_dataset(p) as ds:
            v = ds[name].values.astype(np.float64)
        if v.shape[0] != 12:
            sys.exit(f"{p}: {v.shape[0]} months")
        total = v if total is None else total + v
    return total / len(paths)


def era5(data, n):
    """The global mean of the 2 m temperature in °C, the monthly sea
    temperature of each cell, the share of sea of each cell, and the
    sea-ice extent of each hemisphere and month on the grid, in km²."""
    with xr.open_dataset(os.path.join(data, "era5", "lsm.nc")) as ds:
        lsm = ds["LSM"].values
        lsm = (lsm[0] if lsm.ndim == 3 else lsm).astype(np.float64)
        lat, lon = ds["latitude"].values, ds["longitude"].values
    t2m = climatology(era5_paths(data, "128_167_2t"), "VAR_2T") - 273.15
    ci = climatology(era5_paths(data, "128_031_ci"), "CI")
    glat, glon = np.meshgrid(lat, np.where(lon > 180, lon - 360, lon), indexing="ij")
    w = np.cos(np.radians(glat)).ravel()
    # The rows at the poles are points with no width.
    w[np.abs(glat.ravel()) >= 90] = 0.0
    global_mean = float((t2m.reshape(12, -1) * w).sum() / (12 * w.sum()))
    cells = cells_of(glat.ravel(), glon.ravel(), n)
    count = 6 * n * n
    total = np.bincount(cells, w, count)
    sea = lsm.ravel() < 0.5
    t_sea, weight = weighted_mean(cells[sea], w[sea], t2m.reshape(12, -1)[:, sea], count)
    share = weight / total
    ice = np.nan_to_num(ci.reshape(12, -1)[:, sea])
    ice_mean, _ = weighted_mean(cells[sea], w[sea], ice, count)
    area = cell_areas(n) * RADIUS_KM**2
    lat_c = centers(n)[:, 0]
    extent = np.zeros((2, 12))
    is_sea = share >= HALF
    for m in range(12):
        covered = is_sea & (ice_mean[m] >= EXTENT_COVER)
        extent[0, m] = area[covered & (lat_c >= 0)].sum()
        extent[1, m] = area[covered & (lat_c < 0)].sum()
    return global_mean, t_sea, share, extent


def main(data, n, out):
    n = int(n)
    land_t, land_share = beck(data, n)
    global_mean, sea_t, sea_share, extent = era5(data, n)
    c = centers(n)
    months = lambda v: " ".join(f"{x:.2f}" for x in v)
    lines = [
        "# The observations of the Earth preset on the cells of a cube grid.",
        "# Written by scripts/isotherm-data/observations.py. Do not edit.",
        "#",
        "# Land: the 0.5° climatology of 1991 to 2020 of Beck et al. (2023),",
        "# https://doi.org/10.6084/m9.figshare.21789074, CC BY 4.0.",
        "# Sea, global mean, and sea ice: ERA5 monthly averaged data on single",
        "# levels, 1991 to 2020 (Copernicus Climate Change Service, 2019),",
        "# https://doi.org/10.24381/cds.f17050d7, from the copy of NSF NCAR,",
        "# https://doi.org/10.5065/P8GT-0R61, CC BY 4.0. The values are averages",
        "# of these data sets, made by the Isotherm project.",
        "#",
        "# A cell row: land, sea, or neither, the index, the latitude and the",
        "# longitude of the center, and the monthly surface air temperature in °C.",
        f"face_size {n}",
        f"global_mean_c {global_mean:.3f}",
        f"ice_extent_north_km2 {' '.join(f'{x:.0f}' for x in extent[0])}",
        f"ice_extent_south_km2 {' '.join(f'{x:.0f}' for x in extent[1])}",
    ]
    for i in range(6 * n * n):
        head = f"{i} {c[i, 0]:.4f} {c[i, 1]:.4f}"
        if land_share[i] >= HALF:
            lines.append(f"land {head} {months(land_t[:, i])}")
        elif sea_share[i] >= HALF:
            lines.append(f"sea {head} {months(sea_t[:, i])}")
        else:
            lines.append(f"neither {head}")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with open(out, "w") as f:
        f.write("\n".join(lines) + "\n")
    land = sum(1 for l in lines if l.startswith("land"))
    sea = sum(1 for l in lines if l.startswith("sea"))
    print(f"wrote {out}: {land} land cells, {sea} sea cells, global mean {global_mean:.2f} °C")
    print("ice extent, million km²:", np.round(extent / 1e6, 2).tolist())


if __name__ == "__main__":
    main(*sys.argv[1:])
