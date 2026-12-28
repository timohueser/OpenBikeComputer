# Host crates

The Rust crates that run on a workstation or a server and never on the device: the `obc data`
engine and its steps, the producers of the device map, terrain, places and search, the TrailView
producers, and the test oracles and tools.

Code that the device can reach lives in `firmware/`. The shells that drive these crates live in
`sim/`, `builder/` (the WebAssembly bridges) and `planner/`. All crates are members of the root
workspace.

## Where to start

| Group | Crates |
| --- | --- |
| `obc data` | [`obc-data`](obc-data/README.md): the engine, store, registry, targets, releases, serve and the commands; it knows no product. `obc-data-steps`: the `obc-data` binary, the products `device` and `planner`, the test-area bakes, the producers of prepared sources and the operator page. |
| Device map | `obc-bake` (the bakery and the catalog tree; the `obc-pack` binary is here), `obc-pack` (content, [landmarks and peaks](obc-pack/src/landmarks/README.md), catalog), [`obc-draw`](obc-draw/README.md), [`obc-network`](obc-network/README.md), [`obc-map-core`](obc-map-core/README.md) (config, grid, framing), [`obc-pbf`](obc-pbf/README.md) (PBF scans, polygons, GEOS), `obc-tree-walk`, `obcm-assemble` (cells to one `.obcm`). |
| Sources | [`obc-dem`](obc-dem/README.md) (terrain to OBCT; [`reference/`](obc-dem/reference/README.md) is the national terrain archive), [`obc-osm`](obc-osm/README.md) (Osmium steps). |
| Planner bakes | `obc-bake-work` (mapped columns, sort and scratch for routing and search). |
| Places and search | [`obc-places`](obc-places/README.md), [`obc-search-bake`](obc-search-bake/README.md). |
| TrailView | [`obc-trailview-features`](obc-trailview-features/README.md), [`obc-ground-plan`](obc-ground-plan/README.md), `obc-trailview-parts`. |
| Tools and oracles | `obc-inspect` (`obc inspect FILE`), `obc-mkimage` (wrap and sign an update), `obc-vectors` (the builders of `specs/vectors/`), `obcm-testkit` (hand-written OBCM bytes), `obc-fixtures` (the fixture paths), `obc-file-source` (a file behind `ByteSource`), `obc-fit` (FIT for the web). |

In `obc-data`, open `src/product.rs` (the `Product` trait) and `src/engine.rs` (`Layer`, `Step`,
`Run`, `Function`). In `obc-data-steps`, open `src/device.rs`, `src/planner.rs` and
`src/functions.rs`. `src/planner.rs` assembles the planner graph: the sources, the optional parts
and the order. The layers and steps of each part are modules of `src/planner/` with their own
tests; the tests of the whole graph are in `src/planner/tests.rs`. `src/planner/bake.rs` holds the
test-area bakes of `obc data bake`. The contracts are the `specs/obc-data-*.md` files.

## Run and test

```sh
obc data ...                 # cargo run --release -p obc-data-steps; obc help data
obc bake ...                 # also obc pack, obc inspect FILE
obc test -p CRATE
obc test fixtures -p obc-data-steps    # the tests that read fixture packages; also obc-dem
obc exec cargo clippy -p CRATE --all-targets -- -D warnings
```

Use `obc exec` for a raw cargo command: a plain shell lacks GEOS, `tools/obc.local` and the
Cargo target of the checkout. GEOS 3.14 or newer is a dependency of `obc-pbf`, `obc-pack` and
`obc-draw`, and so of everything that links them; `obc doctor --install` builds it. A real data
update also needs Osmium, uv, Java 21 with Maven, and Node; `obc data setup` lists what the
machine has.

Some tests need tools that a fresh container lacks. `obc test -p obc-data` needs `rclone` on the
path. The planner tests of `obc-data-steps` need the uv groups `planner-relief`, `planner-search`,
`planner-snow` and `dev` synced, and `npm ci --prefix builder/web`; without them they fail and
name the missing tool. The tests of `obc-data` share one stop flag, so a plain `cargo test` fails
dozens of them: run them on nextest (`obc test`), or one process per test.

Before you drop a test because another test holds it, run the mutants of its functions. Such a
verdict is often wrong: the holder only ran the code or held a neighbouring case.
The tests of `obc-data-steps` call `git ls-files`, so cargo-mutants needs `--copy-vcs true`.
Most mutants of `obc-network` are caught by the reader tests of `obc-bake` and `obcm-assemble`,
not by its own suite.

## How `obc data` is divided

`obc-data` owns the commands, the store, the versions, the plans, the runs and the publication.
`obc-data-steps` declares what is baked: the `Layer` statics, the step lists of each product
and the `Function` table. The body of a Rust step lives in the crate that makes its bytes, as a
`step` module (`obc_bake::step`, `obc_dem::step`, ...). A step runs in a child process: the
binary runs itself again with the step name, and the request arrives as JSON on standard input.
A Python step runs through `uv run --offline`, so the uv groups must be synced first.

Before you add a step or a product:

- Add a Rust step function to `FUNCTIONS` in `obc-data-steps/src/functions.rs`. Its name is
  `<crate>/<function>` in kebab case.
- A changed producer does not rebuild its layer. Raise `revision` of the `Layer` in the same
  change. Raise `format` when readers need new data. A step key holds no code, no `outputs` and
  no `client`, so a step that gains an output also needs the raise. A change of a step's
  options needs none: the layer is already stale ("options changed"). A change of how
  `tools/planner_grid_maps.py` or `tools/planner_grid_pack.py` packs or names its files raises
  `PACKING` of `obc-data-steps/src/planner/grids.rs`, an option of the steps that they run: the
  grids pack again without the producers of their layers. `TERRAIN_CODING` there is the same for the
  encoding of the terrain tiles alone.
  A step that reads a grid runs again, as the TrailView features and materials read the terrain
  grid.
- A test binary that runs a Rust step needs a `#[test] fn obc_data_step()` that calls
  `obc_data::engine::child`. Without it the step "did not write its output".
- One binary links every product, so Cargo unifies features. A step crate enables every feature
  that its bytes depend on.
- Each step name of a product starts with `<product>/`, and each source that a product reads is
  a row of `data/sources.toml`. Tests hold both.

A planner grid step writes the files that a client finds by name below `named/` of its output,
and a release gives each step a folder of its own (`releases/<digest>/`), so a step whose files
did not change keeps its keys and URLs. A named file is a client file of an output, so its bytes
are in the pool too: one that a step index also lists has the transport `identity`, or the target
holds it three times. A step reads the folder of another with `layer_files(step, &["named/"])`.
A tile pack holds only the format keys that a reader of one pack needs and the bounds of its own
square: a copy of the layer's metadata (an OSM hash, a routing package) would give every pack a
new key with each road data day. The Python `pmtiles` writer takes the zooms of a header from the
tiles it wrote, but its bounds and centre from the header it is given, so each pack passes its own
(`tools/planner_grid_maps.py`).

Releases move one way. `obc data update` bakes only into a folder target (`local`); an R2 target
refuses. Production changes only through `obc data publish`, which copies the release that
`local` serves, unchanged and without its lock. `obc data bake routing|trailview --out DIR`
never opens a target. A source moves only on purpose (`--source`, `source refresh`), never by
age. A helper that update and publish share takes its retry command from the caller, because
"run the update again" is wrong after a publish. A refusal is one list in `publish_cli.rs`: the
foreground check, the detached run and the page all read it.

## Store and step files

- A step's `TMPDIR` is its work folder in the store (`Store::work`). Use `tempfile::tempdir()`;
  a folder beside the output is only for renaming a finished file into place.
- `OBC_DATA_WORK` from `tools/obc.local` reaches test stores too, so each store has its own
  subfolder there. Delete only what your store made.
- A store object can be a symbolic link into the archive. Ask `Store::has`, not `is_file()`;
  give a step `store::readable(path)`. `fs::set_permissions` follows the link and would change
  the archive file.
- A step reads a store object named by its SHA-256. The file name of the producer is the key in
  `request.layers[step]`. An input path that ends in `/` selects a folder, and an empty folder is
  not a missing file.

## Gotchas

- Every workspace package must be in exactly one group of
  `firmware/tools/dependency_rules.json`, or `firmware/tools/check_dependencies.py` fails. A
  new crate here goes in the group `host`. Device crates must not depend on that group: this is
  what keeps host code off the device.
- `obc-file-source` is in the group `host`, but it may depend only on `heapless`, `libm` and the
  crates of `closed_dependencies` in the same file.
- `obc-data` must not depend on a GPL crate (`tools/check_obc_data_licence.py`). The operator
  page is in `obc-data-steps` for that reason.
- `obcm-assemble`, `obc-dem`, `obc-ground-plan` and `obc-trailview-parts` also compile to
  WebAssembly. Keep the file system, HTTP and GeoTIFF out of their default paths.
- `obc-ground-plan` must give the same bytes natively and in WebAssembly: `libm` only, no std
  `HashMap` or `HashSet`, no `mul_add`. A change of its width rules re-bakes the feature tiles.
- The fixture tests of `obc-ground-plan` are one binary, `fixture_census`: it builds each
  fixture cell once and runs each check on its own thread. Its heights check is most of its
  time. The suite `ci.ground-plan-census` owns it, so CI runs it only for a change of its
  triggers.
- `obc-draw` and `obc-ground-plan` build optimized in the dev profile (`Cargo.toml`), because
  their fixture tests are slow without it. An edit of either compiles slower.
- A terrain bake needs the reference archive. A bake without `--reference` bakes every lifted
  cell again without its lift; `OBC_REFERENCE_ARCHIVE` in `tools/obc.local` names it once.
- `obc-dem --bbox` is latitude first, the opposite of `obc-pack --bbox` and of the region
  boxes in `data/`. For an Alpine box both orders look plausible, so nothing catches a mix-up.
- The fixtures of the `obc-bake` ingest tests are in `builder/tests/corpus/`.
- `device/landmarks` reads no OSM: the map step writes the landmark links of its leaf from its
  ingest (`obc-places/src/links.rs`). A change of what a link holds changes that file, so raise
  the `revision` of `device/map`.
- The coast and summit shapes of `obc-dem` (`Terrain::shaped`) are applied only by the planner's
  terrain step (`obc-dem/src/step.rs`) and by `planner-dem --osm`. The router opens the terrain
  without them, so a shape rule moves no route slope.
- `GOLDEN` in `obc-data-steps/tests/cells_fixture.rs` holds Linux digests; macOS bakes some cells
  differently, so take the values from `obc ci --pr N`. A presentation value in
  `builder/presets/schema.json` is in every cell's bake key: an edit re-bakes every cell.
- A rule of the ground plan that the features bake must mirror (such as `snap_m`) comes through
  `CLASS_FIELDS` of `obc-trailview-features/src/kinds.rs`, so it is part of the step's key. The
  width rule `Widths` holds only widths.
- Every tracked file of `obc-trailview-parts` and `builder/trailview-parts-wasm` but Markdown,
  tests included, is in the stamp version (`builder/web/vite/stamp-bundle.ts`,
  `obc-data-steps/src/planner/trailview.rs`). Any edit there re-bakes the stamps; batch a cleanup
  with a change that re-bakes them anyway.
- Bridge construction is one rule, `Deck::of` of `obc-trailview-parts`: the ground plan, the
  stamp worker and the features bake (`CABLES`) all call it. The road paint groups are one table,
  `data/trailview/road-paint.json`, that `obc-ground-plan/build.rs` compiles and the viewer
  imports. An edit of either changes the feature tiles and the stamps.
- Some `obc-pack` sources hash their own text into a digest (`include_bytes!` in
  `landmark_map.rs`, `peak_map.rs` and `src/landmarks/`). A comment edit there changes the bytes.
- The catalog has a third, hand-written writer, `tools/fixture_catalog.py`, for the browser test.
  A catalog format change updates it with `obc-pack/src/catalog/write.rs`.
- A committed TrailView fixture cannot be baked again byte for byte: it needs the owner's OSM and
  the terrain outside the box. Measure a bake change by baking develop and the branch from the
  same inputs. `planner-dem` without `--reference` makes the terrain of a fixture folder in
  seconds. A change of the producer and the reader needs two comparisons: hold the reader fixed
  to isolate the bake, then compare both branches.
- A better count of a TrailView check is not a fix on its own. Fewer closed crossings can hide
  crossings that turned at grade or vanished and ways that got steeper; zero folded chords can
  hide a tunnel that left its way. A face between two carriageways shows only from the lower
  one: look from each lane before you call a step new. Test a tunnel rule on connected branches
  too: a constraint on the lower line moves the upper one through their shared junctions. Score
  the ways on the ground beside the bridges: a lighter terrain weight that scored better on
  bridges raised short dead-end paths by up to 5 m.
- A small tune box hides a cost of the TrailView features step that grows with holes × ways, as
  the tunnel heads once did: the share of the parts stage grows with the region. Compare the
  stage times of two sizes.
- Rounding a contour point near a tile edge can add a crossing in one neighbour only: compare
  the decoded edge vertices, not only the contacts in the buffer (`tools/planner_contours.py`).
  The baker checks contacts within each visible interval, so a style that draws two intervals
  at once can show contacts between them.
- `obc_places::kind` (`obc-places/src/kind.rs`) is the one rule from OSM tags to a place kind:
  the search dump writes it into each record; the device's `classify` shares its water rule. A
  record without `kind` falls back to its tag value, so a hand-made test record sets `kind`.
- A step without a measured run of the same layer, format and revision reserves 512 MiB plus 16
  bytes per input byte (`UNMEASURED` in `obc-data/src/engine/runs.rs`). A raised revision can so
  reserve less than the last peak of a step with a small input, until its first run.
- Servers answer `HEAD` and `GET` differently. On a 403 to `HEAD`, `obc data` reads the headers
  of a `GET`. A `GET` without `Last-Modified` passes only when the expected SHA-256 or the listed
  size identifies it (`obc-data/src/fetch/http.rs`).

## Decisions

- The engine knows no product, so the store, the versions and the publication are the same for
  the device maps and the planner.
- The operator page (`obc data ui`) runs the command line: each action is one
  `obc data --json` command, and `refused()` in `obc-data-steps/src/ui.rs` admits an exact list
  of argument shapes. A credential is set in a terminal (`obc data source credential ID`), never
  through the page. The page answers only this machine or an SSH tunnel, and only JSON posts
  from itself. `obc-data-steps/src/ui.rs` has the tests.
- Release edits resolve in Rust: product declarations and `obc-data/src/cli/choices.rs` apply
  them to the local release. The area inventory is not the selected set; read as one, it would
  quietly complete a partial TrailView release.
- `obc-file-source` is its own crate, so a host tool that reads a file takes no reader, packer
  or renderer with it.
- `obcm-assemble` uses the real `obc-reader` and the one OBCT writer of `obc-dem`, so its output
  is read back as the device reads it.
- `obc-vectors` builds its files from the spec text, not from the production codecs, so a drift
  on either side fails a test.
- `obc-inspect` reads each format through the crate that owns it, so it cannot disagree with
  the device.
- `obc bake terrain` is its own command: it needs terrain tiles and no OSM, and must never be a
  step of a re-bake after a schema change.
- R2 stores the device map and terrain cells Brotli-encoded (`Product::brotli`); the catalog and
  the release name the decoded size and SHA-256. A directory target keeps plain files.
- A publish asks an R2 bucket for each key of the release, one HEAD each, and uploads those that
  it lacks: its requests follow the release, not the bucket, and a stopped upload resumes. It
  lists and deletes nothing, so nothing reclaims the old releases of a bucket. rclone does that
  only with flags (`obc-data/src/r2.rs`): `lsjson --files-from-raw` lists every folder of a named
  key without `--no-traverse`, and `copy` sends a bare PUT only with `--no-check-dest` and
  `--s3-no-head`. It types a key by its extension; only an unknown one (`.pbf`) needs a header.
- A bake has no hard memory stop. A step records the time and peak of each stage
  (`obc_data::engine::Stages`); a design that does not fit the 32 GB bake PC is fixed in the
  design, not stopped at a limit.
- The follower's gate (`obc-data/src/serve/gate.rs`) gives each client a fair share of each
  service: the next turn goes to the client with the least work in the last minute. The shape
  cap lives inside the one gate, because a request that waits at a second gate holds its slot in
  the first. Search and downloads work on after their client leaves, so the gate keeps their slot
  until they answer; otherwise a client that aborts and resends gets past it.
- On a cliffed coast the land rises from the coastline no steeper than `COAST_RISE`
  (`obc-dem/src/shape.rs`): a vertical step at the line draws as flutes in TrailView
  ([#4340](https://github.com/timohueser/OpenBikeComputer/pull/4340)).
