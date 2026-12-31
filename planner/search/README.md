# Planner search

Place search and smart requests, local or on the VPS. The service binds to loopback; Caddy serves
hosted requests with the configured site origin. SQLite and model inference need no external
search service. Map tiles and routing are separate services.

## Setup

`obc data update local` prepares maps, search and routing data; see the
[planner README](../../builder/web/src/components/planner/README.md). To prepare dependencies and
the query model separately, install Node 24 or later, Python 3.14 or later and `uv`, then run
from the repository root:

```sh
python3 planner/search/setup.py
OBC_SEARCH_DATA=RELEASE/search npm run dev --prefix planner/search
```

Use the search directory of a planner release. Setup verifies the query model hash. Pass
`--data-dir DIRECTORY` to store it elsewhere. The Python and Node `major.minor` versions are in
`data/planner-runtime.toml`; the [runtime contract](../../specs/obc-data-products.md#service-runtimes)
defines them.

## Build

The [Rust baker](../../host/obc-search-bake/README.md) produces addresses, POIs and localities from
the release's OSM snapshot. POI tiles are a projection of this search database. Build packages in a fresh directory; an interrupted
build has no completion metadata. Build independent components from one verified enriched dump:

```sh
uv run --locked --group planner-search python planner/search/split.py SOURCE.jsonl.zst /tmp/search-records
uv run --locked --group planner-search python planner/search/build.py /tmp/search-records/pois.jsonl.zst --component pois --output DATA/pois --region REGION --bounds=WEST,SOUTH,EAST,NORTH --countries=de,ch --osm-sha256=SHA256 --time-zone=Europe/Berlin
```

Use `addresses.jsonl.zst`, `--component addresses` and `DATA/addresses` for addresses. The service
opens both directories from `OBC_SEARCH_DATA=DATA`. The split runs once per source identity. A POI
transform update reads only its filtered records. Search packages use schema 7; rebuild with
`build.py` after a schema change. Pass `--landmarks CONTENT.json` and `--peaks PEAKS.json` to
include prepared content. The normal `obc data` POI step reads both content layers.

## Test

```sh
npm test --prefix planner/search
npm run test:query --prefix planner/search
npm run test:data --prefix planner/search
npm run test:model --prefix planner/search
```

The first two suites run in CI without large downloads. The last two use local packages and model
weights. Model evaluation uses the hand-written EN, DE, FR and IT testsets. For the shared BW
cache, pass `OBC_SEARCH_DATA` and `OBC_SEARCH_REGIONS=baden-wuerttemberg` to the data suite.

### Relevance baseline

Run from the checkout root with Node 24. The fixture uses an unavailable parser stand-in.
It needs no release, Python or weights. The Swiss run needs the installed Central Switzerland
release `fb3b44e197b9` and the Python environment from Setup. Point at its absolute `search`
directory containing `pois/`, `addresses/` and `model/` (the pinned int8 export). The
[cases](test/relevance-cases.mjs) pin both database hashes. A missing or different database
or unavailable model stops the regional run. Nothing is downloaded by the benchmark.

```sh
npm ci --prefix planner/search
node planner/search/test/benchmark.mjs
export OBC_SEARCH_DATA=/absolute/path/to/RELEASE/search
node planner/search/test/benchmark.mjs --swiss
node planner/search/test/benchmark.mjs --swiss --sweep > /tmp/settlements.jsonl
```

JSON lines give the revision, data and model identities, then the cases and a summary.
Each case compares the submitted runtime answer with `resolve` of the intended request and
literal `search`. `invoked` says whether the runtime called the parser. For short Swiss text
cases outside the sweep, `parsed` also shows what a bypassed parser would have returned.
The [browser journey](../../builder/web/tests/browser/planner/planner-search.test.js)
checks which slots and requests survive edits with stub replies.

Rates are [count, eligible cases] per family and ambiguity class. Interpretation compares
request fields apart from ignored text. Top one and five require an allowed source, kind,
precision and, for the return leg, kilometre range. Restaurant cases allow mapped restaurants
within 3 km of the specified centre. Negative cases have no rank. A misleading answer leads
with a disallowed result or proposes an edit. A tolerated alternative is legitimate but
doesn't earn preferred rank. Empty includes expected misses. These measurements set no gate.

The sweep groups cities, towns, villages and hamlets by full `norm(name)` before querying.
It excludes empty keys and groups with multiple records. Aliases and namesake businesses
don't affect eligibility. Each remaining source gets a 3 km view around it and one around
the farther of Meiringen and Engelberg. Compare each view separately with the proposed 99%
top-one reference. The population counts each place once.

### Cost baseline

From the checkout root after `npm ci --prefix planner/search`, run the two generated sizes
and the dense variant with Node 24 and Python with SQLite FTS5 and R-tree support.
No release or model is needed.
Regional runs need Linux with procfs, an installed release (including its `installed` marker),
and the Python runtime from Setup. Set `OBC_SEARCH_PYTHON` for another environment. The Swiss
databases must match the relevance cases. Compare the printed model hashes with the pinned
export in [interpretation.py](query/interpretation.py).

```sh
obc exec node planner/search/test/cost.mjs
export OBC_SEARCH_DATA=/absolute/path/to/RELEASE/search
obc exec node planner/search/test/cost.mjs --swiss
# On a compatible Germany install, after estimating runtime from the short run
obc exec node planner/search/test/cost.mjs --germany
obc exec node planner/search/test/cost.mjs --germany --replay
```

[Cases](test/cost-cases.mjs) and synthetic trips use fixed inputs. JSON lines report bytes,
milliseconds, checks and process RSS in KiB. Direct cold means a fresh SQLite connection,
warm means one untimed call before five samples. File hashing warms the OS cache.
[Work counters](test/cost-work.mjs) reissue the query separately with a JS function around
each SQL sort key. `scored` counts distinct place IDs per file per statement before the limit.
`rows` counts SQL output before federation, including discarded probes, spelling inputs and full
records under `hydrate`. For `vmSteps`, Python's SQLite replays the original SQL and counts instructions
in batches of 100. This includes rejected rows but misses work inside virtual tables and
JavaScript. Keep both instrumented passes out of latency samples.

The client replays request bodies serially against fresh loopback servers after model readiness.
Session CPU covers the Node and Python main threads. For query timings the server clock runs
from HTTP request start through response finish. The client clock includes response transfer.
The first pass primes each case. `--replay` replaces five warm passes with 1,000 requests,
varying the view and interleaving 200 nearby village lookups. Inspect the checks, memory
every 100 requests and nearest-rank p95 for groups of at least 20. The separate overlap
probe sends a cheap query five milliseconds after a heavy one. No browser, follower or map
requests run here.

### Named retrieval

The [writer](index.py) and [reader](web/text.mjs) keep a lowercase NFC key with letters,
numbers and marks. Separate keys cover Latin keyboard spellings and German umlauts. A
mapped spelling wins a collision. Results display the primary name even when an alias
matched. Search indexes names in the supported languages everywhere, plus regional names
where they are used. [records.py](records.py) selects these tags by the place's country,
independently of the rider's language. [Shared examples](test/name-cases.mjs) cover both
directions of multilingual lookup. There is no automatic
transliteration or dictionary segmentation. FTS uses the Unicode 6.1 tokenizer with marks
included in words. Spelling distance counts code points, so one visible character can
cost several edits.

Use [searchNames](web/text.mjs) for name evidence. In `place_records`, a NULL alias list
means the single mapped name. An empty list means the name is a display label only.
The [indexer](index.py) skips those labels in the server and phone indexes. Category
and source lookups still return the places.

Whole settlement names and their translations get the full proximity allowance.
A closer pass or summit can still win. Business importance carries no weight.
Before paging, a train station represents stops and platforms with the same name
and locality within 250 m, enough to include the platform at Engelberg.

[Search](web/engine.mjs) uses [one candidate selector](web/retrieval.mjs) on the server and
phone. Probe one past a limit and discard incomplete posting lists. An arbitrary rowid sample
can lose the closest place on a cell boundary. The 640 slots cover both the name and token
lists for the Swiss sweep’s broad `Gross` case. Compact spans share another 640. Probe both
the typed and keyboard prefixes when they differ. An overflowing prefix still gets a full-name
probe. If even the full compact spelling overflows, `names` holds just the mapped spellings
with their word boundaries. For broad matches, narrow the R-tree view until the
names fit (1,536 covers the cost fixture’s Swiss view) and seek geographic names on either
side of the centre longitude. When FTS cannot expand the final prefix within budget,
check local names too. When proximity could fill the page, exact names, geographic
matches and other prefixes get separate shortlists.

Spelling checks at most 16 trigram lists of 64 terms, spelling neighbours and direct edits.
Up to 256 spellings reach edit distance. Each of eight retries gets 64 places per shortlist
versus 400 for each literal or alternate spelling. A model fallback or another named
reference can repeat the search. Candidate budgets are independent of page size.
Broad terms can miss distant businesses, secondary word
prefixes and names outside the sampled area. Counts describe the retrieved matches.

[Addresses](web/addresses.mjs) share the literal FTS budget across up to three possible
house numbers (a numbered street, house and postcode). Longer sequences stay literal.
Compare the remaining words with each street group's names, city and mapped postcode.
Keep every street group until the postcode check ends: two postcodes of one street can lie
within the street deduplication radius.
One indexed query checks up to 640 street and number pairs across all readings. If either
the pairs or the houses exceed 640, ask the rider to narrow the search.

Every selected cell still runs the probes. Work also depends on alias lengths, FTS posting
intersections and R-tree overlap. Category
and corridor queries have their own spatial search in [the resolver](resolver.mjs).

### Model-free interpretation

[readings(text)](web/phrases.mjs) gives possible category, name and place spans as half-open
UTF-16 offsets into the original text. The categories come from the decoder's vocabulary.
Regenerate the [qualifiers](web/qualifiers.json) with `python3 planner/search/query/lexicon.py marks`.
A single word of at least five letters may take one edit if it identifies one category.
With a complete numeric filter, a two-word category can also take one edit.
For example, “fast fod 9km before finish” searches the final 9 km of the route.
“Water 2km” sets a rider radius, “water next 2km” searches ahead along the route,
“water km 20” uses a route marker and “water day 2” selects a day.
An unanchored place radius requires the rider's location. Use `where.scope: "view"`
to search around the map centre. A selected point, named place or route area
supplies its own reference.
Spelled-out metres and kilometres work too. “Water last kilometres” selects
the final section, while “water last 3 kilometres” sets an explicit interval.
“First leg” selects day one. “First few kilometres” selects the opening section.
“Bakery last 10km day 2” measures from that day's end. A numbered kilometre
range such as “water km 40–60” uses distances from the route start. “Before the
first climb” uses the start kilometre of the first climb in the supplied profile.
“Near the first overnight stop” needs a multi-day route. “Tonight” can refer to
the end of today's ride on a dated trip, but does not identify a campsite.
Water searches, refill gaps and place tiles use sources mapped as drinking water.
Springs, taps, water points and fountains require an explicit `drinking_water=yes`.

[localQuery(db, text, plan)](local-query.mjs) adds mapped evidence without inference.
A mapped compound wins a speculative split. A bare settlement like Brunnen can return a
category in `alternatives`. Pass a chosen request back as `request` to skip interpretation.
Without mapped evidence, a category can stand alone. Other text stays literal for suggestions.
On submission, a sentence without a convincing name or address goes to the model if available.

A single named search anchor prefers exact settlements. Looking for one can inspect all
homonyms, but scoring uses the posting budget and falls back to named retrieval on overflow.
`anchor.alternatives` holds other matches. Send `{name, source}` to pin one.
Both “in” and “near” use a radius because the index has no municipal boundaries.
An exact category followed by a single endpoint word uses the first section or the
finish circle. “Water at start” uses the start circle and “water first stretch”
searches the opening section. A complete mapped name still wins. Without a route, preserve mapped
names and localities or ask for a route.
With a route, “next” uses the planner's 20 km ahead of the rider and keeps travel order.
Without one it searches around the rider. See the [runtime examples](test/query.test.mjs).

### Online destination suggestions

POST `{"suggest":"Alpnach D","view":[8.15,46.7,8.23,46.76]}` to the release's usual
`search/query` URL. Deploy services first. An older service rejects the missing `q` with
400. Only the two fields above are valid. Send the full destination span (up to 240 UTF-16
units) and round map bounds outwards to hundredths of a degree. Send no trip or position.
Wait for two letters or numbers after NFC, or one Han, kana or Hangul character.
Shorter input returns no rows. Invalid input gets 400.

The [examples](test/suggest.test.mjs) show `results` and `attribution`. Select the row
itself using `lon`, `lat` and `precision`. Keep `source` and precision with the release.
A synthetic street and an exact house need no follow-up source lookup. Only places and
streets carry extents. Discard stale replies on edit or release change. On 429, 503 or
offline, skip the suggestion and keep Enter available. Respect Retry-After before another
lookup. Never retry a stale request.

Both searches keep the best whole name and show the leading settlement before repeated
namesakes when it matches the prefix. Suggestions take six results. They use 64 light
records per shortlist except for possible addresses, which need the full street selection.
Mapped prefixes skip correction. Otherwise at most two spellings are retried.
Only the online server handles suggestions. It uses no parser, calendar or plan.

To replay four typing bursts against a local follower, start it with optional tracing
and run the client in another shell. The trace logs request number, elapsed milliseconds
since dispatch and outstanding work. Only a traced follower adds the 450 ms delay.

```sh
NODE_OPTIONS="--import=$PWD/planner/search/test/suggest-trace.mjs" obc data serve local
obc exec node planner/search/test/suggest-burst.mjs 8710
obc exec node planner/search/test/suggest-burst.mjs 8710 --slow
obc exec node planner/search/test/suggest-burst.mjs 8710 --slow --overload
```

## Reference

| Setting | Default |
| --- | --- |
| `OBC_SEARCH_DATA` | This folder's `data/` |
| `OBC_SEARCH_PYTHON` | This folder's `.venv/bin/python` |
| `OBC_SEARCH_PORT` | `8780` |
| `OBC_SEARCH_REGIONS` | `baden-wuerttemberg` |
| `OBC_SEARCH_ORIGINS` | Loopback origins only when unset |

One process serves the one region that `OBC_SEARCH_REGIONS` names, from its two whole databases
`pois/REGION.sqlite` and `addresses/REGION.sqlite` in `OBC_SEARCH_DATA`. `node server.mjs --formats`
prints the formats that it reads, such as `{"planner/search":7}`, and opens no data.

`POST /api/planner-search/reverse` accepts `[longitude, latitude]` in `coordinate`. It returns
`label` for the nearest mapped house within 100 metres, or `null`.

[`query/`](query/) parses sentences with the pinned int8 model.
[`query/contract.json`](query/contract.json) defines the decoded request.
[`validation.mjs`](validation.mjs) checks its plan context. The resolver applies it to the view,
route, days and places. Explicit words override pointing; pointing overrides the view. Edited
requests bypass inference.

The server and the [native provider](../../companion-ios/PlannerSearch/README.md) share
[`runtime.mjs`](runtime.mjs). Search returns plan edits; the client applies them and calls its
routing service. Search does not call routing.

- Supply riding time only when every leg is routed. Stretch queries need routed segments. Without
  cumulative distances, search measures the line. Split and join require unpinned nights; they
  preserve the line.
- `request.where` fixes the requested route section. An empty section from
  `context.pointing` can widen with a notice. A place at a shared day boundary belongs to
  the day ending there. Project a reference onto the selected section and take the first
  closest pass at a crossing unless the reference already supplies a route kilometre.
  A list keeps one result per source. A gap uses one closest point per continuous visit
  within the corridor, including a new visit after the route leaves it and returns.
  Each mapped kind uses its category's `routeM` from `place-kinds.json`, with 1 km for
  unmapped kinds. For `plan.hiking`, widths of 250, 500 and 1500 m become 100, 250 and
  750 m. An explicit radius overrides these defaults. Only a complete corridor search
  can report a supply gap.
- For places, `where.part` at the start or end searches a 1 km circle. Set
  `where.section` to true to follow the first or last 20% of the selected route,
  day or interval, capped at 12 km. The middle covers the central 40%. Route facts
  and gaps always use sections. A single circle returns `endpoint` with its centre
  and radius. A corridor returns its `range` and category `widths`, in km.
- Opening filters use mapped `opening_hours`, each place's country holidays and the region time
  zone. Unknown hours are excluded and counted. Trip-day filters need a start date. Weekday filters
  need no date; date-dependent rules remain unknown. No filter predicts arrival time.
- Distances from the route are geometric, not routed detours. Place gaps depend on map
  completeness. Search does not interpolate house numbers; a missing number returns a clearly
  labelled street location.
- Search matches explicit Wikidata and Wikipedia links and returns one result per curated
  landmark. Summit links keep OSM coordinates. The planners keep short articles offline. Photos
  load from Commons only after current file and credit revisions match. A failed check leaves the
  text and photo source link available. Search and routing packages contain no photo bytes.

## Pitfalls

- The server exits with status 1 if inference stops or hangs. Run it under a supervisor such as
  systemd. Clients must discard stale responses.

## Model development

The generator, templates, decoder, training and ONNX export code live in `query/`. Use
[the training CLI](query/train.py) to retrain. Keep the held-out sentences separate from template
and lexicon changes.

Search data carries the `osm-planet` credit of [`data/sources.toml`](../../data/sources.toml).
The category vocabulary derives from the iD tagging schema (ISC). The model derives from
[mmBERT-small](https://huggingface.co/jhu-clsp/mmBERT-small) (MIT). German address terms derive from libpostal (MIT). See the adjacent
`LICENSE.*` files. `opening_hours` is an npm dependency under LGPL-3.0.
