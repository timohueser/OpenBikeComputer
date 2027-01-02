# Builder

The web app of the rider and what it needs in the browser: the Svelte app in `web/`, four
Rust-to-WebAssembly bridges, the native USB transport, the map presets and OSM test fixtures.

`web/` builds four pages. The planner is the app at `/plan/` of the site and the only page
that is deployed. The operator page of `obc data ui` runs on the operator's machine. The
TrailView page is a development tool; a rider opens TrailView from the planner, or in the iPhone app,
which packs `web/trailview-app.html`.

Not here: the planner services and search (`planner/`), the data engine (`host/obc-data`), the
Rust cores behind the bridges (`host/obcm-assemble`, `host/obc-ground-plan`,
`host/obc-trailview-parts`), and the device protocol (`firmware/obc-link`).

## Where to start

| Path | What |
| --- | --- |
| [`web/`](web/README.md) | The app. `vite.config.ts` has one build mode for each page. |
| `web/src/planner.ts`, `web/src/Shell.svelte` | The app at `/plan/`: the top bar, one page of `src/pages/` (the table `PAGES`), the footer. The hash selects the page (`lib/routes.ts`). The shell also syncs routes and rides with the device on USB and makes cover pictures in the background. |
| `web/src/pages/` | One page of the shell each; Explore, Routes, Home, Area and Device keep their parts in a folder of their own. |
| [`web/src/components/planner/`](web/src/components/planner/README.md), `web/src/lib/planner/` | The route planner and its search. |
| [`web/src/components/data/`](web/src/components/data/README.md), `web/src/lib/data/` | The operator page of `obc data ui`. Bake opens on current coverage, offered reviews and recovery. |
| [`web/src/lib/trailview/`](web/src/lib/trailview/README.md) | TrailView: WebGPU and WGSL, the still function, the route lines. |
| `web/src/lib/` | Shared: `core/` (loads the WebAssembly core), `ui/`, `download.ts`, `routes.ts`. Device: `usb/`, `device/`, `device-sync/`, `firmware/`. Maps: `catalog/`, `cells/`, `assemble/`, `coverage/`, `map/`, `convert/`. Style: `skin/`, `color/`. Rider data: `library/`, `covers/`, `settings/`. |
| [`wasm/`](wasm/README.md) (`obc-builder-bridge`) | The core in the browser: conversion, assembly, preview, the device client. |
| [`ground-plan-wasm/`](ground-plan-wasm/README.md), [`trailview-parts-wasm/`](trailview-parts-wasm/README.md), [`webp-wasm/`](webp-wasm/README.md) | The TrailView bridges. |
| [`usb/`](usb/README.md) (`obc-usb`) | The native USB transport and `obc format-card`. |
| `web/tests/browser/` | Playwright suites ([planner](web/tests/browser/planner/README.md), data, [trailview](web/tests/browser/trailview/README.md)) on `tools/loopback_server.py`, and the scripts that render home views and route pictures. |
| [`web/tests/device-smoke/`](web/tests/device-smoke/README.md) | The upload smoke test on a real board. |
| `presets/` | The default pack config of `obc pack`, and the skins. |
| [`tests/corpus/`](tests/corpus/README.md) | OSM fixtures of the `host/obc-bake` ingest tests. Not for the web app. |

Before UI work, the `ui` skill (`.agents/skills/ui/SKILL.md`) routes to the design and motion
skills in `.agents/ui/`.

## The look

The tokens (colours, radii, motion) are in `docs/assets/theme.css`, the planner's own in
`web/src/styles/tokens.css`; the global `obc-` parts (keys, the field, the frame, what floats, the
tag, figures, the notice line, the busy bar) in `docs/assets/parts.css`, which the site shares.
The planner's global rules are in `web/src/styles/shell.css`; a transition in script takes its
speed and curve from `web/src/lib/ui/motion.ts`. The paint of the maps, the canvases, TrailView,
the device drawings and the operator page keep their own. `tools/check_style_literals.py` fails
on a colour or a curve in a style outside the token files and its short list of exceptions.

1. What you press has a ledge: a key stands on a 2 px ledge and goes down when pressed, and
   nothing else has a shadow.
2. Everything else is flat, with a 1 px hairline; the radius is 5 px on a control, 6 px on a frame.
3. What floats (a menu, a callout, a window, a panel over the map) has an ink outline.
4. One amber key per view: amber is the one action, and what is on.
5. Joined keys set a value and folder tabs change what a panel shows; a key that can be on with
   others shows a small amber lamp.
6. Colour goes to the route, the days, the grade and the one action; a figure is a plain number
   in the mono face with its name under it.
7. The planner, Explore, Routes and Home share one search part: a field and joined two-line keys.
8. Feedback is in place: a thin bar while it waits, a key that answers in itself, and a line with
   "Undo" only after an action from the search results and after a delete. No toasts.

The planner does not assume an activity: a text uses a neutral word where one fits ("go", not
"ride"), else the word of the chosen activity.

## Run and test

```sh
cd builder/web && npm ci && npm run build:wasm    # needs wasm-pack and the wasm32 target
npm run check && npm test                         # svelte-check, then Vitest
obc site                                          # build the planner as the deploy does; serve on :4173
npm run test:planner --prefix builder/web/tests/browser   # CI runs it; also test:data, test:trailview
obc test -p obc-builder-bridge                    # also obc-usb, obc-ground-plan-bridge
python3 builder/wasm/wasm_size_guard.py           # the size budget of the bridges
```

`obc suites prepare` installs the npm projects and builds the bridges of the web suites. The
suites are `web.builder-vitest`, `web.planner-requests`, `web.data-page`, `web.trailview-wgsl` and
`web.trailview-smoke`; `web.trailview-gpu` is manual and needs a GPU. `web.builder-vitest` has no
trigger in `builder/wasm/`, so a change of the bridge alone runs no Vitest test: a Rust test that
seems to repeat a Vitest test may be the only check of such a change.

The browser journeys are the end-to-end tests of the app. In TrailView, a Vitest test on the CPU
is often the only CI check of a GPU behaviour. A test goes as covered only when a kept test fails on
a mutant of each of its asserts, not of one. StrykerJS fails its dry run here (Vite resolves the
app's `vite/` directory as a URL), so mutate by hand and run `npx vitest run DIR`. Before you chase
a planner browser failure in a cloud container, run it on unchanged `develop`: `ride-page.test.js`
and `routes.test.js` fail there too. The stubs and fixtures of the planner journeys have their
own traps ([planner tests](web/tests/browser/planner/README.md)).

- A missing bridge can hang a Vitest run at 0 % CPU instead of failing it: build all of
  `build-wasm-bridges.sh` in a fresh worktree.
- `patientFetch` retries a failed request on a real timer, so a test that counts every `fetch`
  call flakes: count the requests it is about. `expect.poll` does not retry a callback that throws.
- A tampered body for a digest test keeps its length: `fetchVerified` refuses a longer body
  before it hashes. A test of a sweep leaves something that only the sweep removes.
- Serve a browser suite with `tools/loopback_server.py`: `python3 -m http.server` resets
  connections on macOS when a page opens more than 5 at once.

## Gotchas

- The outputs of the bridges are generated and ignored. Vitest and `svelte-check` need
  them. `obc site` builds them every time, because an existing output does not prove that it
  matches its Rust source.
- `wasm-pack` downloads `wasm-opt` from GitHub, which fails behind an agent proxy. Put
  binaryen `version_117` on `PATH`, or build with `--no-opt` for a local run. Debian's `wasm-opt`
  108 builds a core bridge whose first load fails with `WebAssembly.Table.grow()`.
- The planner and the page of a route start without the builder core and without TrailView's engine. Code there
  that calls `core()` awaits `initCore()` first, as the GPX import and the exports do, and a static import of a module that
  reaches `trailview/gpu/wgsl.ts` puts every shader in its start. `web/src/lib/platform/bundle.test.ts`
  and `web/tests/browser/planner/startup.test.js` hold this.
- The simulated device (`web/test-support/flat-device/`, `lib/usb/flat-device.ts`,
  `loopback.ts`) must never ship. `lib/platform/bundle.test.ts` holds this. Nothing under
  `web/test-support/` may be imported by a shipped build.
- Every asset URL stays relative (`base: "./"`), so the app works under any path of a server.
  `bundle.test.ts` and the deploy step "Mountable at any prefix" hold this.
- `vite build` with an unknown `--mode` stops on purpose. So does a planner build with a
  `VITE_PLANNER_CONFIG` that the planner cannot parse.
- The version stamp of the parts bridge is a hash of its tracked sources. After a change of
  `host/obc-trailview-parts`, the bridge or `data/trailview/parts.json`, build the bridges
  again, or the app refuses the package.
- `web/vite/third-party-licenses.ts` and `web/vite/stamp-bundle.ts` import no local module: the
  native search build of `planner/search` and `web/scripts/trailview-stamps.mjs` load them in
  plain Node.
- `npm run test:trailview` builds the TrailView page against a fixture. Build for production
  again before you render home views or route pictures.
- In a cloud container headless SwiftShader cannot present a WebGPU canvas; a window under
  `xvfb-run -a` with `--disable-gpu-watchdog` can, at tens of seconds a frame. There, check a
  shader change by its bindings, `npm run check:wgsl` and `tools/check_height_shaders.mjs`.
- pmtiles keeps a failed header read for good, so a retry replaces the archive. A browser sees
  a block of the Cloudflare rate rule as a network error, because the block has no CORS headers.
- MapLibre places symbols from the top layer down, and a placed symbol hides the ones below it.
  The planner's lines stay under the labels. The map canvas runs under the profile panel, so a
  Playwright click on the map stays inside `.map-area`. A delayed wheel tick can start a move
  with no `originalEvent`: `scrollZoom.isActive()` tells it is the rider's.
- MapLibre blends premultiplied colours, and Firefox can keep straight RGB in an `ImageBitmap` of
  `ImageData`: a picture for the map asks for `premultiplyAlpha: 'premultiply'`, a height decode
  for `'none'`.
- The overlay tiles carry `road` only from zoom 12 (`ROAD_ZOOM` of `tools/planner_overlays.py`).
  `route-overlays.test.ts` measures the network widths against the basemap style, so a
  Protomaps upgrade that widens the roads fails it.
- A Svelte element in an `{#if}` inside an `{#each}` needs `transition:…|global`, else it does
  not play when the `{#each}` adds or removes it. Svelte takes `:global(...)` only at the start
  or the end of a selector: `:global(li.selected) .tools`.
- A Svelte 5 `onkeydown` is delegated to the app root and runs after MapLibre's keydown: a key
  that a popup keeps from the map takes a listener on the element. MapLibre can move the focus to
  a popup's close button as it opens, so `Callout.svelte` does both itself.
- The lists of the Routes page (`web/src/pages/routes/WindowedList.svelte`) draw the rows near their
  view, the first and the last row, the selected row and the rows around the focus. A selector
  finds only a drawn row: code that needs another one calls `show(key)`, a test scrolls the list.
  The last row is always drawn, so a wait for its text waits for nothing after a scroll. A list's
  text keeps one `Intl.DateTimeFormat`: `toLocaleDateString` with options builds one per call.
- A microtask runs between the `focusout` and the `focusin` of one Tab press. State that
  `focusout` clears is drawn before the next element has the focus, so an element that this state
  kept is gone by then.
- An IntersectionObserver's `rootMargin` stops at a scroll box between target and root, so the
  one of `web/src/pages/routes/RouteRow.svelte` does nothing inside a list on a computer. Only
  `scrollMargin` moves a list's edge, and in Chromium it adds to `rootMargin` at the page.
- A planner draft belongs to the tab that holds the Web Lock `obc-draft:<id>`. Take it with
  `ifAvailable` in one step: a `navigator.locks.query()` and a later request let two tabs take
  the same draft (`web/src/lib/planner/plan-session.svelte.ts`).
- The library (`web/src/lib/library/store.ts`) keeps no write queue: IndexedDB runs the
  transactions of a store in the order of their creation, so a write creates its transaction at
  the call, with no `await` before it but the open. A write that must survive a closing page makes
  its requests in one task and calls `tx.commit()`; a flush in `pagehide` does not replace this.
- In tests, `vi.advanceTimersByTimeAsync` does not wait for the `setImmediate` of
  fake-indexeddb: drain it before you assert that nothing happened yet.
- After any failed request, both USB clients clear the halts of the record endpoints. A device
  whose USB driver then keeps its data toggle drops the next packet; the fix lives in the
  firmware's vendored driver, not here.
- A refusal's busy detail picks its sentence in `BUSY` of `web/src/lib/usb/errors.ts`. A new
  detail of `obc-link` needs a row there, or the rider reads the plain busy text.
- `tools/check_height_shaders.mjs` budgets the inlined WGSL of the plan corners and the stamp
  heights for the phone, and of the plan pieces' fragment stage for Intel's Linux driver, whose
  Chrome runs out of memory at three times it. Call a large helper once.
- The stamp version is a hash of the bundled stamp bake (`web/vite/stamp-bundle.ts`): any change
  of a module in it, even a refactor of a table, changes it. A build whose version differs from
  the release's `stamp_version` stamps every level itself, so covers render slower until the next
  data release.
- Where the bake decides, the viewer reads its verdict or applies the same rule: a tunnel end
  reads its `tunnel-end`, `bins.ts` caps a way's tagged width as
  `host/obc-ground-plan/src/sections.rs` does, and `m_decide` of `model.wgsl` builds the crossing
  word as `crossing_word` of the Rust records does. A change of both sides needs two comparisons:
  the new bake under the old reader, then both branches on the same raw input.
- A near mesh takes its corners from the LOD map of the frame in which its read key changes. A
  change that `Pages.reads` counts must mark the map dirty in that frame. A race shows as corner
  heights that differ between loads of one view.
- `data/trailview/materials.json` is an input of the ground bake. A look value goes in the
  region looks, or every ground box bakes again.
- A presentation value in `presets/schema.json` is in the bake key of every cell. The simulator
  draws with the style tables inside the map file, not with `presets/skins/`: to see a skin
  edit there, `obcm-assemble restamp` a copy of a fixture map.
- WebKit (Safari and the app's web view) decodes images premultiplied, and after a cold start
  it can change the pixels of a stored terrain tile. TrailView reads the ground tiles and the
  stored terrain through `web/src/lib/trailview/stream/exact-pixels.ts`, which falls back to
  the WASM decode of `webp-wasm/`. A new TrailView read of a terrain tile uses
  `terrainPixels`.
- The iPhone's Metal refuses a compute pipeline too large to compile (hence the two stamp
  pipelines of `web/src/lib/trailview/terrain/stamp.wgsl`) and copies a function into each call
  site, so a large WGSL function keeps one call site. Assign a WGSL array through a pointer one
  element at a time. WebKit puts the Metal error at the end of a long message; when a shader stops
  compiling with no change of its text, compare the phone's WebGPU features between the two runs.
- iOS ends a web page that reaches 1,536 MB, GPU memory included, and TrailView in a town comes near it.
  JavaScriptCore lets a heap grow to about twice its live data, so what a worker keeps counts double.
  Do not ask a small typed array for its `buffer`: that alone makes it an `ArrayBuffer`, which holds more
  than its numbers. WebAssembly memory is copied whole each time it grows (`builder/ground-plan-wasm`).
- WebKit compiles GPU pipelines one after the other and answers only once its queue is empty, and a draw
  call that waits some 30 s behind them is lost, which ends the page. So `gpu/device.ts` asks for one at a time.
- A slower TrailView first frame can be pure ordering in the GPU process. Take a Chromium
  trace of the GPU main thread before you look for more work.
- `obc data ui` refuses an `Origin` that is not its own host, so the dev proxy keeps the Host
  header.
- `web/src/lib/catalog/selection.ts` holds a NUL byte, so `grep` and `rg` call it binary and skip
  its lines; search it with `rg -a`.
- To find dead code in `web/`, a TypeScript `findReferences` over each export finds more than a
  grep. Check each hit: a field can be read through a structural interface, by destructuring, or
  by a browser script that dumps `stats()` whole.
- `wasm/tests/determinism.rs` includes a support file of `host/obcm-assemble` by `#[path]`, which
  uses `obcm-testkit`: that dev-dependency is needed although no search in `wasm/` finds a use.
- The Linux udev rule of [`usb/README.md`](usb/README.md) is needed for WebUSB too.
- After a production data update, run the route pictures steps of
  [`web/tests/browser/trailview/README.md`](web/tests/browser/trailview/README.md).

## Decisions

- One WebAssembly core for each browser realm, loaded once before the synchronous data APIs.
  A worker loads its own.
- The shared web code (`lib/core`, `lib/ui`, `download.ts`, the theme, `routes.ts`) has no
  product rule and imports no feature directory, so each feature can use it with no cycle.
  No check holds this.
- The planner, its basemap and TrailView read the indexed PMTiles packs of a release, small ones
  whole and others by range (`web/src/lib/planner/layers/archive.ts`), with no tiles service in between
  ([#4832](https://github.com/timohueser/OpenBikeComputer/pull/4832)).
- `download.ts` refuses bytes whose size or SHA-256 differs from the published values.
  One rule for a refused request: `patientFetch` of `download.ts`, and `PatientSource` of
  `web/src/lib/planner/layers/archive.ts` for PMTiles reads. A 429, a 503 and a network error
  wait as `Retry-After` says, else 1, 2, 4 and 8 s with spread, then try again. No other
  status is tried again, so a `500 internal` of the route API reaches the rider. TrailView
  asks again for a part that failed to load (`web/src/lib/trailview/stream/failures.ts`); an
  absent part or one that does not decode is no failure. A still still fails on a failed tile
  ([#4444](https://github.com/timohueser/OpenBikeComputer/pull/4444)).
- The planner has no status line. A notice that nothing else shows (a failed save, the day
  limit, a part of the route the router did not check) is a chip at the top left of the map and
  goes at the next edit. A done action has no confirmation; the Undo is in the top bar.
- Unsaved changes open by themselves, with no reminder: a stored route opens with its draft as
  one Undo step. "Discard" at the question before another route deletes the draft.
- An install request carries the receipt of the firmware PUT (store, object id, revision), so
  the device confirms that exact package. A lost receipt needs a new PUT.
- `router.from` names the page before the current one in this tab. It changes for another page
  or id, never for the settings window, and is undefined after a load. Route planning uses the
  router too, so it is not in the shell.
- Each action of the operator page is one `obc data --json` command, so the page can do only
  what the command line does, and a credential never reaches an argument or a log.
- The output of the test device lies outside `src/`, because nothing shipped may import it. It
  has no size budget: only tests download it.
- The assembly worker is an ES module, because it imports the bridge dynamically and only ES
  output splits code. A browser without module workers loses only the assembly in the browser.
- `svelte-check` runs before each `obc site` build, because Vite strips types without a check.
