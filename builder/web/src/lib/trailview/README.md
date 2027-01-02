# TrailView

The 3D view of the planner: TypeScript, raw WebGPU and WGSL, no framework. The page is
`builder/web/trailview.html`. The terrain streams with LOD from terrain packs at zooms 0
to 13. The ground comes from the TrailView layers of
the release ([specs/trailview-tiles.md](../../../../../specs/trailview-tiles.md)) and the planner's
snow tiles.

## Build and run

From `builder/web`, against a local release:

```sh
obc data serve local                                    # prints VITE_PLANNER_CATALOG
VITE_PLANNER_CATALOG=URL npm run dev -- --mode trailview   # open /trailview.html
npm run build:trailview                                 # dist/trailview
```

The page reads the `active` entry of the planner catalogue, or `VITE_PLANNER_CONFIG`. The ground
needs `trailview_rules` and the `trailview-*` archives in `layers` of the entry; without them it is
the palette of the `world` region.

## Layout

| Path | Holds |
| --- | --- |
| `engine.ts` | The frame loop, the view, `prepare()`, `waitForIdle()`, `nearReady()`, `eyeReady()`, `capture()`, `destroy()`, the recovery from a lost device |
| `still.ts` | `still()`: one view to an image and, for a line, the place of each point in the image and whether it is visible, with an engine of its own that ends after it |
| `still-view.ts` | The view of a cover from the route and the terrain tiles (`coverView()`, `chooseView()`): a low view for local routes, a wider overview for long trips |
| `budget.ts` | The tiers and the budget of each: the pools, the loads in flight, the frame rate, the byte caps of the caches, the plan workers and the stamp workers |
| `pacer.ts` | The display frames that draw at a rate. Headless Chromium runs at 60 Hz, so flights and shots draw each display frame |
| `motion.ts` | A moving view draws in one frame of three, in more where frames are long or the move is fast, from a pose ahead of the one that the canvas shows. Only `render()` knows both: the rest of the engine sees the pose of the picture |
| `frame/` | The local metric frame, the walk and fly camera, the input |
| `gpu/` | The device, its pools and shared layouts, the GPU time per pass, the WGSL `// #include`; `canRenderStills()` (`adapter.ts`): false with no GPU or a software renderer |
| `stream/` | The stored terrain and its decode worker, the feature codec, the ground layers and the worker that builds their pages |
| `terrain/` | The LOD rules and the node selection, the page pools, `drawn-height.wgsl`, the mesh (`drawn-mesh.wgsl`), the page compute, the probe; the stamp pass (`stamp.wgsl`), which shapes and paints the pages from the records of the cells (`model.ts`, `model.wgsl`) and stamps the water and the structures (`stamp-core.wgsl`), and its workers that bin the feature tiles (`bins.ts`); the lines' shapes that the models at points and the street lamps read (`town.ts`, `corners.ts`, `approaches.ts`); the feature mask (`features.wgsl`), the water meshes (`water-mesh.ts`, `water.wgsl`) and the water's look (`water-look.wgsl`), with the mirror image of the land from the last frame's picture, whose outline past the picture's edge is the terrain's horizon, and a lake's shore from the depth of the water over its bed, the invariant audit (`audit.wgsl`); the relief of steep rock: its erosion and its smoothed walls (`relief.wgsl`); the colour of the terrain once per pixel, from a picture of each pixel's node and the frame's depth (`once.wgsl`) |
| `structures/` | The bridges (`bridges.ts`), tunnels and their portals (`tunnels.ts`) and parts (`parts.ts`), galleries (`galleries.ts`) and the masts, contact wires and platforms of the tracks (`rails.ts`) as flat faces in vertex colours: one mesh per node from its feature tile, made in the stamp worker (`node.ts`, `mesh.ts`, the stations along a line: `stations.ts`), the anchored meshes of the kinds, whose vertices hang from anchors on the drawn surface (`anchored.ts`); their pools, the heights of the anchors and the draw (`structures.ts`, `structures.wgsl`) |
| `roads/` | The looks of the ways (`looks.wgsl`, `track-looks.wgsl`, `details.wgsl`, `look-codes.wgsl`; [guide](../../../../../docs/content/software/trailview-roads.md)); the ways' cores, which the models at points keep out of and the street lamps stand beside (`cores.ts`, `section.ts`, `decks.ts`, `lamps.ts`, `band.wgsl`) |
| `kinds/` | One module per kind of `data/trailview/kinds.json`, found by its file name (`index.ts`), with the models that it stands on the surface; the shared handlers (`kind.ts`): a line structure on the surface, models at points. The instances draw the models of the kinds' points (`structures/kind-points.ts`). A kind's `near` meshes and points draw only within about 2 km, where a node of level 17 draws; a kind names its models, never their numbers |
| `ground/` | The ground pages, `look.wgsl` (the ground shading of the prototype), the road paint (`roads.wgsl`), the rows of the material fields (`fields.wgsl`), the rules packing and the per-page compute |
| `structures/` | The houses: a worker makes a record per building of each zoom 14 quarter of the zoom 13 feature tiles (`house-records.ts`); `houses.wgsl` fits each to the drawn surface with a basement, culls it, picks its level of detail and draws it from a template, and lights its windows at night |
| `models/` | The house templates: the prototype's buildings as faces whose coordinates name slots that `houses.wgsl` fills per house; the prototype's trees and plants without three.js (`shape.ts`, `trees.ts`, `trees/`, `plant-shape.ts`, `plants/`); the models of flat faces of the kinds and the dressing (`flat.ts`, lifts, landmarks, rocks, crosses); the modelling kit of the soft low-poly style (`sculpt.ts`), the herd animals, one file per breed (`animals.ts`, `animals/`), and the smooth cars and the rider of a ride (`cars.ts`, `rider.ts`) with a kit of their own (`skin.ts`): code makes them when a ride begins, so they have no file. The build writes the fixed models as files (`bake.ts`, [contract](../../../../../specs/trailview-models.md)) |
| `instances/` | Instances on the drawn surface: producers emit them (`emit.wgsl`), one indirect draw per model and tier (`sort.wgsl`, `draw.wgsl`), a tree's phase models and crown colours, impostors, culling by the last frame's depth (`hiz.wgsl`), point pools of kinds (`points.ts`) |
| `vegetation/` | Each tree's phase on the date (`phenology.ts`); the tree models of the phases, shared by the forest, the shrubs and the plantings (`tree-models.ts`); the canopy tiles about the eye (`canopy.ts`) and the forest placed from them each frame (`forest.wgsl`); the ground plants and shrubs about the eye (`plants.wgsl`); the clearing that moves with the eye (`clearing.wgsl`); the plants of the materials planted in rows, on the rows of the material fields (`rows.wgsl`, `ground/fields.wgsl`) |
| `dressing/` | The herds of the packs on the materials that they graze, rocks on rough and rocky ground, and loose stones near the eye on ground with a stones share, placed each frame (`dressing.wgsl`); the `showroom` address option, which stands a row of animals or tree tiers before the eye for the model review; the rocks' density and placement, which the ground also paints past their instances (`rocks.wgsl`) |
| `rock/` | The rock's habits (`habits.ts`) and the rock picture, which the device makes once (`picture.ts`, `picture-make.wgsl`): the look of bare and steep ground reads a layer per habit (`picture.wgsl`) |
| `light/` | The light keys and weather presets, the look at the eye, `shade.wgsl` (toon bands, haze, `finish()`), the sky with the moon, the stars and the Milky Way, and a solar eclipse where the moon covers the sun (`celestial.ts`, `eclipse.ts`, `night.ts`; `tools/trailview/sky.py` makes `milkyway.webp`, `stars.bin` and `moon.webp`), the object shadow maps near and far from the eye (`shadow.ts`) |
| `resolve/` | The render targets, the jitter, TAA and `finish()`; the pass that shows the last picture from a moved camera (`show.wgsl`) |
| `plan/` | The ground plan ([guide](../../../../../docs/content/software/trailview-roads.md)): the cells' inputs (`inputs.ts`), the build in the bridge of [`builder/ground-plan-wasm`](../../../../ground-plan-wasm/README.md), one copy per page (`bridge.ts`, `plan-worker.ts`, `pkg/`); the meshes near the eye, their corners and the cells that they own (`pieces.ts`, `mesh.ts`, `piece.wgsl`, `corners.wgsl`, `cells.wgsl`), the details of tracks and steps (`details.ts`, `details.wgsl`); the debug draw over the canvas (`plan.ts`, `debug.ts`, `draw.ts`, `debug.wgsl`) |
| `rules/` | The regions of `rules.json`, resolved |
| `ride/` | A ride on a smart trainer along a route, on the page `src/pages/Trainer.svelte` with the panels of `src/components/ride/`: what the page reads of the route (`plan.ts`), the physics (`ride.ts`), the sensors over Web Bluetooth (`sensors.ts`), the workouts and how they fit the rider's time (`workouts.ts`), the rider's way through one (`intervals.ts`), the rider ahead who sets its pace (`leader.ts`), the rider's side of the road and the streets about it, from the feature tiles in a worker (`roads.ts`, `roads-ahead.ts`), a few cars (`traffic.ts`), the cars and the rider ahead as the engine's `guest` (`company.ts`), and the session that sets the view of each frame, runs the clock of the water, holds the frame rate and the pixels low for a battery, and keeps the ride (`session.svelte.ts`) in a library apart from the real rides, with a copy of each route that was ridden (`indoor.ts`) |
| `view.ts` | The view in the address |
| `hud.ts` | The HUD |

## The address

| Parameter | Value |
| --- | --- |
| `lat`, `lon` | The eye, in degrees |
| `heading`, `pitch` | Degrees: heading clockwise from true north, pitch up |
| `eye` | Walk: metres above the surface, 1.6 by default. A fresh view on a bridge starts on the deck. Walking in from below keeps the lower level. |
| `alt` | Fly: metres above sea level, at most 100 000 |
| `date`, `time` | `YYYY-MM-DD` and `HH:MM` or `HH:MM:SS`, the wall clock in Europe/Zurich |
| `weather` | `sunny`, `cloudy` or `rainy` |
| `debug` | `normals`, `lod`, `cracks` (red clear colour), `surface` (red where drawnHeight leaves the mesh by 5 cm), the ground codes `material`, `lithology`, `region`, `snow` (white where snow lies on the date), `albedo` (the ground colour without light), `mask` (the features of the mask, flat, as `mask_view` in `terrain.wgsl` colours them), or `owned` (the meshes green, the terrain red, blue where a mesh owns the point) |
| `scale` | The render scale per axis, 0.25 to 0.75 (default 0.7); debug views draw at 1, with the nodes of the scale |
| `tier` | `phone` uses smaller pools and caches, fewer loads in flight, one plan worker, one stamp worker and 30 fps (`budget.ts`). Otherwise `desktop`. The planner chooses `phone` for a coarse primary pointer or at most 4 GiB of reported RAM when opening the view. |
| `plan` | `faces` draws the plan over the view in the debug tool's colours (default `off`) |
| `names` | Standalone peaks and passes. `point` (default) names one on hover or tap. `rest` also labels prominent peaks and passes when the camera stops. `off` hides them. |
| `poi` | Standalone points of interest. `point` styles nearby huts, hotels and restaurants at rest. Point at a building or lift to identify it, click for details. `off` (default) restores the regional house styles. |
| `places` | Standalone towns and lakes. `rest` (default) shows names that fit when the camera stops. `off` hides them. |
| `finest` | The finest terrain level, 16 to 18, as a lower quality caps it. Read once |
| `still` | No engine starts. A headless script calls `window.trailviewStill.still(job, options)`, `coverView(line, when)`, `canRenderStills(options)`, `view(search)`, the view of a query string, and reads `release`, the id of the release; `still.test.js` and `home-views.mjs` show how |

The HUD lists the keys; Ctrl+C and Ctrl+V copy and paste the view as an address.

## Shots and flights

From `builder/web/tests/browser`:

```sh
npm run pretest:trailview                  # the page against the fixture
node trailview/shoot.mjs [--views FILE] [--out DIR] [--width PX] [--height PX] [--tiles FILE] [--ground DIR] [--colour V] [--features DIR] [--hud] [--gpu] [--audit] [--pages N] [--query Q]
node trailview/shoot.mjs --gpu --views trailview/road-views.json --width 1920 --height 960  # these views need this size: the default is 1280 × 800
node trailview/flight.mjs --gpu [--flights FILE] [--tiles FILE] [--ground DIR] [--colour V] [--features DIR] [--cracks N] [--audit N] [--resolve MS] [--query Q]
flock /tmp/trailview-gpu.lock node trailview/shoot.mjs --gpu --views trailview/road-views-top.json --width 1920 --height 960 --query 'plan=faces'  # Q is appended to each view
node trailview/skyline.mjs [--tiles FILE] [--gpu]
trailview/box.sh [view | flight ARGS]       # bake the Engelberg box without obc data; open it; time it
node trailview/network.mjs [--view V] [--mbit 25] [--rtt 40] [--web DIR]  # a cold view of the bake on a shaped link
node trailview/stamps.mjs serve [--host IP] [--box] [--open]  # the stamps bench: a cold view with the baked stamps and without
npm run test:trailview                     # every browser test; CI adds -- --grep-invert @gpu
OBC_TRAILVIEW_GPU=1 flock /tmp/trailview-gpu.lock npm run test:trailview -- --grep @gpu  # @gpu tests on the GPU
(cd ../.. && npx vite-node scripts/road-census.ts .artifacts/census)  # the census's water samples
flock /tmp/trailview-gpu.lock node trailview/census.mjs --gpu ../../.artifacts/census --ground DIR  # plants-in-water
```

The census counts `plants-in-water` over the fixture, 70 m inside its bounds: the samples where `kept_off` lets a
plant stand at a point of a stream's or river's ribbon, a lake or a river area, on a 0.5 m grid. It prints
`{"count":…,"samples":…,"places":…}`; a place is a 10 m square with 2 or more samples.

`shoot.mjs` writes one PNG per view after `waitForIdle()`, `--pages` views at once (3 with `--gpu`,
else 1); lines come as views finish. Two runs can differ in a few pixels by a few levels: compare
their difference. `flight.mjs` prints the GPU time per pass, the CPU selection time, and
the nodes, triangles and pages of each flight of `flights.json`. The `ground` pass runs only when ground pages
arrive: read its `amortized` time. The terrain's own passes are `under`, `seen`, `mark` and `once`; a debug view
and the frames before those compile draw it in one `terrain` pass instead. `--gpu` draws 2560 × 1600 pixels with exact timestamps. With
`--resolve MS`, a flight whose `resolve` median drifts prints `valid: false`. `zoom-out` always reads
invalid: its pass is too small to hold the clock, so only walk and drive count. With `--tiles` or
`--features`, build the page with a config whose `bounds` are its box. `--cracks 10` counts the red
pixels of every tenth frame with `debug=cracks`; such a flight looks down on known terrain only, as
`cracks.json` does.

`--ground DIR` serves the bakes of `tools/trailview` and `tools/planner_snow.py` as archives:
`DIR/rules.json`, `DIR/{ground,trailview-canopy}.pmtiles`, `DIR/snow.pmtiles` and
`DIR/colour/<variant>/{q1,q2,q3,q4}.pmtiles`; `--colour` picks the variant (`webp-12`). Build
the page with a config whose `layers` name `https://tiles.test/<name>.pmtiles` and whose
`trailview_rules` is `https://tiles.test/trailview/rules.json`.

`stamps.mjs serve` bakes the stamps layer of its feature tiles with the bake's stamp program and prints its time and
bytes per tile. It serves the page through the shaped link of `network.mjs` (25 Mbit/s, 40 ms). Its bench page,
`stamps.html` (`?tier=phone`, `?runs=N`), loads the view cold with the layer and without it in ABBA order, drives the
1,200 views of `valley-drive`, and prints in the terminal when each view was complete and how long the stamp workers
worked. A browser trusts `/cert.cer` once; `--open` runs Playwright's Chromium, which needs no trust. The fixture's
coarse feature tiles hold only its box, so it understates the far field; `--box` serves the bake of `box.sh`.

`skyline.mjs` draws each photograph of `peak-view-photos` and prints the RMS of the drawn skyline
against the photograph's, per quarter-degree column. It exits 1 past an `rms_limit_deg`.

## Test

```sh
npx vitest run src/lib/trailview
npm run check
npm run check:wgsl          # cargo install naga-cli --version 30.0.1 --locked
```

`check:wgsl` composes each file with its `// #include NAME` lines, as `gpu/wgsl.ts` does.

## The fixture

`tests/browser/trailview/fixture/` holds the planner terrain of a box at Engelberg, its feature
tiles and its config. `box.sh` made the terrain. To bake the features on it, from GLO-30
square N46 E008 in DIR, with `make-fixture.py` as FIX:

```sh
osmium extract -b 8.34961,46.73986,8.48145,46.83013 switzerland.osm.pbf -o osm.pbf
cargo run --release --locked -p obc-dem --features terrain-rgb --bin planner-dem -- \
  --dem DIR --bounds 8.37,46.765,8.46,46.83 --output terrain.mbtiles
uv run --locked --group planner-maps python FIX overlay terrain.mbtiles
cargo run --release --locked -p obc-trailview-features --bin trailview-features -- --osm osm.pbf \
  --terrain terrain.mbtiles --bounds 8.37,46.765,8.46,46.83 --output features.pmtiles
uv run --locked --group planner-maps python FIX features features.pmtiles
```

## Pitfalls

- SwiftShader times are not GPU times. Measure on a GPU.
- Outside the debug views, the terrain colours each pixel once, in a full-screen pass after its nodes (`once.wgsl`). What
  hides much ground draws before the nodes (`under`), or the ground under it is coloured for nothing.
- A GPU lowers its clock when a frame has time to spare, so a pass measures long;
  `flight.mjs --gpu` keeps the clock high.
- Tag a browser test that draws for minutes on SwiftShader `{ tag: '@gpu' }`: pull requests skip
  it; `web.trailview-gpu` runs it on a GPU.
- Headless Chromium on Linux with no GPU shows a WebGPU canvas only with
  `--use-vulkan=swiftshader` (`SWIFTSHADER` in `harness.js`). Else the device is lost: "A valid
  external Instance reference no longer exists".
- Chrome rounds timestamps to 100 µs unless it runs with `--enable-webgpu-developer-features`.
- `OBC_CHROMIUM` names a Chromium for the scripts and the smoke when Playwright's own is absent.
- `OBC_BROWSER_WS` names a Playwright browser server for the scripts.
- Vitest needs the generated WASM: `npm run build:wasm`.
- No shader uses NaN: compilers may assume that there is none. An unknown height is `NONE`.
- Surfaces write linear light; the resolve calls `finish()`. Pixel sizes (`dpdx`, minimum widths)
  multiply by `look.screen.z`.
- A still view shows the mean of 16 jittered frames; only new pages, nodes or extras restart them.
- While the view moves on a desktop, only one frame of three draws (`reuse` in `engine.ts`). `trailView.reuse = false`
  draws each one: set it before you time a frame, as `flight.mjs` does. What changes with no move of the camera shows with the
  next picture, so a page whose scene moves by itself runs below `SHOWN_RATE`, as a ride does.
- Debug colours lose bits in the `rg11b10ufloat` frame (2–4/255 near 1).
- A finer node meets a coarser one only on the LOD plateau: keep `lod` of `budget.ts`
  (`lod.test.ts`).
- The page pools have a fixed size. A view that wants more pages lowers `quality` in the HUD.
- Never let a synthesis read a stamped page: a stored page keeps its raw layer and draws a copy.
- The ground pool has a fixed size too: the farthest pages past it draw from their cover, two levels
  coarser (`short` in the HUD).
- A new date builds every ground page again (the rules, the Sentinel-2 quarters and the snow are
  part of a page) and loads most tile bodies again: a view's bodies exceed their cache (`caps.groundBodies`).
- Mountain shadows need the `trailview-ground` layer.
- `eyeMissing` of the pages counts visible nodes only, so a view whose near nodes are all culled
  counts as ready.
- What `gpu.once` makes lives as long as the device, past the engine that asked first: make it from
  the device, never through an engine's scope. Each test page starts one engine, so only two stills
  in a row on one page show such a fault.
- To find the draw that makes a frame slower, cut whole draws from the console (`window.trailView`,
  a draw set to `() => {}`) in two builds and time them in turn. After each replacement, move the camera to
  restart the 16-frame sequence. Repeat the same movement in both builds. A uniform switch
  still runs the draw.
- The ground noise is in frame metres about the first view: far from it, float32 coarsens its
  finest grains, and a view that starts elsewhere draws other grains. Compare shots of one first
  view.
- `eye` is a height above the surface. To compare two camera positions, compare the camera's
  altitude and the sequence of probe and floor heights, not `eye` and the idle terrain.
- The stamp worker makes the camera floor apart from the packed mesh. To check a late bridge in
  the planner, hold its level-15 archive response, keep the cover on, and measure the eye from
  the first partly visible frame.
- The engine's request count covers the terrain pages, the ground and the forest, not the
  feature tiles: count the matching PMTiles ranges.
- Check a deck's coverage apart from the terrain's cracks: ground or water under a deck can cover
  the pixels that it drops. `debug=owned` hides the fallback structures.
- The ground guard rails and delineators are the last two runs of the storey mesh. When one
  survives a tunnel cut, check its triangle range and the near-cell draw before the clearance
  boxes; the shadow caster draws by another path.
- The eye can settle before the buildings draw: a label depth image taken then would put a roof
  pick on the ground behind the building.
- iOS ends a web page that reaches 1,536 MiB, GPU memory included, and TrailView in a town comes near
  it. JavaScriptCore lets a heap grow to about twice its live data, so what a worker keeps counts
  double. Do not ask a small typed array for its `buffer`: that alone makes it an `ArrayBuffer`, which
  holds more than its numbers. WebKit on an iPhone copies a WebAssembly memory whole each time it grows.
- WebKit compiles GPU pipelines one after the other and answers only once its queue is empty, and a
  draw call that waits some 30 s behind them is lost, which ends the page. So `gpu/device.ts` asks for
  one at a time.

## The still function

A page that does not show the 3-D view can still use one image of it: the cover of a route or a ride, or a home view. `still()` in [`still.ts`](still.ts) starts an engine of its own on a canvas that the page does not show. It waits until the view is complete, takes the image, and ends the engine. The image is WebP, or JPEG in a browser that cannot encode WebP. The still also gives the credits of the release and of the layers that the engine opened for the view, so that a page shows them with the image.

The script `home-views.mjs` in `builder/web/tests/browser/trailview/` renders the home views with the still function on a GPU of the owner, and uploads them as one set ([specs/home-views.md](../../../../../specs/home-views.md)).

The script `route-pictures.mjs` beside it renders the cover of each route of the route catalog in the same way, with `coverView()` and the still function. It writes the image and the place of each point of the route's line, and makes a row image of half the size of each image for the list rows. The key of a cover comes from the line, the size and the camera rule, not from the month of the image, so a new planner release needs a render only of the routes whose line changed ([specs/route-pictures.md](../../../../../specs/route-pictures.md)). Its command `check` reads only public files and names each route of the production release that has no cover in the live set, for example a route whose line changed or a new record.

For a line that the caller gives, the still also gives the place of each point in the image, its distance from the eye, and whether it is visible. The engine puts each point on its drawn terrain. A point is hidden only when the drawn terrain rises above the line of sight from the eye to the point: the engine reads the terrain height on that line, in steps that grow with the distance from the eye. Trees, houses, bridges and water do not hide a point. So a page draws the line on the image with no depth image and no camera values.

`coverView()` in [`still-view.ts`](still-view.ts) chooses the view of a cover before the render, from at most four terrain tiles of the release. For each heading away from the sun, it fits the route and finds the lowest tilt that keeps the ends and at least 90 % of the samples in sight over the terrain. A short loop gets room above the line for the landscape and a preference for a low angle. As the route spans more ground these preferences fade, until at 30 km across the longest line on screen wins.

For a signed or planned route, `still()` with `sideLight` keeps the camera but can use afternoon light when the morning sun behind it hides the relief. Recorded rides keep the time at the middle of the ride.

- The caller starts no still while another engine draws: each engine holds hundreds of megabytes of GPU memory.
- A still fails when a tile fails to load, so no still has holes.
- A browser with only a software renderer renders no still (`canRenderStills()`): one still takes minutes there.

## Overlays

The planner window controls the overlays under Weather. The development page sets them through its address.
Both use [`names.ts`](names.ts). After the view rests, [`landmark-view.ts`](landmark-view.ts) reads the depth
image and projects the points from [`landmarks.ts`](landmarks.ts). A summit ranks by its silhouette against
the sky or a more distant ridge, its elevation and its position in the view. Only labels that fit reserve
space. The pointer can still find the others. [`venues.ts`](venues.ts) matches nearby places to the resident
house records and tests lift lines on demand. These lookups stay outside the frame loop.

## The route lines

The engine draws routes on the drawn terrain: the one route of a plan in the planner, or several routes at once. `showRoutes()` in [`engine.ts`](engine.ts) takes a list of routes. A route has a line, a colour for each edge, and can have a height profile. The number of a route is its place in the list, from 1. A route with fewer than two points draws nothing and keeps its number.

All routes are one triangle strip in one buffer ([`route/route.ts`](route/route.ts)), so the CPU does no work for the line in each frame. Each point of the buffer holds the number of its route. Between two routes, the buffer has two break points with the number 0: a copy of the last point of the one route, and a copy of the first point of the next. The shader ([`route/route.wgsl`](route/route.wgsl)) gives a break point no width, so no line joins two routes. For the direction of the line at a point, the shader uses a neighbour point only when the neighbour has the same number. Each route has round ends: the buffer repeats the first and the last point of a route, and the shader moves each copy half the line width beyond the end and cuts a half circle from the part between.

`boldRoute()` draws one route bold: 2.5 times as wide, and on top of the others where routes share a path. The engine then draws the strip two times in the same pass. The first time it draws all routes but the bold route, and the second time only the bold route. So the bold route draws one time, and its light does not add up. A new list of routes has no bold route.

`routeAt()` gives the number of the route at a point of the canvas, or none. It reads nothing from the GPU, so it answers at once. Each route with a profile has pick points: each vertex of its line, and each entry of its profile between two vertices, at the height that the profile gives there (`profile_m` of [specs/route-catalog.md](../../../../../specs/route-catalog.md)). The engine projects the pick points to the screen with the camera of the last frame, without the jitter (the small shift of each frame that smooths the edges). Of a segment that passes behind the eye, it keeps the part in front of the eye. [`route/pick.ts`](route/pick.ts) takes the route that has a segment between two pick points within 12 pixels of the point. Of several routes, the bold route wins, then the route nearer to the eye.

- `routeAt()` does not test whether the terrain hides a pick point. So a route behind a ridge answers when no nearer route is at the point.
- A route with no profile is never found.

The controls ([`frame/controls.ts`](frame/controls.ts)) tell a click from a look around. A look around starts only after the pointer moves more than 4 pixels from the press. A release of the primary button before that, within 300 ms of the press, is a click. Another button looks around at once and never clicks. The options `onclick` and `onhover` of the start of the engine get each click, and each move with no button at most once in each display frame. The page then asks `routeAt()` for the route there.

`coverView()` also takes several lines. It leaves out a line with a point outside the bounds of the release. Each line gets its share of the 200 points that the search tests, by its length, and at least 3. The length of a view is the sum of the drawn lengths of the lines.
