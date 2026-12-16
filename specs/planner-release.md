# Planner release

A planner release joins map, routing, search and model data. `release.json` is its UTF-8 JSON
manifest. This contract also defines the grid storage, the tile API paths and the catalogue. The
release and its files are immutable. A release of `obc data update` has the ID of the [folder of
its manifest](obc-data-products.md#planner).

- Version: manifest `format` `2`; catalogue `format: 2`. A client refuses a catalogue `format` that
  it does not know.
- Writers: `obc data update` (`host/obc-data`).
- Readers: the web app (`builder/web/src/lib/planner/release.ts`), the tile
  service ([`planner/tiles`](../planner/tiles/README.md)), `obc data serve`, the companion app.
- Related: [offline bundle](planner-offline.md), [route package](route-package.md), [route
  catalog](route-catalog.md), [snow tiles](planner-snow-tiles.md), [climate
  tiles](planner-climate-tiles.md), [`obc data` targets](obc-data-targets.md).

## Manifest

| Field | Value |
| --- | --- |
| `format` | `2` |
| `region` | Lowercase region ID, with letters, digits, and hyphens |
| `name` | Region display name for an applied grid publication |
| `bounds` | `[west,south,east,north]` in degrees |
| `areas` | The ground of the release near its area outlines: a list of boxes `[west,south,east,north]` inside `bounds`, in whole µdeg. The route files, far files, facts files and search shards are those of the cells that overlap a box with a positive area. The basemap has only the tiles that meet a box |
| `osm_sha256` | Hash of the common OSM PBF |
| `routing_package` | SHA-256 of `routing/directory.bin`, the identity of the [route package](route-package.md) |
| `profiles` | Sorted routing profile IDs |
| `attribution` | OSM credit: the `osm-planet` attribution of `data/sources.toml` |
| `landcover_attribution` | Credit of the basemap's land cover: the `daylight-landcover` attribution of `data/sources.toml`. Can be absent |
| `terrain_attribution` | Elevation source credits: each reference model used, and the `copernicus-glo-30` credit when the bake reads GLO-30 tiles |
| `terrain_bounds` | Bounds of the precise terrain, including the margin for neighbouring heights |
| `grid` | `{format: 3, zoom: 9}`, see [Canonical grid storage](#canonical-grid-storage) |
| `indexes` | One entry for each grid step, sorted by step name: `{"<step>": {bytes, sha256, folders}}`. The file is `index.json` of the step, an object of the pool. `folders` is the sorted list of the first path parts of the files of the index, for example `["offline", "routes", "routing"]` |
| `files` | The files that no step index lists: an empty object |

The files of a release are the `files` of each step index and the `files` of the manifest. A reader
reads only the indexes whose `folders` hold the files that it needs, and checks the `bytes` and the
`sha256` of each. Manifest format 1 has no `indexes`; its `files` list every file of the release.

File paths stay inside the release directory. File hashes use lowercase 64-character hex. Maps,
search, and routing have the same OSM hash and bounds. The terrain inputs cover every routing
elevation input. Search metadata contains the OSM hash. The terrain TileJSON has `source_sha256`:
the SHA-256 of the list of the terrain input hashes, as compact JSON with a final line feed. The
step index of the terrain grid holds the list itself, as `source_sha256`. The [`obc data` release manifest](obc-data-targets.md#release-manifest) records source versions,
tool identities and layer receipts. These are not client files.

## Objects and services

A release of `obc data` uses the layout of [Canonical grid storage](#canonical-grid-storage).

`maps/` contains `basemap.pmtiles`, `places.pmtiles`, `overlays.pmtiles`, `terrain.pmtiles`, map
assets, and their manifest. When the region recipe names a snow source, it also contains
`snow.pmtiles`, `snow-levels.pmtiles` and `snow-seasons.pmtiles` from the [snow tile
contract](planner-snow-tiles.md). When the recipe has a `climate` field, it also contains
`climate.pmtiles` from the [climate tile contract](planner-climate-tiles.md). When the release
has the part `routing`, it also contains `ways.pmtiles`. The files of the
release are exactly the files of the map manifest and the manifest itself. `routing/` contains the
files of the [route package contract](route-package.md): `routing/package.json`,
`routing/directory.bin` and `routing/objects/SHA256`, and no `blocks.json` or packs. Each object is
an `identity` file. The overlay index stores the identity
of that route package and has the same OSM source. `search/` contains `pois/REGION.sqlite`,
`addresses/REGION.sqlite`, and `model/`. Local combined packages use `REGION.sqlite`. `routes/`
contains `REGION.json` from the [route catalog contract](route-catalog.md). `device/catalog.json` is
a snapshot. Its file references are absolute URLs to the original immutable cell objects.

Search packages use schema `7`. Each place stores `website`, `phone`, and `description` as UTF-8
text. Empty values are empty strings. Each place stores `ele`, its height in metres as a real
number, from the OSM tag `ele`. The producer trims the tag. The tag gives a height only when it is
one to four digits, optionally followed by a point and one or more digits, for example `1234` or
`1234.5`. Otherwise `ele` is null, so a height is below 10,000 metres.
Each place stores `country`, the lowercase ISO 3166-1 code of its source record, and `region`, its
state. A Swiss `region` is the German canton name of the opening hours library, for example
`Sankt Gallen`. Opening hours select public holidays by `country`
and `region`, and evaluate times in the metadata `time_zone`. The producer uses `website` before
`contact:website`, and `phone` before `contact:phone`, skipping empty values. A description uses
`description`, then `description:en`, then `description:de`, then the first nonempty `description:*`
key in sorted order. The producer trims outer whitespace and keeps the description's internal text.
The search query accepts an optional `source` with an OSM identity such as `n123`, `w123`, or
`r123`, or a curated Wikidata identity such as `Q123`. It returns that place without name matching
or model inference. An absent identity returns an empty result.

`place_identities` maps place ids to explicit Wikidata and Wikipedia identities. `place_content`
contains `place_id`, `content` (UTF-8 JSON), and nullable `landmark_id`. The `places` view joins
this content. A landmark reuses matching OSM places, including explicit Wikidata redirects and
validated Wikipedia title redirects. Search results deduplicate their `landmark_id`. A landmark
without a match uses its Wikidata identity and prepared coordinate. Peak articles join by OSM node
id. Distinct summits that share an article stay distinct places.

Content contains `default_language` and `variants`. Each variant contains `language`, `text`,
and `attribution` (`source_url`, string `revision`, `license_url`). `text` is the article text of
the device as one paragraph: its one or two complete sentences, with single spaces and no line or
page break. Optional `photo` contains `online_url`, four complete `credit` strings, those
attribution fields, `file_identity` (`filename`, `page_id`), `page_revision`, and `file_revision`
(`timestamp`, `sha1`). `online_url` is the canonical 500 px thumbnail URL of
[wikimedia-content.md](wikimedia-content.md). Missing photo identity fields are null. Content
excludes original notice envelopes, device pages, device paths, hashes, byte counts, and image
payloads. Grid shards retain the content of their selected places.

Planner details select English, then the prepared default language. Photo details make one bounded
Commons metadata request when opened. A photo appears only when its page identity, description
revision and file revision match the prepared reference, and the canonical form of the current
500 px `thumburl` equals `online_url`; the image loads from `online_url`. A failed request or
mismatch retains the article and source links. A missing online URL never falls back to an original
image.

The overlay database has SQLite `user_version=4`. `features` has a row for each block of a feature,
with an index on `block`: the block, the layer kind, the cycling and walking minimum zooms, the
geometry ID and the attribute ID. A block is a tile of zoom 9, as `x * 512 + y`. A feature has a
row for each block that the box of one of the segments of its geometry touches when the box grows
by 1/32 of the block on each side. `attributes` stores distinct JSON
properties without the way ID or layer kind. Route memberships are ordered relation IDs. The `road`
of a route line groups the `highway` of its way by the width at which the basemap draws it: `major`
for `motorway`, `trunk`, `primary`, `secondary` and `tertiary`; `minor` for `residential`,
`unclassified`, `living_street`, `service`, `road` and each `*_link`; empty for all other ways. `routes`
stores each relation's JSON properties once. `geometries` stores the way ID, a point count, and a
Postcard `Vec<[i32;2]>`. Each coordinate pair is longitude and latitude in microdegrees. The first
pair is absolute; each later pair is a difference from the previous pair. Decoding uses checked
addition. Shared geometry retains every source point.

`places.pmtiles` holds rider places from the POI search database. It has gzip MVT at zoom 11, extent
4096, and one `pois` layer. Each point has the database's `kind` and `name`. String properties `lon`
and `lat` retain the search coordinates without tile quantization. The unsigned integer property
`ele` is the database `ele` rounded to the nearest whole metre, with a tie to the even metre. It is
absent when the database `ele` is null. The feature ID is `(type << 44) | source_id`, where type is
1 for nodes, 2 for ways, 3 for relations, and 4 for curated Wikidata items. Source IDs are positive
and below 2^44; a Wikidata item uses the digits after `Q`. Categories are defined in the [place categories](../planner/search/place-kinds.json).
Archive metadata includes the source `osm_sha256`. Empty tiles are absent, except that an empty
archive contains one empty tile at the southwest bound.

`overlays.pmtiles` holds the route networks and access restrictions of the overlay index. It has
gzip MVT tiles from zoom 6 to 14, with extent 4096. Its metadata `routing_package` is the identity
of the route package, also in `maps/overlays.json`.

| Layer | Feature ID | Properties |
| --- | --- | --- |
| `cycling`, `hiking`, `mtb` | Way ID of the first way in the line | `rank`, `ref`, and `routes`: a JSON array of relation IDs in rank order. `hiking` adds `marker`, the first route `symbol` that is not empty. From zoom 12, a line adds the `road` of the overlay index when it is not empty. |
| `access` | Way ID | `cycling_status`, `walking_status`, `name`, `ref`, `conditional`; `riding`, `walking`, `pushing` and `tags` as JSON text; `cycling_minzoom` and `walking_minzoom`, the overlay index minimum zoom of each restricted mode |
| `routes` | Relation ID | The route properties that are not empty: `kind`, `network`, `rank`, `name`, `ref`, `website`, `symbol`, `symbol_text`. The point is the tile origin. |

A feature starts at the lower mode minimum zoom of its overlay index feature, at most zoom 14. The
planner shows access from the `MODE_minzoom` of its travel mode. A line names only the routes that
start at or below the tile zoom. Lines with equal properties join where exactly two of them meet,
among the rows of the tile's block from zoom 9, and below zoom 9 among the rows of the blocks under
the tile and of the ring of blocks around them. A line across the edge of a block can have another
feature ID on each side.
At zoom 14 a point of a line within a unit of a point of the basemap's line of the road under it
moves onto that point. These points and the line's ends in the tile split the line: a piece where
one end lies on a segment of the basemap's lines from the other is simplified by 3 tile units, any
other piece by a unit.
The `routes` layer of a tile holds each route that its lines name. A tile with no features is
absent.

The ways database `ways.sqlite` is the file of the step `planner/routing-ways`. It is not a
release file. It has SQLite `user_version=1` and one table `stretches`, with an index on `block`.
A stretch is a part of a way with one steepness class.

| Column | Value |
| --- | --- |
| `block` | A tile of zoom 9, as `x * 512 + y` |
| `way` | The way ID |
| `minzoom` | 13 for a way with `highway=service`, else 12 |
| `slope` | The steepness class from 0 to 5, or NULL |
| `mtb` | The `mtb:scale` from 0 to 6, or NULL for no grade |
| `sac` | The `sac_scale` from 0 (`strolling`) to 6, or NULL for no tag and for a value that the bake does not know |
| `trail` | 1 for a way with `highway` `path`, `footway`, `bridleway`, `steps` or `track`, else 0 |
| `coordinates` | The encoding of `coordinates` of `geometries` in the overlay database |

A stretch has one row for each block that the box of one of its segments touches when the box
grows by 1/64 of a tile of zoom 12 on each side. The stretches come from the roads of the
routing bake, without the ferries. The roads of a way join in their order along the way, and a
road and the road of its other direction count once. When the roads of a way do not make one
chain, each road is a chain. The steepness of a piece between two points of a chain is the
height difference from 50 m before to 50 m after the middle of the piece, along the chain,
divided by that distance. The window stops at the ends of the chain and at a point without a
known height. A piece whose window is shorter than 20 m has no class. The class is the number of
the limits 3, 6, 10, 15 and 20 % that the absolute steepness, rounded to 0.1 %, reaches. These are
the steepness and the bands of `profileGrades` and `gradeBand` in
`builder/web/src/lib/planner/grade-data.ts`. The cases in
`builder/web/src/lib/planner/grade-cases.json` hold for both.

`ways.pmtiles` holds the stretches of `ways.sqlite`. It has gzip MVT tiles from zoom 12 to 14,
with extent 4096, and one layer `ways` of lines. A tile holds the rows of its block whose
`minzoom` is at or below the tile zoom. Lines with equal properties join where exactly two of them
meet. The feature ID is the way ID of the first way in the line. A line across the edge of a block
can have another feature ID in each block. The metadata has `ways_format: 1`. A tile with no
features is absent. An offline area does not hold the archive.

| Property | Value, only when the stretch has one |
| --- | --- |
| `slope` | The steepness class, 0 to 5 |
| `mtb` | 0 to 6 |
| `sac` | 0 to 6 |
| `trail` | `true` |

The tile API reads `releases/ID/public/`, which a release of this layout lacks: it serves none.
Of a release that has it, it serves `/releases/ID/basemap.json`, vector tiles at `/releases/ID/basemap/Z/X/Y.mvt`,
`/releases/ID/places.json`, places tiles at `/releases/ID/places/Z/X/Y.mvt`,
`/releases/ID/overlays.json`, overlay tiles at `/releases/ID/overlays/Z/X/Y.mvt`, terrain tiles at
`/releases/ID/terrain/Z/X/Y.webp`, and, for each data layer of the release,
`/releases/ID/LAYER.json` and its tiles at `/releases/ID/LAYER/Z/X/Y`. It serves route catalog cells
at `/releases/ID/routes/tiles/ACTIVITY/9-X-Y.json`, the [trail files](route-catalog.md#trail-files) at
`/releases/ID/routes/tiles/trails/7-X-Y.json` and `/releases/ID/routes/tiles/long/T.json`, where `T`
is the `id` of a trail, the [facts files](route-catalog.md#facts-files) at
`/releases/ID/routes/tiles/facts/9-X-Y.json`, and TrailView's ruleset at `/releases/ID/trailview/rules.json`. Each TileJSON
holds its archive metadata. Data layer tiles that are not MVT or WebP keep their gzip encoding. An
absent tile returns 204. The raw archives remain downloadable from R2.

Routing, search and downloads APIs have the prefix `/planner-api/releases/ID/`. The final path
component selects `routing`, `search` or `downloads`. `obc data serve` runs the services of each
release that `release.json` of its target names.

## Display relief

The web catalogue can name two relief layers, `shade` (WebP) and `contours` (MVT), each by the URL
of its TileJSON (`maps/shade.json`, `maps/contours.json`). Both use the map pack grid. Their TileJSON
and packs have `relief_format` 1. They use the terrain
credits and cover tiles of the release areas with known terrain at zooms 10–12. A missing tile
answers 204. Neither product supplies heights. A missing template or failed tile leaves that
decoration blank.

- Shade is one 384 × 384 neutral WebP per tile. Northwest lighting uses centred differences of
  the precise heights at the same zoom, with five pixels of neighbouring heights for the
  gradient and Lanczos downsampling. Grey 128 is clear. The client expands half contrast and
  tints shadows and highlights for the theme and snow. Unknown pixels are transparent.
- Contours are gzipped MVT lines in layer `contours` with integer `ele` in metres and extent 8192.
  Average the four pixel centres around each corner, omitting cells with missing samples. Between
  neighbouring corners add a Catmull-Rom midpoint in both directions, clamped between the two,
  and trace on that grid: it keeps every sample and adds no summit or hollow. Keep two terrain
  pixels of buffer. Vertices within one pixel of an edge stay as traced, so neighbours share
  their crossings. Simplify the rest within 5 units at zooms 10 and 11 and within 1 at 12, which
  the map stretches to every closer zoom. Restore the traced line where simplification collapses
  a ring or makes a line touch itself, and where lines of different heights touch, checking the
  rounded geometry throughout the buffer. Drop a ring that rounding folds flat. Tiles without
  lines are absent. If even the traced lines touch, warn and omit only that contour tile.

Both use a 512 CSS pixel footprint. The web map starts at zoom 10 and overzooms 12. Source
zooms 10, 11 and 12 hold levels every 200, 100 and 20 m. The map draws nested levels so that
zooming in keeps every visible elevation. Lines are 200 m apart at 10 and 100 m from 11.
Between 13 and 14 the intermediate 20 m lines fade in. Emphasize every fifth line at whole
zooms. Labels start at 12 every 500 m and change to every 100 m at 14.

## Terrain tiles

One terrain pyramid serves the planner and TrailView: format 3 of the layer `planner/terrain`. A
tile is a 512 × 512 lossless WebP in the Mapbox Terrain-RGB encoding (`mapbox` in MapLibre). A pixel
is the height at its centre rounded to the nearest decimetre: R × 65536 + G × 256 + B − 100000
decimetres, which is (R × 65536 + G × 256 + B) × 0.1 − 10000 metres. A pixel with alpha 0 has no
known height.

| Zoom | Tiles |
| --- | --- |
| 0–12 | Each tile of `terrain_bounds` that meets a terrain area of the bake ([`planner/terrain`](obc-data-products.md#planner)) and has a known height |
| 13 | Only where a national terrain model holds the ground, in tiles whose centre is between 58.4° S and 58.4° N |

The `planner/terrain/grid` step publishes the tiles in two sets of archives, so the planner, the tile
service and an offline area never load zoom 13:

| Archive | Tiles |
| --- | --- |
| `maps/tiles/terrain/<z>-<x>-<y>.pmtiles` | The tiles of zooms 0 to 12 of the [map pack](planner-offline.md#grid-publication-and-selection) `z/x/y` |
| `maps/tiles/terrain/13/<z>-<x>-<y>.pmtiles` | The zoom 13 tiles of the map pack `z/x/y`, with base level 9. Only TrailView reads them |

`maps/terrain.json` has the `maxzoom` of the first set, 12. Where zoom 13 packs exist, it also has
`trailview_maxzoom: 13`. Packing encodes each tile again with libwebp (`lossless` in
`tools/planner_map_archive.py`). The pixels stay the same; the bytes differ from those of
`terrain.mbtiles`. An opaque tile can lose its alpha chunk: a decoder then gives alpha 255.

The planner reads zooms 0 to 12; TrailView reads zoom 13 too. The heights are the mean pool of the
national terrain models (`terrain`) where they hold the ground, and Copernicus GLO-30 elsewhere. The
two meet in a seam that `host/obc-dem/src/planner.rs` defines. The national weight is 0 within one
coverage cell (about 114 m × 78 m at 47° N) of a cell where the national model misses a pixel, and
rises to 1 over the next 1 km. GLO-30 takes the bias of a national model there: the median of
national − GLO-30 that `index.json` of `terrain` states for the best model of the tile, or outside
the coverage for that of the nearest full cell, faded out over 1 km. The height is continuous, also
at a concave edge such as a national border. A height reads the archive tiles of the terrain areas
of the bake and one ring of tiles around each, so it does not depend on the bounds of the bake. The routes read
the same heights, without the OSM corrections of coastlines and summits.

## Canonical grid storage

The online services serve grid releases only. A grid release has `grid: {format: 3, zoom: 9}`. A
step index maps each logical path to its entry: the decoded `bytes` and `sha256`, and
`transport: {bytes, sha256, encoding}`. Encoding is `identity` or `gzip`. A target of `obc data`
stores each distinct transport once at `objects/SHA256`. The online services and offline installer
consume this same pool. The files that a client finds by name lie in
[folders](obc-data-targets.md#target-layout) `releases/DIGEST/`, each named by the digest of its
paths and bytes. The manifest `release.json` is alone in its folder, whose digest is the ID of the
planner release. Each grid step has a folder of its own with its named files, so a step whose files
did not change keeps its folder, and every URL into it, from one release to the next. The release
manifests of `obc data` bind each named path to its size and SHA-256. Producer directories and
source archives are not part of these verification indexes.

Before publication, the verifier checks the packed bytes and named metadata against their receipts.
It composes the indexes with the same source and coverage checks as the producer. It reads changed
decoded map archives and search databases with their format validators, and checks changed routing
objects with the installer check of the route package. Unchanged
binary payloads retain their previous verification. The Python group and Node reader dependencies
must be prepared from their locks. A fresh store can restore the named indexes and client objects
without the producer files. Verification does not install tools, download data or build runtimes.

The planner release binds service source and locked dependencies in its final index. The VPS builds
services from a commit.

A grid step names two kinds of files in its folder. A file of a grid cell, at `DIR/Z-X-Y.EXT`
under `maps/tiles/` or `routes/tiles/`, stays in the pool and has its pointer in the block index
`DIR/B-BX-BY.json` of the folder: a JSON object that maps `Z-X-Y.EXT` to the pointer. A pointer
repeats the transport entry of a file and adds `decoded_bytes`. `BX` and `BY` are `X` and `Y` shifted right by `Z - B` bits. For a [map
pack](planner-offline.md#grid-publication-and-selection), `B` is the larger of `base - 2` and 0,
where `base` is the base level of zoom `Z`. So the pointers of all packs of a base square are in one
block index, which holds 4 × 4 base squares. For a route catalog file, `B` is the larger of `Z - 4`
and 0, so an index holds at most 16 × 16 cells. Every other file under `maps/` or `routes/tiles/`,
and `trailview/rules.json`, is a plain file: it lies in the folder at its logical path with its
decoded bytes. These are the TileJSON `maps/KIND.json` of a map layer, the glyph ranges and sprite
files under `maps/assets/`, the ruleset of TrailView, and the trail record files
`routes/tiles/long/ID.json`. The step index gives a plain file the transport `identity`, so the pool
holds the same bytes. The folder of a step that names no file does not exist.

A reader finds each folder in the [catalogue](#catalogue). The block index of a map pack lies at
`tiles/KIND/B-BX-BY.json` beside the TileJSON `KIND.json` of its layer. The block index of a route
catalog file has the URL of its template with `B-BX-BY` as `{cell}`. A reader reads the block index
of the base square of a tile, finds the pack of the tile in it by the rule of map packs, and reads
the pack at `objects/SHA256` of `origins.objects_origin`; it unpacks a `gzip` transport. A tile
without a pack is absent. No regional map archive is required beside the pool. The tile service and
the web app read a release whose catalogue has `format: 1`, not this layout.

A block index holds at most 64 KiB, about 400 pointers. A reader fetches it whole before the first
tile of its squares, and the tile service refuses a larger one. A larger block index fails the bake.
A block index of base level 7 or 9 holds 16 base squares, so it fits while a base square has at most
24 packs: a pointer takes at most 167 bytes. The size of the terrain tiles keeps the terrain under it. A terrain square has at most 21
packs of zooms 9 to 12 while a tile of zoom 11 and its four tiles of zoom 12 fit in 15 MiB. It has at
most 16 packs of zoom 13 while 16 of its tiles fit in 15 MiB, and they lie in a block index of their
own under `maps/tiles/terrain/13/`. The block index of base level 0 holds the packs of zooms 0 to 6
of the whole release, at most one for each tile, so the extent of the release bounds it: a release
of all of Europe has 274 such tiles. No rule bounds the packs of a square of a vector layer.

The VPS materializes routing, search, and offline selection metadata. It reads only the step
indexes whose `folders` hold `routing`, `search` or `offline`. Search opens the two whole
databases `search/pois/REGION.sqlite` and `search/addresses/REGION.sqlite`; the VPS installs no
file of `search/tiles/`, which only phones download. Route catalog cells follow the [route
catalog contract](route-catalog.md#files). The [offline
contract](planner-offline.md#grid-publication-and-selection) defines cell selection and download
manifests.

## Catalogue

`planner/catalog.json` has `format: 2`, `origins` and `active`. `origins` is the `[publication]`
table of `data/planner-runtime.toml`. `active` contains the release `id`, manifest URL, region,
bounds, `areas`, attribution, land cover attribution when the release has one, terrain attribution, device
catalogue URL, and routing, search and downloads API prefixes. `name` is
the name of the recipe's region in `data/regions/`.

Each other URL of `active` points into the folder of the grid step that writes its file, at
`<objects_origin>/releases/DIGEST/`, here `F/`. A folder differs from step to step.

| Key | URL |
| --- | --- |
| `basemap`, `places`, `overlays`, `terrain` | The TileJSON `F/maps/KIND.json` |
| `shade`, `contours` | When the release has [display relief](#display-relief): the TileJSON `F/maps/KIND.json` |
| `layers` | The name of each data layer of the release, with its TileJSON URL. It has `ways` when the release has `ways.pmtiles` |
| `glyphs` | `F/maps/assets/fonts/{fontstack}/{range}.pbf`, plain files |
| `sprites` | `F/maps/assets/sprites/v4`, the prefix of plain files |
| `trailview_rules` | `F/trailview/rules.json`, when the release has TrailView's ruleset |
| `routes` | The route catalog cell template `F/routes/tiles/{activity}/{cell}.json`, where `{activity}` is `hiking`, `bicycle` or `mtb` and `{cell}` is a cell ID `9-X-Y`. Each activity has its block indexes in its folder |
| `trails`, `trail` | When the release has trail files: the far file template `F/routes/tiles/trails/{cell}.json`, where `{cell}` is a cell ID `7-X-Y`, and the trail record file template `F/routes/tiles/long/{id}.json`, where `{id}` is the `id` of a trail |
| `facts` | When the release has [facts files](route-catalog.md#facts-files): their template `F/routes/tiles/facts/{cell}.json`, where `{cell}` is a cell ID `9-X-Y` |

A TileJSON, a glyph range, a sprite file, the ruleset and a trail record file are plain files at
their URL. A map tile, a route catalog cell, a far file and a facts file are files of a grid cell: a
reader finds them through the [block index](#canonical-grid-storage) beside their URL. An offline
selection holds no trail files and no facts files.

The publisher uploads and verifies all release files before the manifest. The catalogue cache
lifetime is 30 seconds. Immutable objects have a one-year cache lifetime. The web app reads the
catalogue at page load. Its planner uses `active`, unchanged, as its configuration. Its map pages
use the device catalogue of `active`. A client refuses a catalogue `format` that
it does not know. When a release object returns 404 or no answer, a client reads the catalogue
again, once, and retries with the new `active` entry.

## Component receipts

`sources.components` maps component names to immutable receipts. Each has `format: 1`, `key`,
`spec`, `files`, and `cost`. The key is SHA-256 of the canonical JSON `spec`, including its trailing
newline. The spec contains `format`, `name`, `producer`, `inputs`, `options`, `coverage`, and
`dependencies`. Producer identities include effective source code and dependency contracts. Inputs
identify source snapshots and upstream component keys. Coverage uses `[west,south,east,north]`. A
receipt contains only completed, verified files. Selection includes consumers of changed shared
inputs. Terrain and routing share an elevation identity for source rasters and local elevation code.
Each file entry has `bytes` and `sha256`. Cost fields are `elapsed_seconds`, `cpu_seconds`,
`output_bytes`, and `peak_ram_bytes`; unavailable RAM is null. `cpu_seconds` counts the whole bake
process while the component builds, so it includes a component that builds at the same time.
`sources.grid_components` records the partition and transport receipts.

Search schema 7 metadata `component` is `pois`, `addresses`, or `all`. Metadata `time_zone` is the
IANA time zone of the region recipe. All components and cells of a release have the same
`time_zone`. Addresses own street records and house records. POIs own the other searchable places,
including locality records. Independent POI IDs are positive integers below 2^52; independent
address street IDs are above 2^52 and below 2^53. Components share the declared OSM snapshot and
regional bounds. Each search cell retains that snapshot and declares its clipped cell bounds.

The step index of each search component lists its whole database, `search/COMPONENT/REGION.sqlite`,
which the search service reads, and the cells cut from it, `search/tiles/COMPONENT/CELL.sqlite`,
which phones download. Its `metadata` describes the complete region. Each cell has `id`, `bounds`,
and `files`. Both components are present. Offline catalogue cell files use release-relative paths.
Consumers require one schema and OSM snapshot in all databases, and select cells by the bounds in
each cell's metadata.
