# obc-boot — the nRF54L bootloader

The 32 KB first-stage bootloader for the SD-staged DFU path. At every entry it starts the
watchdog and counts the boot in the failed-boot word; the shared [`obc-dfu`](../obc-dfu) crate's
ladder picks the rung from that count and the `BOOT_STATE` RRAM page, and `obc_dfu::engine` runs
it. This crate only wires the card transport, RRAMC and GPIO into that engine (`src/semmc.rs`,
`src/install.rs`, `src/led.rs`). The byte formats, the word and the ladder are normative in
[`obcu-update.md`](../../specs/obcu-update.md).

The card transport is the sEMMC soft peripheral, a 14.4 KB coprocessor image this crate cannot
embed. The app-side armer stages it into the `SEMMC_STAGE` RRAM carve before every arm, and
`src/semmc.rs` validates it before it boots it on the FLPR. The driver speaks the register
interface of sEMMC firmware v1.0.0, and the validator accepts those bytes only
(`obc_dfu::blobstage`). An app that stages another image, or frames it with another stage version,
cannot install through this bootloader: the arm is given up and the app in the slot stays.

## Build

Standalone, workspace-excluded crate. **Build it from inside this directory.** The
`thumbv8m.main-none-eabihf` target comes from the crate-local `.cargo/config.toml`, which cargo
finds by working directory: building through `--manifest-path` from elsewhere silently targets the
host and fails.

```sh
cd firmware/obc-boot
cargo build --release

# Debug only: defmt over RTT, plus the install throughput report. Never the shipping shape —
# the 32 KB budget is measured with rtt off.
cargo build --release --features rtt
```

## Flash — once

probe-rs writes each ELF at its linked address, so flash `obc-boot` once and then iterate on the
app; an app reflash never touches the bootloader's 32 KB.

```sh
cd firmware/obc-boot
cargo run --release        # or, from the repo root: obc flash-boot
```

The board runner (`obc board run|download`) writes the failed-boot word with count 0 before each
flash, so a flashed image boots at entry 1; a bare `probe-rs` flash counts on.

A power cycle then shows one short LED1 blink, and the app boots. If a flash fails, keep the
output and run `obc board doctor` before the next attempt; see the
[board connection guide](../obc-fw-nrf54l/README.md#board-connection-and-recovery).

## Recovering a device with no bootloader

A chip-erased or fresh device needs both images. Order does not matter, because each flash writes
only its own address range.

```sh
cd firmware/obc-boot      && cargo run --release   # bootloader @ 0x0
cd ../obc-fw-nrf54l       && cargo run --release   # app @ 0x8000
```

No LED blink and no boot means there is no bootloader at `0x0`. One blink and then nothing means
there is no app at `0x8000`.

## Test

No host test can run this crate, and an ordinary boot takes only the fast path. So only a board
verifies the card, the FLPR, the RRAM writes, the count, the trial and the rollback. Run the board
tests of the boot ladder after any change to `src/main.rs`, `src/semmc.rs`, `src/install.rs` or
the engine wiring.

The `lab-*` features build the faults those tests need: a card that never comes up
(`lab-cardfail`), an invalid staged blob (`lab-noblob`), an undefined instruction in the verify
pass (`lab-udf-install`) or after a record's first slot write (`lab-udf-flash`), failing slot writes
(`lab-flashfail`), and a park band that ends at 10 (`lab-short-band`). No default build compiles
them: `cargo tree -e features` names none, and the guarded size is the default shape's.

The `rtt` build logs each entry. Attach without the vector catch: probe-rs halts the core on a
warm reset, and the session then dies before the bootloader prints a line.

```sh
probe-rs attach --chip nRF54LM20A --non-interactive --no-catch-reset --no-catch-hardfault \
    target/thumbv8m.main-none-eabihf/release/obc-boot
```

## LED codes (LED1, P1.25 — the bootloader's entire UI)

| Pattern | Meaning |
| :-- | :-- |
| one short pulse | proof of life on every entry, then the app boots |
| slow heartbeat | verifying the staged image or the snapshot; nothing is written yet |
| fast heartbeat | flashing the app slot and reading it back |
| 2 blinks, then boot | an update or a rollback was given up and the app in the slot boots: the image failed its check, the staged sEMMC blob is invalid, or the card stayed unreadable for about a minute |
| 3 blinks, pause, repeat | the card is missing or reads are failing; retrying with backoff for about a minute |
| one short pulse every 24 s | parked: the bootloader waits for the watchdog, and each reset counts on. After about an hour the count starts again at 1 |

The panel is not dark during an install: the app paints a static "Installing update" card as its
last frame, and `src/com.rs` keeps the memory-in-pixel glass alive with a software COM wave.

## RRAM layout

[`memory.x`](memory.x) must agree with `../obc-fw-nrf54l/build.rs`.

| Address | Region | Size |
| --- | --- | ---: |
| `0x0000_0000` | `obc-boot` (this crate) | 32 KB |
| `0x0000_8000` | app slot (`obc-fw-nrf54l`) | 1976 KB |
| `0x001F_6000` | `SEMMC_STAGE` (the staged sEMMC blob) | 20 KB |
| `0x001F_B000` | `BOOT_STATE` page | 4 KB |
| `0x001F_C000` | `SETTINGS` page (the app's) | 4 KB |

## Pitfalls

- The image must fit **32 KB** of flash. `firmware/tools/resource_guard.py boot` gates it in CI,
  against the default shape. The `rtt` feature must never be load-bearing for the budget.
- There is no executor, no interrupt and no FAT here: blocking HAL plus polled MMIO. Every wait
  runs on SysTick (`src/clock.rs`), which counts with debug locked.
- Every wait must end. The card retries are counted; the park ends when the unfed watchdog
  resets. A fault or a panic resets through `reset()`, and the next entry counts it.
- RAM links from `0x2000_0010`: the first 16 bytes are the failed-boot word, which no image may
  link. The `obc-dfu` layout test pins `memory.x` to it.
