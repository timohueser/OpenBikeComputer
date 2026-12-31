# Source this before the scripts: the browser with WebGPU (OBC_CHROMIUM may be set already) and a profile that keeps the map tiles.
export OBC_CHROMIUM="${OBC_CHROMIUM:-$(ls -d "$HOME"/Library/Caches/ms-playwright/chromium-*/chrome-mac-arm64/"Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing" | tail -1)}"
export PROFILE="${PROFILE:-$(git rev-parse --show-toplevel)/prototype/work/profile}"
