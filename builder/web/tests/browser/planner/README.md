# Planner request budget

A browser journey counts the requests of one planning session: browse the map, plan a trip,
drag markers, switch bikes, search, and highlight a kind of places. Two stand-in hosts answer
for the tile Worker and the route service, so nothing leaves the machine. CI runs it. To debug it:

```sh
npm run test:planner --prefix builder/web/tests/browser -- --project alone --no-deps planner-requests.test.js
```

`request-budget.json` holds one limit per request kind. The test fails when a kind exceeds its
limit. The log shows each phase of the session, so the growth is easy to find.
The test also fails when, at load, a terrain or overlay request comes before the last basemap,
glyph or sprite request.
Cloudflare bills `basemap`, `places`, `overlays`, `ways`, `terrain`, `glyphs` and `sprites`. The VPS serves the rest.

After a deliberate change, set each limit by the rule in `basis`.

`places` counts the places TileJSON and the zoom 11 place tiles that the place marks read for
the view. The marks read tiles only from zoom 16, or from zoom 12 with a highlighted kind, so this
session reads none. `places.test.js` counts the place tiles that the marks read while the map pans. `overlays` counts the route network and access TileJSON and its tiles.

## Visits

`planner-visits.test.js` counts what a direct visit to the Planner, Routes and Explore asks for, and
what two rounds through the three pages add, at the size of a computer and of a phone, with a
library of 300 routes. The section `visits` of `request-budget.json` holds, for each size and first
page, the limit of each request kind for the visit and for the rounds, and `eager`: the WebAssembly
modules and workers that the direct visit loads, and `repeats`: how many requests of a kind ask a
question (method, address, body) that the same part already asked. It fails when a kind exceeds
its limit, when `eager` differs, or when the Routes list mounts more rows than `rows`.

While the test answers the requests, the browser keeps no HTTP cache. A count is what the app asks
for, never what a cache saves, so the test has no reload, and a repeat is a question that only a
cache keeps off the network. The measurement run of [`../perf/`](../perf/README.md) measures the
cache, the bytes and the times.

A limit of `visits` is the measured count, as its `basis` says. The change that makes the app ask
for less lowers the limit in the same pull request.

## Tile pictures

The tiles of the map settings show crops of the planner map. To make them again, start the
development server in `builder/web` (`npx vite --port 5316`), then run from `tests/browser`:

```sh
node planner/tile-pictures.mjs --base http://127.0.0.1:5316 [--only cycling,contours]
```

The script writes `src/components/planner/tiles/<id>-<light|dark>.jpg`. It needs the network of
the planner release. The pictures `steepness` and `trail-grade` need a release with `ways`.

## Pinned boxes

`routes.test.js` holds the boxes that CI measures in Chromium on Linux, where bold Atkinson is wider than on a Mac, so on a Mac the test fails at 1440 and 390 px; its failure prints each box it measured.
