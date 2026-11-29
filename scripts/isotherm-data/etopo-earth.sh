#!/usr/bin/env bash
# Downloads ETOPO 2022 and writes the terrain of the Earth preset to
# crates/isotherm-import/data/earth.png. The download stays in
# target/isotherm-data.
#
#   scripts/isotherm-data/etopo-earth.sh
set -euo pipefail
source "$(dirname "$0")/env.sh"

url="https://www.ngdc.noaa.gov/thredds/fileServer/global/ETOPO2022/60s/60s_surface_elev_netcdf/ETOPO_2022_v1_60s_N90W180_surface.nc"
file="$data/ETOPO_2022_v1_60s_N90W180_surface.nc"
if [ ! -f "$file" ]; then
	curl --fail --location --retry 4 --output "$file.part" "$url"
	mv "$file.part" "$file"
fi
$python "$root/scripts/isotherm-data/earth_png.py" "$file" "$root/crates/isotherm-import/data/earth.png"
