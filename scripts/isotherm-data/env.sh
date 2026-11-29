# Makes the Python environment of the scripts in target/isotherm-data/venv.
# The scripts source this file.
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
data="$root/target/isotherm-data"
venv="$data/venv"
mkdir -p "$data"
if [ ! -x "$venv/bin/python" ]; then
	python3 -m venv "$venv"
	"$venv/bin/pip" install --quiet -r "$root/scripts/isotherm-data/requirements.txt"
fi
python="$venv/bin/python -I"
