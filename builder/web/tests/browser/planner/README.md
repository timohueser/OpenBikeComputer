# Planner request budget

A browser journey counts the requests of one planning session: browse the map, plan a trip,
drag markers, switch bikes, search, and highlight a kind of places. Two stand-in hosts answer
for the map bucket and the route service, so nothing leaves the machine. CI runs it. To debug it:

```sh
npm run test:planner --prefix builder/web/tests/browser -- --project alone --no-deps planner-requests.test.js
```

`request-budget.json` holds one limit per host and per request kind. The test fails when a kind exceeds its
limit. The log shows each phase of the session, so the growth is easy to find.
The test also fails when, at load, a terrain or overlay request comes before the last basemap,
glyph or sprite request.
The map host serves `basemap`, `places`, `overlays`, `ways`, `terrain`, `glyphs` and `sprites`. The VPS serves the rest.

After a deliberate change, set each limit by the rule in `basis`.

`places` counts the places TileJSON and the indexes and ranges for zoom 11 place tiles that the place marks read for
the view. The marks read tiles only from zoom 16, or from zoom 12 with a highlighted kind. The
visit of this session reads the place tile it is on for its name. `places.test.js` counts the place tiles that the marks read while the map pans. `overlays` counts the route network and access TileJSON, indexes and ranges.

## Tile pictures

The tiles of the map settings show crops of the planner map. To make them again, start the
development server in `builder/web` (`npx vite --port 5316`), then run from `tests/browser`:

```sh
node planner/tile-pictures.mjs --base http://127.0.0.1:5316 [--only cycling,contours]
```

The script writes `src/components/planner/tiles/<id>-<light|dark>.jpg`. It needs the network of
the planner release. The pictures `steepness` and `trail-grade` need a release with `ways`.

## Stubs and fixtures

- A stored cover of a test sets `lineKey: coverKey(route)`. With `lineKey(route)` the card still
  shows the image, only without mark, part and pins, so nothing looks broken.
- The route files are one per cell and activity. A test that answers the files of one activity
  answers the others too, or the shared stub (`stubs.js`) fills them in.
- The shared stub's long-trail files are empty. A test that wants trails answers
  `/routes/tiles/trails/7-X-Y.json` itself, as `explore-trails.test.js` does.
- A row or a card asks for its cover only once its IntersectionObserver reports it near the view,
  which sometimes never happens in a container. A test that needs the ask selects a card of a
  shelf, which then holds its cover. A selected row (`RouteRow.svelte`) still waits for the observer.
- A wheel can scroll the page on past the end of a list, and Explore's page sometimes scrolls by
  itself on a phone. A test that needs one scroll box scrolls that box. A wheel step in headless
  Chromium is one jump of 100 px.

## Pinned boxes

`routes.test.js` holds the boxes that CI measures in Chromium on Linux, where bold Atkinson is wider than on a Mac, so on a Mac the test fails at 1440 and 390 px; its failure prints each box it measured.
