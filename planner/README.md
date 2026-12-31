# Planner

The services behind the route planner: the route engine, the builder of its graph, the HTTP and
phone wrapper around the engine, and place search with its query model for English, German,
French and Italian sentences.

Not here: the planner UI (`builder/web/src/components/planner/`,
[setup and deployment](../builder/web/src/components/planner/README.md)), the iOS providers
([`companion-ios/PlannerNative`](../companion-ios/PlannerNative/README.md), `PlannerSearch`),
the search dump (`host/obc-search-bake`), and the data pipeline that calls these crates
(`obc data`, in `host/obc-data` and `host/obc-data-steps`, with `tools/planner_*.py`). Data
reaches the services from the store or the bucket, never through this folder. No tile server
runs: the web app and the phone read the map packs (PMTiles), small ones whole and others by
range, and the named files of a release straight from `maps.`
([#4832](https://github.com/timohueser/OpenBikeComputer/pull/4832)).

## Where to start

| Package | Runs | Open first |
| --- | --- | --- |
| [`router/`](router/README.md) (`planner-router`) | A library inside `service` and `router-build`. | `src/lib.rs`; the contract is `specs/route-api.md`. |
| [`router-build/`](router-build/README.md) | On the operator machine, as the `obc data` routing steps. | `src/step.rs`; `specs/route-package.md`, `specs/route-catalog.md`. |
| [`service/`](service/README.md) (`planner-service`) | On the VPS, one process per planner release, behind Caddy at `/planner-api/`. The same crate without the `http` feature is a static library in the iOS app. | `src/lib.rs`: `respond` is the one entry for HTTP and for the phone. |
| [`search/`](search/README.md) | On the VPS (Node server and a Python environment, one process per region). iOS bundles the same `runtime.mjs`. Its own npm root. | `server.mjs`, `runtime.mjs`, `web/engine.mjs` (retrieval), `web/phrases.mjs` (readings without the model); [`query/`](search/query/README.md) trains the model. |

The three crates are members of the root Cargo workspace. The web planner calls the service over
HTTP; no browser code links the router today, though it compiles for `wasm32`.

## Run and test

```sh
obc test -p planner-router -p planner-router-build   # also planner-service
obc data update local --only planner/routing   # rebuild the routing layer
obc data serve                      # the services and files of a local release
npm test --prefix planner/search    # also: npm run test:query
```

Search needs Node 24, Python 3.14 and uv; `python3 planner/search/setup.py` restores the pinned
model. `npm run test:data` and `npm run test:model` need local data and are manual. CI runs the
search suite in the job `planner-search`. The relevance and cost benchmarks
(`search/test/benchmark.mjs`, `search/test/cost.mjs`) run on an installed release; the
[search README](search/README.md#relevance-baseline) says how. They set no gate.

To try a router change on real roads, `obc data bake routing --box W,S,E,N --out DIR` bakes a
few km in seconds and `planner-service DIR` serves the install. The web planner reaches it
through `VITE_PLANNER_CONFIG` with `routing` replaced; set `ROUTE_ORIGIN` to the dev origin.

## Deployment

```sh
obc data deploy services --dry-run   # then the command that it prints, with --expect COMMIT
```

A deploy runs only the commit of its dry run, and only a commit on `origin/develop`: a pull
request deploys after it merges. `deploy services` builds the commit on the VPS in its own
directory, restarts the follower (`obc data serve prod`) and keeps one previous build for a
rollback.
[`tools/vps/README.md`](../tools/vps/README.md) describes the machine. Deploy only at the owner’s
request, and never run two publications or deployments at the same time. During a flood,
Cloudflare can stand in front of the planner server: [the shield](../tools/vps/README.md#the-shield).

## Gotchas

- Deploy the services before you publish a release in a new format. The follower does not start
  a release whose format the services cannot read, and `obc data publish prod` waits for it, up
  to 24 hours, then leaves prod as it was. The other way round, a server that needs files that
  only a new release holds deploys after that release is published. Until a second such release
  is out, the rollback release cannot start its services
  ([#4574](https://github.com/timohueser/OpenBikeComputer/pull/4574)).
- The format numbers must agree between code and data: the routing package (`FORMAT` in
  `router/src/cells.rs`) and the search schema (`search/federation.mjs`). `--formats` prints them.
- `deploy services` refuses uncommitted changes in `tools/vps`, `data/planner-runtime.toml`
  and `.python-version`.
- A merge to develop that touches an input of the site deploys it at once: `builder/`, `host/`,
  `sim/`, `search/web/`, `search/query/`, `search/place-kinds.json` and the other paths of
  `.github/workflows/deploy-site.yml`. A service change that the new client needs lands in its
  own pull request and deploys first ([#4889](https://github.com/timohueser/OpenBikeComputer/pull/4889)).
- A block of the Cloudflare [rate limit rule](#rate-limit-rule) carries no `Retry-After`. The web
  and iPhone clients wait 1, 2, 4 and 8 s to outlast it; keep the two rules alike.
- The one-way, cycleway and barrier rules live in `obc_places::routing::access`
  (`host/obc-places/src/routing/access.rs`). The device map graph reads them too, so a change
  there changes device routes and the OBCM maps.
- `search/place-kinds.json` is the one list of place categories: the map, search groups
  (`search/query/schema.py`), night stops and the iPhone app read it. `obc_places::kind`
  (`host/obc-places/src/kind.rs`) gives each OSM place its kind. The search and place-tile builds read
  only the union of the kinds, so a category can be split without a data release; a new kind needs one.
  A change of `obc_places::kind` changes search, place tiles and device maps: raise the revisions
  of `planner/search` and `device/map`.
- A record of the search dump without `kind` falls back to its tag value, so a hand-made test
  record sets `kind`. Water counts as a refill only with a `kind` from the dump.
- Content that a client reads and no service reads changes with the `revision` of its layer
  (`host/obc-data-steps/src/planner/`), not its format, so the services start the old and the new
  release alike. The web deploy and the data publish must then land together.
- A change of the cost code of `router-build` raises the revision of the work layer whose step
  runs it, not that of `planner/routing`, which rebuilds when a work layer does. `cost::doubts`
  and the chances of `risk.rs` run in the source and the roads steps, and the prices of a chance
  (`risk::entry`, `risk::length_factor`) in the costs step. The comment on the layers in
  `host/obc-data-steps/src/planner/routing.rs` says which step runs what.
- The router has only a few unit tests. The integration tests of `planner-router-build` hold it:
  they build, install and route a graph. Test both crates after a router change,
  and give cargo-mutants both as `--test-package`.
- A point attaches at the first radius of `snap::RADII_M` (250 m to 64 km) that finds a usable
  road. A window with no usable road is not empty: the roads of other profiles and whole level-1
  cells count towards the road limit of a snap. `compare::requests` draws points by the 1 km
  rule (`snap::REACH_M`), or points in empty land all attach to one road edge.
- The cost model lets a route U-turn at any junction for a small charge. `trim` in
  `router/src/router.rs` cuts a ride past a point and back over it, so a shaping point turns
  where a visit would; its direction only matters where the way on leads elsewhere.
- Only `host/obc-data-steps/tests/planner_build.rs` runs the planner steps end to end, on a
  small PBF. To compare the packages and routes of two checkouts, reuse the graph and package
  writer of `router-build/tests/cells.rs` in a temporary test; set its `difficulty` and
  `hiking_difficulty` low, or the bike profiles find almost no route. To measure an import
  change, the pinned Swiss PBF of the fixture `assistant-osm` is enough.
- `planner-service` and `obc-data` build in two separate cargo calls on the VPS. One call would
  unify their features.
- The routing bake and the search dump share their mapped columns, sort and scratch folder
  (`host/obc-bake-work`). The work folder (`TMPDIR`) must be on a disk, not tmpfs. A killed
  bake leaves `obc-bake-<pid>-<n>` behind. The OSM input must be sorted by ID.
- `search/query/contract.json` and `marks.json` are generated (`python3 schema.py`,
  `python3 lexicon.py marks`). A stale file fails a test and triggers web and iOS suites.
- The query model is pinned in three places that change together: `start` of `query-model` in
  `data/sources.toml`, `MODEL_SHA` in `search/setup.py` and the file hashes in
  `search/query/interpretation.py`. A new pin reaches riders through the step `planner/model`
  of the next data release, after the services deploy.
- `open`, `install` and `compare` of the router do not exist on `wasm32`; a wasm host lends
  the parts of an install through `host::Host` (`host::Memory`).
- `releases.openbikecomputer.com` is also the origin of the planner API and of the iOS offline
  downloads. Never take it down with another service on it.
- A panel number of the route bench of `router-build` holds only for its pairs file. Keep the
  pairs file of a baseline and pass it to each run that compares with it: another import
  numbers the junctions in another order and draws other pairs.
- The `compare` example of the router proves equal answers: a route of another cost is an error
  to it, so it cannot show what a change of the costs does to routes. Price the new route on the
  old install with `Router::cost` (`router/src/router.rs`).
- Run the real package writer on a real extract before a merge that adds a closure kind: no unit
  test reaches it. Tune costs on a list of trips, not on the voted pairs of the arena alone: the
  worst fault (800 m down a footpath) showed only in the full list.

## Decisions

- The engine knows no transport, file system, rendering or itinerary, so one core serves HTTP
  and the phone, and can serve a browser.
- The service has one `respond`, so HTTP and the phone answer with the same code. The phone
  library has no `http` feature, so no HTTP stack ships in the app.
- Search returns edits to a plan and never calls routing. The client applies the edits and routes.
- Mapped names, addresses and the readings of `search/web/phrases.mjs` come before the model; a
  sentence goes to inference only on submission, and an edit stays a proposal until the rider
  applies it. The phone has no inference runtime.
- Destination suggestions run only on the server, with no model, trip or plan, so typing never
  waits for inference ([#4886](https://github.com/timohueser/OpenBikeComputer/pull/4886)).
- A point more than 1 km from a road attaches to its nearest road, and the client draws the gap:
  a route to the nearest road is better than a leg with no routing
  ([#4891](https://github.com/timohueser/OpenBikeComputer/pull/4891)).
- The search server reads the two whole databases of a release; the search cells are only a
  phone's offline download. A statement asks two databases through their indexes, not one
  database per cell.
- `router-build` has four work layers (source, roads, costs, ways), so a stopped bake or a new
  profile list repeats only the later steps.
- A bake has no hard memory stop. A step records the peak of each stage; a design that does not
  fit the bake PC is fixed in the design.
- The route catalogue has one file per cell and activity, so Explore loads one activity. A long
  trail and a stage of another activity sit in the files of both (`router-build/src/grid.rs`), so
  a reader needs one activity's files.
- The route bench has its own exact search over the costs of the bake, so it measures the
  costs of a checkout without the hierarchical search of the router.
- A release names `areas`, boxes near the outlines of its areas, beside `bounds`. Route, facts
  and search cells are written only for cells of the bounds that meet an area, and clients test a
  cell against the areas. Boxes, not a cell list, because every page load fetches the catalogue.
- The phone reads the objects of an offline map from the object pool that `bundle.json` names.
  The download service serves only the files that it writes for one selection, so it is not in
  the path of every object
  ([#4224](https://github.com/timohueser/OpenBikeComputer/pull/4224)).

## Cloudflare dashboard settings

These zone settings are not in `wrangler.toml`. Check them after an account change.

### What costs money

The web app reads map files and byte ranges directly from `maps.`. Cache misses cost R2 reads.
R2 egress is free. The VPS has a fixed price. The contact form and the tune hub run on Workers.

### Budget alert

Create the alert in Billing > Billable Usage. An alert only sends an email. It never stops usage.
Create two: one near the expected monthly spend and one at five times that figure.

### Rate limit rule

Create the rule in Security > WAF > Rate limiting rules. The free plan allows one rule, counted per
IP address and Cloudflare location over 10 seconds, with a 10 second block. Its expression can
name only the path, so it counts the requests to every host of the zone that Cloudflare proxies:
`maps.`, `updates.` and `contact.`. The Pro plan can name the host, and has two rules.

| Field | Value |
| --- | --- |
| Expression | `http.request.uri.path contains "/"`; with Pro, `http.host in {"maps.openbikecomputer.com"}` |
| Characteristic | IP address |
| Requests per 10 seconds | 700 |
| Action | Block for 10 seconds |

The limit lets two riders behind one address, such as an office or a phone network, open
TrailView at the same time ([measured](https://github.com/timohueser/OpenBikeComputer/pull/4441)).
The web app and the phone wait and try again after a refusal, longer than a block lasts, so a
rider over the limit waits and sees no hole. A browser sees the block as a network error, because the block has no CORS
headers, and the web app treats that error as a refusal. The shield of the planner server puts
`releases.openbikecomputer.com` under the rule
([VPS services](../tools/vps/README.md#the-shield)).

### Custom rules

Create these in Security > WAF > Custom rules, with the action Block.

| Rule | Expression |
| --- | --- |
| Query strings on `maps.`: each one misses the cache and reads R2 | `(http.host eq "maps.openbikecomputer.com" and http.request.uri.query ne "")` |
| Other websites | `(http.host in {"maps.openbikecomputer.com"} and len(http.request.headers["origin"]) > 0 and not any(http.request.headers["origin"][*] in {"https://openbikecomputer.com" "https://www.openbikecomputer.com"}) and not any(starts_with(http.request.headers["origin"][*], "http://localhost:")) and not any(starts_with(http.request.headers["origin"][*], "http://127.0.0.1:")))` |

Add a new site origin to the second rule and to the bucket CORS rules. A native client sends no
`Origin` and passes.

### Tiered Cache

Turn on Tiered Cache with the Smart topology in Caching > Tiered Cache. It sends `maps.` and
`updates.` misses through one upper tier.

### Cache Rule for `maps.` and `updates.`

Cloudflare caches by file extension. It does not cache `.json`, `.pbf` or `.sqlite`, or any
extension that is not in its list, unless a Cache Rule allows it. Without the rule, every request
reads R2. Create the rule in Caching > Cache Rules:

| Field | Value |
| --- | --- |
| Expression | `http.host in {"maps.openbikecomputer.com" "updates.openbikecomputer.com"}` |
| Cache eligibility | Eligible for cache |
| Edge TTL | Use cache-control header if present, bypass cache if not |

Uploads set `Cache-Control`. An object uploaded without it stays uncached until it is uploaded
again.

### Check

Run each command twice. The second answer must read `HIT`. `DYNAMIC` means the object is not cached.

```sh
curl -sI https://maps.openbikecomputer.com/planner/catalog.json | grep -i cf-cache-status
curl -sI https://maps.openbikecomputer.com/objects/SHA256 | grep -i cf-cache-status
```
