# Firmware

Every crate that the device image can reach, and four standalone Cargo roots: the board image
for the nRF54LM20 development kit, the 32 KB bootloader, the BLE sensor simulator and the fuzz
targets. `tools/` holds the guards of these crates. The device core (`obc-app`) runs the same
code on the board, in the simulators and in tests.

Not here: host tools, bakers and test oracles (`host/`), the simulators and the render bench
(`sim/`), the web app and its WebAssembly bridges (`builder/`). The site explains how the system
works: <https://openbikecomputer.com/>.

## Where to start

| Group | Crates |
| --- | --- |
| Foundations: no product policy, `no_std` | `obc-formats` (the code copy of `specs/`, with `ByteSource` and `ByteSink`), `obc-crc` (the one CRC-32), [`obc-ports`](obc-ports/README.md) (the traits between the app and a host), `obc-map-scene` (the interface between a map source and the renderer) |
| Core | `obc-reader` (OBCM), `obc-elevation` (OBCT), `obc-route` (OBCR, GPX), [`obc-render`](obc-render/README.md), `obc-link` (the protocol v4 codec and engine), `obc-ble` (BLE policy with no radio), `obc-dfu` (OBCU, the armer, the boot ladder and the install engine that `obc-boot` runs) |
| Platform | `obc-display` (draw targets, the LS021 row diff and wire bits), `obc-platform` (board adapters, sound), `obc-sensors` (chip decoders), `obc-storage` (the flat store on the raw card) |
| App | `obc-app`: the device core. `build.rs` generates the texts from `i18n/*.toml`. |
| Standalone roots | [`obc-fw-nrf54l`](obc-fw-nrf54l/README.md) (the board image), [`obc-boot`](obc-boot/README.md), [`obc-sensor-sim`](obc-sensor-sim/README.md) |
| Fuzzing | [`fuzz`](fuzz/README.md): one target for each parser of outside bytes. A standalone root on nightly that `obc fmt`, `obc check` and pull request CI leave out. |

`obc-app/src` is one crate with several subsystems. The file names do not show the grouping:

| Subsystem | Files of `obc-app/src` |
| --- | --- |
| Runtime | `app`, `device_core`, `arena_gate`, `placement`, `host`, `wall_clock`, `settings*`, `crc16`, `sort` |
| Rider interface | `screen`, `ui_runtime`, `input*`, `dirty`, `render_key`, `hold_hint`, `map_icons`, `stat_fields`, `i18n`, `cues`, `distress`, `alert`, `fault`, `device_status` |
| Navigation | `navigator`, `route`, `corridor`, `next_ahead`, `whats_next`, `easier`, `breadcrumb` |
| Card and library | `catalog_state`, `trip`, `ride`, `card_scheduler`, `map_catalog` |
| Ride recording | `recorder`, `metadata`, `upload_facts`, `effort`, `altitude`, `activity` |
| Discovery | `landmarks`, `photo`, `settlements`, `peak_view`, `find_place` |
| Edges | `sensors`, `ble`, `dfu` |

The tests of `obc-app` are `obc-app/tests/main.rs` with its `cases/`, the fixture test
`peak_view_photos.rs`, and `obc-app/src/harness/`, which reaches crate-private state. The first and
the last share `obc-app/src/harness/support.rs`, which `obc-app/tests/common/mod.rs` includes by
path; take a helper from it before writing one. It compiles twice and so has `#[allow(dead_code)]`: only a
search of `firmware/` and `sim/` finds a dead helper.
A screen's own tests call `handle` with a `Ctx` and hold what the stack hides: the kind of a
transition, a guard, a clamp. They do not repeat a rule that a test through `App` walks.
A one-shot read of the test host (`took_commit`, `took_release`) answers for every event since
the last read, so read it after each step. `took_release` is already set once a detour plan
lands; `navigator.detour_planned()` shows a cancel.

In `obc-fw-nrf54l`, the drivers are `vendor/` and, in `src/`, `ble/`, `usb/`, `flpr/`,
`semmc.rs`, `ls021_flpr.rs`, `com.rs`, `sensors.rs`, `sensor_bus.rs`, `buzzer.rs`, `panel_power.rs`,
`flpr_mux.rs`, `card_io.rs`, `cs_impl.rs` (the one critical section) and `board.rs`. The rest is
glue: the tasks in `main.rs`, the shared RAM block (`arena.rs`), the one task that writes to the
card, the settings in RRAM, the update path (`dfu.rs`) and the fault record (`fault.rs`).

## Run and test

```sh
obc test -p CRATE            # a workspace crate
obc check device             # obc-app and obc-link compile for thumbv8m.main-none-eabihf
obc flash                    # build and flash the board image; obc flash-boot once before it
obc check obc-fw-nrf54l      # clippy and the release build; also obc-boot, obc-sensor-sim
obc shot NAME                # one UI frame; --check, --accept
obc fmt                      # the workspace and the three standalone roots; cargo fmt --all skips those
```

Tests of the workspace crates need GEOS: a dev-dependency may reach a host crate, because it
never enters the `no_std` build. The board image needs the `thumbv8m.main-none-eabihf` target
and a RISC-V gcc for the display coprocessor; `obc doctor` checks both. The board image and the
bootloader have no host tests; their READMEs have the procedures on the board.
`obc board`, `obc rtt`, `obc uart` and `obc debug` talk to a board. `obc test -p obc-route`
leaves out the tests behind its `alloc` feature; CI runs with `--all-features`, and so can you.

A test stays only if it holds a behaviour that no other test, UI frame or type holds. One
`cargo mutants` run with `-- --no-fail-fast` lists the failing tests of each mutant, and its logs
then answer any set of removals; never run it again on the reduced suite. That answer is only a
list of candidates: cargo-mutants never deletes a statement, and never mutates test code or a
file pulled in with `include!` (`obc-app/src/stat_fields/selection.rs`). So before a test goes,
delete by hand the statement it is about and run the suite; for a draw helper, compare the PNG of
`obc shot NAME` with its row in `ui-snapshots.sha256`. A hand mutant that passes the whole suite
before any removal points at an assertion that cannot fail. A behaviour that only the board
reads, or that no UI frame draws (imperial units), has its unit test as its only check.

A UI frame is a row of `ui-frames.toml`, and `ui-snapshots.sha256` holds one PNG digest for each.
After an intended change of a screen: `obc shot --all`, look at the changed frames, then
`obc shot --accept`.

`tools/resource_guard.py` holds a release image to `tools/resource_baseline.json`: RAM, frames,
the boot chain and the flash size. It runs in CI. Take figures from one build of your head and
compare them with that file; never rebuild the base. A build with `--features resource-report` is
for diagnosis: never flash or package it. Its `compile_time_allocations` pin `size_of::<App>()` and
the arena arms exactly, so removing a field that nothing read needs a re-pin too. A probe gives a
size without a board build:
`const _: [(); 1] = [(); core::mem::size_of::<T>()];` makes `cargo check --target
thumbv8m.main-none-eabihf` fail with the size. Remove it before the commit.

The frame time of a board image moves with its code layout, also for a change that costs nothing
on that view. For the cost of a change to the renderer, the route planner or Peak View, count
instructions on the device's code with `sim/m33-profile`. After a zoom change the map's chunk
cache can take more than three frames to warm: compare frames with equal hit and feature counts.

## Firmware update images (OBCU)

A field update is an OBCU container a client uploads as an update-package object. The byte format
is [`obcu-update.md`](../specs/obcu-update.md); the codec, the armer and the boot ladder live in
`obc-dfu`, and the producer is `obc-mkimage`. The pipeline is objcopy, then wrap and sign:

```sh
cd obc-fw-nrf54l                                # its .cargo/config.toml selects the target
cargo objcopy --release -- -O binary app.bin    # cargo-binutils; the raw image in LMA order
cargo run -p obc-mkimage -- wrap --bin app.bin --version "$(git describe --always --dirty)" \
    --out UPDATE.BIN --sign-seed ../obc-dfu/keys/test/obcu-test.seed    # CI: --sign-seed-env
cargo run -p obc-mkimage -- inspect UPDATE.BIN  # both CRCs and the signature; non-zero if bad
```

**Signing is not optional.** `wrap` needs a seed, and the armer rejects an unsigned container.
`obc-mkimage sign` replaces the trailer of a wrapped container, so the machine with the release
key can re-sign; `keygen` makes a keypair. `obc-dfu/keys/obcu-release.pub` is still the test key:
[`obc-dfu/keys/README.md`](obc-dfu/keys/README.md) has the rotation owed before the first release.

To install, upload the container and confirm on the device, or trigger the armer over the debug
VCOM link ([board README](obc-fw-nrf54l/README.md#host-input-and-firmware-update)). The armer
validates the object, writes the running image into a rollback reserve, arms the boot-state page
and resets into `obc-boot` ([its README](obc-boot/README.md) has the LED codes).

The bootloader counts every boot in the failed-boot word, the first 16 bytes of SRAM. The app
writes 0 at the keep point, ten minutes after its first frame with the panel still drawing, and
before a restart the rider or a host asked for. `obc-dfu/src/ladder.rs` turns the count into a
rollback, a restore or a park, and the app opens safe mode from 4, on a reported revert, or with
Back held at start. Spec §4 holds the table and every writer of the word.

## Gotchas

- Build a standalone root from inside its directory. Cargo finds the MCU target in
  `.cargo/config.toml` by working directory, so `--manifest-path` from elsewhere builds for the
  host and fails. `obc-sensor-sim` is the exception: its device build names the target.
- Never commit a `memory.x` in the board crate. `build.rs` writes the linker map; a file in the crate
  root shadows it, and the stack then grows into the coprocessor image. `obc-boot/memory.x` is
  committed, and the `layout` test of `obc-dfu` holds it to `obc_dfu::layout`.
- Keep `+strict-align`. OBCM navigation records hold multi-byte fields at odd offsets, and an
  unaligned load faults. A job-wide `RUSTFLAGS` shadows the flag.
- A large part of `App` uses the placement constructors (`init_in_place`). An `App` by value is
  larger than the device stack.
- The shared RAM block (`arena.rs`) is one union of users that are never active together (render,
  navigation, USB, Peak View, photos, place search): the board pays for the largest arm, and
  growth below it is free. `const` asserts hold that each arm fits. A guard is never held across an
  `.await`. Map and route caches are never arms. Peak View gives the block back on Back.
- The display coprocessor (FLPR) is shared in time between the panel scan and the card host.
  Never stop it in the middle of a scan or switch it in the middle of a transfer.
- Never call `SCB::sys_reset()` directly: a soft reset needs constant-latency mode first
  (nRF54LM20A anomaly 63), or part of the device can stay not reset. `board::reset()` is a reset
  for a failure, and the bootloader counts it as a failed boot. `board::restart()` writes 0 first,
  for a restart the rider or a host asked for. `board::restart_once()` is the one automatic restart.
- A panic or a CPU fault writes a record (`obc-fw-nrf54l/src/fault.rs`) and resets at once. A test
  of it needs the probe detached: an attached debugger catches the fault before the handler runs.
- The bootloader is flashed once and never updated. So the OBCU header stays at version 1, and
  the boot-state page, the failed-boot word and the staged sEMMC image (`obc_dfu::blobstage`) are
  contracts with a bootloader that cannot change. The armer in the app checks the signature. An
  app with another sEMMC image than the one it stages cannot install through the bootloader.
- In `obc-dfu`, the engine decodes the boot-state page again on every call, and a rewind of the
  attempt lines keeps the first one set. Either shortcut lets a retry enter a half-written slot.
- Safe mode takes its cause from the bootloader's report in the failed-boot word. The page's
  `last_outcome` outlives the boot it describes.
- An arm is refused until the keep point confirms the running update. Waiting with the device off
  never ends a trial.
- The ride loop is one task. Long work, such as the route planner or the update check, runs in
  steps of at most 100 ms (`NAV_BURST_MS`), so a press is never kept waiting.
- Each screen has one `Idle` role in its `screens!` row. `Way` leaves after the idle-return
  setting, `Place` once the bike has moved that long (with no ride, after a five-minute
  backstop), `Stays` never. The simulator's `I` token waits five minutes and one second, so a
  frame that parks on a place with no ride and sends `I` lands on Home.
- The bootloader and the app share the `_SEGGER_RTT` address. A probe-rs session of the bootloader
  left attached across the jump eats the app's first lines, and a session does not follow a pin
  reset.
- embassy-nrf applies none of the errata workarounds of Nordic's start-up code. Read the errata
  against the HAL when the chip or the HAL changes.
- The app turns the M33 instruction cache on (`board::enable_icache`); the bootloader runs without
  it. `cortex_m::asm::delay` is then much shorter in wall time, so never size a wait by eye. The
  cache also holds data reads from RRAM; a write invalidates its line.
- A card timing fault comes and goes with the code layout of a build. A clean board run of one
  build proves nothing about it.
- A card stop (CMD12) that the card misses can still come back as an answer, with a CRC error.
  Only the card state of CMD13 shows that the card left `data`, so a read stops until it does
  (`stop_read` in `obc-fw-nrf54l/src/semmc.rs`).
- The card's DMA needs word-aligned buffers. A plain `[u8; N]` static lies where the linker puts
  it, and an odd one sends every read through `card_io::with_bounce`, in small pieces. Wrap a
  buffer the card reads into in `#[repr(C, align(4))]`. `ble::v4::OUT` is still a plain array.
- Every send on a link has a deadline (`SEND_TIMEOUT` in `obc-fw-nrf54l/src/ble/v4.rs` and
  `obc-fw-nrf54l/src/usb/records.rs`): a peer that stops reading keeps the link up for ever. A
  pulled cable drops the USB endpoint futures (`usb::while_cabled`), so the stage is released.
- A fact computed at the end of a pass and read early in the next one lags by a pass. Read it
  live, as the recorder reads `store_mounted`.
- A public item with no user in its crate may still have one in the board image, `sim/`,
  `builder/`, the vector tests of `host/obc-vectors` or `firmware/fuzz`, which no pull request
  check builds. Search them all before removing it.
- A GPX route keeps a reversal point and every point whose drop would move the line by more than
  1 m (`Wedge` in `obc-route/src/convert.rs`). The stored distance follows that line, so a gate on
  a distance difference, such as Easier's "Shorter", can flip on a few metres of shape.
- The settings blob in RRAM (`obc-app/src/settings.rs`) is the one format with users in the
  field. Its versioned codec stays; it may become simpler, never go. Its layout is the row
  order of `settings_table.rs`. The record ring that holds it (`obc-app/src/settings_ring.rs`)
  belongs to the same format: a change to the ring loses every device's settings once.
- RRAM wears by 16-byte line writes, and a write of unchanged bytes still costs its line one.
  Write whole lines, and skip a write that changes nothing.
- The Bluetooth host (`trouble-host`) gets no logging feature: its logs would hold bond keys.
  cargo-deny holds this (`tools/licenses/board-features.toml`).
- The vendored `trouble-host` takes only backports of merged upstream commits; a fix goes upstream
  first. The vendored USB driver also holds a local change. The `VENDORING.md` of each lists its
  changes.
- Check the flash size after every commit. A `const` of a large non-zero value is a `.rodata` copy
  plus a `memcpy`, a branch in a helper inlined at many sites (`fill_solid`) is paid at each, and
  a per-package `opt-level` can grow the image.
- The device draws a map with the style tables inside the map file, not with
  `builder/presets/skins`. A skin edit moves no UI digest until the fixture map is restamped.
- A new workspace crate goes in one group of `tools/dependency_rules.json`, or
  `tools/check_dependencies.py` fails. Production dependencies point downward; a foundation crate
  takes only `heapless`, `libm` and other foundation crates. Dev-dependencies are not checked.
- Latitude and longitude are integers of microdegrees in every crate. A "source" here gives bytes
  (`ByteSource`) or map features (`MapScene`), not a data set such as OpenStreetMap.
- A map `Style` stays at 12 bytes or less, because a map source keeps 256 of them in RAM.

## Decisions

- One device core for the board, the simulators and the tests. The `obc-ports` traits are
  synchronous and own no driver: a sensor poll takes the newest value from a mailbox. So the
  app needs no executor and cannot tell a simulator from hardware.
- The specs are the contract, and `obc-formats` is only their code copy, so bakers and readers
  share one set of constants. It has no reader, because a reader carries policy (what to cache,
  what to skip), and a host producer would then take a device reader with it.
- `ByteSource` reads a byte range on request. A reader keeps small tables in RAM and streams the
  rest, so a map can be larger than the RAM; the device cannot load or map a whole file.
- One renderer for every host, generic over the draw target, so a preview cannot differ from
  the panel. The walk methods of `MapScene` are generic, not trait objects: the renderer calls
  them for each feature of a frame, and the hot loop pays no dynamic dispatch.
- The CRC is its own crate with no dependency, because the bootloader links it. The
  `slice-by-8` feature costs 7 KiB of flash for speed; the app turns it on, the bootloader
  does not. `obc-dfu` uses only `core` for the same reason. The companion app's Swift copy of
  the CRC-32 must agree with it.
- `obc-fw-nrf54l/build.rs` is the one definition of the contract between the two cores. It
  writes the Rust, C and linker files, so a change of one side only is not possible.
- Render and present are separate calls, so an object operation never waits behind a panel scan.
- The app chooses which cue plays (`Cue` crosses the port); each platform chooses how it sounds.
- The bootloader ends every failure by itself, so no state needs a power cut
  ([#4339](https://github.com/timohueser/OpenBikeComputer/pull/4339)). The watchdog runs on every
  boot and the app feeds it in every wait; a boot proves itself only at the keep point.
- At most one automatic restart in a row, for a panel lost in a ride or a card lost for five
  minutes; the restart for a lost panel waits out a transfer
  ([#4454](https://github.com/timohueser/OpenBikeComputer/pull/4454)). A panel dead at start
  leaves the device running without it, unless the firmware is an update on trial.
- After a fault, a lockup or a watchdog reset, a journaled ride continues by itself with its
  route, and a warning card says so. A power-on or a pin reset offers Continue or Discard.
- Bluetooth and USB run at once; only the rider's switch turns the radio off. An error of one BLE
  link ends that link; an error of the whole host resets the device, because its runner cannot
  start again over live state.
