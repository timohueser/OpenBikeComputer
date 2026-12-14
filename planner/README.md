# Planner

The services behind the route planner: the route engine, the builder of its graph, the HTTP and
phone wrapper around the engine, place search with the sentence query model, and the tile Worker.

Not here: the planner UI (`builder/web/src/components/planner/`,
[setup and deployment](../builder/web/src/components/planner/README.md)), the iOS providers
([`companion-ios/PlannerNative`](../companion-ios/PlannerNative/README.md), `PlannerSearch`),
and the data pipeline that calls these crates (`obc data`, in `host/obc-data` and
`host/obc-data-steps`, with `tools/planner_*.py`). Data reaches the services from the store or
the bucket, never through this folder.

## Where to start

| Package | Runs | Open first |
| --- | --- | --- |
| [`router/`](router/README.md) (`planner-router`) | A library inside `service` and `router-build`. | `src/lib.rs`; the contract is `specs/route-api.md`. |
| [`router-build/`](router-build/README.md) | On the operator machine, as the `obc data` routing steps. | `src/step.rs`; `specs/route-package.md`, `specs/route-catalog.md`. |
| [`service/`](service/README.md) (`planner-service`) | On the VPS, one process per planner release, behind Caddy at `/planner-api/`. The same crate without the `http` feature is a static library in the iOS app. | `src/lib.rs`: `respond` is the one entry for HTTP and for the phone. |
| [`search/`](search/README.md) | On the VPS (Node server and a Python environment, one process per region). iOS bundles the same `runtime.mjs`. Its own npm root. | `server.mjs`, `runtime.mjs`; [`query/`](search/query/README.md) trains the model. |
| [`tiles/`](tiles/README.md) | A Cloudflare Worker on `tiles.openbikecomputer.com` that reads the R2 bucket. `src/local.mjs` serves the same tiles on loopback for `obc data serve`. Its own npm root. | `src/worker.mjs`; `specs/planner-release.md`. |

The three crates are members of the root Cargo workspace. The web planner calls the service over
HTTP; no browser code links the router today, though it compiles for `wasm32`.

## Run and test

```sh
obc test -p planner-router -p planner-router-build   # also planner-service
obc data update local --only planner/routing   # rebuild the routing layer
obc data serve                      # the services and tiles of a local release
npm test --prefix planner/search    # also: npm run test:query
npm ci --prefix planner/tiles && npm test --prefix planner/tiles
```

Search needs Node 24, Python 3.14 and uv; `python3 planner/search/setup.py` restores the pinned
model. `npm run test:data` and `npm run test:model` need local data and are manual. CI runs the
search and tile suites in the job `planner-search`.

## Deployment

```sh
obc data deploy services --dry-run   # then the command that it prints, with --expect COMMIT
obc data deploy tiles --dry-run
```

A deploy runs only the commit of its dry run, and only a commit on `origin/develop`: a pull
request deploys after it merges. `deploy services` builds the commit on the VPS in its own
directory, restarts the follower (`obc data serve prod`) and keeps one previous build for a
rollback.
[`tools/vps/README.md`](../tools/vps/README.md) describes the machine. `deploy tiles` runs
`wrangler deploy` to production. Both act on production: do not run one without the owner's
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
  `router/src/cells.rs`), the search schema (`search/federation.mjs`) and the tile grids
  (`tiles/src/grid.mjs`). `--formats` on a server prints them and opens no data.
- Wrangler reads the checkout, not a commit, so `deploy tiles` refuses uncommitted changes in
  `planner/tiles`. `deploy services` refuses them in `tools/vps`, `data/planner-runtime.toml`
  and `.python-version`.
- Only `obc data deploy tiles` applies `wrangler.toml`. A Worker pasted in the dashboard has no
  rate-limit binding and applies no limit, and a `workers.dev` route bypasses the firewall
  rules of the zone.
- On the free plan, the Cloudflare rate rule can name only the path, so it counts every proxied
  host of the zone. Its block lasts 10 s and carries no `Retry-After` and no CORS headers. The
  web and iPhone clients wait 1, 2, 4 and 8 s to outlast it; keep the two rules alike.
- The routing service drops a request when its client leaves; search and downloads work on. So
  the gate of the follower holds their slot until they answer, or an abort-and-resend loop gets
  past it.
- The one-way, cycleway and barrier rules live in `obc_places::routing::access`
  (`host/obc-places/src/routing/access.rs`). The device map graph reads them too, so a change
  there changes device routes and the OBCM maps.
- The category in `search/place-kinds.json` is presentation only. The search and place-tile
  builds read only the union of its kinds, so a category can be split without a data release.
- Content that a client reads and no service reads changes with the `revision` of its layer
  (`host/obc-data-steps/src/planner/`), not its format, so the services start the old and the new
  release alike. The web deploy and the data publish must then land together.
- A change of the cost code of `router-build` raises the revision of the work layer whose step
  runs it, not that of `planner/routing`, which rebuilds when a work layer does. `cost::doubts`
  runs in the source and the roads steps, not in costs. The comment on the layers in
  `host/obc-data-steps/src/planner/routing.rs` says which step runs what.
- The router has only a few unit tests. The integration tests of `planner-router-build` hold it:
  they build, install and route a graph. Test both crates after a router change,
  and give cargo-mutants both as `--test-package`.
- Only `host/obc-data-steps/tests/planner_build.rs` runs the planner steps end to end, on a
  small PBF. To compare the packages and routes of two checkouts, reuse the graph and package
  writer of `router-build/tests/cells.rs` in a temporary test; set its `difficulty` and
  `hiking_difficulty` low, or the bike profiles find almost no route. To measure an import
  change, the pinned Swiss PBF of the fixture `assistant-osm` is enough.
- `planner-service` and `obc-data` build in two separate cargo calls on the VPS. One call would
  unify their features.
- The work folder of `router-build` must be on a disk, not tmpfs. A killed bake leaves
  `obc-router-build-<pid>-<n>` behind. The OSM input must be sorted by ID.
- The search server exits when inference hangs; it needs a supervisor.
- `search/query/contract.json` and `marks.json` are generated (`python3 schema.py`,
  `python3 lexicon.py marks`). A stale file fails a test and triggers web and iOS suites.
- After you copy a model by hand into `search/data/model/`, do not run `setup.py`: it restores
  the pinned model.
- `open`, `install` and `compare` of the router do not exist on `wasm32`; a wasm host lends
  the parts of an install through `host::Host` (`host::Memory`).
- `releases.openbikecomputer.com` is also the origin of the planner API and of the iOS offline
  downloads. Never take it down with another service on it.
- A panel number of the route bench of `router-build` holds only for its pairs file. Keep the
  pairs file of a baseline and pass it to each run that compares with it: another import
  numbers the junctions in another order and draws other pairs.

## Decisions

- The engine knows no transport, file system, rendering or itinerary, so one core serves HTTP
  and the phone, and can serve a browser.
- The service has one `respond`, so HTTP and the phone answer with the same code. The phone
  library has no `http` feature, so no HTTP stack ships in the app.
- Search returns edits to a plan and never calls routing. The client applies the edits and routes.
- The search server reads the two whole databases of a release; the search cells are only a
  phone's offline download. A statement asks two databases through their indexes, not one
  database per cell.
- `router-build` has four work layers (source, roads, costs, ways), so a stopped bake or a new
  profile list repeats only the later steps.
- The route bench has its own exact search over the costs of the bake, so it measures the
  costs of a checkout without the hierarchical search of the router.
- The Worker counts only a cache miss against its rate limit, because only a miss reads the
  bucket. It refuses a zoom above 16 before any bucket read, because no archive is deeper. It
  caches a missing object for five minutes only, because a release gets its objects before it
  goes live.
- The local tile server gives the same bytes as the Worker; `tiles/test/worker.test.mjs` holds it.
- A release names `areas`, boxes near the outlines of its areas, beside `bounds`. Route, facts
  and search cells are written only for cells of the bounds that meet an area, and clients test a
  cell against the areas. Boxes, not a cell list, because every page load fetches the catalogue.
- The phone reads the objects of an offline map from the object pool that `bundle.json` names.
  The download service serves only the files that it writes for one selection, so it is not in
  the path of every object
  ([#4224](https://github.com/timohueser/OpenBikeComputer/pull/4224)).
