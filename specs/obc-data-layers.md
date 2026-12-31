# obc data layers

The layers that a bake makes: their declarations, keys, receipts, plans, runs and versions, and
the state of a layer.

- Writers: `host/obc-data` (engine, receipts, runs).
- Readers: `host/obc-data`, the steps of `host/obc-data-steps`.
- Code authority: `host/obc-data` (`engine.rs`, `product.rs`).
- Related: [products](obc-data-products.md), [store](obc-data-store.md),
  [registry](obc-data-registry.md), [targets](obc-data-targets.md).

## Layers

A layer is data of the store with a version. An operator names an operator layer, such as
`device/map`. An internal layer, such as `osm`, has no readers: only the steps of other layers
read it. One or more steps make a layer, and the version of the layer applies to each of them. A
[plan](#plan) lists the steps to build, and a [run](#runs) builds them in dependency order. The
engine reuses a receipt whose objects are in the store, unless `--only` forces the step to bake.

The `obc data` binary declares each layer beside the steps that make it:

| Field | Meaning |
| --- | --- |
| `name` | Lowercase kebab-case segments joined by `/` |
| `shape` | `tiled`: built per grid leaf. `whole`: built once over the full coverage. `whole` with named partitions: the last part of the name of each step names a declared partition, else the plan fails. A partition stales, bakes and is published on its own, as a step is |
| `format` | The number that the readers of its files check. Where a reader has a constant, the layer uses it: `obct::CELL_VERSION` for `device/terrain`, `obcm::VERSION` for `device/map`, the router `FORMAT` and `CATALOG_SCHEMA_VERSION`. `device/landmarks` has the sum of `obcm::landmarks::SECTION_VERSION` and `obcm::peaks::VERSION`: each only grows. Another layer has the format that its spec states, or 1 |
| `revision` | The number that a person changes in the change that improves the output. It starts at 1 |
| `readers` | The programs or layers that read its files. An internal layer has none |
| `cache` | `true` for a work layer that a later step reads: a [collection](obc-data-store.md#clean) keeps only the layer of each of its steps and options that a run used last, and a release does not keep it. `false` for each other layer |

| Layer | Steps |
| --- | --- |
| `osm` | `planner/source/<area>`, `planner/osm`, `device/osm`, `planner/osm/bounds` |
| `device/terrain` | `device/reference/<i>-<j>`, `device/terrain/<i>-<j>` |
| `device/map` | `device/map/<i>-<j>` |
| `device/landmarks` | `device/landmark-content…`, `device/peak-content…`, `device/landmarks/<i>-<j>`, `device/peaks/<i>-<j>` |
| `device/catalog` | `device/catalog` |
| `planner/basemap` | `planner/basemap`, `planner/assets` and their grids |
| `planner/terrain` | `planner/reference`, `planner/terrain`, its detail squares and packs, and the terrain grid |
| `planner/relief` | Display packs derived from terrain squares and the shade and contour grids |
| `planner/places`, `planner/route-facts`, `planner/climate`, `planner/snow`, `planner/trailview-rules`, `planner/trailview-colour`, `planner/trailview-canopy`, `planner/ways` | The step of the same name and its grids |
| `planner/trailview-features` | `planner/trailview-features`, `planner/trailview-stamps` and their grids |
| `planner/trailview-ground` | `planner/trailview-material`, `planner/trailview-lithology`, `planner/trailview-region`, `planner/trailview-ground` and its grid |
| `planner/routing-source`, `planner/routing-roads`, `planner/routing-costs` | The step of the same name. Internal, `cache`. Their format is 13. Their files hold router types: the closure sets, `Point` and the `CostBasis` of the dictionary. Raise the format by hand when the files of one of them change |
| `planner/routing-ways` | The step of the same name. Internal, `cache`. Its format is the `user_version` of `ways.sqlite` |
| `planner/routing` | `planner/route-sources`, `planner/routing`, `planner/routing/grid`, `planner/routing/cells/grid`, `planner/overlays`, `planner/overlays/grid` |
| `planner/search` | `planner/search/…`, `planner/model` and their grids |
| `planner/index` | `planner/fonts/grid`, `planner/offline/grid`, `planner/index`, `planner/catalog` |

A step declares:

| Field | Meaning |
| --- | --- |
| `layer` | The layer that it makes part of |
| `name` | Lowercase kebab-case segments joined by `/`. A step that two products list has the same declaration in both |
| `inputs` | Snapshots, as `source`, `version`, `params` and `files`. With `params` (the `NAME=VALUE` of the fetch), the step reads the files that a fetch with them gives, and `files` is empty. Without, `files` names the files that the step reads, or is empty for every file. The files of other steps, as `name` and `files`: the paths that the step reads, or none for every file. A path that ends in `/` selects every file below it, maybe none. Another selected path that the other step does not have fails the step |
| `options` | A JSON object |
| `outputs` | Paths in the output directory. A path is a file, or a directory whose files are all part of the layer. The step must write each path and no other file. A symbolic link fails the step |
| `client` | `"none"`, `"all"` or `{"paths": [<output>]}`. Selected paths name declared outputs: a file, or a directory and its files. Paths are sorted and unique. An empty selection or a path outside `outputs` fails the plan |
| `run` | A Rust function of the binary, a command (a program and its arguments), or a Python command. No argument names a path outside the repository root: no argument is an absolute path, contains `=/` or has a `..` segment between `/` and `=` |

Each step runs in a child process. A Rust step runs the binary again as `<binary> obc_data_step
<function>`, and that process runs the function that the binary registered with that name
(`obc_data::engine::child`). A function name is `<crate>/<function>` in kebab-case. One binary
links the Rust steps of every product, so Cargo unifies their features. A step crate enables
every feature its bytes depend on itself, or makes its bytes independent of it (structs, or
sorted keys for JSON objects).

A Python command runs `uv run`. The engine sets `UV_PYTHON` to the interpreter that `uv python
find --system --offline --no-python-downloads` selects for the project, with an explicit
`UV_PYTHON` request when set, and sets `UV_NO_SYNC=0`.

## Keys

The digest of a list of files is the SHA-256 of the text that `sha256sum` writes for them: one
line `<sha256>  <name>` with a final newline per file, in byte order of the names.

- The digest of a snapshot input lists its selected files by `name`.
- The digest of the files of a step lists them by `path`. The digest of a step input lists the
  files that it selects.

The key is the SHA-256 of this JSON object, as the compact output of `serde_json` with the keys
of each object in byte order:

| Key | Value |
| --- | --- |
| `layer` | The name of the layer of the step |
| `step` | The name of the step |
| `format`, `revision` | The version of the layer |
| `inputs` | One `{"kind", "name", "digest"}` per input, sorted by `kind`, then `name`. `kind` is `snapshot` or `step`; `name` is the source id or the step name |
| `options` | The options |

The engine hashes code only when a step includes it through an input or option, as
`planner/trailview-stamps` does with its `stamp_sources` option. A change that improves output
raises the layer's `revision`. A change that readers need raises its `format`.

A step input enters a key with its digest, not with its key. A snapshot version enters a key the same way, by the digest of its files.

The recipe of a step is the SHA-256 of the same object without digests and with `client`: each
input as `{"kind", "name", "files"}` for a step and `{"kind", "name", "version", "params",
"files"}` for a snapshot, `params` and `files` sorted, and the inputs sorted by their compact
JSON. It holds no digest, so a plan has it also for a step whose key waits for a fetch or
another build.

## The step contract

A step gets a request as JSON on standard input. The child process of a Rust step reads it and
gives the same fields to its function.

| Key | Value |
| --- | --- |
| `step` | The name of the step |
| `snapshots` | `{source: {file name: object path}}` |
| `layers` | `{step name: {path: object path}}`, with the files that the input selects |
| `layer_files` | `{step name: [{path, size, sha256}, …]}`, from receipts for exactly the same selected files |
| `options` | The options |
| `output` | An empty directory. The layer is the files that the step writes in it |
| `metrics` | A path. The step can write a JSON object there, for example the size of each section. A step that names its stages writes them in order as `stages`: `[{"stage", "wall_ms", "peak_bytes"}, …]`, where `peak_bytes` is the highest anonymous memory (`RssAnon`) of the process of the step in the stage, sampled every 100 ms, or `null` where the system does not report it. A Python step that starts a `pool` of `tools/step_pool.py` writes the workers of its largest pool as `workers` |

A step starts in the repository root, in a process group of its own. On Linux it gets SIGKILL
when the engine ends; the programs that it started can stay. Its standard output and
standard error go to the standard error of the engine. Exit status 0 is success. When a Rust
function fails, its child process writes the error as the last line of standard error and exits
with 1. The objects are read-only. While a step runs, `output` and `metrics` are in
`partial/layer-<key>/`; the engine removes that directory when the step ends, also when it fails.
`TMPDIR` of a step is the empty directory `layer-<key>/` of the
[work folder](obc-data-store.md#store), which the engine removes too. A step writes its work files
there. A file that it renames into `output` at the end is made on the disk of `output`, and so is
a directory of hard links to its inputs. A program puts no socket in `TMPDIR`: its path can be
longer than the 108 bytes of a socket path. A failed step writes no receipt. A declared directory
may be empty when the step creates it. A declared output that does not exist is an error.

An optional `cache_bytes` in the step options requests space on the work disk. The scheduler
reserves it only if the free space is known and covers the running, current and pending
steps' estimates plus the disk reserve. Without this grant the step runs without its cache.
When granted, `OBC_DATA_STEP_CACHE` names a directory in the same work folder shared by runs of this step
across input versions. A step may create it for bounded, disposable results. A hit must verify
the inputs and result and produce the same bytes as a fresh build. Missing or damaged entries
are misses. The cache is outside `TMPDIR` and its size is excluded from `work_bytes`.

For an input object that is a symbolic link into the archive (see
[Links into the archive](obc-data-store.md#links-into-the-archive)), the request gives the path of
the archive file. Just before the step starts, after the objects of a kept step come from the
target, the engine checks each such link with two `stat`s and no hash. A link that is no object
any more, because its file is missing, such as on a disk that is not mounted, or has another
modification time than when it was linked, fails the step, and the message names the archive file
and `OBC_DATA_ARCHIVE`.

## Offline

A step reads the data inputs of its request. A step does not use the network; fetchers are the
only network users. A step must not write to its inputs: their paths, and the links of a view, are objects of the store or archive files, and a step that runs as
root can write to a read-only object. The engine does not enforce this.
A step that needs a package or a tool finds it installed, or reads it as a snapshot.

The `protomaps-basemaps` GitHub fetch needs a full commit SHA and takes no parameters. It
stores the source archive and `basemap-<recipe SHA-256>.jar`, built by Maven under Java 21.
The recipe hash identifies `tools/basemap_tool.py`. A step selects that jar only; other
preparation recipes in the source snapshot do not change its inputs. The source POM
must pin a Planetiler release. Tool preparation may download Maven packages. The jar holds
the resolved dependencies, so their bytes are part of the basemap input identity. The bake
reads only the prepared jar and the data snapshots. It validates every input file before
Java starts, and passes `--download=false`.

For a tool that reads a directory, `engine::view` in Rust and `view` of `tools/step_request.py`
in Python make a new directory with one symbolic link per file of an input, to its object. A
step makes it in `TMPDIR` or beside `output`; the engine removes both when the step ends.

## Receipt

`layers/<key>.json` is the receipt of the files of one step, a JSON object:

| Key | Meaning |
| --- | --- |
| `layer`, `step`, `format`, `revision`, `key`, `options` | As in the key |
| `inputs` | As in the key, with a sorted `files` array. A snapshot records the exact file names it read, including an empty read. A step input records the selected paths, or `[]` for every file |
| `digest` | The digest of `files` |
| `files` | One item per file: `path` in the layer, `size` in bytes and `sha256`, sorted by `path` |
| `built` | `YYYY-MM-DDTHH:MM:SSZ` |
| `wall_ms` | The time from start to end, in milliseconds |
| `cpu_ms` | User and system time in milliseconds of the process of the step and of the children that it waited for, such as Osmium (`wait4`). `null` when the system does not report it |
| `peak_rss_bytes` | The highest anonymous memory, resident or swapped, of the step with all its processes: on Linux the sum of `Pss_Anon` and `SwapPss` over the process group of the step, sampled once a second, and `null` when no sample reads it, such as when the step ends before the first. Not counted: shared memory (`/dev/shm`, `memfd`), mapped files, and a process that leaves the group. On other systems, the peak resident set of the process of the step or of the largest child that it waited for; `null` when the system does not report it |
| `work_bytes` | The highest size on disk of the files in the `TMPDIR` of the step, a file with more names once, sampled once a second while the step runs and once more when it ends. `null` where the system has no `wait4`, and in the record of a step of a [prepare](obc-data-prepared.md#prepare) in its run: its programs get no `TMPDIR` from the engine |
| `cache` | The `cache` of the layer (`false` when absent) |
| `used` | For a `cache` layer, `YYYY-MM-DDTHH:MM:SSZ` when the last build phase that built or read it finished successfully. Absent before that |
| `own_process` | Whether the step ran in a process of its own. Without it (`false` when absent), `cpu_ms` and `peak_rss_bytes` can be those of the engine, and no estimate reads the peak |
| `bytes_in` | The size of the input files |
| `bytes_out` | The size of `files` |
| `metrics` | The JSON object the step wrote, or `{}`, plus the Linux pool measurements below when sampled |

For Linux workers of `tools/step_pool.py`, the engine reads `Private_Dirty` from the same
`smaps_rollup` samples as the step peak. `metrics.worker_peak_private_dirty_bytes` is the
largest reading of one worker across all samples. `metrics.workers_private_dirty_bytes_at_peak`
is the sum for workers in the first sample at the highest whole-step peak. Each field is
absent if its sample set contains no worker reading. These figures exclude shared pages and
the parent process. They can include dirty file mappings and exclude swapped pages, so they
are not an exact partition of `peak_rss_bytes`.

## Plan

An update keeps unchanged serving outputs by reference, indexed by step name. Its plan
lists each other step once, in dependency order. A standalone bake uses the same plan with
an empty release.

| Key | Value |
| --- | --- |
| `changes` | Each affected layer with its `layer` name, `cause`, selected step names (`steps`), selected `partitions` and removed step names (`drops`). A removed layer has no work. |
| `work` | One entry per selected step with `step`, `recipe` (see [Keys](#keys)), `key`, `estimate`, `again`, `built` and the output `digest` for a store hit that will be reused. |
| `fetches` | One request per source, version and parameter set with `source`, `version`, `params` (name and value pairs), `files` and `bytes`. |
| `fetch_growth` | The estimated bytes that the fetches add to the store, excluding linked files and unknown sizes. |

A layer changes because it is `stale` with the [cause of the layer](#state-of-a-layer),
`named` by `--only`, `off` when no step makes it, or
[`unheld`](obc-data-targets.md#any-machine).

A snapshot input needs a fetch when the store lacks a record for its parameters or version,
a selected file or the object of that file. The request names the union of missing files.
An unnamed selection (`[]`) takes every file the fetch gives and supersedes any names.

A step with a complete store receipt gives its build time in `built` and reuses the result
unless `again` is true. Each step of a named layer runs again even on a hit. A step waiting
for a fetch or for output bytes has a null `key` and `built`. The run checks for reuse
when it has the inputs. Other steps without a receipt have a known key and a null `built`.

The estimate of a build gives `wall_ms`, `bytes_out`, `work_bytes` (`0` for `null`), `client_bytes`
(the size of the files that a client reads) and `peak_rss_bytes`. It uses a receipt of the same
step with the same options, else the serving release's cost with those options, else a receipt
of the step, else the serving cost, else `null`. A serving cost gives zero work bytes. Among
eligible receipts prefer the same layer, format and revision, then the same known input byte
count, then the latest `built`.

Only a receipt with `own_process` for the same layer, format and revision supplies a peak. A receipt
with `own_process`, a `peak_rss_bytes` of `null` and a `wall_ms` under 1.1 seconds ended before the
first sample, which comes a second after the start; `wall_ms` also counts the start of the process.
It gives 512 MiB, the part that a step without a peak reserves for its process.
An estimate is a guess (`guess`) unless the receipt matches the layer, format, revision, options
and known input byte count. A serving cost lacks the input byte count.
A guess scales `wall_ms`, `bytes_out`, `work_bytes` and `client_bytes` by the input size of the
step against theirs: the input bytes (`bytes_in`) when the store has every input of the step and
the receipt read some, else the area of the option `bounds` (`[west, south, east, north]` in
degrees, on a sphere) when both have it, else not at all. Its `peak_rss_bytes` does not scale.

The `bytes` of a fetch is the size of its files in the record of the version. When that record does not list them all, it is the size in the record of
another version that lists them all, the last in byte order. Without `files`, it counts the files
of a recorded fetch with the same `params`, or every file if there are no parameters. Without a
matching nonempty record, `bytes` is `null`. The size is computed once for the union.

## Runs

An update and a rollback own one run each. It starts after the arguments are checked, and
finishes after the switch, and for an update after the collection that follows it. The review of
`update --dry-run` is a run of its own, and a read-only command creates none. A failure after the
run starts returns its id in `error.run`.

A run [fetches](obc-data-store.md#fetch) each request in order, then schedules the steps
that need work. Each input must come from a completed step, a verified store hit or a
retained release output. A changed planned key or reused output digest fails the run.

A planned step whose key, after the steps that it reads are built, is the key of its output in
the serving release is unchanged: the step does not bake, also when the store lacks its layer. The
new release keeps the files, the digest and the cost of that output by reference, with the
versions and the client of the step now. This needs the store to have each file of that output
that no client of the serving release reads. `--only` bakes the steps of the named layers also
when they are unchanged.

- A step starts when the layers that it reads are built.
- At most one step per core runs at a time.
- Independent steps run in parallel within the job and memory limits.
- Of the steps that can start, the step with the longest chain of planned steps from it to the
  end of the run starts first: its estimated `wall_ms` and that of the longest chain of the steps
  that read it. A step without an estimate counts as the longest.
- The memory that the steps that run at the same time reserve is not more than three quarters of
  the physical memory of the machine, or of the least `memory.max` of the cgroup v2 of the process
  and of its parents when that is less. A step reserves its estimated peak (`peak_rss_bytes` of the estimate).
  A step with a guess, or without a peak, reserves from its measured runs too, the larger of the
  two. The measurements come from receipts for the same step, layer, format and revision,
  including other options or leaves of a tiled step, with `own_process`, a peak and input bytes,
  in the store or of this run. They give their
  smallest peak, or, when that is more, its input bytes (`bytes_in`) times the peak per input byte
  of the run that read the most. A run that ended before the first sample counts as 512 MiB for at
  least 32 MiB of input. Without a measured run the scheduler uses 512 MiB plus 16 times
  the actual input bytes at dispatch, or the guessed peak if larger. A step that reserves more
  than the memory runs alone.
- A step gets `OBC_DATA_MEMORY_BYTES`: the part of the budget that the steps that run do not
  reserve when it starts. On Linux a Python step pool defaults to the number of workers that fit in the available
  cores and memory, with a minimum of one. On other systems it defaults to four threads.
  Steps that start later can reserve memory already in use by these workers.
- A step reserves its estimated `bytes_out` on the disk of the store and its estimated
  `work_bytes` on the disk of the work folder, one sum when both are on one file system. The
  steps that run at the same time reserve on a disk no more than its free bytes when the engine
  looks, before the steps that can start, less 4 GiB. A step that does not fit waits for the steps
  that run; a step that does not fit while no step runs fails the run before it starts, and the
  error names the step, the folder of the disk, its free bytes and the bytes that the step needs.
- A step that does not fit in the free memory or disk holds back the steps after it, so that it
  starts first.
- After a fetch fails, no step starts. After a step fails, no other step starts, and the steps
  that run finish. The layers that the run built stay in the store; the next update reuses them.

The id of a run is its start time in UTC, `YYYY-MM-DD-HHMMSS`, with `-2`, `-3` and so on when
another run has that id. The folder `runs/<id>/` and a status `starting` reserve the id. The
process that holds the lock `run-<id>` is the process of the run. A run whose status says
`running` and whose lock is free has failed: its process ended before it finished. A run whose
status says `starting`, whose process does not exist and whose lock is free has failed too: its
process never started.

- `status.json` is the status of the run (`runs RUN --follow --json` in
  [JSON schemas](obc-data-cli.md#json-schemas)): its arguments after `obc data`, its process (while it starts,
  the process that reserved it, then the process that it starts), its state (`starting`,
  `running`, `ok`, `failed` or `stopped`), each phase that it entered with its state and why it
  waits (`waiting`, see [Router ready](obc-data-targets.md#router-ready)), the progress of each layer that it bakes
  (when its first step started, steps done of the total, and for a tiled layer the leaves done,
  the leaves that bake now and the leaves whose steps are all unchanged), its fetches and steps
  with their start and end times in milliseconds after the start of the run, the releases that it
  switched the target to, the region and the parts that an update bakes (from its `settings`
  event, which the update records when it has its settings; `null` and empty for another run),
  and its error with the code, the fix and the steps whose layers the store keeps. A step marked
  `unchanged` has no start time. The run replaces the status with one rename, immediately for
  phase, wait, switch and fetch events, and at most once a second for ordinary step events. A
  reader ignores keys that it does not know.
- `summary.json` is what `obc data runs` gives of the run, written after each status with one
  rename. The list reads it in place of the status; it reads the status of a run without a
  summary, and of a run whose summary says `starting` or `running` while its lock is free. Such a
  run that ended gets its summary then, once. The list never writes a summary for a status it
  could not read or a reservation still marked `starting`. The writer may still be starting the run.
- `log` has one line per event, with the time, and the output of the process of a detached run:
  any bytes, which a reader reads as UTF-8 with replacements. After the builds, one line per
  tiled layer gives its leaves: `<layer>: <baked> of <total> leaves baked, <unchanged> unchanged`.
  A leaf is baked when one of its steps baked, and unchanged when all of its steps are.
- `stop`: when it is present, the run stops before its next fetch, step or phase.
  `obc data runs RUN --stop` writes it, and sends SIGTERM to the process group of a `running`
  run, once. When a run stops, the process group of each step that runs gets SIGTERM: the step
  ends with the programs that it started, and fails. A detached run whose process finds it at its
  start does nothing more. A run that stops frees the lock of its target, keeps what it baked, and ends as `stopped`; so does a
  detached `serve`.

`obc data update --dry-run` writes `runs/<id>/review.json` in a detached run, which a terminal
follows to the review. With `--json`, the command returns `{run, review}` with `review` set to
`null`.
An update that publishes makes the review in its own process, refuses as the review
says, and then starts its own program in a new session, without a terminal, with the arguments of
the review (with `--expect ID`) and `OBC_DATA_RUN=<id>`. That process is the run: it takes the
lock and makes the review again, so an update whose target changed refuses. Closing the terminal
does not stop it. The first process follows the log of the run until it ends, with the exit
status of the run, and after a failure writes the fix; Ctrl-C ends only the following. With
`--json`, it writes `{run, review}` and ends. A rollback runs in the process that starts it.

## Versions

A step list gets the version of each fetch that it reads from one function
(`obc_data::product::version`), by these rules:

1. A version that the update names comes first. `--source SOURCE@VERSION` gives every fetch of
   the source that version, with any `NAME=VALUE`s, so every area of a region reads one day. The
   update fetches it when the store lacks it. With `--only` or `--refresh`, for each source that is not
   `prepared` and that the serving release read, each fetch that the serving release read reads
   that version, and another fetch, such as a new area, reads the newest version that it read of
   the source, unless `--source` names another. The update refuses a `--source` of a source that
   `data/sources.toml` does not declare, of a `prepared` source, of a version that is not of the
   source's form, of a source that another `--source` names at another version, and of a source
   that no step of the update reads. When upstream answers HTTP 404 for a version that `--source`
   names, the plan is blocked, and the fix names `--source`.
2. Otherwise the fetch reads the version that the target serves, else the newest version of the
   fetch in the store; and the `start` of its source when that is newer. The serving version of
   any fetch of a source with a `start` is the newest serving version of the source: one version
   names all its fetches, such as the GLO-30 tiles of every region. A version of the store serves
   a fetch without `NAME=VALUE`s only when no record of a fetch with `NAME=VALUE`s names it.
3. Otherwise it reads the newest version upstream: the product names the fetch, and the update
   fetches it. A source whose URL needs a `NAME=VALUE`, such as the GLO-30 tiles, has no one newest
   version: a fetch of it without that value fails with `failed`, and the fix names the code of the
   product.

So a source moves only on purpose: `--source` names a version, such as the road data day of a
monthly update; a person prepares a version of a prepared source, or takes the newest `digest`
with `obc data source refresh`; a change of `data/sources.toml` moves a `start`.

A `date` or a `release` version is newer by its parts: a run of digits by its number, any other
run as text, so `v1.9` comes before `v1.11`; two versions with equal numbers, such as `v1.0`
and `v1.00`, are in the order of their text. A `commit` or a `digest` has no order: rule 2 gives
its `start`; else the version that `obc data source refresh` took last on this machine, when the
target serves a version that the targets served then, or none: a refresh never moves a target
that another machine moved since; else the serving version; else the one version in the store,
when the store has exactly one. A `prepared` source has the rule of
[Prepared sources](obc-data-prepared.md#prepared-sources).

In one update, a fetch without a version takes the version of the first fetch of its source, so
the requests of a source fetched over midnight keep one version. A Geofabrik file of each area
has a day of its own.

## State of a layer

The engine judges each layer when it is asked, and stores nothing. It compares each step with its
output in the serving release of the target. A layer has one state:

| State | When |
| --- | --- |
| `ok` | The release has each step of the layer as the steps make it now |
| `off` | The serving release has the layer and no current step makes it |
| `stale` | A build changes the layer |

A stale layer has exactly one of three causes. A change of code, a commit or a compiler is no
cause. When more than one row applies, the first row gives the cause. Within one row, `format`
comes before `revision`, then the lower `from`, with `null` first; and the `source` or `name`
that is first in byte order:

| `cause.kind` | Fields | `text` | When |
| --- | --- | --- | --- |
| `version` | `field` (`format` or `revision`), `from`, `to` | `format 19 → 20: readers need new data`, `revision 2 → 3: improved output`, or `new` | The format or the revision of the layer is not that of a release output of its steps. `from` is `null`, and the text `new`, when the release has no step of the layer; `field` is then `format` |
| `source` | `source`, `from`, `to` | `wiki 2026-06-01 → 2026-09-01` | A step reads another version of the source than its release output, as [Versions](#versions) gives it: `to` |
| `input` | `name` | `follows device/map`, or `options changed` | A step reads a step of another operator layer that is stale, or whose files in the release are not the files that its release output read; or the store has other files of a snapshot that it reads, at the same version and `params`. `name` is that layer or source. `name` is `options` when the release has other steps of the layer, or a step with other options, inputs (kind and name), snapshot `params` or `client` |

A step that reads a step of its own layer, or of an internal layer, gets the cause of that step.

An [update](obc-data-targets.md#update) follows every input by default. The planner declares
two exceptions in `Planner::refreshes` for unchanged coverage. A change to `planner/osm`
alone can wait for an explicit refresh of these consumers.

| Refresh | Consumers of merged OSM |
| --- | --- |
| `terrain` | Terrain coastline and summit corrections |
| `trailview` | TrailView features and ground |

The overview includes `refresh` on an affected layer. A retained output keeps its original
input digest, so another ordinary update makes the same decision. The exception applies
only to this read. A changed input selection, format, revision, option or other input still
counts. Every build uses current inputs, including merged OSM. A change of region or its
definition uses all dependencies. Map, routing, places and search follow the bounded OSM
cut. Terrain heights still feed routing, and the terrain grid feeds TrailView.

Each layer gives its `layer` name, `state`, `cause` and `text`. The last two are `null` unless
the layer is stale. It also gives `shape` (`tiled` or `whole`), the `format` and `revision` of
its steps, its `readers`, and `reads`, the layers and sources that its steps read, sorted. In
place of an internal layer, `reads` names what that layer reads. `served_format` and
`served_revision` give the versions in the release, or `null` when it has no such layer.
`leaves` and `stale_leaves` list the grid leaves of a tiled layer and those a build changes.
Both lists are empty for other shapes. A partitioned layer gives the same lists for its
partitions as `partitions` and `stale_partitions`, omitting either when empty.
A layer that only the release has gives `null` for its current shape and versions and has empty
reader, input and leaf lists. An internal layer in the step list gives its cause to the layers
that read it.
A step that cannot be planned is not judged: `blocked` lists it with its layer and the reason.
