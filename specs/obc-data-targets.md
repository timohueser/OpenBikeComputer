# obc data targets and releases

The targets that serve data, the releases that they serve, and the update, the rollback and the
collection that change them.

- Version: release manifest format 4. A follower reads its format and each one before, see
  [Release manifest](#release-manifest).
- Writers: `host/obc-data` (targets, releases, locks).
- Readers: `host/obc-data`, the device, the web and iOS planners, the planner services.
- Code authority: `host/obc-data` (`target.rs`, `release.rs`, `lock.rs`, `ready.rs`,
  `collection.rs`).
- Related: [serve and deploy](obc-data-serve.md), [layers](obc-data-layers.md),
  [products](obc-data-products.md), [commands](obc-data-cli.md),
  [planner release](planner-release.md).

## Targets

A target is a place that serves data. `data/targets.toml` says where each target is. What a
target holds is in the release that it serves.

## `data/targets.toml`

One table per target. The name of the table is the name of the target, in lowercase kebab-case.

| Key | Type | Meaning |
| --- | --- | --- |
| `kind` | string | `r2` or `dir` |
| `public` | string | `r2` only: the `https://` origin that serves the keys of the bucket, without a path |
| `bucket` | string | `r2` only: the name of the bucket. `OBC_R2_BUCKET` must name it to write the target |
| `prefix` | string | `r2` only, optional: the folder under `test/` of the bucket that holds the target, such as `test/run-1`, without `/` at the end. Without it, the root of the bucket. A publish writes keys of the target, and a folder outside `test/` can hold live keys |
| `dir` | string | `dir` only, optional: an absolute path, or a path that starts with `~/` for the home directory. Without it, the folder with the name of the target beside the store |
| `device` | boolean | `dir` only, optional, `true` without it. `false`: the target needs no device part, so a release may hold the planner catalogue alone. An `r2` target always needs both |

The file has `prod`, the public bucket, and `local`, a folder on this machine with
`device = false`. The directories of `dir` targets and the store must be disjoint after
resolving links. [Standalone bakes](obc-data-cli.md#trailview-scenes) need no target.

`obc data` reads an R2 target through the S3 API when it has the credentials, because the public
origin can serve a cached pointer. Else, and always in [serve](obc-data-serve.md#serve), it reads through the public
URL, with each part of a key percent-encoded, so a `#` in a key under `sources/` is no fragment.

`obc data` writes an R2 target with the credentials of `OBC_R2_*` (see [Credentials](obc-data-cli.md#credentials)):
a small document through the S3 API, signed with AWS Signature Version 4, and the files of a
release with rclone. `OBC_R2_BUCKET` must be the `bucket` of the target. A command that writes an
R2 target without these variables refuses (`blocked`); so do a publish and a rollback without
rclone, which uploads and checks the files of a release. A tagged read and a review need the
credentials too: the switch of a run is conditional on the tag of the `release.json` that its
review read, the ETag of the S3 API, and the public origin can give another form of it.

## Target layout

A key is a path with `/` between its parts. No part is empty, `.` or `..`. A key contains no
control characters.

| Key | Holds |
| --- | --- |
| `release.json` | The release that the target serves, its rollback and, while a publish waits, the next release. A switch writes it first |
| `lock.json` | The [lock](#lock): the run that changes the target, or free |
| `releases/<id>.json` | The [manifest](#release-manifest) of a release. Immutable |
| `releases/<folder>/<path>` | A file that a client finds by name. `<folder>` is the [digest](obc-data-layers.md#keys) of the files of the folder, listed by `<path>`. Immutable |
| `objects/<sha256>` | A client file of an output, or a list of a release. Immutable |
| `cell-catalog/catalog.json`, `planner/catalog.json` | On R2, copies of the catalogue objects named by the serving release. A directory serves these URLs from the manifest |

Only client files of outputs go to a target: an output that no client reads can derive from a
source that we may not give to others, and a bucket is public. No target holds a version of a
[prepared source](obc-data-prepared.md#prepared-sources). A step that reads such an output of a kept layer reads it
from the store of the machine.

## Release manifest

`releases/<id>.json` is compact JSON with the keys of each object in byte order. The id is the
SHA-256 of these bytes. The manifest has format 4. A change of the manifest or of `release.json`
that a follower of the format before cannot read raises the format. A follower reads the manifests
of its own format and of each one before. It says its format at `/planner-api/version`, and the review
of a publish to prod names a follower that cannot read the release. A manifest of format 3 is as
one of format 4: a follower of format 3 reads no `release.json` with `next`. The settings of a
manifest of format 2 have `refresh`, a policy of each source that nothing reads now: a reader
ignores it.

A list is an object of its own at `objects/<sha256>` of the target: compact JSON with the keys of
each object in byte order. The manifest names each list as `{size, sha256}`, so the id proves each
list, and the manifest grows with the number of steps, not with the number of files.

| Key | Meaning |
| --- | --- |
| `settings` | The [settings of the target](obc-data-registry.md#settings-of-a-target) |
| `outputs` | One output per step, sorted by `step` |
| `pointers` | `[{key, size, sha256}]`, sorted by `key`: both pointer keys, or `planner/catalog.json` alone on a target with `device = false`, each with the client file of an output that a client reads there |
| `named` | The list of the files under `releases/<folder>/`: `[{key, size, sha256}]`, sorted by `key`. Each is a client file of an output |
| `sources` | `[{source, version, params, list}]`, sorted by `source`, `params` and `version`: each fetch that an output read, with `params` as sorted `[name, value]` pairs. Its list holds the files that the outputs read: `[{name, url, size, sha256, retrieved}]`, sorted by `name`; `url` is where upstream gives the file, and `retrieved` when a machine retrieved it first. The target holds no copy of these files |
| `machine` | The machine that made the release |
| `time` | When the machine made it, `YYYY-MM-DDTHH:MM:SSZ` |

An output has `layer`, `step`, `format`, `revision`, `key`, `options` and `digest` as in the
[receipt](obc-data-layers.md#receipt), and:

| Key | Meaning |
| --- | --- |
| `list` | The list `{"files", "inputs"}` of the output, with `files` and `inputs` as in the receipt |
| `snapshots` | `{source: {"version", "params"}}`: the version and the sorted `[name, value]` pairs of each snapshot that the step read |
| `client` | The client outputs that the step selects (see [Layers](obc-data-layers.md#layers)) |
| `cost` | The `wall_ms`, `peak_rss_bytes` and `bytes_out` of the [receipt](obc-data-layers.md#receipt) of the build |

A manifest of format 1 holds its lists inline: an output has `files` and `inputs` instead of
`list`, a fetch has `files`, and `named` is the list itself. A reader ignores other fields of a
fetch of format 1, such as `copy` in the manifest of an older publisher.

The objects of a release are the client files of its outputs, one object per SHA-256. The keys of
a release are its manifest, its lists, its objects and its named files. A release names its files
exactly: a file in a folder of `releases/` that the manifest does not name is not a file of the
release. A product puts the named files that change together in one folder, so a folder whose files
did not change keeps its key from one release to the next: the planner has a folder for each grid
step.

## `release.json`

```json
{
  "serving": {
    "id": "<id>",
    "since": "2026-10-12T08:00:00Z"
  },
  "rollback": {
    "id": "<id>",
    "since": "2026-10-12T08:00:00Z"
  },
  "next": {
    "id": "<id>",
    "since": "2026-10-12T08:00:00Z"
  }
}
```

`since` is the time, by the clock of the target, at which the release took its role, or at which
a switch to the serving release wrote its pointers again. `rollback` is `null` until the target switches
to a different release.

`next` is there only while a publish waits as [Router ready](#router-ready) says. It names a
published release that the target does not serve yet. [Serve](obc-data-serve.md#serve) starts the services of its planner release
beside the others, and gives it to no client.

## Publish and switch

1. The store gets the lists of the release. The target gets each key of the release that it
   lacks, as [Upload](#upload) says, the lists with the objects, and the manifest last. Before the
   target changes, each of these files in the store must have the SHA-256 that the release gives.
2. The switch reads the manifest from the target and checks the length and SHA-256 of every
   catalogue object it names. A missing or corrupt object stops the switch.
3. A conditional write replaces `release.json` only if the version used for the decision still
   matches, including absence on the first switch. The serving release becomes the rollback.
   The write names `serving` and `rollback` alone, so no switch leaves a `next`.
   A failed condition leaves all serving keys unchanged.

For a directory this completes the switch. `obc data serve` answers the catalogue URLs from the
immutable objects of the release it has loaded. It ignores loose files at the same paths.

On R2, before switching to another release, each public catalogue must be absent or hold the
bytes of the current or incoming release. After the switch the publisher writes the checked
catalogues to their public keys. A public copy that differs from the serving release has drifted.
Publishing that same release again uploads the keys of it that are gone, repairs the copies and
resets `since` while preserving the rollback. No switch deletes a public catalogue key.

A `dir` target must be on a local file system. A conditional write holds `<dir>/.lock` while it
compares and writes, and writes through a rename. The tag that it compares is the SHA-256 of the
bytes. A key can be a hard link to an object of the store: nothing writes a key or an object in
place.

On an R2 target the tag is the ETag. A conditional write is a PUT with `If-None-Match: *` for an
absent key, or `If-Match: <tag>`. Only HTTP 412 says that the condition fails; another answer
that is not 2xx is an error. `release.json` and `lock.json` get
`Cache-Control: no-store`, a pointer `public, max-age=60, must-revalidate`, and every other key
`public, max-age=31536000, immutable`. A document is `application/json`.

New device map and terrain cell objects on R2 carry `Content-Encoding: br` (Brotli quality 10).
Their keys, release sizes and catalog hashes describe the decoded bytes, so the stored length of
such an object is not the size that the release names. Clients fetch the whole encoded cell
before using its decoded offsets.

An uploaded file gets the media type of the extension of its key. A glyph range, `.pbf`, gets
`application/x-protobuf`: Cloudflare compresses a named file on the way out only when it knows its
type.

### Upload

The target is asked for each key of the release, and gets those that it lacks. A key is
immutable: a key with another size is refused, and nothing replaces it.

An R2 target is asked with one HEAD for each key, and no listing. The review asks, and the upload
of a run sends what its review found: one upload for each key, done when the bucket answers that
it took the bytes. So the requests of a publish follow the release, not the size of the bucket.
The stored length of a cell is not checked: the release does not name it. The cells are encoded
in batches, and one rclone call uploads a batch. rclone deletes a key that it just wrote when the
checksum of the bucket differs from its own, and the upload fails.

An upload that does not write each key fails before the manifest and the switch, so the target
serves as before. The next publish finds the keys that were written and uploads the others.

The `prod` bucket also holds keys of older publishers, such as `cell-catalog/objects/`,
`planner/releases/` and `reference/v1/`. An update and a rollback never write or delete them.

## Lock

`lock.json` names the run that changes a target: `{"state": "free"}`, or the holder. Only the bake
PC bakes and publishes for production, so the lock only keeps two runs of one machine apart.

```json
{
  "state": "held",
  "machine": "<machine>",
  "run": "<run id>"
}
```

An update and a rollback hold the lock from their start to their end. The review of `--dry-run`
does not take it.

- A run takes the lock with a conditional write: when `lock.json` is absent, or free with the tag
  that the run read. When another run holds it, the run refuses (`blocked`) and names the holder.
- The run reads `lock.json` at the start of each phase, immediately before the switch, and before
  each batch of the collection. When it no longer names this run, as after another run took the
  lock or `unlock` freed it, the run stops and changes nothing more. A read that fails while the
  run waits for its follower waits on. After the switch, a lost lock stops only the collection. The
  run makes its review after it takes the lock, so `--expect` compares the id of the target that
  the lock keeps.
- The server can apply a write whose answer does not come, so a later write on the old tag fails.
  After a write that fails or gets no answer, the run reads `lock.json`: when it is what the run
  wrote, the write is done; when it names this run on this machine, the run writes again on its
  tag. Else another run took the lock.
- At its end, the run frees the lock with a conditional write of `{"state": "free"}`: also when
  it fails or panics. When another run took the lock meanwhile, the run reports that. SIGINT and
  SIGTERM stop the run before its next fetch, step or phase, and end the steps that run, so it
  frees the lock too. A run that a signal stopped before the switch does not switch. A second
  signal ends the process at once.
- A process that ends without that, such as on SIGKILL, a crash or an out-of-memory kill, keeps
  the lock. On its machine, on Linux, the next run of the same store takes the lock over at once,
  with a conditional write, and writes that to its log: the store shows that the process of the
  run ended (see [Runs](obc-data-layers.md#runs)), and no process of its session runs, such as a program of a step.
  Elsewhere, `obc data unlock TARGET` frees the lock. For a run of this machine, it refuses while
  the run runs and when the store lacks the run: it frees only a run that the store shows ended. It
  asks first.

## Update

`obc data update TARGET` makes a `dir` target serve its settings as the steps make them now. It
refuses an R2 target: an R2 target serves riders and changes only by a [publish](#publish) and a
[rollback](#rollback). The first process checks the arguments of the person, before the run. One run does each phase in this order, while it holds the
[lock](#lock):

1. Prepare. It starts with the serving selection, adds the target's required parts and applies
   explicit edits using the [product declarations](obc-data-products.md#planner). Removing a
   required part fails before source discovery. A selective update needs an existing release
   and the same area. The update refuses a target
   without a region. It takes the versions that `--source` and `--only` name, and the others as
   [Versions](obc-data-layers.md#versions) says, and lists the steps, with the fetches that the step lists need. It
   judges each layer against the serving release, as [State of a layer](obc-data-layers.md#state-of-a-layer) says:
   each stale step enters the [plan](obc-data-layers.md#plan) once. Each other step keeps
   its serving output by reference. A reader uses the files of that release even when
   the store has different files under the same key. `--only LAYER,…` bakes the steps of the named layers again, also when they are
   not stale, with the stale steps that they read at any depth and the steps that the release
   lacks. A step that reads one of them bakes when its key changes. A stale step that the named
   layers do not need keeps its output. A serving target requires unchanged coverage for
   `--only`. The [release rules](obc-data-layers.md#state-of-a-layer) decide which readers
   follow a change. `--refresh terrain` or `--refresh trailview` includes the named OSM
   dependencies in a normal update of a serving target. It pins fetched versions as `--only`
   does, allows other due work and reuses matching outputs. It requires the selected layers
   and the serving merged OSM input. It cannot combine with edits of the area, parts, sources
   or `--only`.
2. Review, as [Review](#review) says. A refused review changes nothing.
3. Build. It fetches the planned files, checks their bytes and runs the planned builds.
4. Verify. The new release has the output of each step, the pointer and the named files of each
   product. When it serves as the serving release, with the same settings, outputs apart from build costs,
   pointers, named files and source files, and a manifest of this format, the update changes nothing.
   A source file that the serving release read with the same name, size and SHA-256 keeps its entry, so
   where and when a machine retrieved it changes no list. Else each product checks it, and a
   failed check changes nothing.
5. Upload and switch, as [Publish and switch](#publish-and-switch) says.
6. Collect, as [Collection](#collection) says, when it switched to another release.

An update that stops keeps what it baked in the store, and the next update reuses it.

## Router ready

The follower of an R2 target, [serve](obc-data-serve.md#serve) on the machine that serves its API, must run the
planner release of a release before a client gets the release. So between the upload and the
switch to a new release, a publish to an R2 target does this. A `dir` target skips it. So does a
target without `release.json`: no client has a release that the switch could break, and the
follower loads the release after the switch.

1. `release.json` gets `"next": {"id": "<release>", "since": "<time>"}`, in place of a `next`
   that a run that stopped left, with a conditional write on the tag that the review of the run
   read. A failed condition ends the run as a failed switch does.
2. Every 10 seconds (`EVERY` in `ready.rs`), the run asks `GET
   <api_origin>/planner-api/releases/<planner>/ready`, with `api_origin` and `active.id` of the
   planner pointer of the new release. Only 200 with `{"state": "ready"}` ends the wait. Any
   other answer, also 404, another 200 and no answer, is a reason to wait: the reason of the
   answer, or its status. Each new reason goes to the log and the status of the run. The next
   phase clears it.
3. The switch is conditional on the tag of the write of step 1, so nothing changed `release.json`
   since the review. It takes `next` out.

While `release.json` names a `next`, the follower runs the services of the serving release
and of that release. Once that release has an install, the services of the rollback stop, and its
`ready` answers 503 with `{"state": "installed"}` until `next` goes.

The run waits at most 24 hours (`GIVE_UP` in `ready.rs`). After that, or when the run stops or
another run takes the lock, it fails with `<target> unchanged: <last reason>`. `serving`,
`rollback` and the pointers stay as they were. The keys of the release stay on the target, and the next publish finds them there.
A wait that ends without a switch takes `next` out, with a conditional write on the tag of the
write of step 1, and never after the run lost the lock: then the file belongs to the run that took it. A `next` that a run left,
such as one that was killed, voids no review, and the next publish replaces it. A rollback takes it
out too. But while it has an install, the follower does not run the services of the rollback, so
the rollback of a target with a follower refuses until a publish replaced it.

## Any machine

An update needs no file of the serving release in the store of the machine. It takes only what
its bakes and the checks of the products read:

- A fetch comes from the store, else from upstream. The target holds no copy of a fetch.
- A version of a prepared source comes from the store, else from the archive. A machine without
  the archive bakes only what its store holds, as [Prepared sources](obc-data-prepared.md#prepared-sources) says.
- For each fetch of a step to be baked, the update compares the files already recorded in the
  store with the serving release's files for that source, version and params. A matching name
  with a different SHA-256 fails the update (`verify_failed`). The comparison runs before the
  review and again after fetching, before any bake.
- A fetch that the serving release read, of a source whose upstream gives only its newest version
  (a capture), refuses the update (`blocked`) before the fetch, also while the update lists the
  steps, when the store lacks it and a capture cannot give it. A capture gives the version of today, and a version that the store started (see [Fetch](obc-data-store.md#fetch)).
  The fix names the machine that made the serving release, and `--source` with the day of today,
  the other way.
- When the store and the serving release give a fetched file the same name, size and SHA-256, the
  new release keeps the entry of the serving release.
- A file of a kept step that a step that bakes reads, or that the check of a product reads, comes
  from `objects/` of the target when the store lacks it.
- A kept step whose file a step that bakes reads, when no client reads that file and the store
  lacks it, bakes again on this machine: the target does not hold it. Its cause is `unheld`. The
  review lists such a layer, including one that only other layers read.

## Review

The review of an update says what it does before it changes a target. `--dry-run` makes the
review in a detached run, as [Runs](obc-data-layers.md#runs) says: the run logs each fetch with its progress and each
product that it plans, writes the review to `runs/<id>/review.json`, and bakes nothing. It takes no lock: it writes nothing to the target.
`runs RUN` gives that review. To list the steps, an update fetches what the step lists need, which can be bulk data. It fetches into
the store only, and it never writes to the target.

- `contents` summarizes the exact parts in `settings`. `added` names each new part.
  `coverage` compares the serving area and the selection. A larger enclosing box or a strict
  superset of the same extract paths proves expansion. Any other change is reviewed as replacement. The selected
  area is the whole new coverage. Routing covers that region even for a change in heights.
- `layers`: each layer that bakes or goes, with its cause (`stale` with the cause of
  [State of a layer](obc-data-layers.md#state-of-a-layer), `named` by `--only`, `off`, or `unheld` as
  [Any machine](#any-machine) says), the steps that bake, the grid leaves (the last part `<i>-<j>`
  of the names of the steps of a tiled layer), the partitions whose steps bake, the steps of the
  release that no step makes now and their grid leaves, the readers, and a format change with what
  the new format means for each reader. With `--only`, a layer that bakes because it reads a named
  layer follows that layer. A layer that only other layers read appears when a missing intermediate file
  forces a bake. A planned step can end unchanged (see [Runs](obc-data-layers.md#runs)), so the text gives the bakes and the leaves as upper bounds ("at
  most").
- `sources`: each fetch that a baked step reads at another version than the serving release.
- `keep` lists the layers that retain an earlier input and the refresh that would take it.
- `kept` counts outputs kept by reference and `retained` names their layers. `fetches` lists upstream fetches, and `downloads`
  gives the file count and bytes to download from the target. `bakes` lists steps to build,
  and `reused` lists steps whose earlier build is in the store, with its build time in `built` and output `digest`.
  The client files of a reused step go to the target.
- `cost`: the estimate of each bake, as [Plan](obc-data-layers.md#plan) says. `upload_bytes` is the size of the
  files of the bakes and of the reused steps that a client reads. `unknown` lists each bake
  without an estimate, with a guess or without a peak, and each fetch whose size is not known.
  With a guess, the review calls the peak "about" its size. Of a fetch, `store_bytes` leaves out
  the files that the store links instead of copying: a prepared file (`url` under `prepared/`) and
  a file that the archive gave (`archive`, without a `#` in the `url`: the file of a capture is its
  program's output), as the record that sizes the fetch says; a version that the archive does not
  hold downloads in full.
- `machine`: the memory of the machine and the free bytes of the disk of the store after the
  listing. A bake whose estimated peak, also a guess, is more than the memory, or fetches,
  downloads and bakes that leave less than 4 GiB free on the disk, refuse the update. A planner
  bake also requires the planner tools checked by `obc data setup`.
- `after`: the release that becomes the rollback, and the rollback of now, which the collection
  drops, with the keys that the serving release does not name: what it deletes at most.
- `args`: the arguments after `obc data` that start the update of this review.
- `notes`: what a layer bakes without, such as a national terrain model without a version, with
  the command that gives it. A note does not stop the update.

The id is the first 12 hex digits of the SHA-256 of the canonical JSON, as for the release id, of
an object containing the target name, `serving` and `rollback` of `release.json` (`null` for an
empty target), the settings, layer changes, and each selected step in plan order with its name, recipe,
resolved key, force flag and reused output digest. It includes the source, version and
parameters of each snapshot read and the files of each planned fetch. It excludes costs,
timestamps and machine limits. `--expect ID` starts the update
only when its review, computed after the listing, has this id.

A format change is a layer that bakes, and whose outputs in the serving release have another
`format` than the layer now. The review names it, and the update bakes it: riders meet the format
at the [publish](#publish), which asks for it. A new layer is no format change.

## Publish

`obc data publish TARGET` gives a target the release that `local`, this computer, serves, as it
is: the same manifest, so the same id, and the same files. Nothing bakes. It refuses `local`
itself, a target already serving that release that lacks none of its keys and has no drift, and a
release whose manifest is of an older format. An R2 target serves riders: the publish starts only with `--expect ID`, the id of a review
that the owner approved, and asks first, or needs `--yes` without a terminal.

A bare `publish` on R2 shows the review. `--yes` and `--accept-format-change` require `--expect ID`
on R2. A directory publish starts immediately. On either target `--dry-run` requests a review
and conflicts with all approval flags.

The review compares the release with what the target serves.

- `area` and `countries`: the name of the region of each, and the countries that the regions
  name which riders gain and lose.
- `layers`: each layer whose outputs differ, `new`, `changed` or `gone`, with a change of its
  format.
- `sources`: each source whose versions differ, such as the road data day.
- `upload`: the keys of the release that the target lacks, as [Upload](#upload) says, the manifest
  among them, and their size.
- `refusals`: what the target needs and the release lacks: the pointer of each product that it
  needs (both, unless a `dir` target has `device = false`), and the required parts of those
  products. A refusal blocks the publish.
- `services`: for an R2 target at the root of its bucket whose release has a `planner/` layer,
  why its follower or its tile Worker cannot serve the release, each with its fix, as
  [Deploy](obc-data-serve.md#deploy) says: the follower or Worker fails to answer `version`, the
  follower reports another manifest or layer format, or the Worker lacks the release grid format.
  A follower that answers another manifest format, and a Worker that answers without support for
  that grid format, block the publish before the upload: deploy the services or the Worker first.
  Else the publish waits for the follower at `router-ready`.
- `after`: the release that becomes the rollback. `collects` is `null`: a publish collects
  nothing.
- `args`: the arguments after `obc data` that start the publish of this review.

The id is the first 12 hex digits of the SHA-256 of the canonical JSON of the name of the target,
`serving` and `rollback` of its `release.json` (`null` while it serves nothing) and the id of the
release. A publish with a format change starts only with `--accept-format-change`.

One run does each phase in this order, while it holds the [lock](#lock) of the target: it makes the
review again and refuses another id; each product checks the release (Verify); it uploads what the
target lacks, from the store, which takes a file that it lacks from `local`; on an R2 target it
waits as [Router ready](#router-ready) says; it switches as [Publish and
switch](#publish-and-switch) says. It lists no target and deletes no key: the files of a release
that the target no longer keeps stay. It holds no lock of `local`, so this computer can bake while
a publish runs.

## Rollback

`obc data rollback TARGET` makes a target serve its rollback release again; for an R2 target, it
asks first, or needs `--yes` without a terminal. With `--expect ID`, where ID is the id of the
rollback release or its first 12 or more hex digits, it refuses with `blocked` and changes nothing
when the rollback release is another one. The release that served becomes the rollback, so a
second rollback undoes the first. A target without a rollback refuses. The target must have each
key of the rollback release, else nothing changes. On an R2 target, the follower must also serve
the planner release of the rollback: the rollback asks its `ready` once, as [Router
ready](#router-ready) says, and only HTTP 200 with `{"state": "ready"}` permits the switch. Any other answer
refuses the rollback (`blocked`) with its reason. The follower keeps that planner release running. Then it switches as
[Publish and switch](#publish-and-switch) says. It holds the [lock](#lock) as an update does. A rollback bakes, uploads and deletes nothing.

## Collection

A `dir` target keeps the files of the serving release and of the rollback. After an update
switches to another release, it collects the target. Nothing reclaims an R2 target yet: a
[publish](#publish) collects nothing and an update writes no R2 target, so the files of each
release that a bucket got stay. The grace of a collection is 10 minutes (`GRACE` in
`collection.rs`): longer than a client needs to fetch the files that a pointer it just read names.

- Collection stops on a missing or corrupt catalogue object.
- It deletes the keys under `objects/` and `releases/` that no kept release names, and the
  temporary files of a write that stopped: a hidden `.part` or `.tmp` file in the root, or beside a
  pointer with the name of the pointer. The pointers, `release.json` and the keys of older
  publishers stay.
- A release that `release.json` does not name stopped serving at or before the time when the
  release that served before the switch began to serve. The first collection the grace or more
  after that time deletes it. Until then it stays, and its files too.
- It runs while the update holds the [lock](#lock): no other run writes the target. It deletes in
  batches of up to 1,000 keys (`BATCH` in `collection.rs`). Before each batch, a read of the lock
  checks that the run still holds it. A collection writes no removal log: its output gives what it
  deleted.
- It deletes each other file that no remaining manifest names, then the manifests of the releases
  that go, then their lists that no remaining manifest names. A collection that stops resumes at
  the next update that switches, from the manifests that remain, and their lists are there.
- When it cannot read a manifest, or a list of a release that stays, it deletes nothing. It reads
  a list through the store of the machine, which keeps it: a list is immutable.

A collection that stops does not undo the switch: the output gives what it deleted and why it
stopped.
