# TrailView features

The step `planner/trailview-features` of `obc data`: the TrailView feature tiles of a region, with
the heights of roads, paths, tracks, bridges, tunnels, rivers and lakes, and the sea. The
[spec](../../specs/trailview-features.md) defines the archive and what the heights promise.

`obc-data-steps` runs the step as the function `obc-trailview-features/features`. The step needs
Osmium (`osmium-tool`) on the path.

## Run

The binary bakes the archive of a box without `obc data`, with the kind table and the road classes
of the checkout, and the terrain of a `planner-dem` MBTiles. Without `--sea`, the archive has no sea:

```sh
cargo build --locked --release -p obc-trailview-features --bin trailview-features
target/release/trailview-features --osm OSM.pbf --terrain TERRAIN.mbtiles --bounds W,S,E,N --output OUT.pmtiles \
  --sea water-polygons-split-3857.zip
```

`builder/web/tests/browser/trailview/box.sh` and the engine fixture recipe use it. With
`--crossings CROSSINGS.jsonl` it also writes a JSON line per crossing of the road solver: the OSM
IDs of both ways, the room that the rule asks and gets, and what became of the rule.
For two tunnels, `fixed_end_room_max_m` bounds the room at the centreline crossing if the upper
way stays put and the lower way keeps its end heights and class grade limit. It is absent without
a measured crossing, a finite limit or enough length to join the ends at that grade. The bound
allows a sharp bend and ignores width and intermediate junctions. It can rule out a fit but
cannot prove one.

| Variable | Effect |
| --- | --- |
| `OBC_OSMIUM` | The Osmium executable. The default is `osmium` on the path. |
| `OBC_DATA_MEMORY_BYTES` | The road jobs that run at once fit in this memory. `obc data` sets it. |

## Stamps

`planner/trailview-stamps` runs the viewer's [stamp bake](../../specs/trailview-tiles.md#stamps)
in Node. It reads feature zooms 8–11 for the baked nodes and 13 for owner meshes and masks.
The step reports `tiles_baked` and `tiles_reused` in its metrics. When the work disk has room
after the planned steps and the free-space reserve, it keeps one result per feature
coordinate in `$OBC_DATA_STEP_CACHE/stamps.sqlite`, up to 4 GiB per store. A result over 4 MiB
goes straight to the archive. Store collection empties the cache.

## Census

`census` builds each zoom-16 cell of a box as the TrailView viewer does: the ground plan of the cell
(`obc-ground-plan`), then its mesh with the rims of its eight neighbours. It reads a local release
of `obc data` (its feature and terrain map packs) or a fixture folder, and it writes nothing into
them. Run it under a memory cap. Each worker process gets its own cap (`--memory`, a user scope of
`systemd-run`):

```sh
cargo build --locked --release -p obc-trailview-features --bin census
systemd-run --user --scope -p MemoryMax=1G -p MemorySwapMax=0 nice -n 19 target/release/census \
  (--release STORE [--id ID] | --fixture DIR) --out OUT [--workers 3] [--memory 2G|none] [--timeout-s 60] \
  [--grid-m 4] [--strip 10] [--rows 48] [--limit N] [--cells X/Y,...] [--bounds W,S,E,N] [--min-available-gb 2]
```

| Output | Holds |
| --- | --- |
| `OUT/census.jsonl` | One line per cell: the state (`ok`, `empty`, `error`, `mesh_error`, `panic`, `timeout`, `memory`, `killed`, `crash`), the stage times, the heap, the counts, the metres of guard rail (`rail_m`), the caps of `obc_ground_plan::probe`, the crate's checks, and the checks with the west and north neighbours |
| `OUT/summary.json` | The counts per state and per cap, the metres of guard rail, the checks, the border faults, each failed cell with its latitude and longitude, the slowest and largest cells |
| `OUT/workers.log` | The stderr of the workers |

A release is the store folder of a target (`release.json`, `releases/`, `objects/`). Without `--id`,
the census reads the release that the target serves. A fixture has `features/13/C/R.bin` (gzip),
`terrain/Z/X/Y.webp`, `config.json` and an optional `cells.json`.

A worker that panics, passes `--timeout-s` in one stage of a cell or is killed ends. The census
records that cell and gives the rest of the job to a new worker. It records `memory` only when the
worker's scope ended by the OOM killer, else `killed`. Three workers in a row that end before their
first cell stop the run: the source cannot be read. The census refuses to start when `--workers` ×
`--memory` is more than the available memory less `--min-available-gb`, and it stops when the
available memory falls under `--min-available-gb`. One driver at a time writes an `OUT` folder.

A run continues from its `census.jsonl`. The first line holds the source and the options, and a
resume with other ones stops. A resume builds again, once, each cell that a `timeout`, `memory`,
`killed` or `crash` stopped (`attempt` 2); a `panic` stays.

Limits:

- The mesh check of a shared line needs both meshes in one worker. It leaves out the lines between
  two strips of `--strip` columns and two runs of `--rows` rows, and after a new worker starts, the
  lines between the rest of the job and the cells that the old worker built (`"mesh": null`).
- The census does not run `records::check::agreement`, `heights::check::border`, `edge_steps`,
  `ripple`, `kinks` and `short_features`.
- It does not read the feature archive's `features_format`: a release of another format gives
  errors or wrong cells, where the viewer shows no features.

## Memory

Up to 1.2 GB of input (`RENUMBER_MAX_BYTES`), Osmium renumbers the objects of the OSM from 1 before
it cuts them: its extract and its filter keep a bit for each ID up to the largest ID of the file,
about 4 GiB with the IDs of OSM. A larger input keeps its IDs: there the map of the renumber can
take more than the bit sets. So does a bake with `--crossings`, which reports the IDs.

The bake reads the cut two times. The first read keeps only what the water and road solvers need,
and the solvers run before the bake places a feature. The second read places the features.

The water networks run on all cores. The road jobs run on a core each, the largest first, as many
at once as fit in the memory that is free past a quarter of RAM, less what the process holds and the
results of the jobs that ended. With no memory free, one job runs at a time. The largest job sets
the peak of the step: a job takes about `JOB_BYTES_PER_M` bytes for each metre of the ways that it
solves.

## Test

`obc test -p obc-trailview-features`. Without Osmium, the tests of the cut and of the bake of a small
region return at once, except in CI (`CI` set), where they fail.
