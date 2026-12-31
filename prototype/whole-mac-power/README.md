# Watts of the whole Mac for a moving TrailView

The second set of measuring tools of the power study. The first set, `../moving-power`, reads the graphics chip alone, which shows only about half of what the 3-D view costs. Results: issue 4939 and the pull requests 4953 and 4956.

macOS on Apple silicon only. The scripts expect this folder two levels below the root of a checkout with `builder/web` installed; builds, the browser profile and results go to `prototype/work/`, which is not for git. To measure `develop`, copy this folder into a checkout of it.

## Set up

```sh
cd prototype/whole-mac-power
. ./env.sh
clang -O2 -framework IOKit viewer/smc.c -o viewer/smc
clang -O2 -fblocks -framework CoreFoundation -framework IOKit -lIOReport viewer/meter0.c -o viewer/meter0
```

## Measure

```sh
cd rig
sh build.sh new                 # builds the checkout to prototype/work/builds/new
node rig.mjs &                  # headless Chromium, commands on port 9541
sh start.sh new fly             # loads twice and tests the ground: [[15,990,1068],0]
sh cmd.sh lib                   # loads the flights and the switches (flights.js, variant.js)
uv run --no-project --with numpy python mac.py 7 3 fly 40 "still|1" "all drawn|reuse(false)" "as built|reuse(true)"
sh cmd.sh quit
```

- `rig/mac.py`: the whole Mac (SMC key `PSTR`), the graphics chip and the browser's processor time per variant, in random order, with the load of other programs fitted out. Flights: `fly`, `walk`, `road`, `meadow`, `look`.
- `rig/ab.py`: the graphics chip and the pass times; `table.py` and `passes.py` read its output (`OUT=FILE`).
- `rig/hook.js` with `vars1.py` or `vars2.py`: compiles changed copies of a shader beside the originals, and `use('name')` swaps them in the running page. `proof.sh NAME` counts the pixels that change at rest.
- `rig/phases.js`: a picture in its last showing. `counts.js`, `smooth.js`: how many frames draw. `views.sh` with `cmpviews.py`: two builds from 14 places.
- `viewer/serve.mjs`: a page on port 9560 to fly two versions by hand (keys 1 and 2).
- `minimap-prototype.diff`: the corner map with at most 10 redraws a second, not built.

Several scripts belong to one step of the study and name switches or functions that later builds no longer have (`old`, `order`, `ride`, `moving` in `variant.js`).

## What to know

- `SystemLoad` of the battery changes once a minute: never compare with it. `PSTR` changes each second.
- Look at the fitted watts per busy core: about 1 is plausible. A negative or large value means that the other programs hardly changed, and the result is no good; take the difference with a fixed 1 W per core instead (`prototype/work/mac.jsonl` holds each turn).
- Measure nothing while somebody flies in the viewer, and run no second job on the graphics chip.
- Prove that a shader swap changes the picture before you weigh it.
