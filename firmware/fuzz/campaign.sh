#!/usr/bin/env bash
# Runs fuzz targets for a fixed slice each, four at a time, and prints one result line per target.
#
#   firmware/fuzz/campaign.sh [SECONDS [TARGET...]]      default: 1800 seconds, every target
#
# FUZZ_BUILD holds extra `cargo fuzz` build arguments; the 32-bit pass is
#   FUZZ_BUILD="--target armv7-unknown-linux-gnueabihf -s none" firmware/fuzz/campaign.sh 600
set -euo pipefail
cd "$(dirname "$0")"

seconds=${1:-1800}
shift || true
read -r -a build <<<"${FUZZ_BUILD:-}"

# The largest input of each target: a few times its largest seed, so a mutation can grow a file
# but a run is not spent on megabytes.
declare -A max_len=(
    [link]=4096 [codecs]=1024 [boot]=4096 [dfu_armer]=4096 [store_mount]=1024 [store_metadata]=8192
    [ride_trip]=8192
)

cargo run --quiet --example seeds
mapfile -t targets < <(if (($#)); then printf '%s\n' "$@"; else cargo +nightly fuzz list --fuzz-dir .; fi)
cargo +nightly fuzz build --fuzz-dir . "${build[@]}"

mkdir -p logs
run_one() {
    local target=$1
    # The slowest seed takes milliseconds, so a second is a hundredfold of a valid input.
    cargo +nightly fuzz run --fuzz-dir . "${build[@]}" "$target" -- \
        -max_total_time="$seconds" -max_len="${max_len[$target]:-65536}" -timeout=1 -print_final_stats=1 \
        >"logs/$target.log" 2>&1 || true
}
for target in "${targets[@]}"; do
    while (($(jobs -rp | wc -l) >= 4)); do wait -n; done
    run_one "$target" &
done
wait

printf '%-16s %10s %12s %8s %8s  %s\n' target seconds executions edges corpus result
for target in "${targets[@]}"; do
    log=logs/$target.log
    stat() { grep -oE "$1[: ]+[0-9]+" "$log" | tail -1 | grep -oE '[0-9]+$' || echo -; }
    result=$(grep -oE 'SUMMARY: .*|panicked at .*' "$log" | head -1 || true)
    printf '%-16s %10s %12s %8s %8s  %s\n' "$target" "$(stat 'runs in')" "$(stat stat::number_of_executed_units)" \
        "$(stat cov)" "$(stat corp)" "${result:-no finding}"
done
