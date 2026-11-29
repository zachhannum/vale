#!/usr/bin/env bash
# Downloads the climatology of Beck et al. (2023), the ERA5 monthly means of
# 1991 to 2020, and ETOPO 2022, and writes the reference values of the Earth
# preset to crates/isotherm-sim/data/observations/earth-32.txt and
# earth-points.txt. The downloads stay in target/isotherm-data.
#
#   scripts/isotherm-data/observations.sh
set -euo pipefail
source "$(dirname "$0")/env.sh"

# The checks of the Earth preset use this grid.
face_size=32

# Downloads a URL to a file once, and retries a failed or short download.
fetch() {
	local url=$1 file=$2
	[ -s "$file" ] && return
	for try in 1 2 3 4; do
		# A server error can come back as a short body with no error code.
		if curl --fail --silent --location --output "$file.part" "$url" &&
			[ "$(wc -c <"$file.part")" -gt 100000 ]; then
			mv "$file.part" "$file"
			return
		fi
		sleep $((try * 5))
	done
	echo "cannot download $url" >&2
	return 1
}

# The 0.5° and 1° climatologies of Beck et al. (2023), version 2 on figshare.
fetch "https://ndownloader.figshare.com/files/61012816" "$data/climate_data_0p5.zip"
fetch "https://ndownloader.figshare.com/files/61012813" "$data/climate_data_1p0.zip"

# ETOPO 2022 at 60 arc seconds, for the heights of the points.
fetch "https://www.ngdc.noaa.gov/thredds/fileServer/global/ETOPO2022/60s/60s_surface_elev_netcdf/ETOPO_2022_v1_60s_N90W180_surface.nc" \
	"$data/ETOPO_2022_v1_60s_N90W180_surface.nc"

# The ERA5 monthly means on single levels, from the NSF NCAR copy (ds633.1).
era5="$data/era5"
mkdir -p "$era5"
base="https://osdf-director.osg-htc.org/ncar/rda/d633001/e5.moda.an.sfc"
fetch "$base/1991/e5.moda.an.sfc.128_172_lsm.ll025sc.1991010100_1991120100.nc" "$era5/lsm.nc"
for year in $(seq 1991 2020); do
	for var in 128_167_2t 128_031_ci; do
		name="e5.moda.an.sfc.$var.ll025sc.${year}010100_${year}120100.nc"
		fetch "$base/$year/$name" "$era5/$name" &
	done
	wait
done

$python "$root/scripts/isotherm-data/observations.py" "$data" "$face_size" \
	"$root/crates/isotherm-sim/data/observations/earth-$face_size.txt"
$python "$root/scripts/isotherm-data/points.py" "$data" \
	"$root/crates/isotherm-sim/data/observations/earth-points.txt"
