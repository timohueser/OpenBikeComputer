#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repo_dir"

wasm-pack build builder/wasm --release --target web \
  --out-dir ../web/src/lib/core/pkg \
  --out-name obc_builder_bridge

# The test device: the real flat engine over a real card, for Vitest and the dev harness.
# It lands outside src/ because nothing shipped may import it, and it carries no size budget
# and skips wasm-opt because it is downloaded by tests only.
wasm-pack build builder/wasm --release --target web --no-opt \
  --out-dir ../web/test-support/flat-device/pkg \
  --out-name obc_builder_bridge --features test-device

bash builder/build-trailview-bridges.sh
