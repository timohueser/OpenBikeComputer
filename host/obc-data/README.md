# Data operations

Run `obc data` from the repository root. Without a command it shows each target: what it serves,
how its layers stand, and the command to run next. Use `--json` for structured output.
The [data guide](../../docs/content/software/data.md) explains the model.
The `obc-data-*` contracts of [specs](../../specs/README.md) define bytes and admission checks.

## Setup

Prepare Rust, Python with `uv`, GEOS and Osmium before an update, a Java 21 JDK and Maven for
the planner layers, and `npm ci --prefix builder/web` for TrailView; `obc data` does
not install them.
Install CMake to read the Bulgarian soil survey's RAR archive.
`obc data setup` shows what this machine can do and the tools and credentials that it has.

`data/targets.toml` names `local`, a folder beside the store, and `prod`, the public bucket.
With `device = false`, `local` can hold the planner alone. `prod` needs both device and planner.
A publish or a rollback of `prod` needs the `OBC_R2_*` variables and rclone. The
settings of a target (region, parts) are in the release that it serves; they need no commit.

| Configuration or credential | Purpose |
| --- | --- |
| `data/targets.toml` | Targets and where they are |
| `data/regions/` | Region presets |
| `data/archive/` | The datasets of the archive |
| `data/sources.toml` | Source declarations |
| `data/planner.toml` | Planner producer options |
| `data/planner-runtime.toml` | Runtime target and publication origins |
| `OBC_DATA_STORE` | Build store |
| `OBC_DATA_WORK` | Where the steps write their work files: each store in a folder of its own there, named by the hash of its path; unset: `work/` of the store. Set it in `tools/obc.local` beside `OBC_DATA_STORE`: `obc` loads that file after the environment, so a value there wins over one on the command line |
| `OBC_DATA_ARCHIVE` | Archive roots, separated by `:`, see the spec section Archive; unset: no archive. A source with `keep = "archive"` reads its files there before upstream. `obc data archive get DATASET` fills a root from `data/archive/`. `prepared/ID/` of one root holds the versions of a prepared source: a prepare writes there, and a bake reads from there what the store lacks. The store links the files of the archive and makes them read-only: replace one only with `mv`, never by writing into it |
| `OBC_WIKI_DUMPS` | Archive cache; default: `wiki-dumps/` in the store. Existing archives and symlinks are reused |
| `OBC_WIKIMEDIA_ENTERPRISE_USERNAME`, `OBC_WIKIMEDIA_ENTERPRISE_REFRESH_TOKEN` | Download missing Wikipedia HTML; access tokens refresh automatically |
| `OBC_WIKIMEDIA_ENTERPRISE_TOKEN` | Access token when no refresh credential is set |
| `OBC_DATA_MACHINE` | The machine name in a release; the short host name without it |
| `OBC_R2_BUCKET`, `OBC_R2_ACCESS_KEY_ID`, `OBC_R2_SECRET_ACCESS_KEY` | Production bucket and key, for `prod` and `obc data r2` |
| `OBC_R2_ACCOUNT_ID` or `OBC_R2_ENDPOINT` | Cloudflare account or explicit endpoint |
| `OBC_FIXTURE_R2_*` | Separate fixture bucket and credentials, with the same suffixes as production |
| `UV_PYTHON` | Selected prepared Python interpreter |
| `~/.config/openbikecomputer/credentials.env` | `env` credentials of sources; the environment wins |
| `~/.cdsapirc` | CDS credential for a prepare of `climate` |
| `~/.config/openbikecomputer/cdse-s3.env` | CDSE S3 credentials for a selected snow fetch and a prepare of `colour` |
| `~/.config/openbikecomputer/clms-key.json` | CLMS service key for the CORINE fetch; save the JSON of the token whole, mode 0600 |

Set a source credential in a terminal: `obc data source credential ID` reads its values on standard
input. The Sources screen of the page names each that the sources of an area need.
Put other secrets, such as the R2 key, in `credentials.env`, never in `tools/obc.local`.

## Bake a test area

From the repository root, choose `--region ID` or `--box west,south,east,north` and a new output
directory under an existing folder. A bake runs in the foreground and reuses the store. It
leaves every target alone. Move the result freely. Use `obc data runs RUN` to inspect the work.

```sh
obc data bake routing --box 7.79,47.99,7.82,48.02 --out /tmp/roads
obc exec cargo run --release -p planner-router --example query -- /tmp/roads < request.json

obc data bake trailview --box -4.74,56.67,-4.66,56.72 --out /tmp/hills
obc exec node builder/web/tests/browser/trailview/view.mjs --bake /tmp/hills
obc exec node builder/web/tests/browser/trailview/shoot.mjs --bake /tmp/hills --gpu --out /tmp/shots
```

Routing produces an installed graph for a JSON route request. TrailView includes terrain,
features, ground, rules and four seasons of colour. The viewer starts at the centre of the box
and computes stamps locally. Add `--with canopy` for prepared forest and `--with snow` for snow
where covered. Use `--view` with the viewer or
`--views` with the screenshot tool to choose another camera. Omit `--gpu` for slow software rendering.

Before viewing, install the [browser tools](../../builder/web/tests/browser/) and Chromium,
run `obc exec npm run build:wasm --prefix builder/web`, then
`obc exec env -u VITE_PLANNER_CONFIG npm run build:trailview --prefix builder/web`.
Repeat the last command after building against the browser test fixture.

For a retry, pass `--reuse SCENE` and a fresh `--out DIR`. Use the printed path or the `out`
of `--json`. A complete matching scene keeps its path. Otherwise the bake exports to `DIR`.
The [scene contract](../../specs/obc-data-cli.md#trailview-scenes) describes the checks.

Even a tiny box may fetch a whole road extract or a global source. Check `obc data setup`
and `obc data sources --box W,S,E,N` for availability. TrailView needs prepared colour data.

## Run

| Command | Action |
| --- | --- |
| `obc data` | Show each target and what needs attention |
| `obc data update local --region ID --dry-run` | Review a fresh planner preview with map, routing and search |
| `obc data update local --region ID --add device --dry-run` | Review a candidate with both catalogs for publication |
| `obc data update local` | Bake what is stale, keep the rest, switch, in a run that closing the terminal does not stop |
| `obc data update local --region dach --dry-run` | Review the update in a run: fetch what it reads, with progress, and bake nothing. The review says what bakes and why, the cost, and its id; `obc data runs RUN` gives it again |
| `obc data update local --region dach --expect ID` | Repeat the reviewed settings with the approved ID to start |
| `obc data update local --add snow` | Switch on an optional [planner part](../../specs/obc-data-products.md#planner). `--remove snow` switches it off. |
| `obc data update local --source geofabrik-extracts@2026-12-01` | Bake the road data of that day in every area: Geofabrik keeps the days of about the last month and the first of each month |
| `obc data update local --only LAYER` | Bake a layer again after a code change with the same version |
| `obc data update local --refresh trailview --dry-run` | Review an update that also brings TrailView features and ground up to the served roads |
| `obc data update local --refresh terrain --dry-run` | Review an update that also brings the terrain coastline and peak corrections up to the served roads |
| `obc data publish prod` | Review what riders would get from `local`. The owner approves the review ID |
| `obc data publish prod --expect ID` | Publish the approved review to riders; asks, or `--yes` without a terminal. It waits up to 24 h until the follower serves the release |
| `obc data rollback local` | Serve the rollback release again; a second rollback undoes it |
| `obc data source refresh natural-earth` | Move a `digest` source to upstream's newest version |
| `obc data get terrain copernicus-glo-30 --region dach --dry-run` | Review what a bake of the area lacks of these sources: the fetches, then the prepares, in one run that `--expect ID` starts |
| `obc data source prepare ID --dry-run` | Review a prepare; the owner approves its id |
| `obc data source prepare ID --expect ID` | Make a version of a prepared source in the archive; the same command resumes it |
| `obc data source prepare wiki --region europe/dach --languages en,de --dry-run` | Review a DACH version with English and German articles |
| `obc data serve` | Serve `local` to the apps until Ctrl-C |
| `obc data runs RUN --follow` | Observe progress; Ctrl-C ends only the following |
| `obc data runs RUN --stop` | Stop a run: it frees the lock and keeps what it baked |
| `obc data unlock local` | Free the lock of a run that ended without freeing it |
| `obc data unlock --source ID` | Free the lock of a prepared source in the archive |
| `obc data clean` | Review unused store bytes before `--apply` |
| `obc data ui` | Serve the page of this machine at `http://127.0.0.1:8700/` |
| `obc data open HOST` | Open the page of the machine HOST through an SSH tunnel |

An update runs in a process of its own: Ctrl-C ends only the following of its log, and
`obc data runs RUN --stop` stops it. An update that stops keeps what it baked: run it again. The
previous release stays as the rollback of the target. A target takes one update or rollback at a
time: the run holds `lock.json` of the target, and another run refuses to start. A run that fails
or stops frees the lock. A crash or an out-of-memory kill keeps it; on Linux the next run of the same
store takes it over, and elsewhere `obc data unlock TARGET` frees it.

**Bake** opens on local and published coverage and any unfinished local bake. Choose an area
and additions, then **Review local bake**. Review can download inputs. **Start local bake**
changes this computer. **Releases** has the separate publication review and rollback.

An existing release keeps its choices. `--add trailview` includes features, rules, ground and
colour. Complete a partial selection explicitly before adding forest (`--add trailview-canopy`).
A road update can leave terrain and TrailView behind. Their refreshes use served roads.
Preparing national heights is separate and can change routing across the entire region.

**Sources** shows missing inputs and credentials. Review a single source or **Get the N missing**
before starting a get. Stopping a running row stops that whole run. Resume gets a stopped
source again. Use the terminal to prepare a subset of article languages.

The [page README](../../builder/web/src/components/data/README.md) covers the page.

## Serve

`obc data serve` serves `local` on port 8710 of every IPv4 address of the machine; `--port`
serves a second target beside it. It prints the
command that opens each app on `local`: the web planner, the map builder, the simulator and the
Debug iOS app. It runs the routing, search and downloads services of each
planner release and the tile server of `planner/tiles`. At start it builds `planner-service` with
cargo. Prepare Node and the other services once:

```sh
python3 planner/search/setup.py
npm ci --prefix planner/tiles
npm ci --prefix builder/web
npm run build:wasm --prefix builder/web
```

Leave it running while `obc data update local` runs in another terminal. Clients get the new
release when its services answer. A failed release leaves clients on the current release; the
services write the cause to the terminal, and `GET /planner-api/releases/<planner id>/ready`
gives it. A failed release starts again after a minute, then after longer waits, up to 30 minutes.
Serve reads the formats of the services once, at start: start it again after a change of the
format that a service reads.

`obc data serve prod` is the follower on the VPS: [`tools/vps/README.md`](../../tools/vps/README.md).
It gives only the planner API, on `127.0.0.1`.

- Every machine on the local network reaches every file of the target, also `release.json`, and
  the three services. Any web page can read them (CORS `*`).
- The download bundles name the network address that the machine has at start. After a change
  of network, start `obc data serve` again.
- The services read their files from `<store>/serve/local/`. Serve removes it when it starts and
  when it stops; `obc data clean` does not touch it.

## Test

`cargo test -p obc-data --test r2_live -- --ignored` writes the bucket of the `OBC_R2_*` variables
in a throwaway folder `test/<time>-<pid>/`; it skips without them. A plain test run leaves it out.

## Pitfalls

- A raise of the release manifest `FORMAT` (`src/release.rs`) needs the follower of its commit
  first: a publish to `prod` refuses while the follower answers another format. Deploy it with
  `obc data deploy services`; a follower reads its format and the one before.
- A changed producer does not rebuild its layer. Raise the `revision` of the layer in the change
  that changes its output; a reader that needs new data raises its `format`.
- Each step runs in a process of its own. A Rust step shows as `obc-data obc_data_step FUNCTION`
  in `ps`. Add the function of a new Rust step to `host/obc-data-steps/src/functions.rs`: a
  function that is not there fails its step.
- A test binary that runs a Rust step needs a test `obc_data_step` that calls
  `obc_data::engine::child` with its functions. Without that test, the step fails because it did
  not write its output.
- The engine samples the memory of a step, over its process group, and the size of its `TMPDIR`
  once a second. A step that ends within the first second has no `peak_rss_bytes`, and its
  estimate takes 512 MiB. A program that leaves the group (`setsid`) is not counted. A test that
  needs a measured peak runs its step past the first second.
- On a host with `KillUserProcesses=yes` in logind, an SSH logout ends a detached run, unless
  `loginctl enable-linger USER` is set for the user.
