#!/usr/bin/env bash
# Downloads the observations of the Earth preset and writes its reference
# files. Each reference file holds the observations on the cells of one grid.
# The files of the grids 32 and 64 go to crates/isotherm-sim/data/observations,
# and the files of 128 and 256 go to target/isotherm-data/reference. The script
# also writes earth-points.txt. The downloads stay in target/isotherm-data, and
# a file that is already there is not downloaded again.
#
#   scripts/isotherm-data/observations.sh [FACE_SIZE...]
#
# With no face size, the script writes all four grids.
set -euo pipefail
source "$(dirname "$0")/env.sh"

face_sizes=("$@")
[ ${#face_sizes[@]} -gt 0 ] || face_sizes=(32 64 128 256)

# Downloads a URL to a file once, and retries a failed or short download.
# A file smaller than MIN bytes (default 100000) counts as a failed download.
fetch() {
	local url=$1 file=$2 min=${3:-100000}
	[ -s "$file" ] && return
	for try in 1 2 3 4; do
		# A server error can come back as a short body with no error code.
		if curl --fail --silent --location --output "$file.part" "$url" &&
			[ "$(wc -c <"$file.part")" -ge "$min" ]; then
			mv "$file.part" "$file"
			return
		fi
		sleep $((try * 5))
	done
	echo "cannot download $url" >&2
	return 1
}

# The 0.1°, 0.5°, and 1° climatologies and the Köppen-Geiger maps of Beck et
# al. (2023), version 2 on figshare. The grids 128 and 256 use 0.1°.
fetch "https://ndownloader.figshare.com/files/61012831" "$data/climate_data_0p1.zip"
fetch "https://ndownloader.figshare.com/files/61012816" "$data/climate_data_0p5.zip"
fetch "https://ndownloader.figshare.com/files/61012813" "$data/climate_data_1p0.zip"
fetch "https://ndownloader.figshare.com/files/61012822" "$data/koppen_geiger_tif.zip"

# The monthly precipitation of GPCP version 2.3, from the copy of NOAA PSL.
fetch "https://downloads.psl.noaa.gov/Datasets/gpcp/precip.mon.mean.nc" "$data/precip.mon.mean.nc"

# ETOPO 2022 at 60 arc seconds, for the heights of the points.
fetch "https://www.ngdc.noaa.gov/thredds/fileServer/global/ETOPO2022/60s/60s_surface_elev_netcdf/ETOPO_2022_v1_60s_N90W180_surface.nc" \
	"$data/ETOPO_2022_v1_60s_N90W180_surface.nc"

# The ERA5 monthly means on single levels, from the NSF NCAR copy (ds633.1).
# The analysis files hold the state, and the forecast files hold the
# snowfall and the runoff as daily totals.
era5="$data/era5"
mkdir -p "$era5"
osdf="https://osdf-director.osg-htc.org/ncar/rda/d633001"
fetch "$osdf/e5.moda.an.sfc/1991/e5.moda.an.sfc.128_172_lsm.ll025sc.1991010100_1991120100.nc" "$era5/lsm.nc"
analysis="128_167_2t 128_031_ci 128_151_msl 128_165_10u 128_166_10v 128_164_tcc
	128_034_sstk 128_168_2d 128_039_swvl1 128_040_swvl2 128_041_swvl3 128_042_swvl4"
forecast="128_144_sf 128_205_ro"
for year in $(seq 1991 2020); do
	for var in $analysis; do
		name="e5.moda.an.sfc.$var.ll025sc.${year}010100_${year}120100.nc"
		fetch "$osdf/e5.moda.an.sfc/$year/$name" "$era5/$name" &
	done
	for var in $forecast; do
		name="e5.moda.fc.sfc.accumu.$var.ll025sc.${year}010100_${year}120100.nc"
		fetch "$osdf/e5.moda.fc.sfc.accumu/$year/$name" "$era5/$name" &
	done
	wait
done

# The hourly data of the NOAA Global Drifter Program, version 2.01.1, from
# its copy on AWS Open Data. The store is a zarr store, and the script gets
# only the arrays that it reads.
gdp="$data/gdp"
store="https://noaa-oar-hourly-gdp-pds.s3.amazonaws.com/latest/gdp-v2.01.1.zarr"
mkdir -p "$gdp"
fetch "$store/.zgroup" "$gdp/.zgroup" 1
for var in time lat lon ve vn drogue_status; do
	mkdir -p "$gdp/$var"
	fetch "$store/$var/.zarray" "$gdp/$var/.zarray" 1
	fetch "$store/$var/.zattrs" "$gdp/$var/.zattrs" 1
	chunks=$($python -c "import json, math, sys
a = json.load(open(sys.argv[1]))
print(math.ceil(a['shape'][0] / a['chunks'][0]))" "$gdp/$var/.zarray")
	seq 0 $((chunks - 1)) | xargs -P 16 -I {} bash -c \
		"$(declare -f fetch); fetch '$store/$var/{}' '$gdp/$var/{}' 1"
done

$python "$root/scripts/isotherm-data/observations.py" "$data" \
	"$root/crates/isotherm-sim/data/observations" "$data/reference" "${face_sizes[@]}"
$python "$root/scripts/isotherm-data/points.py" "$data" \
	"$root/crates/isotherm-sim/data/observations/earth-points.txt"
