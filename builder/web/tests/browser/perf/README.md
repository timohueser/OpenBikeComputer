# Planner measurement

A run by hand that measures what a rider's browser downloads, how much it works and keeps, and how
long it takes until the screen answers, on repeatable journeys through the Planner, Routes and
Explore. It is no test: nothing passes or fails, and no CI job runs it. The checks that CI runs are
in [`../planner/`](../planner/README.md).

## Run

From `builder/web/tests/browser`, after `npm ci` here and in `builder/web`, and with the bridges
built (`npm run build:wasm` in `builder/web`):

```sh
npm run perf:planner                      # builds the planner as the deploy does, then one sample of every journey
node perf/report.mjs RUN                  # the comparison by phase of a run; RUN is the directory the run printed
```

The first run records the public release (see "The capture"); it needs the public hosts and no
credential. `npm run perf:planner -- OPTIONS` passes options:

| Option | Meaning |
| --- | --- |
| `--only plan,explore` | These journeys only: `visit-planner`, `visit-routes`, `visit-explore`, `plan`, `library`, `explore` |
| `--viewport desktop` | One viewport: `desktop` is 1366×820 at 1×, `phone` is 390×844 at 2× |
| `--line slow` | 2 Mbit/s down, 1 Mbit/s up and a round trip of 150 ms, in place of the loopback line |
| `--samples 5` | That many samples of each journey |
| `--delay route=800,pictures=2000` | A family answers that many ms late, as a slow service would |
| `--builds base=DIR,head=DIR` | Two builds in one run, in alternating order |
| `--keep` | Keeps the Chromium trace of each journey, and a picture of a journey that stopped |
| `--out DIR` | The directory of `run.json`; else a new one under `.artifacts/web-builder/planner-perf/runs/` |

A sample of every journey at both viewports takes minutes, and the slow line several times that:
a cold load of megabytes takes its seconds at 2 Mbit/s. The run prints its time. Bytes, requests,
cache hits and DOM size repeat between samples of most phases, so one sample answers them. They do
not where the app moves the camera by its own timing: a flight to a card or to a new route asks for
the tiles of the zooms it passes. Two identical builds differ in the time of a phase by some tenths
of a second. A timing question takes one journey, one viewport and five samples of two builds:

```sh
npx vite build --mode planner --outDir dist/base      # in builder/web of the checkout of the base
node perf/run.mjs --builds base=BASE/builder/web/dist/base,head=../../dist/perf --only library --viewport desktop --samples 5
```

`node perf/report.mjs RUN` then prints each figure as `base → head`, and for the time to the last
frame the difference of each pair. `node perf/report.mjs BASE_RUN HEAD_RUN` compares two runs of one
build each; it refuses runs of two releases or two lines. `--families` lists the families of every
phase.

## How it works

| File | What |
| --- | --- |
| `origin.mjs` | The delivery origin: one HTTP/2 server on loopback for every host the planner calls. |
| `measure.mjs` | One journey in a fresh browser, in phases. |
| `trace.mjs` | Reads the Chromium trace of a journey. |
| `families.mjs` | The resource family of a request, and its tile. |
| `journeys.mjs` | The journeys. A new one is a function and a row of `JOURNEYS`. |
| `run.mjs`, `report.mjs` | The run and its report. |

Chromium resolves every host name to the origin and trusts its key, so the page keeps the addresses,
origins and cache keys of production, and nothing leaves the browser another way. The origin serves a
build at `https://openbikecomputer.com/plan/LABEL/` with Brotli and the cache headers of the site's
host, and answers every other address from the capture. Its log is the count of what was delivered:
a cache hit of the browser never reaches it, and a request of a worker reaches it once. A request
that the browser gave up is `aborted`, with the bytes that were already written.

Each journey has a browser of its own, so no cache and no storage passes between samples or
builds. A phase starts from a still screen and a quiet line and ends at the next ones. The report
takes its figures from three places:

- the origin log: bytes and HTTP requests by family, logical tiles (the distinct `z/x/y` of a
  family; `unknown` for a family that is read by range), answers `304`, aborts, retries (the same
  request after a 429, a 503, a failure or an abort) and duplicates (the same request after a full
  answer);
- the Chromium trace: the requests as the page saw them (cache hits, the thread), scripts, layout
  and paint of the main thread, tasks of 50 ms and more, the time of the workers, main frames in an
  idle second, and a memory dump after a garbage collection at the end of each phase;
- the screencast: the frames that changed on the screen, with their times.

"First frame" after an input is the first frame that differs from the still screen before it,
anywhere, or inside a named rectangle (the map, the list). "Complete" is the last such frame of the
phase. Both count from the time stamp of the browser's own input event. They are approximations:
the screencast delivers a frame when the screen changed, and headless Chromium draws on the CPU.
The journey `explore` opens one card as it is and one with pictures and facts two seconds late: the
first frame must not move, and the last one must move by the delay. A run where they do not is not
to be trusted.

## The capture

The data is the public planner release, recorded: when the origin has no answer for a request, it
fetches it once from the real host and stores the body as it came over the wire, compressed, with
its status and caching headers, under `.artifacts/web-builder/planner-perf/capture/`. A question to
the router or the search is keyed by its body with each number rounded to 10 m. A sample in which
an answer was fetched is a priming sample: the run discards it and takes it again.

One capture is one release. The recorded catalogue names it; when the live catalogue names another,
the run stops and says so. `OBC_PERF_OFFLINE=1` replays without any fetch, and a request that is
not in the capture is then a failure of the sample. To record a new release, move the capture away.

## Gotchas

- Headless Chromium on a machine without a GPU draws with SwiftShader. Its frame times say nothing
  about a phone or a laptop, so no check may gate on them. "GPU asked" in the report is what the
  page asked the GPU process for, not a measurement of a graphics card.
- The origin counts HTTP requests. It cannot count the invocations of the tile Worker or the reads
  of its storage: the report prints them as unknown.
- A focused field blinks its caret. The run hides it from the picture, but its two main frames each
  second stay in "main frames in the idle second".
- On loopback an answer is written before the page can give it up, so the origin counts it as
  delivered in full. The report names the requests that the page gave up, from the trace.
- A replayed answer of the router or the search comes at once. The wait for a service in a phase is
  the line's, never the service's: use `--delay` to see what a slow service does to the screen.
- The slow line adds one round trip before each answer and two more before the first answer of a
  connection. The certificate of the origin names no host, so Chromium opens a connection for each
  host; the live hosts may share one. Loopback is HTTP/2, never HTTP/3.
- The browser fetches the page and the script of a worker outside the page, so the trace of the page
  lacks them. The report names them in its trace check; the origin log has them.
- Recording fetches with Node. Behind a proxy, Node follows `HTTPS_PROXY` only with
  `NODE_USE_ENV_PROXY=1`. A machine that cannot reach the public hosts replays a capture that
  another one recorded.
- The build under measurement comes from `vite build --mode planner --outDir dist/perf`, with no
  test config. `npm run test:planner` builds another one into `dist/planner`.
