"""Writes the terrain of the Earth preset from the 60 s grid of ETOPO 2022.

The PNG is equirectangular, 2,048 by 1,024 pixels, 16-bit grey. A level minus
32,768 is the height in meters. Each pixel is the mean of the cells of ETOPO
whose centers are in it.
"""

import sys

import numpy as np
import xarray as xr
from PIL import Image

WIDTH, HEIGHT = 2048, 1024


def block_mean(z, rows, cols):
    """The mean of each block of `z`, for `rows` by `cols` blocks of near
    equal size."""
    r = np.arange(rows) * z.shape[0] // rows
    c = np.arange(cols) * z.shape[1] // cols
    sums = np.add.reduceat(np.add.reduceat(z, r, axis=0), c, axis=1)
    counts = np.outer(np.diff(np.append(r, z.shape[0])), np.diff(np.append(c, z.shape[1])))
    return sums / counts


def main(source, out):
    with xr.open_dataset(source) as ds:
        z = ds["z"]
        # Rows from the north.
        if z["lat"][0] < z["lat"][-1]:
            z = z.isel(lat=slice(None, None, -1))
        heights = block_mean(z.values.astype(np.float64), HEIGHT, WIDTH)
    levels = np.clip(np.round(heights) + 32768, 0, 65535).astype(np.uint16)
    Image.fromarray(levels).save(out, optimize=True)
    print(f"wrote {out}: {heights.min():.0f} m to {heights.max():.0f} m")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
