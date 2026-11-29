#!/usr/bin/env bash
# The body of the CI `test` job. CI runs one section per step so each keeps its own
# name and result artifact.
#
# Usage: tools/ci/test.sh [SECTION...]; with no section, every section runs.
#   nextest-fast       fast hermetic binaries
#   nextest-fixtures   captured-fixture binaries, after an explicit fixture sync
#   doctests           doctests of the packages of the fast tier
#   formats-default    obc-formats in the device's default feature shape
#   bench-golden       render + read-counter golden gate
#
# `--all-features` is deliberate: it is the shape the host tests are written for. The
# device's feature shape is checked by the separate formats-default section.
#
# CI sets OBC_SELECTED_SUITES to the plan's suites, and OBC_FAST_PACKAGES and OBC_FIXTURE_PACKAGES
# to the packages that each tier builds, or `workspace`. Unset, a tier builds the whole workspace
# and runs the targets of every suite.
set -euo pipefail
cd "$(dirname "$0")/../.."

# The Cargo package flags of a tier.
# shellcheck disable=SC2086 # package names and suite IDs hold no spaces
packages() {
  case "$1" in
    workspace) echo --workspace ;;
    "") echo "tools/ci/test.sh: the plan names no package for this tier" >&2; return 1 ;;
    *) printf -- '-p %s ' $1 ;;
  esac
}

# `--tests` leaves the examples out: no test runs one, and clippy --all-targets compiles them.
# An empty run of the whole workspace means the filter is wrong; a narrowed set may hold only
# packages that declare no test yet.
# shellcheck disable=SC2086
nextest() {
  local tier="$1" names="$2" flags filter
  flags="$(packages "$names")"
  filter="$(python3 tools/test_plan.py cargo-filter --tier "$tier" \
    ${OBC_SELECTED_SUITES:+--suites $OBC_SELECTED_SUITES} \
    $([[ "$names" == workspace ]] || echo --packages $names))"
  cargo nextest run $flags --all-features --locked --tests \
    --no-tests "$([[ "$names" == workspace ]] && echo fail || echo warn)" --filter-expr "$filter"
}

nextest_fast() {
  export NEXTEST_PROFILE=ci
  rm -f target/nextest/ci/junit.xml
  nextest fast "${OBC_FAST_PACKAGES-workspace}"
}

nextest_fixtures() {
  export NEXTEST_PROFILE=fixtures
  rm -f target/nextest/fixtures/junit.xml
  python3 tools/fixtures.py sync test
  OBC_FIXTURE_ROOT="$(python3 tools/fixtures.py root)"
  export OBC_FIXTURE_ROOT
  nextest fixtures "${OBC_FIXTURE_PACKAGES-workspace}"
}

# nextest runs no doctests, so they run here rather than falling out of the gate. Cargo rejects
# `--doc` on a scope with no library.
# shellcheck disable=SC2086
doctests() {
  local flags
  mkdir -p .artifacts/rust
  flags="$(packages "${OBC_FAST_PACKAGES-workspace}")"
  if ! python3 tools/cargo_scope.py has-library $flags; then
    echo "no library in this scope: no doctests to run" | tee .artifacts/rust/doctests.log
    return
  fi
  cargo test $flags --all-features --locked --doc 2>&1 | tee .artifacts/rust/doctests.log
}

formats_default() {
  mkdir -p .artifacts/rust
  cargo test -p obc-formats --locked 2>&1 | tee .artifacts/rust/formats-default.log
}

# Re-render the fixed bench scenes and route-corridor cases and fail if any frame hash
# or read counter drifts from the committed golden file, so a cache change that halves
# the hit rate cannot pass on identical pixels. Timings print but are never gated.
bench_golden() {
  cargo run -p obc-bench --release --locked -- --check sim/bench/golden.txt
}

SECTIONS=(nextest-fast nextest-fixtures doctests formats-default bench-golden)
. tools/ci/sections.sh
