#!/usr/bin/env bash
# The WebAssembly bridges of TrailView alone, for a page that holds no other part of the builder.
set -euo pipefail

repo_dir="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repo_dir"

# The TrailView ground plan: the cell build in the viewer's plan worker, the timing page and check 7.
CARGO_PROFILE_RELEASE_OPT_LEVEL=2 wasm-pack build builder/ground-plan-wasm --release --target web \
  --out-dir ../web/src/lib/trailview/plan/pkg \
  --out-name obc_ground_plan_bridge

# The TrailView tunnel parts: the stamp code inlines it, and its stamp version takes the hash of the tracked sources
# that built it but their Markdown (`partsSources` of builder/web/vite/stamp-bundle.ts), which sources.sha256 records.
parts_pkg=builder/web/src/lib/trailview/structures/pkg
wasm-pack build builder/trailview-parts-wasm --release --target web \
  --out-dir ../web/src/lib/trailview/structures/pkg \
  --out-name obc_trailview_parts_bridge
git ls-files -z -- host/obc-trailview-parts builder/trailview-parts-wasm data/trailview/parts.json ':(exclude)*.md' \
  | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1 > "$parts_pkg/sources.sha256"

# The exact WebP decode of TrailView's workers where the browser's decode is not exact.
wasm-pack build builder/webp-wasm --release --target web \
  --out-dir ../web/src/lib/trailview/stream/webp \
  --out-name obc_webp_bridge
