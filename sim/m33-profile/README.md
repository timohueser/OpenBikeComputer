# Cortex-M33 render profile

The map render path of the device, built as a bare-metal image for the board's target with the
board's flags, and run under an emulator that counts instructions. It answers what a change of
`obc-render`, `obc-reader` or `obc-display` costs on the device's code, per stage and per
function, with no board. Counts are exact and repeat; they are not time. A board measurement
turns them into time.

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
