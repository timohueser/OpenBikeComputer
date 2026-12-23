#!/usr/bin/env bash
# Packs the TrailView page of the iPhone app into target/TrailView: the engine, its workers and its WebAssembly.
set -euo pipefail

cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

bash builder/build-trailview-bridges.sh
npm ci --prefix builder/web
(cd builder/web && npx vite build --mode trailview-app --outDir ../../target/TrailView --emptyOutDir --logLevel warn)
