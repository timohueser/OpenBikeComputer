# obc data prepared sources

The versions of the prepared sources in the archive, the commands that make and copy them, and
the producer `terrain`, whose rules the other [producers](obc-data-producers.md) share.

- Writers: `host/obc-data` (`source prepare`, `source copy`, `unlock --source`); the producers of
  the `obc data` binary of `host/obc-data-steps`.
- Readers: `host/obc-data` (the fetch of a prepared source).
- Code authority: `host/obc-data` (`prepared.rs`); `host/obc-data-steps` (the producers).
- Related: [archive](obc-data-archive.md), [products](obc-data-products.md),
  [OBCT](obct-terrain.md).

## Prepared sources

A prepared source is a source whose versions `obc data source prepare` makes in a long job, such
as the processing of large dumps. A version is a fixed set of files in the [archive](obc-data-archive.md#archive),
and the archive is the only place that keeps it: no target holds a version. A bake reads a version
as it reads any other source.

A prepared source is a row of `data/sources.toml` with `fetch.kind = "prepared"`. The `obc data`
binary links a producer for each name: the producer of `<name>` makes the source `<name>`. Only a
source whose licence lets us give its bytes to others is prepared.

The name of a version is the UTC date when its first run starts, `YYYY-MM-DD`. A later version of
the same day adds `.2`, `.3` and so on: `2026-10-28`, `2026-10-28.2`, `2026-10-28.10`. Versions
are in the order of the date, then of the number; a plain date is number 1.

The home of a prepared source is the folder `prepared/<id>/` of the first root of
`OBC_DATA_ARCHIVE` that has it. Each version of the source is in its home, because a version can
keep the files of an earlier one (`reused`). When a later root also has files in
`prepared/<id>/`, each command that reads or writes the source warns: only the home serves. The
home holds:

| Path | Holds |
| --- | --- |
| `prepared/<id>/lock.json` | The lock of the source: one prepare or copy at a time. It has the format of the [lock](obc-data-targets.md#lock) of a target |
| `prepared/<id>/versions.json` | The complete versions, oldest first |
| `prepared/<id>/<version>/<path>` | A file of the version. Immutable |
| `prepared/<id>/<version>/manifest.json` | The manifest of the version, written last. Immutable |

A version is complete when it has its manifest.

```json
[
  {
    "version": "2026-10-12",
    "manifest_sha256": "<sha256 of manifest.json>",
    "format": 1,
    "bytes": 1048576,
    "time": "2026-10-19T08:00:00Z"
  }
]
```

`format` is the `format` of the manifest, `bytes` is the size of the files of the version, and
`time` is when it was complete. A scoped version also lists its region id in `region`.
The manifest is compact JSON with the keys of each object in byte order:

```json
{
  "attribution": "<credit>",
  "cost": {"peak_rss_bytes": 8589934592, "wall_ms": 3600000},
  "files": [{"path": "common.tar.zst", "sha256": "<sha256>", "size": 1048576}],
  "format": 1,
  "inputs": [{"digest": "<digest>", "source": "wikidata", "version": "2026-10-01"}],
  "languages": ["en", "de"],
  "licence": "<SPDX expression>",
  "machine": "<machine>",
  "revision": 1,
  "scope": null,
  "source": "wiki",
  "time": "2026-10-19T08:00:00Z",
  "version": "2026-10-12"
}
```

| Key | Meaning |
| --- | --- |
| `source`, `version` | The id of the source and the version |
| `format` | The number that readers check |
| `revision` | A person changes it in the change that improves the output |
| `inputs` | Each source version that the prepare read, sorted by source and version, with the [digest](obc-data-layers.md#keys) of the files that it read |
| `files` | Sorted by `path`. A path is relative, and is not `manifest.json` |
| `reused` | Absent, or each path of `files` that an earlier version of the same source holds, with that version: the file is at `<that version>/<path>`. A version that extends the one before keeps its files without a copy |
| `scope` | `null` for every place that the source covers, or `{"region", "definitions"}` as in the [settings of a target](obc-data-registry.md#settings-of-a-target) |
| `extends` | Absent, or the scopes of the earlier versions that this version extends, oldest first: the version keeps their content, as its producer says. A tile producer keeps their files outside its own `scope`; [`wiki`](obc-data-producers.md#wiki) rewrites their shards with one form of each fact |
| `languages` | Article language codes in supported order, each once; empty for a source without articles |
| `publish_text` | Absent, or the `publish_text` of the row in `data/sources.toml` |
| `licence`, `attribution` | The licence and the credit of the row in `data/sources.toml` |
| `machine`, `time` | The machine that made the version, and when the version was complete |
| `cost` | The wall time of all runs of the version summed, and the highest peak memory of one program that a run of it ran, or of the process of a run when that is more (`null` when the system does not report it) |

## Prepare

`obc data source prepare ID` makes a version in the home of the source:

1. The prepare refuses while `OBC_DATA_ARCHIVE` names no root, and while a root of it does not
   exist, such as a drive that is not mounted: that root can be the home. A source without a home
   gets one in the first root with 4 GiB free. To put it in another root, a person makes the empty
   folder `prepared/<id>/` there first. A run that made the home and then refuses or fails
   removes the home again while it holds only the lock. While
   a target of `data/targets.toml` lists a version in its legacy folder `sources/<id>/` that the
   home lacks, with its manifest SHA-256 and that manifest, or cannot be read, the prepare
   refuses: [copy](#copy) it first.
2. A new version takes the first name of the day that is after each version of that day in
   `versions.json` and has no manifest in the home. A run keeps its work in
   `prepared/<id>/<version>/` of the [store](obc-data-store.md#store) of its machine. The same command
   resumes the version: the producer does not make a file of the journal again, unless the home
   lacks it. A resume with another archive root, region or language selection refuses. When the
   manifest of a stopped version is in the home and names the files of its journal, its run stopped after the manifest: the run
   only adds the version to `versions.json`, and the review says `listing`. Another stopped version
   that is not newer than the newest complete version in the home, or whose manifest is in the
   home, is not resumed: the run starts a new version, deletes the work of the old one, and the
   review names it in `abandoned`. So a run never writes a file of a complete version.
3. The review names the root of the home, the version, the inputs with their sizes from the store,
   local files or upstream metadata (`unknown` lists inputs without a known size), the files of
   the version at most (`files`, `null` when the producer cannot tell before the run), the files
   that earlier runs moved into the home, the time and archive bytes of the newest version in the
   home when its scope and languages match, the peak memory of the newest version of the format, the bytes that go into the store, with the disk that the
   producer says its programs take, and into the archive (unknown without such a version), the
   check of this machine as in the [review](obc-data-targets.md#review) of an update, which also refuses when the source or an input has a
   `credential` that is not on the machine, or when the root lacks the free space for the bytes of
   the version and 4 GiB more, and for each target of `data/targets.toml` the
   layers of its serving release that read an older version. `--dry-run` writes it. Its id is the
   first 12 hex digits of the SHA-256 of the canonical JSON of the source, the root, the
   version, the format, the revision, the scope, the languages, `publish_text` and each planned
   input, including its archive path, URL, size and object identity. With `--expect ID`, the
   prepare starts only when the review has that id.
4. A detached run, as [Runs](obc-data-layers.md#runs) says, takes the lock of the source as an update takes the lock
   of a target. It makes the review again under the lock, and refuses a review that is not
   `--expect`. One prepare of a store runs at a time: another refuses (`blocked`) before it
   writes, and a prepare of [`get`](obc-data-registry.md#get) waits for it.
5. A run of a new version deletes leftover files under its own name and older version names in
   the home when they have no manifest. Before each 100 deletes, it checks that it still holds
   the lock. A version that `versions.json` lists and that has no manifest refuses the run: its
   manifest is lost, and the fix restores it from the backup.
6. The producer writes each file. At most eight tile programs run at once, and at most as many as
   the memory that the engine hands out holds at the peak of the review. A tile names the sources
   that its program asks: at most `fetch.at_once` programs of a source run at once, or four. The
   run starts at most four programs a minute. A program never asks its provider again after a 403 or a
   429 answer: it ends with exit code 75, and the run records its tile as failed, starts no more tiles
   and fails with an error that names the sources of the tile and their hosts. The run moves completed files into the home in
   batches, records their SHA-256 in the journal and deletes them from the work. Before the
   manifest exists, the move can replace a file that a stopped run left with other bytes. The run shows each tile that a
   program makes as a step `<id>/<tile>` of the layer `<id>`, with its time, CPU, peak memory and
   the bytes of its files.
7. The run checks that it still holds the lock, and that the home has each file of the journal
   with its size. It writes the manifest only when the file is absent: a manifest that an earlier
   run of the version wrote stays when it names the same files. Then a conditional write adds the
   version to `versions.json`, with the time of the manifest, and the work of the version goes.

`--region` and `--box` select the region to prepare. `obc data runs RUN --stop` stops a run.
Repeating the prepare command resumes it. `obc data unlock --source ID` frees a lock that a stopped run left.

A test of a producer uses a root of its own: name it first in `OBC_DATA_ARCHIVE`, and make the
empty folder `prepared/<id>/` in it. Then the prepare and each update with that variable use the
versions of the test root, and the other roots still serve their datasets.

## Read

The archive is the reference: each target reads the versions that the home lists. Before an
update or the [overview](obc-data-cli.md#overview) lists the steps, each prepared source (an update) or each
that the steps read (the overview) gets a version in the `format` of the producer of this
`obc data`. A serving version remains eligible unless the home lists its manifest in another
format. A `manual` source with a serving version keeps it if eligible, or resolves to no version
if ineligible. Otherwise the target selects the newest compatible version in the home, keeping
an eligible serving version if it is newer or the home has no compatible version. A newly selected version makes
each layer that reads an older one stale, with the cause `source`, in each
target. When no root has the home, such as on a machine without the
archive, a target keeps the version that it serves, and a bake from the store needs no archive.
When the home lists no version in that format and the target serves none, the listing blocks the
layers that read the source (`blocked`), and the fix names `OBC_DATA_ARCHIVE` and the command that
prepares one. A product can bake a layer without the source instead, as `device/terrain` does without a national terrain model: then a note
of the [review](obc-data-targets.md#review) names the source and the command.

The manifest is the identity of a version: a step reads `<version>/<manifest sha256>`, and the
record in the store, the `sources` entry of a release
and the fetch name it. Text output shows it as `<version> (<first 12 hex digits
of the SHA-256>)`; with `--json`, a command gives the whole version.

A step names the files of a version that it reads; an update refuses a step that names none. The
fetch reads the manifest of the version in the home, and refuses one with another SHA-256. It
checks the SHA-256 of each named file that the store lacks against the manifest, and
[links](obc-data-store.md#links-into-the-archive) it into the store, never copies it: a file with
other bytes fails the fetch. A file of a version is written once and replaced only by a rename,
never in place, because a store can hold a hard link of it. The record of the version in the
store has the manifest and these files, and the `url` of each is its path under the root. When no
root has the manifest, the fetch refuses (`blocked`), and the fix names `OBC_DATA_ARCHIVE`.

## Delete

No command deletes a complete version: the archive is its only copy, and a release that a target
serves or keeps for its rollback can read any version. A [collection](obc-data-targets.md#collection) of a target and
a [clean](obc-data-store.md#clean) of the store never change the archive. The store of a machine keeps the files of
a version that a release of one of its targets reads, as [Clean](obc-data-store.md#clean) says.

## Copy

`obc data source copy ID --from TARGET` copies the versions of a prepared source from the legacy
folder `sources/<id>/` of a target into its home. That folder has the layout of the home. The
copy only reads the target.

- The home is that of a prepare, and so are its refusals. The copy is a detached [run](obc-data-layers.md#runs) that
  holds the lock of the source.
- It takes the versions of `sources/<id>/versions.json`, oldest first. A version that the home
  lists with the same manifest SHA-256 is copied. A version that the home lists with another one,
  or a manifest whose SHA-256 is not that of its entry, refuses the copy before it writes a file.
- Each file of a version that the home lacks downloads into the store, with the check of its
  SHA-256 against the manifest, and then goes into the home as a copy. A file that the home holds
  with another size refuses the copy; the fix deletes it. Of a version that the home does not
  list, the run reads each file that the home held before and refuses one with another SHA-256.
  Each file that the version reuses must be in the home. Then the copy writes the manifest, adds
  the version to `versions.json`, and deletes the `.part` files that a stopped copy left in the
  folder of the version. A copy that stops resumes.
- `--dry-run` writes the root of the home and, for each version, the files and the bytes to copy
  and those in place, and changes nothing. The run refuses when the root or the store lacks the
  free space for the bytes to copy and 4 GiB more; when they share a file system, it needs the
  space twice there.
- The files stay in the store; a [clean](obc-data-store.md#clean) deletes those that no release reads.

## `terrain`

The producer `terrain`, format 4, makes the blocks of the reference archive
([`obct-terrain.md` §10](obct-terrain.md#10-the-reference-archive)) of the national terrain models `dtm-<key>`, in two pools: the
maximum, which `device/terrain` reads, and under `mean/` the mean, which `planner/terrain` reads.
A version adds a region to the newest complete version of `terrain` in the home, in the same
format.

- A block is 4 × 4 archive tiles, `2^18` µdeg on a side, about 29 km. Block `(bi, bj)` holds the
  tiles `(ti, tj)` with `ti >> 2 = bi` and `tj >> 2 = bj`.
- The models are the `dtm-*` rows with `redistribute = true`. A tile meets the model's `extent`
  and, when the model has `areas`, the `geofabrik-poly` polygon of at least one area. The
  polygon boundary crosses the tile or the polygon holds its centre. The run fetches only tiles
  within one tile height (about 7 km) of a bounding box from `land-polygons`.
- A box or a `geofabrik-poly` polygon of a leaf of the region selects each block it meets that
  contains a model tile. A version of everything selects every block with a model tile.
  A run keeps the version of each polygon source and extract that its first run read: the newest
  version whose files the store holds, else the newest upstream. A version makes each block of its
  region from each model with a tile in it, also from a model of a country that the region does not
  name. So the pixels of a block do not depend on the region.
  Each other block of the version before stays in `reused`; the manifest names the scopes of the
  versions before in `extends`. The review counts the two pools of the blocks that the boxes of the
  region meet, and `index.json`; for a region with a `geofabrik` leaf, `files` is `null`. The review
  names the models with a tile in a block that the boxes meet; for a region without boxes, the
  models of its countries and each model whose `extent` meets the `extent` of one of them, or every
  model when the region names no countries.
- For each country (the first part of a key) of a model with `areas` and a tile in the region, the
  run writes `state/borders/<country>.poly` once: `host/obc-dem/reference/ingest.py border --country
  <ISO> --extract <pbf> … --out <file>` reads the OSM relation with `type=boundary`,
  `boundary=administrative`, `admin_level=2` and `ISO3166-1:alpha2=<ISO>` from the
  `geofabrik-extracts` of the country level of the areas of the country's models (`europe/germany`
  for `europe/germany/bayern`), and writes its rings as an Osmosis polygon file whose first line
  names the relation and its version. A point is inside the border when an odd number of rings hold
  it. The program refuses no such relation or several, a node of a member way that the extracts
  lack, and an end of a member way that meets no other: a ring that the extracts hold in part. A
  ring that they do not reach is absent.
- For each block, `host/obc-dem/reference/ingest.py fetch --block <bi:04>-<bj:04>
  <ti:04>-<tj:04>=<keys> … --outline <key>=<polygon file> … --border <country>=<border file> …`
  pools the rasters of each model of each tile of the block onto the lattice in one pass, and folds
  the models of the tile by `PRIORITY`: the best model with a height holds each pixel. A model with
  `areas` holds no pixel outside the `geofabrik-poly` polygons of its areas. A country claims the
  pixels inside its border that a polygon of one of its models of the tile holds; a model holds a
  pixel that its country claims or that no country claims, and where two claims overlap, the models
  of both hold it. The program refuses such a model without its
  `--outline` or its country's `--border`. For a row with `blend_m`, a height within that distance
  of a value outside −500 m to 9 000 m that the raster does not declare as nodata is void. Before it
  uses a model whose row has a `summit`, the program pools the tiles near that summit and refuses
  the model when the highest height within about 1 km of it is more than 10 m from the surveyed
  height, and names a check that finds no height. `--shared`, one directory for the blocks of a
  prepare, keeps the passed checks. Each lattice pixel that no
  centre of a model reaches and that lies between four of its centres with a height takes their
  bilinear height. A model whose step is longer than the east side of a lattice pixel in the tile
  asks for the tile with two of its steps of margin. A raster of one row or one column fills
  nothing. The program writes `<bi:04>-<bj:04>.tiles`, a JSON object of each tile
  `<ti:04>/<tj:04>` of the block with a height or a missing input:
  `sources`, its sources best first, and `samples`, the bias samples of its mean: the decimetres of
  the 16 × 16 pixels whose row and column are 32 modulo 64, row by row from the south, `-` where the
  tile has no height. It writes `mean/18/<bi:04>/<bj:04>.tif` and then `18/<bi:04>/<bj:04>.tif`,
  each followed by its pixel SHA-256 in `<bi:04>-<bj:04>.mean.sha256` and `<bi:04>-<bj:04>.sha256`
  respectively. A block without heights or missing inputs gets only an empty `<bi:04>-<bj:04>.none`.
  A catalogue file still returning 404 after retries goes in the tile's `missing` list as
  `<key> <file>`. A service box that repeatedly returns 500 while a known box is readable goes
  in that list as `<key> <west,south,east,north>`. A tile without heights has an empty `sources`
  array. More than four missing files or boxes in a model fetch, or any at its `summit`, fail
  the block. It asks a service only for the part of a tile in the `extent`,
  and it removes the raw rasters of a tile after it pools the tile. The run keeps the marks of each
  block until the version is complete, so a resume fetches no block again that it has.
- A block is a GeoTIFF of 4096 × 4096 lattice pixels with the encoding of an archive tile and
  256 × 256 internal tiles. Tile `(ti, tj)` is the window of 1024 × 1024 pixels that starts
  `(4 bi + 3 − ti) × 1024` rows below the north edge and `(tj − 4 bj) × 1024` columns east of the
  west edge. Each pixel of a tile without a height is nodata. The SHA-256 of the pixels of a block
  is over its rows north first, little endian.
- The run moves the files into the home in batches of 64. The review counts into the store the
  files of the programs that run at once and of a batch that waits for its move into the home.
- Then the run measures the GLO-30 bias of each model that is the best source of a tile and that
  the index of the version before does not state: the median of model − GLO-30, to the
  centimetre, over the samples of each tile whose best source it is. The samples of a tile that
  the run made are in the mark of its block; those of a tile of the version before come from its
  mean block. GLO-30 is bilinear at the sample, from the squares of `copernicus-glo-30` that
  `copernicus-glo-30-tiles` names; a land square that the fetch does not give is an error. A
  sample in a square that the list does not name is at sea and does not count, and the run logs
  how many. A model with fewer than 1024 samples with GLO-30 has no bias, and a later version
  measures it again. A model keeps the bias of the version before. A version that extends no
  version, such as the first version of a format, measures every model over all its tiles.
- The plan of `planner/reference` reads `index.json` (a fetch of a prepared version with the param
  `file` gives that file too). It refuses a version that states no bias of the best model of a
  tile that it reads, and names the fix: a prepare of a box of about four tiles in the middle of
  the `extent` of that model extends the version and measures it, such as
  `obc data source prepare terrain --box 8.10,46.75,8.30,46.95 --dry-run` for `ch`.
- Last, `ingest.py index-terrain` writes `index.json`, one for the two pools: the index of the
  version before, where the tiles of each block that the run made replace the tiles of that block,
  and the facts of each model that the run read. Its `fetched`, which dates its `attribution`, is
  the date of the version where the files of a block that holds a tile of the model, in this
  version or the one before, differ from those of the version before; else it is the `fetched` of
  the version before, so a run that changes no block with a tile of a model keeps its facts. The
  rule is per block: a model that shares a changed block takes the new date. A block that
  another GDAL build writes counts as changed: the same pixels can deflate into other bytes. The
  facts of a model hold `glo30_bias_m`, its bias in metres: the bias of the version before, else
  the one that the run measured (`--biases`). The index is compact JSON with the keys in byte order:

  ```json
  {"block_log2":18,"contributors":{"3410/2882":["ch","es"]},
   "sources":{"ch":{"attribution":"© swisstopo","fetched":"2026-09-21","glo30_bias_m":-1.42,
   "licence":"…","product":"swissALTI3D 2 m","vertical_datum":"LN02/LHN95"}},
   "step_log2":6,"tile_log2":16}
  ```

  `contributors` names each tile with a height and its sources, best first; `sources` names each
  source of a tile. `missing`, left out when empty, lists each tile and the files or service boxes
  its models lack. A version that makes the block again replaces its entry. The run logs the ledger
  when it ends. The manifest names each fetched `dtm-<key>` at that date, with the
  [digest](obc-data-layers.md#keys) of the pixel SHA-256 of both pools of the blocks to which
  that model contributed heights.
- Only the machine that prepares needs the `credential` of each model. A `by-hand` model reads
  its delivery: `OBC_REFERENCE_<KEY>_INPUT` names its directory, as an absolute path, and
  `OBC_REFERENCE_<KEY>_DATUM` the vertical datum that the metadata of the order states.
- No run writes `reference/v1/`.
