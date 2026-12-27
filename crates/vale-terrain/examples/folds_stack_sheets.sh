#!/bin/sh
# Makes the sheets of the folds stroke with rock stacks. The argument is the folder of the sheets.
set -e
run() { cargo run -q --release -p vale-terrain --example folds_stack -- "$@"; }
sheet() { python3 crates/vale-terrain/examples/folds_stack_sheet.py "$@"; }
note="Each map is 930 km wide and 680 km high. Gray: plain rock. The cut has the height stretched about 340 times."
run old 1
run stack 1
run stack 2
run stack 3
run stack 4 ranges plain
run stack 4 ranges
heads="Ground after the stroke and its erosion|Rock at the surface|Cut along the dashed line, 0 to 2,000 m"
sheet "$1/folds-main.png" "$heads" "$note" \
    "First Folds/prototype/(PR 1103):/8 fixed/layers|old-1-relief|old-1-rock|old-1-cut" \
    "Folds with/rock stacks:/random/layers|stack-1-relief|stack-1-rock|stack-1-cut"
sheet "$1/folds-seeds.png" "Ground|Rock at the surface|Cut along the dashed line, 0 to 2,000 m" "$note" \
    "Seed 2|stack-2-relief|stack-2-rock|stack-2-cut" \
    "Seed 3|stack-3-relief|stack-3-rock|stack-3-cut" \
    "Seed 4:/two ranges/before the/folds|stack-4-ranges-plain-relief|stack-4-ranges-plain-rock|stack-4-ranges-plain-cut" \
    "Seed 4:/folds over/the two/ranges|stack-4-ranges-relief|stack-4-ranges-rock|stack-4-ranges-cut"
