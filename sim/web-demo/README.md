# Web demo

The shared firmware application and renderer in the landing page. The page owns the frame loop
and the controls. The host embeds the Grimsel map from `sim/desktop/assets/` and the route and
ride from `fixtures/sources/sim-grimsel/`. The ride is the route's own track, cleaned by
`fixtures/clean_track.py`, and each guided part rides to its place on the page's profile.

## Build and test

Needs Rust with the `wasm32-unknown-unknown` target, Trunk 0.22.3, Node.js 22 and Python 3.11 or
newer. Run from the repository root:

```sh
NO_COLOR=true trunk build --config docs/Trunk.toml
npm ci --prefix sim/web-demo/tests/browser
cd sim/web-demo/tests/browser
npx playwright install chromium --only-shell
cd ../../../..
npm test --prefix sim/web-demo/tests/browser
```

On Linux, use `npx playwright install --with-deps chromium --only-shell` to get the system
libraries too. The lock file pins Playwright and its Chromium headless shell revision. The suite
runs on Linux and macOS.

**The suite never builds a second copy of the demo**: it serves the existing `docs/dist` through
`tools/loopback_server.py` on a free port. `OBC_BROWSER_PORT` sets the
port, and an existing server on that port is an error.

Each run clears `.artifacts/web-demo/` and writes JUnit and browser diagnostics there. A failed
test also keeps a screenshot and a Playwright trace. CI uploads `web-demo-browser-ATTEMPT`:

```sh
gh run download RUN_ID --name web-demo-browser-ATTEMPT --dir test-results
```

## What the journey covers

Through the device controls, the `web.demo-browser` suite selects Ride log, follows the real Save
to Home, opens Rides and Ride detail, switches to Send route, waits for reset completion and Route
received, saves another ride, then reloads and completes a fresh demo. It checks readiness, screen and reset-status exports, nonblank canvas
output, and a changed frame after navigation. Errors, panics, failed resets and stalled
transitions fail the suite. One worker, bounded state waits, no retries.

`start.test.js` holds that the page downloads the demo at the first press and not before.

It covers page, WASM, rendering, controls and reset integration. It asserts no saved-object count,
identity or sample byte: the native Demo and storage tests own those.

## Guided Visit

The Add a stop chapter pauses the captured ride and opens the ride tools (`context`), the ride
assistant and its Find Place screen; the tour picks the mapped station, waits for a measured
choice, opens Gletsch and waits for the complete Visit preview. Select accepts that route and returns to the map; the Recorder continues
through acceptance.

The page waits on `obc_demo_find_ready()` and `obc_demo_visit_status()` as well as the screen
name. **A planning screen alone cannot advance a preview or acceptance caption.**
