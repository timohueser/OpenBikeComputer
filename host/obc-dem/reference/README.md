# The reference archive

The archive holds national DTM heights on the OBCT lattice. Copernicus GLO-30 is the native
elevation source; the bakery lifts a crest to the finer heights of the archive. See
`specs/obct-terrain.md` §9 for the lift rule.

`obc data source prepare terrain` fills the archive from the national DTMs, never a bake.

## Run

`obc data source prepare terrain --region R` adds a region to the version before: per block of
4 × 4 tiles, `ingest.py fetch --block <bi>-<bj> <ti>-<tj>=<keys> …`, then `index-terrain`
(`specs/obc-data-prepared.md` §`terrain`). `merge.py --step` is `device/reference/<leaf>` and
`planner/reference`: the tiles of the version, cut out of their blocks into one archive.

The steps need the uv group `terrain-reference` of the root `pyproject.toml`. One block by hand:

```sh
uv run --group terrain-reference python3 host/obc-dem/reference/ingest.py \
    fetch --block 1203-1055 4812-4223=ch --work /tmp/ch-work --out /tmp/ch
```

## The tile contract

[`specs/obct-terrain.md` §10](../../../specs/obct-terrain.md) is the contract of a tile and of
`index.json`. `write_tile` in `ingest/archive.py` writes a tile, and `tile_problems` in
`tests/test_ingest.py` checks one.

## The code

| module | what is in it |
| --- | --- |
| `lattice.py` | Integer microdegrees: the grid, `Window`, tile ids, and the refusals for a box the lattice cannot hold. |
| `pool.py` | One source raster in, the lattice maximum and mean out: voids, the pooling rule and the fill of a coarse source. |
| `archive.py` | Tiles, `PRIORITY`, the pooling of one tile, and the deliveries on disk. |
| `outline.py` | The pixels of a tile that each model holds in the fold: inside its areas' polygons and its country's border. |
| `border.py` | A country's OSM border from Geofabrik extracts, as rings. |
| `sources/` | One module per country, one row per product. `base.py` is what an adapter is; `__init__.py` is the `SOURCES` registry. |
| `cli.py` | The `border`, `fetch` and `index-terrain` steps. |

An adapter has one job: `fetch(bbox, workdir) -> list[Path]`, rasters in any CRS and dtype.
The shared tail turns voids, the row's `void` and heights outside −500 m to 9 000 m into
absence, and pools pixel centres onto the lattice tile. A row's `blend_m` is for a server that
resamples, such as IGN's WMS: it blends its void into the heights at the edge of its coverage, and
the end of that ramp is plausible, so an undeclared value outside the range also voids the heights
within `blend_m` of it. A plain sentinel, such as Madeira's −999 sea, voids nothing beside it.

`PRIORITY` in `ingest/archive.py` orders the sources, finest and best-maintained first. The fold
is per pixel: a better source keeps its own pixels and leaves the others' pixels in its gaps.
A service can answer heights abroad that are not its survey, such as IGN's over Spain, a hundred
metres off. So a model with `areas` holds no pixel outside their `geofabrik-poly` polygons, which
the prepare passes as `--outline`. Those polygons reach past a border by under 100 m to over 2 km,
so the country's OSM border decides between neighbours. A country claims the pixels inside its
border that the polygon of one of its models holds; a model holds a pixel that its country claims,
or that no country claims, such as in Belgium, Andorra or at sea. No German model covers Saarland,
Schleswig-Holstein, Brandenburg, Berlin, Hamburg or Bremen, so France, Denmark and Poland keep the
strip of their polygons in the first three by rank. A model counts only in the tiles that meet its
`extent` box, so where its polygon reaches past the box, the owner can change at a tile edge; in
the borders built so far that is only at sea. `ingest.py border` reads the `admin_level=2`
relation from the Geofabrik extracts of the country, the newest that the store holds, once per
prepare, and the blocks get the file as `--border`. It refuses a ring that the extracts hold in
part. OSM keeps both claims on the summit of Mont Blanc, so there the models of France and Italy
both hold, by rank.

Refused by name: a box at the antimeridian or outside the world box, a scaled band, an ESRI ASCII
or XYZ grid whose row names no `grid_epsg`, and a vertical datum `ORTHOMETRIC` in `sources/base.py`
does not recognise, unless the row has a `summit`. A row's `summit` is checked once per prepare
before the model is used: a model whose highest height within about 1 km is more than 10 m from
it is refused. An ellipsoidal product must be converted to orthometric first; only the `sk`
adapter does, with its agency's quasigeoid.

Memory is one source raster plus the two pools of a block, about 100 MB. A **monolithic** raster,
such as a whole-state DGM of several gigabytes, is held whole: cut it up with `gdal_retile` first.

### Credentials

A credential is one field on a row. `Credential` in `sources/base.py` reads
`OBC_REFERENCE_<KEY>_TOKEN`, or `OBC_REFERENCE_<KEY>_USER` and `_PASSWORD`, out of the
environment — never out of argv, which every process on the box can read.

Each of these rules is a test:

- **A refusal never quotes it.** A keyed request is labelled `<key> <box>`, and every message and
  error body goes through `redact`, which removes every `OBC_REFERENCE_*` value in every form,
  including percent-escaped.
- **It goes to the row's own hosts only, over https.** `credential_hosts` on the row is the allowed
  suffix; a `href` elsewhere is refused by name.
- **A redirect does not carry it.** `DropAuthOnRedirect` removes `Authorization` on any host
  change. A portal that redirects needs its real download host named in its index.

`credential_style` on the adapter and the row's credential shape are checked at the row.

Every request goes through `with_retry` in `sources/base.py`: a dropped connection, a 408 and a
5xx, and an OWS `NoApplicableCode` or `LayerNotDefined` on another 4xx, are retried for up to
twelve minutes; every other 4xx is refused at once with its body. A 403 or a 429 ends the block
with exit code 75, also through GDAL, so the prepare starts no more blocks. A 404 is absence
only where the registry says a name is arithmetic, such as a grid square outside its state. A WCS
2.0.1 request is clipped to the envelope `DescribeCoverage` states; a subset outside it is refused.

A `TiledService` row's `gap` paces raster requests across all blocks of a prepare using a file
lock in the shared folder. It leaves `DescribeCoverage` requests unpaced. A source that overrides
`request` must pass `wait_turn` to `http_get` as `turn` to keep that pace, as `fr` does.

## Sources

`SOURCES` in `ingest/sources/__init__.py` is the registry: each row holds its key, country,
product, resolution, licence and vertical datum. Its credit and its box are `attribution` and
`extent` of `dtm-<key>` in `data/sources.toml`.

Open services, no key: `ch`, `fr`, `us`, `no`, `es`, `nl`, `gb-eng`, `gb-sct`, `gb-wls`, `at`,
`ca`, `nz`, `pl`, `cz`, `sk`, `si`, `is`, `it`, `it-bz`, `it-tn`, `it-21`, `it-36`, `pt-30`, and
the German states `de-nw`, `de-he`, `de-bw`, `de-mv`, `de-st`, `de-by`, `de-sn`, `de-th`, `de-ni`,
`de-rp`. `de-*` is one row per German state. `it` and `is` are 10 m, coarser than the lattice;
`fill_gaps` fills the pixels between their centres.

Behind a free account: `dk`, `se`, `fi`, and `pt` and `pt-20`, which share one DGT account. The
machine that prepares sets the credential; each module names where the account is made. `au` is
ordered by hand: `OBC_REFERENCE_AU_INPUT` names the delivery as an absolute path, and
`OBC_REFERENCE_AU_DATUM` its datum.

`de-sn` and `de-th` carry the Quellenvermerk their services state.

- **`au` needs one answer by hand.** Some ELVIS datasets are ellipsoidal, so a fetch of `au`
  refuses until `OBC_REFERENCE_AU_DATUM` is `AHD`.

A fetch reads every `.tif`, `.tiff`, `.asc`, `.xyz` and `.zip` under a delivery and **writes
nothing into it**; unpacked members go into the work directory under the digest of their bytes.

## Attribution

The attribution of every source a map's cells read must travel with that map, beside the
Copernicus attribution the native heights carry. `index.json` states it per source; the terrain
bakery records per cell which sources its lifts came from, and the catalog's terrain block lists
each of them once in `references` (`obcc-catalog.md` §13.1).

## A local archive

`obc-dem bake --reference DIR` and `obc-bake terrain --reference DIR` read a local archive, such as
the `reference/` layer of `device/reference/<leaf>`. `OBC_REFERENCE_ARCHIVE` in `tools/obc.local`
names one for every `obc bake`; a bake that forgets it re-bakes every lifted cell without lifts.

An archive must hold the tiles the *cells* read, not the rider's box: a terrain cell overhangs a
coverage polygon by up to its own side, and the node halo reads one tile further.

The two bakers answer a short archive differently. `obc-dem bake` warns and names the tiles.
`obc-bake terrain` refuses the run, names how many cells are short and prints the box that covers
them; `--allow-short-reference` publishes anyway. Either way the cell's skip key records the tiles
the bake could read, so completing the archive re-bakes exactly the short cells.
