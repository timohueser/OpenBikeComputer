# Home views

`home-views.mjs` renders the views of `home-views.json` with the TrailView still function, uploads
them as one set, and makes a set the live set. [specs/home-views.md](../../../../../specs/home-views.md)
has the keys, the manifest and the times of the images. Run the commands from
`builder/web/tests/browser`.

## The list

[`builder/web/src/lib/trailview/home-views.json`](../../../src/lib/trailview/home-views.json) is `{date, views}`.
A view is `{id, name, region, view, elevation?, night?}`. The compass follows the camera heading.

| Field | Value |
| --- | --- |
| `date` | The date of the set. Use the 15th of the middle month of the season. |
| `id` | Lowercase letters, digits and hyphens: the folder of the images |
| `view` | The address that Ctrl+C copies in the TrailView page; the list keeps the part from the `?`. Its date and time are not used. |
| `elevation` | Add `{metres, source}` for a named summit or pass with a published elevation. Use an HTTPS link to the source. Never use the camera altitude. |
| `night` | `true` adds an image at 23:00. Use it only where lights show. |

## Steps

1. Build the page against production: `npm run build:trailview --prefix ../..`. For a local
   release, start `obc data serve local` and set its `VITE_PLANNER_CATALOG` for the build.
2. Open the page, find a viewpoint, press Ctrl+C, and add the address to the list.
3. Look at the previews, 640 × 360, in `.artifacts/home-views/preview/<date>/`:
   `node trailview/home-views.mjs render --preview --gpu`.
4. Render the set, 2560 × 1440, in `.artifacts/home-views/<date>/`:
   `node trailview/home-views.mjs render --gpu`. It prints the seconds of each image.
5. Upload the set: `node trailview/home-views.mjs upload`. It prints the set id.
6. Approve the set id, then make the set live: `node trailview/home-views.mjs switch SET`.
   `curl -sI https://maps.openbikecomputer.com/home-views/manifest.json` answers 200.
   `switch` with the id of the previous set goes back.
7. Delete the set before the previous one:
   `obc data r2 delete --prefix home-views/SET/ --reason "an older home view set"`.

For a new season, change `date`, then do steps 4 to 7.

## Options of render

| Option | Effect |
| --- | --- |
| `--view ID` | Only this view |
| `--out DIR` | Another folder than `.artifacts/home-views` |
| `--list FILE` | Another list than `home-views.json` |
| `--gpu` | The GPU of the machine. Without it, SwiftShader draws for minutes. |
| `--fixture` | The tiles of the test fixture: build the page with `npm run pretest:trailview` |

## Pitfalls

- `render` skips a view whose images exist and whose `view.json` has the same `view`, `night` and
  release. A changed view or a new release renders all its images again. `--fixture` writes the
  release `fixture`; `upload` takes only images of the active production release.
- `npm run test:trailview` builds the page against the fixture. Build it again for production
  before you render.
- After a failed tile, `render` waits one minute and tries the image one more time: the tile host
  answers 429 to too many requests. After a second failure it stops; the next run starts at that
  view.
- `upload` and `switch` call `obc data r2`, which needs `OBC_R2_*`. An image key is never replaced,
  so a changed image gives a new set id. `switch` checks the images in the bucket, because the
  public host keeps a deleted image in its cache for a year.

# Route pictures

`route-pictures.mjs` renders the cover of each route of the route catalog with the TrailView still
function, uploads the covers and the set that names them, and makes a set the live set.
[specs/route-pictures.md](../../../../../specs/route-pictures.md) has the keys, the files and the
key of a cover. Run the commands from `builder/web/tests/browser`.

For each camera change, compare the same routes in the same light at row, card and detail sizes.
Include short loops by a lake, in forest and over a summit (Lungerersee, Brennwald, Pazolastock),
a flat river path, a valley and a high pass (Emmenuferweg, Talboden Bike, Gottardo Bike), and
multi-day trips. For the latter, pass joined stages to `coverView` as one line, as the library
does, for example the three stages of Herzschlaufe Napf or Gletsch–Meiringen–Sarnen–Zug.
Check the full frame and both ends of each line as well as how the terrain reads at thumbnail size.

## Steps of the first run

1. Build the still page for production: `npm run build:trailview --prefix ../..`. `npm run
   test:trailview` builds it for the fixture, so build it again after each test run. `render`
   refuses a page of another release than production.
2. Run the test of one fixture route on the GPU:
   `npm run test:trailview -- --trace off route-pictures.test.js` with `OBC_TRAILVIEW_GPU=1`. It
   passes with no test skipped. Then build the page again (step 1).
3. Measure a sample: `node trailview/route-pictures.mjs render --gpu --sample 30`. It prints the
   time and the size of each cover and of all routes.
4. Render all routes in `.artifacts/route-pictures/`: `node trailview/route-pictures.mjs render --gpu`.
   It writes the covers, their row images and the set. Then upload:
   `node trailview/route-pictures.mjs upload`. It prints the set id. Approve the set id, then make the set live:
   `node trailview/route-pictures.mjs switch SET`.
   `curl -sI https://maps.openbikecomputer.com/route-pictures/manifest.json` answers 200.
   `switch` with the id of the previous set goes back.

## After a production data update

```sh
# One minute after the update, as the public host keeps the catalog for up to 60 s. The first line
# must name the new release. Keep the live set id that it prints, for a rollback. --without takes the
# list of the last run, from its pull request or issue.
node trailview/route-pictures.mjs check --without=ID,ID
# When check exits with 1: build the page (step 1), then:
node trailview/route-pictures.mjs render --gpu --out DIR
# --without=ID for each route that fails on each run, has no view or has a faulty cover (a cover
# that the owner rejects); the pull request or the issue gives the reason. upload prints the set id.
node trailview/route-pictures.mjs upload --out DIR --without=ID,ID
# Show the new covers to the owner. Switch only a set id that the owner approved.
node trailview/route-pictures.mjs switch SET
# One minute after switch, as the public host keeps the manifest for up to 60 s. Then check prints
# the new set id, and marks the routes of --without as left out.
node trailview/route-pictures.mjs check --without=ID,ID
# No production data update between render and switch. After a data rollback, switch back to the
# live set id that the first check printed.
```

Before a run, the output folder holds the points file, the full image and the row image of each
route that keeps its cover. A folder without them renders those routes again with the camera from
the bucket and sends nothing new. Copy the folder with `cp -a`, so that each row image stays newer
than its full image.

## Other commands

| Command | Effect |
| --- | --- |
| `row [--out DIR]` | Makes each missing or older row image, with no render or network. A broken image gives exit code 1. |
| `check [--without=ID,ID]` | Prints the production release, the live set id and each route of the release with no cover in the live set, from public files only. A route of `--without` is printed and counted, with the mark `(left out)`. Exit code 1 when a route with no cover is not in `--without`. |

## Options of render

| Option | Effect |
| --- | --- |
| `--sample N` | Only N routes, spread over the catalog |
| `--only=ID,ID` | Only these record IDs. A list that starts with a negative ID needs the `=` form: `--only=-ID`, `--without=-ID`. |
| `--out DIR` | Another folder than `.artifacts/route-pictures` |
| `--gpu` | The GPU of the machine. Without it, SwiftShader draws for minutes. |
| `--fixture` | The routes of `fixture/routes.json` and the tiles of the test fixture, for the test: build the page with `npm run pretest:trailview` |

## Pitfalls

- A route that fails gets no file. `render` goes on with the next route, names each failed route
  with its reason at the end, and exits with 1. The next run tries it again. After 5 failures in a
  row it renders a route with a cover again, and stops if that fails too: the host or the GPU is down.
- `render` skips a route whose cover or `.none` mark exists for its key. A change of the size, the
  camera rule or its light in the script changes `look` and so each key: all routes render again.
- `upload` takes the routes of the active production release, and refuses while one of them has no
  cover and no `.none` mark, or a cover has a missing or older row image. It sends only the files that are not in
  the bucket. After a 429 of the host it waits one minute, at most 5 times for a file.
- `upload` and `switch` call `obc data r2`, which needs `OBC_R2_*`. `switch` checks the covers in
  the bucket, because the public host keeps a deleted file in its cache for a year.

# Startup request budget

From `builder/web/tests/browser`, run `npm run test:trailview -- --grep-invert @gpu`.
`trailview-requests.test.js` starts the shipped page in a fresh browser context on SwiftShader.
It counts HTTP requests per host from navigation through the first frame with drawn terrain.
The page comes from loopback. Playwright serves a format 2 catalogue, block indexes and PMTiles
ranges on `maps.test` from the Engelberg terrain and feature tiles. Other hosts fail the test.

To recalibrate after an intentional change, record three cold starts on the same build.
Keep the build, measurements and per-host limits together in `request-budget.json`.
