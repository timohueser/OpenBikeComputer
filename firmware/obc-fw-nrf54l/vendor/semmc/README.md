# Vendored Nordic sEMMC soft-peripheral firmware

A sEMMC image is the **position-independent RISC-V image the FLPR (VPR00) runs to become an
SD/eMMC host controller**. The M33 copies it into the sEMMC carve, points `INITPC` at the carve
base, and then drives the card through the register interface (VRI) the image exposes at carve
base + 16,896.

Two versions are vendored, because the two drivers speak different register interfaces:

| Image | Who runs it | Driver |
|---|---|---|
| `semmc_firmware_v1.0.0.bin` | the app | `src/semmc.rs` |
| `semmc_firmware_v0.1.1.bin` | `obc-boot`, from the `SEMMC_STAGE` RRAM carve the app's DFU armer fills | `../../../obc-boot/src/semmc.rs` |

The app runs v1.0.0 because of the chip's event router. VPR00 tasks 16 to 19 are wired to DPPIC00
channels 0 to 3, and the Bluetooth controller publishes on channels 1 and 3. v0.1.1 has its stop
task on 19 and subscribes it, so the controller aborts card commands. v1.0.0 subscribes nothing by
default and keeps its config and action barriers on tasks with no DPPI path (upstream
`softperipheral/doc/dppi_integration.rst`). `obc-boot` runs no Bluetooth stack, and a bootloader in
the field cannot be updated, so the image staged for it stays v0.1.1.

## Provenance

| | |
|---|---|
| Upstream | [nrfconnect/sdk-nrfxlib](https://github.com/nrfconnect/sdk-nrfxlib) |
| Path | `softperipheral/sEMMC/include/nrf54l/semmc_firmware_v<version>.h` |
| v1.0.0 | commit `277a4a33d9c8a443720e898d092cf534abb95eed`, **14,432 B**, SHA-256 `2fb0c009bacc7c0d333f87647ed688760e92ec362a29c315a02fcceae0a94c38` |
| v0.1.1 | tag `v3.2.0`, **13,636 B**, SHA-256 `17d2a6c100a4ada0dfbfb870a7693fcadfd15fe6b74d2865d6f0a46f3398f8fe` |
| Code region | both boot into 15,360 B; the tail is zero-init |
| License | **`LicenseRef-Nordic-5-Clause`** — full text in [`LICENSE.txt`](LICENSE.txt), copied verbatim from the nrfxlib repo root `LICENSE` |
| Copyright | © 2025 Nordic Semiconductor ASA |

The headers these are extracted from carry `SPDX-License-Identifier: LicenseRef-Nordic-5-Clause`.
Clause 4 of that license restricts use to a Nordic Semiconductor integrated circuit, and clause 5
forbids reverse engineering — both are satisfied here: the images are redistributed **unmodified**,
run only on the nRF54L this crate targets, and this repo neither disassembles nor patches them.

## Why it is vendored rather than fetched

- **CI must build offline and reproducibly.** A `build.rs` fetch would make every clean build depend
  on GitHub being reachable and on `main` not moving under us.
- **The same license family already ships linked into this firmware**: `nrf-sdc`/`nrf-mpsl` link
  Nordic's SoftDevice Controller and MPSL binaries under the identical `LicenseRef-Nordic-5-Clause`
  terms. Vendoring one more Nordic binary changes nothing about this crate's distribution posture.
- An image is about 14 KB and a released version never changes.

## Regenerating (byte-for-byte)

From this directory, with `V` and `REF` set to a version and its ref from the table above
(upstream keeps only the newest header on `main`):

```sh
curl -sfL https://raw.githubusercontent.com/nrfconnect/sdk-nrfxlib/$REF/softperipheral/sEMMC/include/nrf54l/semmc_firmware_v$V.h \
 | python3 -c "import sys,re;open('semmc_firmware_v$V.bin','wb').write(bytes(int(x,16)&0xff for x in re.findall(r'0x[0-9a-fA-F]+',sys.stdin.read().split('semmc_firmware_bin[] = {',1)[1].split('};',1)[0])))"
shasum -a 256 semmc_firmware_v$V.bin   # must match the table above
```

## Metadata header (first 32 B) — what the carve is derived from

The layout is `softperipheral_metadata_t` (nrfxlib `softperipheral/include/softperipheral_meta.h`,
header version 2). `build.rs` parses exactly these fields out of both vendored images and
**asserts** them against the carve constants, so a blob update that changes the memory footprint
fails the build instead of silently mis-sizing the carve. The two images differ only in `version`:

| word | field | value | meaning |
|---|---|---|---|
| w0 | `magic` / `header_version` / `comm_id` / `self_boot` | `0xA005` / 2 / 1 / 0 | soft-peripheral image, register-interface (REGIF) comms, **not** self-booting → the host copies it into RAM |
| w2 | `version` | 1.0.0 or 0.1.1 | |
| w3 | `fw_code_size` × 16 | **15,360** | the code region the host must reserve and zero |
| w3 | `fw_ram_total_size` × 16 | **2,048** | RAM the firmware owns above the code region = 1,536 exec/data + the 512 B VRI |
| w6 | `fw_shared_ram_addr_offset` | **1,536** | VRI offset **within** that RAM region |
| w6 | `fw_shared_ram_size` × 16 | **512** | VRI size |

⇒ VRI at carve base + 15,360 + 1,536 = **16,896**; total carve **17,408 B**.

## Related upstream sources (read, not vendored)

References used to write the driver — no code from them is copied into this repo:

- `softperipheral/sEMMC/include/nrf_sp_emmc.h` — the VRI register map and `STATUS` bit definitions.
- `softperipheral/include/softperipheral_regif.h` — the `__CSB`/`__ASB`/`__SSB` barrier protocol.
- `softperipheral/include/softperipheral_meta.h` — the metadata header decoded above.
- `softperipheral/sEMMC/src/nrf_semmc.c` — Nordic's own host driver, the shape `src/semmc.rs` follows.
- `softperipheral/doc/dppi_integration.rst` — which VPR tasks reach DPPI, and the default role map.
