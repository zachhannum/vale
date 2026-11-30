"""Averages the observations of the Earth preset onto the cells of cube
grids, by area, and writes one reference file for each grid.

The sources are the climatology and the Köppen-Geiger map of Beck et al.
(2023) for 1991 to 2020, at 0.5° for the grids 32 and 64 and at 0.1° for the
larger grids, so that a pixel is smaller than a cell, the ERA5 monthly means of 1991 to 2020, GPCP
version 2.3 for 1991 to 2020, and the hourly drifters of the NOAA Global
Drifter Program for 1991 to 2020. The format of a reference file is at
`write_file`. The script decodes each file that it writes and compares the
values with the values before the rounding.

    observations.py DATA_DIR SMALL_DIR LARGE_DIR [FACE_SIZE...]

The grids 32 and 64 go to SMALL_DIR, and the larger grids go to LARGE_DIR.
"""

import glob
import io
import os
import re
import struct
import sys
import zipfile
import zlib

import numpy as np
import tifffile
import xarray as xr
import zarr

# The share of a cell that the observations must cover for the cell to
# count as land or as sea.
HALF = 0.5
# The share of a cell under sea ice that counts toward the extent.
EXTENT_COVER = 0.15
# The radius of the Earth preset, in km.
RADIUS_KM = 6371.0
# The resolutions of the climatology of Beck et al.: the name in the file
# names, the pixel size in degrees, and the sub-points along each side of a
# pixel, for the area weights.
BECK_COARSE = ("0p5", 0.5, 5)
BECK_FINE = ("0p1", 0.1, 2)
# The sub-points along each side of a pixel of GPCP.
SUB_GPCP = 25
# The grids that go to the small folder, which is in the repository.
SMALL_GRIDS = (32, 64)
# The days of each month in a year of 365 days.
DAYS = np.array([31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31], dtype=np.float64)
# The depths of the ERA5 soil layers, in cm.
SOIL_LAYERS_CM = np.array([7.0, 21.0, 72.0, 189.0])
# A drifter month of a cell counts when it has this many hourly values, and
# a cell has a current when it has at least DRIFTER_MONTHS such months.
DRIFTER_HOURS = 24
DRIFTER_MONTHS = 6
YEARS = (1991, 2020)
MISSING = -32768

# The fields of a reference file, in file order: key, unit, periods, scale,
# offset.
FIELDS = [
    ("temperature", "degC", 12, 0.02, 0.0),
    ("precipitation", "mm/day", 12, 0.01, 0.0),
    ("pressure", "hPa", 12, 0.1, 1000.0),
    ("wind_east", "m/s", 12, 0.02, 0.0),
    ("wind_north", "m/s", 12, 0.02, 0.0),
    ("cloud_cover", "1", 12, 0.002, 0.0),
    ("sea_surface_temperature", "degC", 12, 0.02, 0.0),
    ("dew_point", "degC", 12, 0.02, 0.0),
    ("snowfall", "mm/day", 12, 0.002, 0.0),
    ("soil_water", "m3/m3", 12, 0.0005, 0.0),
    ("runoff", "mm/day", 12, 0.01, 0.0),
    ("current_east", "m/s", 1, 0.001, 0.0),
    ("current_north", "m/s", 1, 0.001, 0.0),
]

ATTRIBUTION = [
    "# The observations of the Earth preset on the cells of a cube grid.",
    "# Written by scripts/isotherm-data/observations.py. Do not edit.",
    "# The values are area averages of these data sets, made by the Isotherm project.",
    "# Land temperature and precipitation, and the Köppen-Geiger classes: Beck, H. E., et al. (2023),"
    " High-resolution (1 km) Köppen-Geiger maps for 1901-2099 based on constrained CMIP6 projections,"
    " Scientific Data 10, 724, https://doi.org/10.1038/s41597-023-02549-6;"
    " data version 2, 1991-2020, https://doi.org/10.6084/m9.figshare.21789074, CC BY 4.0.",
    "# Sea temperature, pressure, wind, cloud cover, sea surface temperature, dew point, snowfall,"
    " soil water, runoff, global mean, and sea ice: ERA5 monthly averaged data on single levels,"
    " 1991-2020 (Hersbach et al., 2019, Copernicus Climate Change Service),"
    " https://doi.org/10.24381/cds.f17050d7, from the copy of NSF NCAR,"
    " https://doi.org/10.5065/P8GT-0R61, CC BY 4.0. Contains modified Copernicus Climate Change"
    " Service information. Neither the European Commission nor ECMWF is responsible for any use"
    " of the information.",
    "# Sea precipitation: Robert Adler, Mathew Sapiano, Jian-Jian Wang and NOAA CDR Program (2016),"
    " NOAA Climate Data Record (CDR) of Precipitation - GPCP Monthly, Version 2.3, 1991-2020,"
    " NOAA National Centers for Environmental Information (NCEI), https://doi.org/10.7289/V56971M6,"
    " from the copy of NOAA PSL (https://psl.noaa.gov). The CDR use agreement says: the CDR data"
    " sets are non-proprietary, publicly available, and no restrictions are placed upon their use.",
    "# Surface currents: Elipot, Shane; Sykulski, Adam; Lumpkin, Rick; Centurioni, Luca; Pazos, Mayra"
    " (2022), Hourly location, current velocity, and temperature collected from Global Drifter Program"
    " drifters world-wide, version 2.01.1, drogued drifters 1991-2020, NOAA National Centers for"
    " Environmental Information, https://doi.org/10.25921/x46c-3620, from the copy on AWS Open Data."
    " NOAA data disseminated through NODD are open to the public and can be used as desired."
    " These values are averages made from NOAA data, not original NOAA data.",
]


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


class Overlap:
    """The area that each pixel of a regular latitude-longitude grid shares
    with each cell of a cube grid. Each pixel splits into `sub` by `sub`
    points, and each point has the weight cos(latitude). A point beyond a
    pole has no weight."""

    def __init__(self, lat, lon, step, sub, n):
        offsets = ((np.arange(sub) + 0.5) / sub - 0.5) * step
        sub_lat = (lat[:, None] + offsets[None, :]).ravel()
        sub_lon = (lon[:, None] + offsets[None, :]).ravel()
        glat, glon = np.meshgrid(sub_lat, sub_lon, indexing="ij")
        w = np.clip(np.cos(np.radians(glat)), 0.0, None).ravel()
        w[np.abs(glat.ravel()) > 90] = 0.0
        rows = np.repeat(np.arange(lat.size), sub)
        cols = np.repeat(np.arange(lon.size), sub)
        pixel = (rows[:, None] * lon.size + cols[None, :]).ravel()
        self.count = 6 * n * n
        key = pixel * self.count + cells_of(glat.ravel(), glon.ravel(), n)
        key, inverse = np.unique(key, return_inverse=True)
        self.weight = np.bincount(inverse, w)
        self.pixel = key // self.count
        self.cell = key % self.count
        self.total = np.bincount(self.cell, self.weight, self.count)

    def mean(self, values, mask=None):
        """The weighted mean of each cell of `values`, which has the periods
        first and the pixels last, over the pixels of `mask`, and the share
        of each cell that those pixels cover. A cell with no pixel is NaN."""
        keep = slice(None) if mask is None else mask[self.pixel]
        cell, weight, pixel = self.cell[keep], self.weight[keep], self.pixel[keep]
        covered = np.bincount(cell, weight, self.count)
        values = values.reshape(-1, values.shape[-1])
        sums = np.stack([np.bincount(cell, weight * v[pixel], self.count) for v in values])
        with np.errstate(invalid="ignore", divide="ignore"):
            return sums / covered, covered / self.total


def unzip(data, archive, member, name):
    """The path of a member of a zip file, extracted once."""
    path = os.path.join(data, name)
    if not os.path.exists(path):
        with zipfile.ZipFile(os.path.join(data, archive)) as z:
            with z.open(member) as src, open(path + ".part", "wb") as out:
                out.write(src.read())
        os.replace(path + ".part", path)
    return path


def read_beck(data, resolution):
    """The monthly temperature in °C and precipitation in mm per day of the
    climatology at a resolution, the Köppen-Geiger class of each pixel, the
    pixel centers, and the resolution."""
    name, step, _ = resolution
    rows, cols = round(180 / step), round(360 / step)
    path = unzip(data, f"climate_data_{name}.zip", f"1991_2020/ensemble_mean_{name}.nc", f"beck_ensemble_mean_{name}.nc")
    with xr.open_dataset(path) as ds:
        t = ds["air_temperature"].transpose("time", "lat", "lon").values.astype(np.float64)
        p = ds["precipitation"].transpose("time", "lat", "lon").values.astype(np.float64)
        lat, lon = ds["lat"].values.astype(np.float64), ds["lon"].values.astype(np.float64)
    if t.shape != (12, rows, cols) or lat[0] < lat[-1] or lon[0] > lon[-1]:
        sys.exit(f"{path}: unexpected grid {t.shape}")
    p /= DAYS[:, None, None]
    with zipfile.ZipFile(os.path.join(data, "koppen_geiger_tif.zip")) as z:
        raw = z.read(f"1991_2020/koppen_geiger_{name}.tif")
    with tifffile.TiffFile(io.BytesIO(raw)) as tif:
        classes = tif.asarray()
        tie = tif.pages[0].geotiff_tags["ModelTiepoint"]
        scale = tif.pages[0].geotiff_tags["ModelPixelScale"]
    # The map has its first pixel at the corner (-180, 90), and the
    # climatology has its first center half a pixel from that corner.
    if classes.shape != (rows, cols) or list(tie[3:5]) != [-180.0, 90.0] or not np.allclose(scale[:2], step):
        sys.exit(f"koppen_geiger_{name}.tif: unexpected grid")
    if not np.isclose(lat[0], 90 - step / 2) or not np.isclose(lon[0], -180 + step / 2):
        sys.exit(f"{path}: unexpected first pixel {lat[0]}, {lon[0]}")
    return t.reshape(12, -1), p.reshape(12, -1), classes.ravel().astype(np.int64), lat, lon, resolution


def read_gpcp(data):
    """The monthly precipitation of GPCP in mm per day, the mean of 1991 to
    2020, and the pixel centers."""
    path = os.path.join(data, "precip.mon.mean.nc")
    with xr.open_dataset(path, decode_times=False) as ds:
        units = ds["time"].attrs["units"]
        times = ds["time"].values
        precip = ds["precip"].values.astype(np.float64)
        lat, lon = ds["lat"].values.astype(np.float64), ds["lon"].values.astype(np.float64)
    match = re.fullmatch(r"days since (\d+)-(\d+)-(\d+).*", units)
    if not match:
        sys.exit(f"{path}: unknown time units {units!r}")
    y, m, d = (int(g) for g in match.groups())
    origin = np.datetime64(f"{y:04d}-{m:02d}-{d:02d}")
    month = (origin + times.astype("timedelta64[D]")).astype("datetime64[M]").astype(np.int64)
    year, month = month // 12 + 1970, month % 12
    if (year[0], month[0]) != (1979, 0):
        sys.exit(f"{path}: starts in {year[0]}-{month[0] + 1}")
    keep = (year >= YEARS[0]) & (year <= YEARS[1])
    if keep.sum() != 12 * (YEARS[1] - YEARS[0] + 1):
        sys.exit(f"{path}: {keep.sum()} months in {YEARS}")
    clim = np.stack([precip[keep & (month == k)].mean(axis=0) for k in range(12)])
    return clim.reshape(12, -1), lat, lon


def era5_paths(data, product, var):
    paths = sorted(glob.glob(os.path.join(data, "era5", f"e5.moda.{product}.{var}.*.nc")))
    years = sorted({re.search(r"\.(\d{4})010100_", os.path.basename(p)).group(1) for p in paths})
    if years != [str(y) for y in range(YEARS[0], YEARS[1] + 1)]:
        sys.exit(f"ERA5 {var}: years {years[:1]} to {years[-1:]}, need 1991 to 2020")
    return paths


def era5_climatology(data, var, name, product="an.sfc"):
    """The mean of each month of an ERA5 variable over 1991 to 2020, with the
    months first and the points last. The files load one year at a time."""
    paths = era5_paths(data, product, var)
    total = None
    for p in paths:
        with xr.open_dataset(p) as ds:
            v = ds[name].values.astype(np.float64)
        if v.shape[0] != 12:
            sys.exit(f"{p}: {v.shape[0]} months")
        total = v if total is None else total + v
    return (total / len(paths)).reshape(12, -1)


def read_era5(data):
    """The ERA5 fields in the units of the reference file, the land-sea mask,
    and the point centers."""
    with xr.open_dataset(os.path.join(data, "era5", "lsm.nc")) as ds:
        lsm = ds["LSM"].values
        lsm = (lsm[0] if lsm.ndim == 3 else lsm).astype(np.float64).ravel()
        lat, lon = ds["latitude"].values.astype(np.float64), ds["longitude"].values.astype(np.float64)
    fields = {
        "t2m": era5_climatology(data, "128_167_2t", "VAR_2T") - 273.15,
        "ice": np.nan_to_num(era5_climatology(data, "128_031_ci", "CI")),
        "pressure": era5_climatology(data, "128_151_msl", "MSL") / 100.0,
        "wind_east": era5_climatology(data, "128_165_10u", "VAR_10U"),
        "wind_north": era5_climatology(data, "128_166_10v", "VAR_10V"),
        "cloud_cover": era5_climatology(data, "128_164_tcc", "TCC"),
        "sea_surface_temperature": era5_climatology(data, "128_034_sstk", "SSTK") - 273.15,
        "dew_point": era5_climatology(data, "128_168_2d", "VAR_2D") - 273.15,
        "snowfall": era5_climatology(data, "128_144_sf", "SF", "fc.sfc.accumu") * 1000.0,
        "runoff": era5_climatology(data, "128_205_ro", "RO", "fc.sfc.accumu") * 1000.0,
    }
    soil = 0.0
    for k, depth in enumerate(SOIL_LAYERS_CM):
        soil = soil + depth * era5_climatology(data, f"128_0{39 + k}_swvl{k + 1}", f"SWVL{k + 1}")
    fields["soil_water"] = soil / SOIL_LAYERS_CM.sum()
    return fields, lsm, lat, lon


def read_drifters(data, grids):
    """The yearly mean drifter velocity of each cell of each grid, in m/s, as
    the mean of the monthly means of 1991 to 2020 over the months that have
    DRIFTER_HOURS hourly values. A cell with fewer than DRIFTER_MONTHS such
    months is NaN. Only drogued drifters count."""
    store = os.path.join(data, "gdp")
    arrays = {k: zarr.open_array(os.path.join(store, k), mode="r") for k in ("time", "lat", "lon", "ve", "vn", "drogue_status")}
    size = arrays["time"].shape[0]
    start = (np.datetime64(f"{YEARS[0]}-01-01") - np.datetime64("1970-01-01")).astype("timedelta64[s]").astype(np.float64)
    end = (np.datetime64(f"{YEARS[1] + 1}-01-01") - np.datetime64("1970-01-01")).astype("timedelta64[s]").astype(np.float64)
    sums = {n: np.zeros((3, 12 * 6 * n * n)) for n in grids}
    block = arrays["drogue_status"].chunks[0]
    kept = 0
    for i in range(0, size, block):
        b = {k: a[i : i + block] for k, a in arrays.items()}
        good = (
            (b["drogue_status"] == 1)
            & (b["time"] >= start)
            & (b["time"] < end)
            & np.isfinite(b["ve"])
            & np.isfinite(b["vn"])
            & np.isfinite(b["lat"])
            & np.isfinite(b["lon"])
        )
        if not good.any():
            continue
        kept += int(good.sum())
        month = (b["time"][good].astype("datetime64[s]").astype("datetime64[M]").astype(np.int64)) % 12
        ve, vn = b["ve"][good].astype(np.float64), b["vn"][good].astype(np.float64)
        for n in grids:
            key = cells_of(b["lat"][good], b["lon"][good], n) * 12 + month
            count = 12 * 6 * n * n
            sums[n][0] += np.bincount(key, None, count)
            sums[n][1] += np.bincount(key, ve, count)
            sums[n][2] += np.bincount(key, vn, count)
    out = {}
    for n in grids:
        hours, east, north = (s.reshape(-1, 12) for s in sums[n])
        enough = hours >= DRIFTER_HOURS
        months = enough.sum(axis=1)
        with np.errstate(invalid="ignore", divide="ignore"):
            east = np.where(enough, east / hours, 0.0).sum(axis=1) / months
            north = np.where(enough, north / hours, 0.0).sum(axis=1) / months
        full = months >= DRIFTER_MONTHS
        out[n] = (np.where(full, east, np.nan), np.where(full, north, np.nan))
    return out, kept


def quantize(values, scale, offset):
    """The i16 values of a plane, with MISSING where `values` is NaN, and the
    number of values that the range of i16 clips."""
    q = np.round((values - offset) / scale)
    finite = np.isfinite(q)
    clipped = int((finite & ((q < -32767) | (q > 32767))).sum())
    q = np.where(finite, np.clip(q, -32767, 32767), MISSING).astype(np.int16)
    return q, clipped


def encode_plane(q):
    """The bytes of a plane: the differences of neighbor values, with
    wrapping i16 arithmetic, as the low bytes and then the high bytes."""
    d = np.diff(q.astype(np.int16), prepend=np.int16(0)).astype("<i2")
    pairs = d.view(np.uint8).reshape(-1, 2)
    return pairs[:, 0].tobytes() + pairs[:, 1].tobytes()


def write_file(path, header, kind, majority, planes):
    """Writes a reference file: the ASCII magic "ISOREF01", then one zlib
    stream with the header text after its u32 length, the kind of each
    cell, the majority class of each cell, and the planes of i16 values."""
    text = "\n".join(header).encode("utf-8")
    body = struct.pack("<I", len(text)) + text + kind.astype(np.uint8).tobytes() + majority.astype(np.uint8).tobytes()
    body += b"".join(encode_plane(q) for q in planes)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".part", "wb") as f:
        f.write(b"ISOREF01" + zlib.compress(body, 9))
    os.replace(path + ".part", path)


def read_file(path):
    """The header lines, the kinds, the majority classes, and the decoded
    values of each field of a reference file, with NaN where no data."""
    with open(path, "rb") as f:
        raw = f.read()
    if raw[:8] != b"ISOREF01":
        raise ValueError(f"{path}: bad magic")
    body = zlib.decompress(raw[8:])
    (length,) = struct.unpack_from("<I", body)
    header = body[4 : 4 + length].decode("utf-8").split("\n")
    n = next(int(l.split()[1]) for l in header if l.startswith("face_size "))
    count = 6 * n * n
    at = 4 + length
    kind = np.frombuffer(body, np.uint8, count, at)
    majority = np.frombuffer(body, np.uint8, count, at + count)
    at += 2 * count
    fields = {}
    for line in header:
        if not line.startswith("field "):
            continue
        _, key, _, periods, scale, offset = line.split()
        out = []
        for _ in range(int(periods)):
            low = np.frombuffer(body, np.uint8, count, at).astype(np.uint16)
            high = np.frombuffer(body, np.uint8, count, at + count).astype(np.uint16)
            at += 2 * count
            q = np.cumsum((low | (high << 8)).view(np.int16), dtype=np.int16)
            out.append(np.where(q == MISSING, np.nan, float(offset) + float(scale) * q.astype(np.float64)))
        fields[key] = np.stack(out)
    if at != len(body):
        raise ValueError(f"{path}: {len(body) - at} bytes left over")
    return header, kind, majority, fields


def grid_values(n, beck, gpcp, era5, drifters):
    """The kinds, the majority classes, the fields, the global mean, and
    the sea-ice extent of one grid."""
    count = 6 * n * n
    b_t, b_p, b_class, b_lat, b_lon, (_, step, sub) = beck
    beck_overlap = Overlap(b_lat, b_lon, step, sub, n)
    valid = np.isfinite(b_t).all(axis=0) & np.isfinite(b_p).all(axis=0)
    land_t, land_share = beck_overlap.mean(b_t, valid)
    land_p, _ = beck_overlap.mean(b_p, valid)
    # The area of each class in each cell, over the classified pixels.
    o = beck_overlap
    cls = b_class[o.pixel]
    area = np.bincount(o.cell * 31 + cls, o.weight, count * 31).reshape(count, 31)
    area[:, 0] = 0.0
    majority = np.where(area.max(axis=1) > 0, area.argmax(axis=1), 0)

    g_p, g_lat, g_lon = gpcp
    sea_p, _ = Overlap(g_lat, g_lon, 2.5, SUB_GPCP, n).mean(g_p)

    fields, lsm, e_lat, e_lon, e_overlap = era5
    sea, land = lsm < 0.5, lsm >= 0.5
    sea_t, sea_share = e_overlap[n].mean(fields["t2m"], sea)
    kind = np.where(land_share >= HALF, 1, np.where(sea_share >= HALF, 2, 0)).astype(np.uint8)
    is_land, is_sea = kind == 1, kind == 2
    out = {}
    out["temperature"] = np.where(is_land, land_t, np.where(is_sea, sea_t, np.nan))
    out["precipitation"] = np.where(is_land, land_p, np.where(is_sea, sea_p, np.nan))
    for key in ("pressure", "wind_east", "wind_north", "cloud_cover", "dew_point", "snowfall"):
        out[key], _ = e_overlap[n].mean(fields[key])
    sst = fields["sea_surface_temperature"]
    sst_mean, _ = e_overlap[n].mean(sst, np.isfinite(sst).all(axis=0))
    out["sea_surface_temperature"] = np.where(is_sea, sst_mean, np.nan)
    for key in ("soil_water", "runoff"):
        mean, _ = e_overlap[n].mean(fields[key], land)
        out[key] = np.where(is_land, mean, np.nan)
    east, north = drifters[n]
    out["current_east"] = np.where(is_sea, east, np.nan)[None]
    out["current_north"] = np.where(is_sea, north, np.nan)[None]

    # The sea-ice extent counts the cells with ERA5 sea over HALF of the cell.
    ice_mean, _ = e_overlap[n].mean(fields["ice"], sea)
    cell_area = cell_areas(n) * RADIUS_KM**2
    lat_c = centers(n)[:, 0]
    extent = np.zeros((2, 12))
    for m in range(12):
        covered = (sea_share >= HALF) & (ice_mean[m] >= EXTENT_COVER)
        extent[0, m] = cell_area[covered & (lat_c >= 0)].sum()
        extent[1, m] = cell_area[covered & (lat_c < 0)].sum()
    return kind, majority, out, extent


def main(data, small_dir, large_dir, *sizes):
    grids = sorted(int(s) for s in sizes) or [32, 64, 128, 256]
    print("reading Beck et al. (2023) and GPCP", flush=True)
    becks = {}
    for n in grids:
        resolution = BECK_COARSE if n in SMALL_GRIDS else BECK_FINE
        if resolution not in becks:
            becks[resolution] = read_beck(data, resolution)
        becks[n] = becks[resolution]
    gpcp = read_gpcp(data)
    print("reading ERA5", flush=True)
    fields, lsm, e_lat, e_lon = read_era5(data)
    # The rows at the poles are points with no width.
    glat = np.repeat(e_lat, e_lon.size)
    w = np.cos(np.radians(glat))
    w[np.abs(glat) >= 90] = 0.0
    global_mean = float((fields["t2m"] * w).sum() / (12 * w.sum()))
    # Each ERA5 point is one sample, unless a cell of the finest grid then
    # has no sample. Then each point splits into 2 by 2 samples.
    overlap = {}
    for n in grids:
        o = Overlap(e_lat, e_lon, 0.25, 1, n)
        if (o.total == 0).any():
            print(f"grid {n}: {(o.total == 0).sum()} cells with no ERA5 point, splitting points 2 by 2")
            o = Overlap(e_lat, e_lon, 0.25, 2, n)
        if (o.total == 0).any():
            sys.exit(f"grid {n}: cells with no ERA5 sample")
        overlap[n] = o
    era5 = (fields, lsm, e_lat, e_lon, overlap)
    print("reading the drifters", flush=True)
    drifters, kept = read_drifters(data, grids)
    print(f"drifters: {kept} drogued hourly values in {YEARS[0]} to {YEARS[1]}")

    for n in grids:
        kind, majority, values, extent = grid_values(n, becks[n], gpcp, era5, drifters)
        header = ATTRIBUTION + [
            f"face_size {n}",
            f"global_mean_c {global_mean:.3f}",
            f"ice_extent_north_km2 {' '.join(f'{x:.0f}' for x in extent[0])}",
            f"ice_extent_south_km2 {' '.join(f'{x:.0f}' for x in extent[1])}",
        ]
        planes = []
        for key, unit, periods, scale, offset in FIELDS:
            v = values[key]
            assert v.shape == (periods, 6 * n * n), (key, v.shape)
            header.append(f"field {key} {unit} {periods} {scale:g} {offset:g}")
            for period in v:
                q, clipped = quantize(period, scale, offset)
                if clipped:
                    sys.exit(f"grid {n}: {clipped} values of {key} out of range")
                planes.append(q)
        folder = small_dir if n in SMALL_GRIDS else large_dir
        path = os.path.join(folder, f"earth-{n}.bin")
        write_file(path, header, kind, majority, planes)
        check(path, kind, majority, values)
        report(path, n, kind, majority, values, global_mean, extent)


def check(path, kind, majority, values):
    """Decodes a written file and compares it with the values before the
    rounding."""
    _, k, m, decoded = read_file(path)
    if not (np.array_equal(k, kind) and np.array_equal(m, majority)):
        sys.exit(f"{path}: kinds or classes differ after decoding")
    for key, _, _, scale, _ in FIELDS:
        a, b = values[key], decoded[key]
        if not np.array_equal(np.isnan(a), np.isnan(b)):
            sys.exit(f"{path}: {key} has missing values in other cells after decoding")
        error = np.nanmax(np.abs(a - b), initial=0.0)
        if error > scale / 2 * (1 + 1e-6) + 1e-9:
            sys.exit(f"{path}: {key} differs by {error} after decoding, scale {scale}")
    print(f"{path}: decodes to the values within half a step")


def report(path, n, kind, majority, values, global_mean, extent):
    area = cell_areas(n)
    print(f"\n== grid {n}: {path}, {os.path.getsize(path)} bytes")
    print(f"land {int((kind == 1).sum())}, sea {int((kind == 2).sum())}, neither {int((kind == 0).sum())}, "
          f"with a class {int((majority > 0).sum())}, global mean {global_mean:.2f} °C")
    print("ice extent, million km²:", np.round(extent / 1e6, 2).tolist())
    print(f"{'field':<24}{'cells':>8}{'Jan':>10}{'Apr':>10}{'Jul':>10}{'Oct':>10}{'year':>10}")
    for key, *_ in FIELDS:
        v = values[key]
        present = np.isfinite(v).all(axis=0)
        mean = lambda x: (x[present] * area[present]).sum() / area[present].sum() if present.any() else np.nan
        cols = [mean(v[m]) for m in (0, 3, 6, 9)] if v.shape[0] == 12 else [np.nan] * 4
        cols.append(mean(v.mean(axis=0)))
        print(f"{key:<24}{int(present.sum()):>8}" + "".join(f"{c:>10.3f}" for c in cols))


if __name__ == "__main__":
    main(*sys.argv[1:])
