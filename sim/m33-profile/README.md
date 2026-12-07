# Cortex-M33 profile

The map render path, the route planner and Peak View of the device, each built as a bare-metal
image for the board's target with the board's flags, and run under an emulator that counts
instructions. They answer what a change of `obc-render`, `obc-reader`, `obc-display`, `obc-route`
or `obc-app`'s Peak View costs on the device's code, per stage and per function, with no board. Counts are exact and repeat; they are
not time. A board measurement turns them into time.

```sh
python3 -m venv .venv && .venv/bin/pip install unicorn pyelftools    # once
cargo build --release                                                # from this directory
.venv/bin/python run.py target/thumbv8m.main-none-eabihf/release/obc-m33-profile \
    MAP.obcm LON LAT MPP HEADING_DEG [--frames N] [--top N] [--stage draw] [--inline] [--quiet]
```

`LON` and `LAT` are microdegrees. The last of `--frames` (default 3) is the measured one, so the
map cache is warm. The first line gives the instructions of clear, collect, sort and draw; the
second the frame's counters and a hash of the frame's pixels (`fb`), which is how two builds are
shown to draw the same frame. `--text` measures three haloed strings of the map chrome instead.

`src/main.rs` is the image: it renders through `RenderScratch::render_timed` into a device-64
frame, and every clock call is a write the emulator sees. `run.py` loads the ELF, maps the map
file, and counts.

## The route planner

```sh
.venv/bin/python route.py target/thumbv8m.main-none-eabihf/release/route \
    MAP.obcm FROM_LON FROM_LAT TO_LON TO_LAT [--bike N] [--top N] [--phase search] [--out ROUTE]
.venv/bin/python route.py target/thumbv8m.main-none-eabihf/release/route \
    MAP.obcm --detour ROUTE PROGRESS_M TARGET_M
```

`src/bin/route.rs` steps `NavPlanner` as the device does, over the device's node table and nav
cache. The first line gives the instructions of the snap, search and emit phases; the second the
plan's result, the reads of the map source per phase, the cache counters and the CRC-32 of the
emitted route, which is how two builds are shown to plan the same route. A read of the source is
counted and kept out of the instructions: on the device it is card time. `--detour` plans around
a span of a stored route, such as the `--out` of an earlier run. Function names need `rust-nm`
of `cargo-binutils` on the path.

## Peak View

```sh
.venv/bin/python peak.py target/thumbv8m.main-none-eabihf/release/peak \
    MAP.obcm LAT LON [--heading DEG] [--measured M] [--top N] [--stage refill] [--chain] [--out DIR]
```

`src/bin/peak.rs` opens Peak View at the viewpoint and runs it to the end as the board does: the
open (the terrain, the two summit scans, the builder), the build in steps of 16 units (the
heading's own sectors, then the rest), the label passes (a summit scan, then the sight lines of
its new candidates), and three redraws (live, turned by 30 degrees, one summit selected). The
first line gives the instructions of each; the second the view, the reads and bytes of the map
source per stage, and the stack; the third the CRC-32 of the panorama, of the label state and of
each drawn frame, which is how two builds are shown to draw the same picture. `--out` writes
those bytes.

Instructions of the harness's marks and of its source's own `read_at` are in no count. The stack
is given in a stage and from the entry. In a stage it is what the stage's calls add below the
harness's frame, at the stage's deepest point and at a read of the source, where the device adds
the card driver's own. From the entry it is the deepest point of the run with the harness's
frame, which also holds what the compiler inlined into the harness: compare two builds by that
figure. `--chain` lists what was open at each stage's deepest point and at its deepest read, with
the bytes each holds: the harness, then the calls since the stage's start.
