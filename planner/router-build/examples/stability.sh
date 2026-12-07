#!/bin/bash
# stability.sh OLD.pbf NEW.pbf: bakes the routing package of two OSM states of one area and prints
# what a client that holds OLD must fetch for NEW: with the partition recomputed, with the
# partition kept, and with a class table for each level-1 cell. BOX="W S E N" sets the area; the
# default is Central Switzerland. With `osmium` on the path the two files are cut to the area first.
set -euo pipefail
old=$(realpath "$1"); new=$(realpath "$2")
read -r -a box <<< "${BOX:-7.95 46.50 9.05 47.12}"
cd "$(dirname "$0")/../../.."
cargo build -q --release --locked -p planner-router-build --example stability
bin=${CARGO_TARGET_DIR:-target}/release/examples/stability
work=${CARGO_TARGET_DIR:-target}/stability-pair
rm -rf "$work"; mkdir -p "$work"
if command -v osmium > /dev/null; then
  for name in old new; do
    osmium extract -b "$(IFS=,; echo "${box[*]}")" "${!name}" -o "$work/$name.osm.pbf" 2> /dev/null
    declare "$name=$work/$name.osm.pbf"
  done
fi
bake() { "$bin" bake "$1" "${box[@]}" "${@:2}" 2>&1 | grep -E "^(junctions|Kept)" | cut -c1-140; }
start=$SECONDS
echo "box: ${box[*]}"
echo "old: $(bake "$old" "$work/a-old")"
echo "new: $(bake "$new" "$work/a-new")"
bake "$new" "$work/a-kept" "$work/a-old"
export OBC_LOCAL_CLASSES=1
bake "$old" "$work/b-old" > /dev/null
bake "$new" "$work/b-kept" "$work/b-old" > /dev/null
echo "== partition recomputed, patches on the old cells that overlap"; "$bin" compare "$work/a-old" "$work/a-new" box
echo "== partition kept"; "$bin" compare "$work/a-old" "$work/a-kept"
echo "== partition kept, class tables of level-1 cells"; "$bin" compare "$work/b-old" "$work/b-kept"
echo "seconds: $((SECONDS - start))"
