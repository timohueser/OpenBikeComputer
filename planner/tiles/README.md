# Planner tiles

A Cloudflare Worker that serves the map packs of grid planner releases from the `obc-maps` R2
bucket with the upstream PMTiles reader, and caches tile responses at the edge. It reads
`releases/ID/public/` and `objects/SHA256` of the bucket: the layout of a target of `obc data`.
Deploy it only to a bucket that serves such a release. The
[release contract](../../specs/planner-release.md#canonical-grid-storage) defines those paths.

## Build

Install Node 24 or later. Run from the repository root:

```sh
npm ci --prefix planner/tiles
npm test --prefix planner/tiles
npm run build --prefix planner/tiles
```

## Deploy

Deploy from the prod screen of `obc data ui`, Services, or with `obc data deploy tiles --dry-run`
and the command that it shows. It runs `npm run deploy --prefix planner/tiles -- --var COMMIT:SHA`
with `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID`. Create the token with the template
"Edit Cloudflare Workers", for the account and the zone `openbikecomputer.com`. The screen sets both
values, or `obc data deploy credential tiles` from standard input. `wrangler deploy` reads the files
of the checkout, so the deploy refuses changes in `planner/tiles` that the commit does not hold.

Only `npm run deploy` applies `wrangler.toml`. It turns off `workers.dev` and preview URLs and
adds the `LIMITER` binding. The Worker answers `429` with `Retry-After: 60`, which a page can
read, to a client address that exceeds the limit on cache misses. Cache hits are never counted. Counters are per data centre. Raise the limit when
many riders share one address.

For dashboard deployment, create the `obc-planner-tiles` Worker. Paste `dist/worker.js` into its
code editor. Add an R2 binding named `BUCKET` for `obc-maps`. Add the custom domain
`tiles.openbikecomputer.com`. The Worker needs no bucket access key. A dashboard paste has no
`LIMITER` binding, and the Worker then applies no limit.

## Reference

| Path | Result |
| --- | --- |
| `/version` | `{"commit"}`: the `COMMIT` of the deploy, or `null`. Never cached |
| `/releases/ID/basemap.json` | Vector TileJSON from the release's `maps/basemap.json` |
| `/releases/ID/basemap/Z/X/Y.mvt` | Vector tile |
| `/releases/ID/places.json` | Rider places TileJSON |
| `/releases/ID/places/Z/X/Y.mvt` | Rider places tile |
| `/releases/ID/overlays.json` | Route network and access TileJSON |
| `/releases/ID/overlays/Z/X/Y.mvt` | Route network and access tile |
| `/releases/ID/terrain.json` | Terrain TileJSON |
| `/releases/ID/terrain/Z/X/Y.webp` | Terrarium tile |
| `/releases/ID/LAYER.json` | TileJSON of a data layer of the release, such as `snow` |
| `/releases/ID/LAYER/Z/X/Y` | Data layer tile; `application/octet-stream` for a type other than MVT or WebP |
| `/releases/ID/routes/tiles/9-X-Y.json` | Route catalog cell of a grid release; 404 for a cell outside the grid |
| `/releases/ID/routes/tiles/facts/9-X-Y.json` | Route facts of a cell; 404 for a release with no facts files |
| `/releases/ID/routes/tiles/trails/7-X-Y.json` | Far file of a zoom 7 cell; 404 for a release with no trail files |
| `/releases/ID/routes/tiles/long/T.json` | Trail record file of the trail `T` |

The service also serves release font, sprite and device catalog paths. `ID` is the digest of the
[named files of the planner](../../specs/obc-data-products.md#planner). Packs come from the object pool
through their block index pointers. `/version` names the grid formats that the Worker reads.

The pack header gives the zoom levels and the tile type. A tile extension is optional and must
match the tile type. TileJSON tile URLs have no extension. Tiles keep stored gzip bytes when the
client accepts gzip; other clients receive decoded bytes. The edge cache stores these responses
separately.

Queries, unknown paths and zooms above 16 return 404 and read no bucket. An absent tile returns
204; a tile without a pack is absent. A release, archive, cell or asset that the bucket does not
hold returns 404, cached for 5 minutes. Read failures return 503 with no cache. The domain root
returns 404.

Offline payload downloads use the bucket's public domain. See the
[planner instructions](../../builder/web/src/components/planner/README.md).

## Cloudflare dashboard settings

These zone settings are not in `wrangler.toml`. Check them after an account change.

### What costs money

The tile Worker is the only part with a per-request price. It serves tiles, fonts, sprites and the
device catalog. Cloudflare bills each Worker request, also when the edge cache answers it. A
request that misses the cache adds R2 reads. Egress from R2 is free. A request to `maps.` or
`updates.` costs one R2 read and no Worker request. The VPS has a fixed price.

Workers Free has a fixed `10` ms CPU limit, and the configuration does not request a paid CPU
allowance. Start with Workers Free for private tests. Before a public launch, check cold tile
requests for CPU limit failures, and upgrade if the limit is too low.

### Budget alert

Create the alert in Billing > Billable Usage. An alert only sends an email. It never stops usage.
Create two: one near the expected monthly spend and one at five times that figure.

### Rate limit rule

Create the rule in Security > WAF > Rate limiting rules. The free plan allows one rule, counted per
IP address and Cloudflare location over 10 seconds, with a 10 second block. Its expression can
name only the path, so it counts the requests to every host of the zone that Cloudflare proxies:
the site, `tiles.`, `maps.`, `updates.` and `contact.`. The Pro plan can name the host, and has two rules.

| Field | Value |
| --- | --- |
| Expression | `http.request.uri.path contains "/"`; with Pro, `http.host in {"tiles.openbikecomputer.com" "maps.openbikecomputer.com"}` |
| Characteristic | IP address |
| Requests per 10 seconds | 700 |
| Action | Block for 10 seconds |

A first TrailView open with a cold browser cache is about 420 requests: 313 to `tiles.`, 90 to the
site and 19 to `maps.` ([measured](https://github.com/timohueser/OpenBikeComputer/pull/4473)). So
700 lets one rider behind an address, such as an office or a phone network, open TrailView, and a
second rider who opens it in the same 10 seconds reaches the block. The site files are immutable, so a
later open asks the site for none of them.
A blocked request never starts the Worker, so Cloudflare does not bill it. The web app and the
phone wait and try again after a refusal, longer than a block lasts, so a rider over the limit
waits and sees no hole. A browser sees the block as a network error, because the block has no CORS
headers, and the web app treats that error as a refusal. The shield of the planner server puts
`releases.openbikecomputer.com` under the rule
([VPS services](../../tools/vps/README.md#the-shield)).

### Custom rules

Create these in Security > WAF > Custom rules, with the action Block.

| Rule | Expression |
| --- | --- |
| Query strings on `maps.`: each one misses the cache and reads R2 | `(http.host eq "maps.openbikecomputer.com" and http.request.uri.query ne "")` |
| Other websites | `(http.host in {"tiles.openbikecomputer.com" "maps.openbikecomputer.com"} and len(http.request.headers["origin"]) > 0 and not any(http.request.headers["origin"][*] in {"https://openbikecomputer.com" "https://www.openbikecomputer.com" "tauri://localhost" "http://tauri.localhost"}) and not any(starts_with(http.request.headers["origin"][*], "http://localhost:")) and not any(starts_with(http.request.headers["origin"][*], "http://127.0.0.1:")))` |

Add a new site origin to the second rule and to the bucket CORS rules. A native client sends no
`Origin` and passes.

### Tiered Cache

Turn on Tiered Cache with the Smart topology in Caching > Tiered Cache. It sends `maps.` and
`updates.` misses through one upper tier. It does not reach the Worker's Cache API.

### Cache Rule for `maps.` and `updates.`

Cloudflare caches by file extension. It does not cache `.json`, `.pbf` or `.sqlite`, or any
extension that is not in its list, unless a Cache Rule allows it. Without the rule, every request
reads R2. Create the rule in Caching > Cache Rules:

| Field | Value |
| --- | --- |
| Expression | `http.host in {"maps.openbikecomputer.com" "updates.openbikecomputer.com"}` |
| Cache eligibility | Eligible for cache |
| Edge TTL | Use cache-control header if present, bypass cache if not |

Uploads set `Cache-Control`. An object uploaded without it stays uncached until it is uploaded
again.

### Check

Run each command twice. The second answer must read `HIT`. `DYNAMIC` means the object is not cached.

```sh
curl -sI https://maps.openbikecomputer.com/planner/catalog.json | grep -i cf-cache-status
curl -sI https://tiles.openbikecomputer.com/releases/ID/basemap/9/268/176.mvt | grep -i cf-cache-status
```

Open Workers & Pages > `obc-planner-tiles` > Settings > Domains & Routes. The only entry must be
`tiles.openbikecomputer.com`. A `workers.dev` entry skips the zone rules above.
