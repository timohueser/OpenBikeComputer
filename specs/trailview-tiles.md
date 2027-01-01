# TrailView tiles

The raster layers of the planner release that TrailView reads: the ground, the colour and the
canopy of each texel or cell, and the ruleset that the ground indexes. TrailView reads the snow of
a date from `snow` of [the planner snow tiles](planner-snow-tiles.md). The stamp layer holds what
the stamp worker makes of the feature tiles for some terrain nodes.

- Version: `trailview_format` 3 (ground) and 2 (colour); `canopy_format` 1; `format` 3
  of `rules.json`; `stamp_version` of the stamp layer. A reader reads only the format that it knows.
- Writers: `tools/trailview/rules.py`, `tools/trailview/ground.py`, `tools/trailview/colour.py`,
  `tools/planner_trailview_canopy.py`, `host/obc-trailview-features/src/stamps.rs`.
- Readers: the TrailView engine (`builder/web/src/lib/trailview/`), `tools/planner_verify.py`; the
  canopy: also the route facts (`planner/router-build/src/facts/shares.rs`).
- Related: the optional planner layers `trailview-*` of [obc-data-products.md](obc-data-products.md#planner),
  [the planner snow tiles](planner-snow-tiles.md), [TrailView feature tiles](trailview-features.md).

## Archives

The ground and colour archives are tile pyramids over the region bounds.

| Field | Value |
| --- | --- |
| Format | PMTiles v3 |
| Tiles | Web Mercator XYZ, 512 × 512 texels |
| Tile type | `webp` (4); `unknown` (0) in a colour archive, see [Colour](#colour) |
| Tile compression | none |
| Bounds | The region bounds |

Texel (column, row) of tile z/x/y covers that cell of the 512 × 512 grid of the tile. Row 0 is
the north edge and column 0 is the west edge. The value of a texel is the value at its centre.

For a missing ground tile the viewer draws the nearest available ancestor. A missing colour tile
supplies no satellite colour for that quarter. The release packs each archive in
[map packs](planner-offline.md#grid-publication-and-selection):
`maps/tiles/<kind>/<z>-<x>-<y>.pmtiles`, with the
TileJSON `maps/<kind>.json`. The kind is `trailview-ground` for the ground, and
`trailview-colour-<archive>` for the colour.

Decode without colour conversion or premultiplied alpha. Ground RGB must survive even under
alpha 0. The viewer probes its WebGL decode with `createImageBitmap` options
`colorSpaceConversion: 'none'` and `premultiplyAlpha: 'none'` and uses a lossless WebP
decoder in WebAssembly if the browser changes those bytes.

The archive metadata is a JSON object:

| Key | Value |
| --- | --- |
| `trailview_format` | `3` in the ground archive, `2` in a colour archive |
| `archive` | The name of the archive: `ground`, or `q1` to `q4` |
| `variant` | Only in a colour archive: the variant of the table in [Colour](#colour) |
| `attribution` | Text to show with the layer |

## Ground

`trailview-ground` has one archive, `ground`, as lossless WebP at zooms 0 to 13. A texel is four
bytes:

| Channel | Byte |
| --- | --- |
| Red | The material byte: the material code and two flags, see below |
| Green | The barren share |
| Blue | The lithology: the index of the lithology in `lithologies` of `materials.json`; 0 is unknown |
| Alpha | The region id: the index in `ids` of `rules.json`; 255 is no data |

The material byte:

| Bits | Meaning |
| --- | --- |
| 0–5 | The index of the material in `materials` of `materials.json` |
| 6 | Barren: the highest NDVI that a quarter of the year measured is below 0.25 |
| 7 | No data: the texel is outside the region bounds. The other bits are 0 |

The barren share is round(255 × (1 − smoothstep(0.15, 0.35, NDVI))) of the highest NDVI that a
quarter of the year measured, and 0 where no quarter looked or the texel has no data. A quarter that
saw snow counts as NDVI −1.

A material code above 63 needs a new format. The ruleset check rejects more than 255 region ids,
unused ones included, so a region id is 0 to 254; more ids need a new format, with two bytes.

The material and the barren share come from the sources at zoom 13, the lithology at zoom 12 and
the region at zoom 10. The quarters of the satellite, for the barren share, `bare` and `satellite-heath`,
come from zoom 12: a zoom 13 texel takes the zoom 12 texel that holds its centre. A coarser texel
takes the most common byte of its four children, the first in reading order on a tie. A material or region texel with no data counts only where all
four have no data, and a missing child has no data. A coarser barren share is the rounded mean of
the children with data. Finer than the last zoom of its layer, a lithology or region texel is the
texel of that zoom that holds its centre. A tile is in the archive where its material has data.

The region is the ecoregion of `ecoregions.json` that holds the texel centre, or the nearest one
within 25 km, else `world`. From there the texel steps into the subregion whose `where` holds it,
the smallest on a tie, until none does. The place of the texel is the subdivision of
`countries.json` that holds its centre, else the country, else the nearest place within 5 km in the
tile. The texel takes the id of the region and its subdivision, else of the region and its
country, else of the region and `"*"`.

### Ground sources

`data/trailview/ground.json` lists the sources of the material and of the lithology. The ruleset
step checks it and writes it as `ground.json`, which the material and lithology steps read. Each
layer has `refines` and `sources`:

- `refines` maps a material or lithology to the ones that it names more precisely.
- `sources` is the chain, in the order it applies. A material texel starts as `none`, a lithology
  texel as `unknown`. A step reads each source of its chain once, and a source with an `extent` in
  `data/sources.toml` only where the extent meets the bounds.

A source of the chain has these keys:

| Key | Value |
| --- | --- |
| `source` | The id of its row in `data/sources.toml`: its licence, credit, fetch and extent |
| `protocol` | How the step reads its files, see below |
| `datetime` | The UTC survey instant of a BGT capture, included in its capture digest |
| `layer` | The layer of a vector file, or of the file of an `archive-features` source. A zipped Shapefile may use a basename pattern that selects one layer |
| `member` | File name pattern of the GeoPackage or Shapefile and its sidecars to extract from each 7z vector part with 7-Zip; of a `raster` source, of the GeoTIFF to read from a zip that holds several |
| `parts` | Optional bounds `[west, south, east, north]` keyed by file name component. A raster or vector source reads each intersecting file through the `{part}` placeholder of its HTTP URL. |
| `field` | The attribute that names the class of a feature |
| `px_m` | The pixel size of a raster, in metres |
| `values` | A `raster` source only: the native class of each raster value, such as `"7": "131"`. A value that it does not list has no class |
| `legend` | `match` and `classes`: `[native class, name]` pairs, where a name is an id of `materials.json` |
| `combine` | `authority` or `refine`, see below |
| `on` | A stand-alone authority may list the current layer classes it can replace. Water stays protected in the material layer. |
| `mask` | A raster may name an earlier raster `source` in the same layer and its accepted nonzero native pixel `values`. Both rasters are sampled on the tile grid. A missing mask leaves the layer unchanged. |
| `reach_m` | A vector source only: where it names no class, its nearest class within this reach also refines the texel |
| `bare` | `true`, material only: the entry changes a texel only where no quarter of [the colour](#colour) has an NDVI of 0.35 or more there, the top of the barren share's ramp; a texel the satellite never saw changes. A winter quarter (the first and the fourth) with a visible reflectance below 0.025 is in terrain shadow and counts as no reading, as for the colour. An entry of a `survey` has none |
| `survey` | A name that the sources of one survey at several scales share, coarsest first. They make one step with the `combine` and `reach_m` of the first: at each texel the finest source that names a class decides, so a finer survey's other classes hide a coarser one's |

| `protocol` | Files |
| --- | --- |
| `raster` | GeoTIFFs of class values. With `px_m`, finer than its pixels, a shore takes the majority of `inland-water` within half a pixel |
| `vector` | A GeoPackage, a zip containing the named Shapefile or a single GeoPackage, a 7z with a selected GeoPackage or Shapefile, or GeoJSON, such as the answer of a WFS |
| `arcgis-features`, `asig-kml`, `bgt-features`, `archive-features` | The GeoJSON of its capture over the bounds, see [Fetch](obc-data-store.md#fetch) |
| `osm` | The areas of `osm.pbf` of `planner/osm` |

A class matches by its `match`:

| `match` | Class |
| --- | --- |
| `code` | The native class equals the value, or the last part of a URI value |
| `prefix` | The longest native class that starts the value |
| `word` | The native class that the value holds first, ignoring case; the longest on a tie. A native class is lowercase |
| `tags` | The first native class, an object of tags, whose tags all hold on the OSM area |

A `word` legend may have a `qualifier`: `word`, `within` and `class`. Where its word follows the
word of the found class within `within` characters, or the value holds its word and no class, the
value names its `class`. A value without a class names nothing. `authority` takes each class that
the source names, but a material source keeps `inland-water`. `refine` takes a class only where
`refines` lists the texel's code for that class.

The entry with `rule: satellite-heath` reads the quarters of [the colour](#colour) after its rules 1
to 3. It makes `material` of each
texel whose material it lists in `on`, where the summer quarter, or spring where summer saw
nothing, measured green below `green_red` × red, an NDVI of `ndvi` or more, and an NDVI no more
than `peak` below the year's highest. On a lithology of `spring_on`, spring also measured green
below `spring_green_red` × red, or saw snow or nothing. The material step reads the lithology
archive for this rule.

The entry with `rule: cliff-face` reads the `natural=cliff` ways of `osm.pbf` and the zoom 13
heights of the grid of `planner/terrain`, which share the grid of the material; where the grid has
no tile of zoom 13, each texel takes the height of zoom 12 under it. It makes `material` of each
texel whose material it lists in `on`, whose centre lies within `reach_m` of a cliff way, or within
its `height` in metres where that is less, on either side, and whose slope of the heights is
`steep_deg` or more. It may have `bare`.

## Colour

`trailview-colour` has four archives, `q1` to `q4`, from the zoom 12 texels of the prepared
source [`colour`](obc-data-producers.md#colour) of the year `trailview.colour_year`. Quarter q holds the
months 3q − 2 to 3q. A texel has the colour of the quarter and its NDVI code.

The bake applies these rules to the texels of `colour`, in this order:

1. A texel with a look of 3 or more takes the NDVI code 1 + round((max(v, −0.99) + 1) ÷ 2 × 254),
   2 to 255, of v = (nir − red) ÷ max(nir + red, 0.0001), from −1 to 1, of the reflectance of its
   near-infrared and red; v = −1 where nir + red is below 0.001, as such a dark texel is water or
   deep shadow. A texel with a look below 3 takes NDVI code 0.
2. The shadow rule, below.
3. The snow rule: code 1 in the table.
4. A texel whose centre is outside the region bounds takes 0 in each byte.

The colour is the visible reflectance `refl` of the red, green and blue bands, as
round(255 × refl^(1/2.2)). A rule reads the colour c of a texel as refl = (c ÷ 255)^2.2.

| Code | Meaning |
| --- | --- |
| 0 | Fewer than 3 valid looks in the quarter. The viewer uses the other quarter around the date when it has colour, otherwise the palette |
| 1 | The quarter saw snow. The colour is that of the nearest quarter without snow, the previous one first, or black |
| 2–255 | NDVI = (code − 1) / 127 − 1 |

The NDVI has half the resolution of the texels: a texel with a code of 2 or more takes the mean code
m of the texels with a code of 2 or more in its aligned 2 × 2 block, which starts at even texel
coordinates. m is rounded half to even and stored as 128 + 4 × floor((m − 128) / 4) + 2. So a stored
code is a multiple of 4 plus 2, and it is below 128 when m is below 128. Codes 0 and 1 stay as they
are. This is the last step of the bake, on each tile of each zoom.

A tile is two images, one after the other:

1. The NDVI tile: a lossless WebP of 256 × 256 pixels, one pixel per aligned 2 × 2 block of texels.
   Red is the code that the measured texels of the block share, or 0 where no texel is measured.
   Green holds a mark of 2 bits for each of the four texels, in reading order from bit 0:
   north-west, north-east, south-west, south-east. A mark is 0 or 1, the code of the texel, or 2:
   the texel has the code in red. The length of the image is 8 + the RIFF size in bytes 4 to 7,
   little endian.
2. The colour: an RGB image of 512 × 512 texels in the codec of the variant.

The shadow rule: in the first and the last quarter, a texel darker than 0.025 in visible
reflectance is terrain shadow, unless it is snow in shade. Where the third quarter looked, it takes
the chroma of the third quarter at its own brightness.

The archives hold zoom 9 to the last zoom of the variant. A coarser texel is the mean colour, in
linear light, of its children that looked, without the black of a child with code 1; and the mean
NDVI code of those that measured one. It is 1 where more children saw snow than measured an NDVI.

| Variant | Codec | Last zoom | Chroma at 47° N | NDVI at 47° N |
| --- | --- | --- | --- | --- |
| `webp-12` | lossy WebP, 4:2:0 | 12 | 26 m | 26 m |
| `avif-12` | AVIF, 4:2:0 | 12 | 26 m | 26 m |
| `avif444-12` | AVIF, 4:4:4 | 12 | 13 m | 26 m |

`colour` of `[trailview]` in `data/planner.toml` selects the variant of the release.

## Rules

The release publishes `trailview/rules.json` from `data/trailview/`. The rules step rejects a
ruleset with a problem. It also writes `regions.json`, `materials.json` and `ground.json` for
the ground bake.

| Key | Value |
| --- | --- |
| `format` | `3` |
| `materials` | `materials.json` as it is |
| `ids` | Each region id as `[region, place]`, or null where its region is gone. The index is the region id. A region has an id for `"*"` and one for each country or subdivision that a value by place of the region names. `data/trailview/ids.json` gives each its id for good: a new region or place appends an id, and an id stays when the ruleset no longer names it, as null once its region is gone |
| `regions` | The files of `regions/` by name |
| `packs`, `styles` | The files of `packs/` and `styles/` by name |

The bundle keeps each file as it is, without `about` and `where`. The engine resolves a region id
with these rules:

- A null id resolves as `["world", "*"]`.
- A file inherits what it does not say from the file that it `extends`. Objects merge, and any
  other value replaces.
- `look.ramps` of a cover comes whole from the nearest region of the chain that names it.
- A value by place, `{"es-ga": …, "es": …, "*": …}`, takes the entry of the place of the region id,
  else of its country, else `"*"`. The values by place are `style` of the pack and, in a look,
  `roadLine`, `zebra`, `zebraSetts`, `giveWay` and `dashes`.
- In a look, `concrete` and `setts` are optional colours: the concrete of a paved way and the mean
  of its setts. A ruleset without them draws with the colours of the engine.
- In a look, `zebra` and `zebraSetts` are the colours of a zebra's stripes, on setts for the second.
  `giveWay` is the form of a give-way line: `dash_m`, the metres of a dash and of the gap after it,
  and `triangle`, whether a triangle lies behind the line. `dashes` holds two dash patterns, each as
  `[metres on, period]`: `line` for a road's middle line and `lane` for a motorway's lanes. The metres
  on are less than the period. A ruleset without one of these draws with the value of the engine.
- In a look, `materials` is keyed by material id. `mosaic` is the share of the material's ground
  that takes the colour of the satellite's mosaic in place of its cover's ramp: farmed ground, whose
  fields differ by crop and state. A `colour` of the region paints over it.
- In a pack, `trees`, `ground` and `herds` are keyed by species, and in a look, `patches` by
  name. A child adds or changes one, and `null` drops one. The patches draw tints first, then
  blotches, each form in the order of the names; the order of keys means nothing.
- A list of ground (`on` and `off` of a ground plant, `on` of a herd and of a look's patch) names
  covers, materials by id, and the `tags` of materials in `materials.json` as `#tag`.

## Canopy

`trailview-canopy` holds the forest of each cell of zoom 12 at 256 × 256 cells, 26 m at 47° N:
the canopy height, the cover, a class of the stems per hectare and the leaf type. It holds no tree
position. Its bake reads the zoom 12 tiles out of the blocks of the prepared source
[`forest`](obc-data-producers.md#forest), one window each.

| Field | Value |
| --- | --- |
| Format | PMTiles v3 |
| Tiles | Web Mercator XYZ, zoom 12 only, 256 × 256 cells |
| Tile type | `webp` (4), lossless |
| Tile compression | none |
| Bounds | The region bounds |

Cell (column, row) of tile 12/x/y covers that cell of the 256 × 256 grid of the tile. Row 0 is the
north edge and column 0 is the west edge. A tile that the archive does not hold is unknown: no cell
of its window in `forest` is known. The release packs the archive in [map
packs](planner-offline.md#grid-publication-and-selection):
`maps/tiles/trailview-canopy/<z>-<x>-<y>.pmtiles`, with the TileJSON `maps/trailview-canopy.json`.

| Metadata | Value |
| --- | --- |
| `canopy_format` | `1` |
| `archive` | `trailview-canopy` |
| `attribution` | Text to show with the layer |

Decode a tile without colour conversion (`createImageBitmap` with `colorSpaceConversion:
'none'`). The code of a cell is red + 256 × green; blue is 0. The code 65535 is a cell that
`forest` does not know. The code 0 is a known cell that is not a forest cell. A forest cell has a
canopy height of 3 m or more and a cover of 5 % or more; its code is the bits below, and its cover
bits are never 15.

| Bits | Meaning |
| --- | --- |
| 0–6 | Canopy height from the prepared forest's `height_dm` band, in 0.5 m steps. Forest cells use codes 6 to 127, with taller canopies at 127 |
| 7–10 | Cover c, 1 to 10: c × 10 %, the share of the cell where the canopy is 3 m high or more |
| 11–13 | Class of the prepared forest's `stems_per_ha` band, as listed below |
| 14–15 | Leaf type: 0 unknown, 1 broadleaved, 2 coniferous, 3 mixed |

| Stems class | Stems per hectare |
| --- | --- |
| 0 | Fewer than 50 |
| 1 | 50 to 99 |
| 2 | 100 to 149 |
| 3 | 150 to 199 |
| 4 | 200 to 299 |
| 5 | 300 to 399 |
| 6 | 400 to 599 |
| 7 | 600 or more |

The leaf type comes from the conifer share of the cell: 25 % or less is broadleaved, 75 % or
more is coniferous, and a share in between is mixed. A forest cell without a conifer share retains
its height, cover and stems class with leaf type 0.

## Stamps

`trailview-stamps` holds, for each terrain node of zooms 9 to 12, the whole result that the stamp
worker (`builder/web/src/lib/trailview/terrain/stamp-worker.ts`) posts for it with the ground plan,
and for each node of zoom 15 its structure meshes. Its bake runs the stamp code of the viewer in
Node on each tile of `trailview-features`, so a node is equal to what the worker makes of the same
feature tile.

| Field | Value |
| --- | --- |
| Format | PMTiles v3 |
| Tiles | Web Mercator XYZ: tile z/x/y is terrain node z/x/y at zooms 9 to 12 and 15, and the mask of feature tile z/x/y at zoom 13 |
| Tile type | `unknown` (0) |
| Tile compression | gzip |
| Bounds | The region bounds |

Each feature tile at zooms 8 to 11 supplies all four terrain nodes one zoom finer. For each zoom
13 feature tile, the stamp archive holds a u16 little-endian mask of its 16 nodes of zoom 15: bit
(x mod 4) + 4 × (y mod 4) is set when the archive holds node 15/x/y. A zoom 15 entry holds the
structure job's result, including anchored meshes, anchors and point models. A clear bit means
the result is `EMPTY_MESHES` of `node-bytes.ts` and needs no mesh request. The viewer uses the
stamp worker when a required entry or mask is missing or fails to decode.
The release packs the archive in [map
packs](planner-offline.md#grid-publication-and-selection):
`maps/tiles/trailview-stamps/<z>-<x>-<y>.pmtiles`, with the TileJSON `maps/trailview-stamps.json`.

| Metadata | Value |
| --- | --- |
| `stamp_version` | 16 lowercase hex digits: the start of the SHA-256 of the bake module, which `builder/web/vite/stamp-bundle.ts` makes of the stamp code and the tables that it reads, with each WASM module that it inlines replaced by the hash of that module's sources (below) |
| `attribution` | Text to show with the layer |
| `bounds` | The region bounds |

A viewer reads the nodes only when `stamp_version` is the version of its own stamp code.

The bake module inlines the parts bridge (`builder/trailview-parts-wasm`); the page's stamp worker fetches the same
package as a file. The sources of the bridge are the files that git tracks in `host/obc-trailview-parts` and
`builder/trailview-parts-wasm` but the Markdown, and `data/trailview/parts.json`; their hash is the SHA-256 of the
lines `<SHA-256 of the file>  <path from the repository>`, one per file, sorted by path. The build of the bridge writes
that hash next to the package (`sources.sha256`), and the bundle refuses a package whose hash is not that of the
checkout's sources.

The bytes of a node (`builder/web/src/lib/trailview/terrain/node-bytes.ts`) are, in this order:

| Bytes | Value |
| --- | --- |
| 4 | The length n of the JSON, u32 little-endian |
| n | UTF-8 JSON of the value. A binary value is an object `{"$": tag, "at": offset, "n": bytes}`; the tag is `ArrayBuffer`, `Uint8Array`, `Uint16Array`, `Uint32Array`, `Int32Array`, `Float32Array` or `Float64Array` |
| 0–7 | Zero bytes to a multiple of 8 |
| rest | The binary values, little-endian, each at its `at` from the start of this part, which is a multiple of 8 |

In the value, each water mesh (zooms 9 to 12) and each structure and anchored mesh (zoom 15) is the
object `{"$mesh": packed, ...}`: the other keys of the mesh follow, in their order, and `vertices`
and `indices` come first again when the viewer unpacks it. `packed` holds:

| Key | Value |
| --- | --- |
| `n` | The number of vertices |
| `w`, `s` | The number of distinct vertices, in the order of their first use, and the bytes of each in `v` |
| `xy` | Null, or a world point: then the first two int32 of each vertex are int16 from that point in `v` |
| `v` | The distinct vertices, coded with `encodeVertexBuffer` of meshoptimizer |
| `r` | Null when `w` is `n`; else, for each vertex, its distinct vertex, coded with `encodeIndexSequence` (4 bytes) |
| `ni`, `i` | The number of indices, and the indices, coded with `encodeIndexSequence` (4 bytes) |

A vertex of a structure mesh has 7 little-endian words (28 bytes): x, y (int32 world units), z (f32 metres),
colour and flags (4 bytes), the metres across a road face and its half-width (two snorm16 of ±16 m), the sleepers or
the metres along a road's stroke (f32), and the share of daylight of a part (f32 from 0 to 1; −1 where the viewer
takes it from the boxes of the portals).

The indices of a structure mesh are in two ranges, in this order: the faces that the structures' own pipeline draws,
the tunnel parts first; and `decks`, the count of the last indices, a bridge's faces, which the ground plan's storeys
draw where its meshes draw. A count of 0 can be absent. An owner node's `pointsOff` counts the last of its `points`
that lie in the ring of a part: the viewer does not draw them.
