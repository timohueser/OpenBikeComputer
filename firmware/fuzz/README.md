# Fuzz targets

One libFuzzer target for each group of device code that parses bytes from outside: the card, a
file on it, the link, a sensor, the update. A failure is a panic, an access the sanitizer reports,
or an input that takes far longer than a valid one of its size. The device must answer each of
these with an error.

This is a standalone Cargo root. No pull request check builds it; `test-weekly.yml` runs
`campaign.sh 300` each Monday from the corpus of the week before, and its artifact holds the logs
and the input of a finding. The fuzzer needs a nightly toolchain; the product stays on stable.

```sh
rustup toolchain install nightly --component llvm-tools rust-src    # once
cargo install cargo-fuzz --locked                                    # once
cargo run --example seeds                      # write corpus/TARGET/seed-NNN and replay them, on stable
cargo +nightly fuzz run --fuzz-dir . TARGET -- -max_total_time=600 -timeout=1
./campaign.sh 1800                             # every target for 30 minutes, four at a time
cargo +nightly fuzz tmin --fuzz-dir . TARGET artifacts/TARGET/crash-HASH       # the smallest input
cargo +nightly fuzz coverage --fuzz-dir . TARGET                               # then llvm-cov report
```

Run these from this directory. `--fuzz-dir .` is required: `cargo fuzz` looks for `fuzz/` under
the root of the enclosing Cargo workspace only.

| Target | What it runs |
| --- | --- |
| `link` | The protocol v4 engine over a formatted card, behind the USB and BLE record framing |
| `codecs` | BLE descriptors and sensor profiles, the settings blob, the arm marker, UBX, the chip decoders |
| `boot` | The boot-state page, the blob stage and the install engine that `obc-boot` links |
| `dfu_armer` | The update container scan and the arm, where the signature is checked |
| `store_mount` | The flat store on a card whose metadata blocks the input patched |
| `store_metadata` | The Metadata object: archive rows, trip progress, the navigator checkpoint |
| `map`, `map_render`, `map_nav`, `app_frame` | OBCM through the reader, the renderer, the navigation queries and a whole app frame |
| `terrain` | OBCT elevation tiles |
| `route`, `ride_trip` | OBCR routes with their consumers; ride and trip files |
| `att` | The ATT decoder of the BLE host, which every PDU of a connected peer reaches |

## How a target is built

- Each target is a module of `src/` with `run`, the body, and `seeds`, the small valid inputs the
  corpus starts from, and a two-line libFuzzer entry in `fuzz_targets/`. The corpus is built,
  never committed.
- An input starts with the bytes that steer the harness and ends with the bytes under test.
- A format with a checksum gets two modes: the raw bytes, and a sealed mode in which the harness
  makes the checksum right, so the input reaches the layer behind the check.
- A reader takes its bytes through `Source`, which fails one read part-way and panics when a
  reader asks for far more bytes than the file holds. That read budget is the measure of a hang
  that does not depend on the machine.
- A harness asserts what must hold for every input: a decoded value encodes to itself, an install
  writes only inside the slot, a committed upload reads back.

## Build shapes

| Shape | Command | Finds |
| --- | --- | --- |
| x86-64, address sanitizer, debug assertions | the default | bad accesses in `unsafe` code, overflow, panics |
| 32-bit ARM | `FUZZ_BUILD="--target armv7-unknown-linux-gnueabihf -s none" ./campaign.sh 600` | arithmetic that only overflows the device's 32-bit `usize`, with the device's data layout; no sanitizer |
| `--careful` | `cargo +nightly fuzz run --fuzz-dir . --careful TARGET corpus/TARGET -- -runs=0` | checks inside the standard library, on a replay |

The 32-bit shape runs under `qemu-arm` and needs `qemu-user`, `g++-arm-linux-gnueabihf` and the
nightly `armv7-unknown-linux-gnueabihf` target; `.cargo/config.toml` names the linker and the
runner. An x86 32-bit target does not build: it aligns a `u64` to four bytes, and `obc-reader`
asserts the sizes its caches have on the device.

The device's release build has no overflow checks, so an overflow that panics here wraps there;
the bounds checks stay. A panic in the app or in `obc-boot` resets the device. Repeated panics
before the app clears the failed-boot count at the ten-minute keep point can lead to safe mode,
rollback or a park.

## A finding

Reduce it with `tmin`, add the bytes as a test in the crate's normal suite, fix the cause in its
own commit, and say what the release build does with the input. A change of a format or of the
protocol is a reason to run the targets of that format again.
