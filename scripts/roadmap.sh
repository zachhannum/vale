#!/usr/bin/env bash
# Sets the Status of an issue in the GitHub project "Vale roadmap", and its
# Topic if you give one. It adds the issue to the project if it is not there.
#
#   scripts/roadmap.sh <issue> <status> [<topic>]
#   scripts/roadmap.sh 1105 Now
#   scripts/roadmap.sh 1105 Backlog "Rock layers"
set -euo pipefail

if [[ $# -lt 2 || $# -gt 3 ]]; then
  echo "usage: scripts/roadmap.sh <issue> <status> [<topic>]" >&2
  exit 2
fi
issue=$1
project=(1 --owner vale-atlas)
values=("Status=$2")
[[ $# -eq 3 ]] && values+=("Topic=$3")

# Find each option before the first change, so a wrong name changes nothing.
fields=$(gh project field-list "${project[@]}" --format json)
ids=()
for value in "${values[@]}"; do
  found=$(jq -r --arg f "${value%%=*}" --arg o "${value#*=}" \
    '.fields[] | select(.name == $f) | .id as $id | .options[] | select(.name == $o) | "\($id) \(.id)"' <<<"$fields")
  if [[ -z $found ]]; then
    echo "The project has no ${value%%=*} \"${value#*=}\". It has:" >&2
    jq -r --arg f "${value%%=*}" '.fields[] | select(.name == $f) | .options[] | "  \(.name)"' <<<"$fields" >&2
    exit 1
  fi
  ids+=("$found")
done

id=$(gh project view "${project[@]}" --format json --jq .id)
item=$(gh project item-add "${project[@]}" --url "https://github.com/zachhannum/vale/issues/$issue" --format json --jq .id)
for pair in "${ids[@]}"; do
  gh project item-edit --project-id "$id" --id "$item" --field-id "${pair% *}" --single-select-option-id "${pair#* }" >/dev/null
done
echo "#$issue: ${values[*]}"
