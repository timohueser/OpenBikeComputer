# Search baker

`obc data update` builds addresses, POIs, and localities from the OSM of the region. See the
[planner README](../../builder/web/src/components/planner/README.md).
The pipeline verifies the input hash and builds the search packages and place tiles.
It needs no Nominatim database, Photon export, or PostgreSQL installation.

The step `planner/search/policy` runs `policy.py`. It exports the static country data from the
`nominatim-country-data` archive of [`data/sources.toml`](../../data/sources.toml). The step
`planner/search/dump` bakes `search.jsonl.zst`. Its report breaks down time and peak anonymous memory by stage,
with counts of features, geometry vertices, index entries and incomplete geometries. Missing
relation members omit the affected geometry.

Node coordinates and way references use the same mapped work columns as routing. The baker
reads nodes and relations first, then selects ways. It sorts references by node ID, joins them
to the coordinates and restores their order within each way. Unordered nodes need another sort.
Keep TMPDIR on the bake SSD. The join files are released before filtering. The baker uses
half the available work budget for decoded features, reserving half of that cache for roads,
places and administrative boundaries. Larger inputs spill tags and full precision geometry
to work files. The report's `storage` counts cache charges and spill bytes before filtering.
Country IDs, ranks, centers, source references, building and road boxes, address points
and road contexts use mapped files. Alias trees, prepared areas and relations still grow.

On Linux with a systemd user manager, prefix the local update with a memory scope. For
example, to leave 8 GB of a 32 GB PC for other work, replace ID with the region and run

```sh
systemd-run --user --scope -p MemoryMax=24000000000 -p MemorySwapMax=0 obc data update local --region ID
```

The scope limits the update and its children together, including charged file cache.
`OBC_DATA_MEMORY_BYTES` sizes work within a step. Only the scope enforces a ceiling.
Exhausting it can stop the update if the kernel cannot reclaim enough pages.

Country ranks, postcode formats, and the ODbL country grid come from the pinned
Nominatim distribution. The archive is read as data; no Nominatim code runs.
Current OSM country boundaries take precedence over the grid. Missing coverage
uses the `country` option of the step. A house takes its country from its parent street or place.
Infer postcodes once across the region. A distant cluster of addresses can move a postcode
median outside a cell even when the cell includes the planner margin. Offline cells copy
the resulting context from the regional databases.

The device and search bakers use [`obc-places`](../obc-places/) for shared POI
categories and coordinates. Search retains names, aliases, contact details, and
opening hours. Locality nodes retain the extent of linked administrative areas.
The planner also searches categories that the device does not display.

## Test

Run `obc test -p obc-search-bake` and
`obc exec cargo clippy -p obc-search-bake --all-targets -- -D warnings`.
The tests compare device and search POI identities, categories, and coordinates.
Run `npm test --prefix planner/search` for search tests.

## Pitfalls

Address interpolation supports numeric ranges.
Entrance selection, geometry repair, and tokenization can differ from Nominatim.
