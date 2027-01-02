# Regional route builder

`obc data` uses this crate for six steps across `planner/routing` and related layers
(`step.rs`, and the [layers](#layers) below). The [package contract](../../specs/route-package.md) defines the output.

## Build

The step reads the OSM PBF files of the region and clips the graph at the region bounds. It does
not fetch missing data. The nodes of the input must come in ID order, as `osmium sort` writes
them; else the import stops. `data/planner.toml` lists the profiles. To build the layer again after
a code change, run:

```sh
obc data update local --only planner/routing
```

The step writes a new layer directory. Do not edit an installed package in place.

The roads step prints the counts of the roads and turns, and stops when the package cannot number
them.

## Layers

The store keeps only the work layer of each step and options that a run used last (`cache`).
`planner/routing` and `planner/route-facts` (part `route-facts`) are client layers.

| Step | Runs | Layer |
| --- | --- | --- |
| `planner/routing-source` | Pass 1, the node join, the way facts, the turn rules | `source/` |
| `planner/routing-roads` | The walks, the partition into cells, the order with the terrain, the turn restrictions, the topology | `roads/` |
| `planner/routing-costs` | The way bases, the road pass, the snap bits | `costs/` |
| `planner/routing-ways` | The stretches of the ways with their steepness and trail grades | `ways/` |
| `planner/routing` | The package, the overlay index, the route catalog and the routes of each grid cell | `routing/`, `cells/`, `routes/` |
| `planner/route-facts` | The places of the OSM extract, the shares and the facts of each route | `facts/` |

| Change | Steps that run |
| --- | --- |
| A stop or a crash in a step | That step and the steps after it |
| The profile list, or the revision of `planner/routing-costs` | Costs, package, facts |
| `region`, `attribution`, `download_level`, or `areas` with unchanged bounds, OSM cut and terrain inputs | Package, facts |
| The GLO-30 tiles or the reference, `cell_sizes`, or the revision of `planner/routing-roads` | Roads, costs, ways, package, facts |
| The OSM cut, the bounds, the format of the work layers, or the revision of `planner/routing-source` | All six |
| The canopy archive with `route-facts` | Package, facts |
| `snow-seasons` or the revision of `planner/route-facts` | Facts |

A change of the bytes of a work layer changes its format, of its content its revision. A column
is one file of little-endian values; `layout.json` gives its type and count (`column::Layout`).
The columns take, without the tags and the closure sets:

| Layer | Bytes |
| --- | --- |
| `planner/routing-source` | 52 for each way, 24 for each node reference |
| `planner/routing-roads` | 56 for each road, 12 for each shape point, 4 for each turn, 27 for each junction, 4 for each leaving border road of each level |
| `planner/routing-costs` | For each profile, 8.125 for each road and 4 for each turn; and for each cell of each level, a cost table: 16, and 1, 2 or 4 for each pair of an entering and a leaving road, twice with the copy by column |

```sh
obc test -p planner-router-build
cargo clippy -p planner-router-build --all-targets --all-features -- -D warnings
```

```sh
# The package on the roads/ and costs/ folders of a bake: the bytes of each part and column, the
# objects, the long roads and the boxes; then the install of all cells and the check of each object.
cargo run --release -p planner-router-build --example cells -- write ROADS COSTS OUT [ZSTD_LEVEL]
cargo run --release -p planner-router-build --example cells -- install OUT TARGET [THREADS]
```

The builder also writes `overlays.sqlite` into `routing/`: the route networks and access
restrictions of the source data, bound to the identity of the package. The [planner release contract](../../specs/planner-release.md) gives its layout. The
package does not keep the source OSM objects. The index omits proposed routes. Access markings are
snapshot data, not live closures.

| Overlay feature | Minimum zoom |
| --- | --- |
| National or international route | 6 |
| Regional route | 8 |
| Local route | 11 |
| Construction or conditional access | 10 |
| Other access restriction | 13 |
| Directional rule | 14 |
| Pushing section | 15 |

## Work files and memory

The bake keeps its large tables in memory-mapped work files and sorts them on disk.

| Setting | Value |
| --- | --- |
| Work folder | `TMPDIR`, else the temporary folder of the system; `obc data` sets `TMPDIR` to the work folder of the step |
| Bake folder | `obc-bake-<process ID>-<n>` in the work folder, with the first free `n`; a step removes it at the end, also after an error. A step moves the columns that it keeps into its layer by a rename, or by a copy when the work folder is on another disk |
| Page budget | The smallest of the free memory of the bake's cgroup v2 or of a parent (`memory.max` less `anon`), `MemAvailable`, and `OBC_DATA_MEMORY_BYTES` less the bake's own `RssAnon`; read once at the start, and printed with its source; a value that is not a number of bytes stops the bake |
| Sort run | A quarter of the page budget, from 1 MiB to 4 GiB |
| Order buckets | The roads of one bucket, with their shapes before and after the terrain, take about one sort run; 1 to 256 buckets |
| Threads | All cores, or `RAYON_NUM_THREADS`; the bytes of the package are the same for each thread count |
| Road pass | The profiles of one group at a time; the way bases of a group take at most a quarter of the page budget |
| Profile jobs | The snap bits of one profile in each job; the page budget sets how many jobs run at a time |
| Cost tables | One table in each task; a batch of tables holds at most 64 MiB of values at 8 B each, or one table for each thread when that is more |
| Own memory | No cap: the step samples `RssAnon` every 100 ms and records the peak of each stage |
| Partition | 32 B of RAM for each junction and 6 B for each arc, about 47 B for each junction at about 2.5 arcs for each junction. A need above the page budget stops the roads step |
| Disk need | The stored layers above, and the work files of the step that runs; the roads step needs the most. The route catalog installs the package of its bake in the bake folder: the installed bytes of the package, about 1.7 times its objects |

Put the work folder on a disk, not on a tmpfs, whose files take RAM. A killed bake
leaves its bake folder; remove it.

The costs layer holds the columns and the cost tables of each profile, with the bytes above.
The page budget changes only the speed of the bake, never its bytes. Each step prints the time and
the peak own memory of each stage, and writes them into its metrics as `stages`: `import` (source
and roads), `partition` and `emit` (roads), `open`, `way-bases`, `road-pass`, `snap` and `tables`
(costs), `open` and `ways` (ways), `open`, `cells`, `overlays`, `catalog`,
`road index`, `off-road cut` and `merge` (package), `routes`, `places`, `shares` and `write` (facts).

## Route catalog

The builder also writes `route-catalog.json`, the signed routes in the format of
[the catalog contract](../../specs/route-catalog.md). The step metrics are its report: the counts,
the dropped relations by reason and the shaping points. The builder leaves out connector legs
([selection](../../specs/route-catalog.md#selection)). The catalog needs the `touring`, `road`,
`gravel`, `mtb/technical` and `hiking/alpine` profiles. A route in France has no route mark. The
builder checks the profiles before the import. The catalog routes on an install of all cells of the
package of its bake, with one router for each CPU; each router holds only its search.

With `route-facts`, the routing step also reads the bounded OSM extract, road terrain and optional
canopy. `src/catalog/loops/` finds marked hiking circuits, scores the complete outing and checks
its plan against the installed package before it joins the same catalog and facts files. Inspect
the `generated` metrics for losses to quality checks, existing routes, similar walks, density
and routing. Walks up to T2 also need the `hiking` profile for the planner replay.

The step also writes the [trail files](../../specs/route-catalog.md#trail-files) into `routes/trails/`
and `routes/long/`; the metric `trail_files` gives their sizes.

## Terrain

The import samples the terrain while it puts the roads into their final order (`layout::Buckets`):
all cores sample the roads of one GLO-30 square at a time, and the two directions of a way in one
bucket share one sampling. A road and its reverse get the same points in reverse order.
`terrain::sample` takes a height callback, and each task gets its own (`terrain::Heights`). The step
reads heights from the Copernicus GLO-30 tiles of the bounds through `obc-dem`. Terrain samples are
at most 20 m apart. A symmetric 20 m filter leaves junction heights and missing samples intact.
Bridges and tunnels interpolate between their endpoints. The last step rounds a height to a whole
number of decimetres, the grid of the routing package. Without a height, climb and slope remain
unknown.

## Supported import policy

| Input | Policy |
| --- | --- |
| Country defaults | Worldwide defaults, with the differences in the [OSM wiki country tables](https://wiki.openstreetmap.org/wiki/OSM_tags_for_routing/Access_restrictions) (`planner_router_build::country`); a way takes the country of its first known node |
| Side of the road | A cycle lane without a direction runs with the traffic of the country |
| One-way | Binds riding only; `oneway:bicycle=no` or a contraflow lane opens it; roundabouts imply it; circular junctions need an explicit tag; `alternating` is two-way; `reversible` keeps both directions and the route reports a possible closure; the device map shares these rules (`obc_places::routing::access`) |
| Access and direction | Separate cycling, walking and pushing; pushing follows foot access unless `bicycle:pushing` restricts it |
| Node identity | Shared OSM node IDs create junctions; geometry crossings do not |
| Via-node turn restrictions | Mode-specific forbidden transitions, for each pair of a `from` and a `to` way |
| Any other turn restriction: via ways, several `to` ways of an `only_` value, a missing member, an unknown value | Ignored: it forbids one turn, and closing its roads would cost far more routes than it saves; the warnings count each reason, once for each restricted mode |
| `yes`, `designated`, `official`, `permissive`, `mtb`, `optional_sidepath` | Keep the mode |
| `no`; `dismount` for riding | Exclude the mode |
| Any other access value, on a way or a node | Keep the mode; the route reports a possible closure (`planner_router_build::source::classify`). `use_sidepath` and `discouraged` cost three times the road, and the others the chance that the way is shut (`src/risk.rs`). `agricultural` and `forestry` cost nothing: the owner decided that farm and forest roads are open |
| Conditional access | Keep the mode; the route reports a possible closure |
| Conditional turns | Ignored |
| Walking on a cycleway | Allowed. Without a `foot` or `access` tag, a signed hiking route or a rule of the country, the route reports a possible closure |
| Barrier nodes | Pass gates, bollards, toll booths, cattle grids, kerbs and blocks; stiles admit walkers; unknown barriers admit walking and pushing, and the route reports them |
| Bridge and tunnel | Preserve structure flag for terrain |
| Source data | All tags, way node IDs, relation members and roles feed costs, closures, overlays and the catalog |
| Road suitability | Highway, surface, smoothness, tracktype and difficulty remain distinct |

The importer does not model all OSM semantics. It has no ferry schedule, opening-time evaluator
or general via-way automaton. Defaults stop at the country: state and local rules need explicit
tags.

## Profiles

The `profiles` option names the profile IDs, or `all` for all 11 metrics.

| Road profile | Preference |
| --- | --- |
| `road` | BRouter fastbike surfaces, traffic stress and downhill costs; trunk roads cost 10 times more |
| `road/less-climbing` | Additional uphill cost above the slope threshold |

Road weights derive from the MIT-licensed BRouter
[fastbike](https://github.com/abrensch/brouter/blob/29898106b555e342ff3ade7ae3e9c1ae6644a43b/misc/profiles2/fastbike.brf),
[trekking](https://github.com/abrensch/brouter/blob/29898106b555e342ff3ade7ae3e9c1ae6644a43b/misc/profiles2/trekking.brf)
and [gravel](https://github.com/abrensch/brouter/blob/29898106b555e342ff3ade7ae3e9c1ae6644a43b/misc/profiles2/gravel.brf)
profiles.

| Adaptation | Behavior |
| --- | --- |
| Missing surface | Use highway and track-grade context; no universal unknown-surface penalty |
| Explicit poor surface | Apply a minimum cost even on a paved road class |
| Smoothness | Apply gravel-profile dry-surface multipliers |
| Traffic | The class says how many cars use a road, and the speed limit how fast they are. A cycle track in the travel direction takes most of the cost away and a lane a part. No measured traffic |
| Elevation | Filtered heights in decimetres; 1.5% slope threshold; additive costs |
| BRouter elevation buffer | Not reproduced; no path-dependent state in the graph |
| Estimated traffic, forest and noise | Not inferred from BRouter's derived data |
| Access | Importer rules. A way that may be shut costs the chance of it times 5 km, once for each stretch, and each metre of it 1 + 2 × the chance: the way in and back (`src/risk.rs`) |
| Pushing | Allowed where permitted, with distance and entry costs; no cycling permission implied |
| Steps and via ferrata | Cycling profiles never use steps; no profile uses a via ferrata |

Touring, gravel, MTB and hiking use separate surface and road-class tables, and add smoothness,
track grade, trail grade and traffic. Touring and gravel have a less-climbing variant with eight
times the climb cost. `gravel` is for a tour that takes gravel where it lies on the way;
`gravel/more-gravel` makes a detour for it: asphalt and trails cost nearly twice as much. A signed
cycle route takes away only the class preference above the physical and traffic cost, in the
direction that its member role gives: all of it in touring, at each level of the network, and 0.125
of it for each level in gravel (0.04 in MTB and road).

These rules hold for more than one profile. The numbers are the owner's judgement of routes and the
measures of four regions:

| Rule | Cost |
| --- | --- |
| A signed route is worth following (`src/junction.rs`) | Leaving the signed routes of the activity costs 400 m, and changing to another one 200 m; for a road bike a quarter. A share of the length would keep a route on a long loop as well |
| Big roads, not fast ones (`src/traffic.rs`) | A trunk, primary or secondary road above 50 km/h with no lane costs up to 5, 4 and 2.5 times as much. A local or regional cycle route keeps half of the extra and a national one 0.15: it takes a main road only where the valley has no better way. A road bike pays a tenth. A small road is quiet whatever its limit |
| No steep hiking trails (`src/suitability.rs`) | A touring or gravel rider pays 120 m of asphalt for each metre that an unpaved path falls beyond a slope of 15 %, also to push the bike, where the path has no `mtb:scale`, no track grade and no cycling designation. MTB pays nothing |
| Out of the city (`src/town.rs`) | Up to 1.3 times as much for a rider and 1.2 for a walker, by the length of residential street in the square kilometre around the way |
| No boat (`src/cost.rs`) | Boarding costs 1000 km, so a route takes a boat only where no land way leads on, or where a point lies on the boat line |
| Trails on foot (`src/walking.rs`) | A signed trail costs 0.8, also on T2 and T3 with a factor of 1.1; an informal path 1.6; a street without a sidewalk by its traffic |

Touring, gravel and MTB read the surface and the class of a way for a rider (`src/suitability.rs`).
The package keeps the surface class of the import, which the planner shows.

| Way | Cost for touring, gravel and MTB |
| --- | --- |
| `surface` of `sett`, `cobblestone:flattened`, `metal`, `metal_grid` or `wood` | The surface weight of a compacted surface, at least that of asphalt |
| `surface` of `cobblestone` or `unhewn_cobblestone` | The surface weight of gravel, at least that of asphalt |
| `surface=unpaved` with a `tracktype` | The plausible surfaces of the track grade, as with no `surface` tag |
| `surface` of `dirt`, `earth` or `ground` with `tracktype` `grade1` or `grade2` | The surface weight of gravel |
| No `surface` tag | The surface of `cycleway:surface`. Without a known one, a way with the class of a cycleway and no `tracktype` is paved |
| A `path` or `footway` with `bicycle=designated` and no `mtb:scale` or `sac_scale` | The class of a cycleway |
| Another `path` or `footway` that the rider may ride, with a `surface` that the import classes as paved and no `mtb:scale` or `sac_scale` | The class preference of a track |
| A main road with a cycle track in the travel direction | No class preference; with a cycle lane, 0.65 of the preference above 1 |
| A way made for cycling (`highway=cycleway`, or a `path`, `footway` or `track` with `bicycle=designated`), or a signed cycle route in the travel direction, where the rider cycles | Touring pays a tenth of the cost of the surface, the smoothness and the track grade above 1; gravel and MTB pay all of it |

The owner chose the tenth: a designation or a signed route says that a gravel path is decent, so
it costs touring little more than asphalt, and other gravel keeps its cost. Access rules apply to
every variant. MTB permits S2 at most and `mtb/technical` every grade; hiking
permits T2 at most, and T3 on a signed trail, and `hiking/alpine` every known grade up to T6.

The package holds the roads, their geometry and possible closures, the turns, the costs and snap
bits of each profile, and the cost tables of each cell, separate from map tiles. A profile's snap
bits mark the roads in a large strongly connected part of its graph (`connectivity`).

## Junction costs

Each profile pays for a junction in its turn costs (`src/junction.rs`); a walking profile pays
40 m in place of 100 m for a turn, and nothing for a signal. No road has a cost for a bend inside it.

| Rule | Cost |
| --- | --- |
| Turn | 100 m × (1 − cosine of the change of heading): onto the road back always, which is 200 m, and elsewhere where two or more roads other than the road back depart and the next road is of another way, where a rider also pays 30 m at any angle. The headings are taken over the last and the first 15 m |
| Through road | A turn onto another way costs half where the two ways have the same `name` or are members of one signed cycle route. A rider pays no 30 m there. A walker pays nothing along one signed trail. The next road of the same way costs nothing. The road back always pays in full |
| Signalled junction | 30 m where a road enters a signal group from outside it. A group is the signal nodes that roads of at most 40 m in total join, in any direction, with the junctions on those roads; the joins chain |

## Route bench

```sh
# The route measures of a region with the cost code of this checkout: bench.json and bench.md in OUT.
obc exec cargo run --release -p planner-router-build --example route_bench -- run \
  --pbf region.osm.pbf --dem DEM --bounds W,S,E,N --out OUT

# Two checkouts: run each with the same pairs file, for the same panels and for the page of the
# blind comparison.
route_bench run … --pairs ~/bench/pairs.json --out ~/bench/A    # in the first checkout
route_bench run … --pairs ~/bench/pairs.json --out ~/bench/B    # in the second checkout
route_bench compare ~/bench/A/routes.json ~/bench/B/routes.json --names old,new --out compare.html

# Several extracts: one file with its nodes in ID order.
osmium sort first.osm.pbf second.osm.pbf -o region.osm.pbf
```

| Input of `run` | Value |
| --- | --- |
| `--pbf FILE` | One OSM extract with its nodes in ID order |
| `--dem DIR` | The folder with the Copernicus GLO-30 tiles of the bounds |
| `--bounds W,S,E,N` | The region, in degrees |
| `--out DIR` | The folder of the output files |
| `--profiles NAME,…` | The profiles, or `all`. The default is `touring` |
| `--town W,S,E,N` | A draw has the set `town`: both ends of its pairs lie inside this box |
| `--pairs FILE` | The file with the sets of pairs, as coordinates. The run draws the sets into a missing file. With an existing file it draws nothing: it reads each set, so each run with the file routes the same pairs. Adds `routes.json` |
| `--pairs-box W,S,E,N` | Both ends of a drawn pair of the set `compare` lie inside this box. The default is the bounds |

| Output | Content |
| --- | --- |
| `bench.json` | Each number of the run |
| `bench.md` | The same numbers as tables: for each profile the signed routes and the panels, then the price list |
| `routes.json` | For each pair of the set `compare` and each profile the line, the km, the ascent and the measures of the route, or `null` for no route. For each profile the overlay: the lines of the ways of each overlay kind in the box of those pairs, with a margin of about 1 km |
| The page of `compare` | The two routes of a pair on a map of live tiles, in a random order that stays the same. Under them it draws the overlay of the first run, with one checkbox for each kind. It takes one answer for each pair and gives the answers as text. It leaves out a pair with no route in a run, and a pair with the same routes |

| Measure | Definition |
| --- | --- |
| Route | The cheapest roads from a junction to a junction, by an exact search of the bench over the road and turn costs of the bake. The production router snaps a point to a place on a road, so a short route can differ at its two ends |
| Price list | The factor of `cost::way_basis` for a fixed list of tags, with the worldwide access defaults: the cost of 1 m of flat road. A cycling profile also has the factor on a regional and a national cycle route |
| Signed route | A relation with `route=mtb` for `mtb`, `route=bicycle` for another cycling profile, `route=hiking` or `route=foot` for a walking profile, `type=route` or `superroute`, not `state=proposed` |
| Signed line | The route catalog orders the in-bounds main members, prunes forks and places side trips. The bench skips a relation if this ordering fails or its ordered runs total under 5 km. Runs that meet at the same node join. A gap, an inaccessible road or turn, or the wrong direction of a cycling one-way cuts the line. The bench measures pieces of at least 1 km on directed roads |
| Leg | The signed line between two points at junctions about every 5 km. One search runs for each leg |
| `near %` | The share of the signed length of the legs within 30 m of the router's line |
| `same road %` | The share on a directed road that the router's route also takes |
| Split | From the first road of a leg that differs to the next road that both lines take. The same two stretches count once |
| Set `panel` | A panel of 100 pairs each within 10 % of 5, 15 and 40 km in a straight line. SplitMix64 with a fixed seed draws junctions where a road with the snap bit of the profile arrives. A drawn pair has a route |
| Set `town` | A panel of 100 pairs of 3 to 8 km |
| Set `compare` | 40 pairs, a third each within 10 % of 6, 12 and 22 km, for the blind comparison |
| Draw | Without `--pairs`, each profile draws its panels. With `--pairs` and no file, the first profile draws each set |
| Pair of a file | Each end snaps to the nearest junction where a road with the snap bit of the profile arrives. A panel counts a pair with no route in `pairs`, not in `routes` |
| `length / shortest` | The length of a route against the shortest route on the roads and turns that the profile may take |
| Turn | A change of heading over 45° at a junction of three or more road ends. The headings are taken over 15 m |
| Leave-and-rejoin event | The next road shares no `name`, `ref` or signed route with the road before, and a road within 2 km of route length shares one again |
| Signalled junction | A road inside the route that enters a signal group ([junction costs](#junction-costs)), not at its two ends |
| Fast main road | Class 2 with a limit over 50 km/h or no tagged limit, and no cycle track by `traffic::protection` |
| Slow main road | Class 2 with a tagged limit of 50 km/h or less |
| Exposed main road | Where the rider cycles on a trunk, primary or secondary road with a tagged limit over 50 km/h and no mapped place for a rider in the direction of travel (`traffic::exposed`). No tagged limit is no evidence, so this is less than the fast main road |
| Longest exposed stretch | The exposed metres of the longest stretch of a route; for a panel, of all its routes. A run under 100 m crosses the road or joins two ways, and does not count. A break of up to 500 m does not end a stretch. The note of the planner has the same rules |
| `signed route %` | The length on a way of a signed route |
| Overlay kind | `cycle path`: a cycleway, or a `highway=path` or `highway=footway` with `bicycle=designated`. `cycle lane or track`: `traffic::protection` gives a lane or a track in one of the two directions. `signed route`: a way of a signed route. A walking profile has only the last kind |
| Same routes | Each route has at most 10 % of its length farther than 30 m from the other |

## Pitfalls

- Rebuild packages after you change the profile code. Rider validation is required.
- Read the warnings of `package.json` before publishing.
- Preserve the Copernicus source credits with the package, OpenStreetMap attribution and ODbL
  notices with the data, and [the BRouter licence notice](LICENSE.brouter) when you redistribute
  the BRouter weights.
