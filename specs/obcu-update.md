# OBCU update format

The byte format of a field firmware update: the update-image container (§1), the boot-state page
(§2), the storage-blob stage carve (§3), and the failed-boot word with the boot ladder that reads
it (§4).

- Version: container Header Version `1` (§1.1). Boot-state Format Version `0x0003` (§2.1). Stage
  Version `0x0002` (§3.2).
- Writers: `host/obc-mkimage` (`wrap`, `sign`: containers); the app-side armer
  (`firmware/obc-fw-nrf54l/src/dfu.rs` and `firmware/obc-dfu/src/armer.rs` for rollback snapshots,
  boot-state page and stage carve); `obc-boot` (boot-state page, failed-boot word); the app
  (failed-boot word).
- Readers: the armer; `obc-boot`; `obc-mkimage inspect`; the iOS app and the web builder (container header
  and image CRC).
- Code authority: `firmware/obc-dfu` (`no_std`), which `obc-boot` links.
- Test vectors: [`vectors/`](vectors/README.md) (`update-container.bin`).
- Related: [flat-store format](flat-store-format.md), [flat-store protocol](flat-store-protocol.md);
  the same conventions as [OBCM](obcm-map.md) and [OBCR](obcr-route.md).

## Conventions

- Multi-byte integers are little-endian.
- The integrity check everywhere is CRC-32/IEEE (reflected polynomial `0xEDB88320`, init/xor-out
  `0xFFFFFFFF`, check value `crc32("123456789") == 0xCBF43926`).
- Every structure has an explicit magic, version and CRC frame. Every field is at a fixed or
  self-describing offset; there is no runtime discovery.
- The *armer* is the app side of an update. The *installer* is the bootloader.

---

## 1. Update-image container

```
[OBCU header]   (64 bytes, fixed)
[raw image]     (image_len bytes — the app's objcopy -O binary output, vector table first)
[signature]     (sig_len bytes — 64 for Ed25519, absent when sig_scheme = 0)
```

The container is one **update-package object** (kind `7`) in the flat store
([`flat-store-format.md`](flat-store-format.md) §3.1). A client uploads it; the card carries no
filesystem and no sideload path. The armer validates the header, the full image CRC, **and the
signature** before arming (§1.4).

The header's `Sig Scheme` field selects the container's signature:

| `Sig Scheme` | Bytes | Produced by | Armer verdict |
| :-- | :-- | :-- | :-- |
| `1`, Ed25519 | `64 + image_len + 64` | `obc-mkimage wrap` / `sign` | accepted when the staging scan passes (§1.4) |
| `0`, unsigned | `64 + image_len` | the device's own rollback snapshot (§2.3) only | **rejected** (§1.4) |

### 1.1 Header (64 bytes)

| Offset | Field | Size | Type | Description |
| :-- | :-- | :-- | :-- | :-- |
| 0 | Magic | 4 | `char[4]` | Must be `b"OBCU"` |
| 4 | Header Version | 2 | `uint16` | `0x0001`; readers reject any other value |
| 6 | Reserved | 2 | — | `0` |
| 8 | Image Len | 4 | `uint32` | Bytes of the raw image following the header |
| 12 | Image CRC-32 | 4 | `uint32` | CRC-32/IEEE over the raw image **only** |
| 16 | FW Version | 32 | `char[32]` | UTF-8 `--version` value from `wrap`, NUL-padded |
| 48 | Sig Scheme | 2 | `uint16` | `0` unsigned · `1` Ed25519 (§1.3) |
| 50 | Sig Len | 2 | `uint16` | Bytes of the signature trailer: `0` when Sig Scheme = 0, `64` for Ed25519 |
| 52 | Reserved | 8 | — | `0` |
| 60 | Header CRC-32 | 4 | `uint32` | CRC-32/IEEE over header bytes `0..60` |

Bytes `6..8` and `52..60` are reserved and MUST be zero.

**Decode rule** (`ImageHeader::decode(&[u8; 64]) -> Option`): return `None` on bad magic, a Header
Version other than `1`, or a Header CRC-32 that does not match bytes `0..60`. Otherwise it returns `Some`.
`Sig Scheme`/`Sig Len` are decoded but never validated here. Whether a decoded container may be
*installed* is the armer's policy call (§1.4), not the codec's. The raw-image CRC (offset 12) is
verified **separately**, against the staged image bytes, by whoever is about to trust them (the
armer over the file, the bootloader over the resolved extents).

The device reads `FW Version` up to the first NUL or the end of the field. Invalid UTF-8 reads
as an empty string. The wrapper truncates to 32 bytes on a UTF-8 character boundary.

`Image Len` must not exceed **`MAX_IMAGE_LEN` = 2,023,424** bytes: the whole app slot,
`__semmc_stage_base - __app_slot_base` in §3's map. The install engine writes the image in 16-byte RRAM lines,
padding its last line with `0xFF`. `obc-mkimage wrap` refuses a larger image. The **whole container** is
`64 + Image Len + Sig Len` bytes, so the largest signed container is
`MAX_CONTAINER_LEN` = `MAX_IMAGE_LEN + 64 + 64` = 2,023,552 bytes. A container is delivered as a `PUT` of kind `7`
([`flat-store-protocol.md`](flat-store-protocol.md) §3.6, §4). Bytes past `64 + Image Len + Sig Len`
in the delivered file are ignored (§2.3).

### 1.2 What the installer reads (normative)

`obc-boot` is flashed by SWD probe and is not updated by DFU. Its install engine decodes the
container header off the card (§1.1) and compares it with the `ImageHeader` embedded in the
boot-state page's `StagedRef` (§2.3). It then CRCs and flashes the next `Image Len` bytes,
padding the final write line. It ignores the signature trailer.

### 1.3 The signature (normative)

`Sig Scheme` = `1` means **Ed25519** (RFC 8032, the standard SHA-512 / Curve25519 parameters) and
`Sig Len` = `64`. The trailer at file offset `64 + Image Len` holds the signature's 64 bytes,
`R ‖ S`, exactly as RFC 8032 encodes them.

The signed message is **domain-separated** and **binds the labelling**:

```
signed_message =
      "OBCUv2-sig\0"            11 bytes — the context, ASCII, trailing NUL included:
                                  4F 42 43 55 76 32 2D 73 69 67 00
   || FW Version                 32 bytes — header bytes 16..48, raw and NUL-padded
   || Image Len                   4 bytes — header bytes  8..12, uint32 little-endian
   || image[0 .. Image Len]      the raw application image, unmodified
```

Total length `47 + Image Len`. `Image CRC-32` and `Sig Scheme` are **not** covered: the CRC is a
pure function of image bytes that are covered, and a rewritten scheme value only moves the container
into a bucket the armer rejects (§1.4).

Signing MUST be **deterministic**: no per-signature randomness beyond RFC 8032's own seed-derived
nonce.

The trusted **public key** is compiled into the firmware image
(`firmware/obc-dfu/keys/obcu-release.pub`, one line of 64 hex characters). Key rotation is a
firmware change: a device trusts exactly the key its own build carries. See
`firmware/obc-dfu/keys/README.md`.

### 1.4 Armer acceptance rules (normative)

The app-side armer's staging scan MUST reject a container unless **all** of the following hold. The
order determines which error the scan returns:

1. A package is staged → else *missing*. It has at least 64 bytes → else *truncated*. Its header
   decodes per §1.1 → else *bad header*.
2. `0 < Image Len ≤ MAX_IMAGE_LEN` → else *oversize*.
3. `Sig Scheme` = `1` **and** `Sig Len` = `64` → else ***unsigned***. This covers a container
   with no signature and any scheme this firmware cannot verify. **An unsigned container is
   rejected, not merely flagged.**
4. The file is at least `64 + Image Len + Sig Len` bytes → else *truncated*.
5. The trailer parses as an Ed25519 signature under the trusted key → else *bad signature*. (Checked
   before the image is read.)
6. CRC-32 over the image body matches `Image CRC-32` → else *bad CRC*.
7. Ed25519 verification over §1.3's message succeeds → else *bad signature*.
8. The whole-object extent chain resolves within `MAX_EXTENTS` (§2.3) → else *I/O error*.

Steps 6 and 7 run over a **single streaming pass** of the image: the same bytes feed the CRC and the
signature hash. Verification adds no second read of the card and no image-sized buffer. Corruption
(6) is reported **before** trust (7).

The bootloader performs **no signature check** (§1.2). Its guarantee is verify-before-erase by CRC
over the raw extents, and always leave a bootable image. Signature verification is an
*authorization* gate on arming, not a second integrity gate on flashing.

---

## 2. Boot-state page

One CRC-framed blob written to a dedicated **4 KB RRAM page** (`PAGE_LEN = 4096`). It is one of
three channels between the app and the bootloader; the others are the §3 stage carve and the §4
failed-boot word. RRAMC writes
16-byte lines, so the **encoded length is always a multiple of 16** (guaranteed by construction and
a compile-time assert), and the armer writes whole lines with no read-modify-write.

The blob is a fixed 16-byte header, a tag-specific payload, zero padding, and a trailing whole-blob
CRC-32. `blob_len` (offset 8) is the total encoded length including the CRC; the CRC covers bytes
`0 .. blob_len − 4` (the padding included).

The final 256 bytes of the page are two banks of **attempt lines**, outside the CRC frame: eight
16-byte lines each (`ATTEMPT_LINES = 8`). Offsets 3840–3967 belong to `Armed` installs, offsets
3968–4095 to `Trial` rollbacks. Before publishing either record, the writer zeroes its bank. The
other bank keeps its value, so a reset before the new record commits preserves the previous
record's lines. `Idle` has no lines.

Before each flash of the slot, of up to `1 + FLASH_RETRIES` = 4 passes, the install engine sets
the first clear line of the record's bank to all ones and verifies it by readback. A line with
any nonzero byte is set, including a torn one. A record with a set line is *touched*: the slot may
hold part of an image. With all eight lines set the engine writes the slot no more, and the ladder
parks the record (§4.3). A rewind sets the first line and clears the other seven in one write.

### 2.1 Blob header (16 bytes)

| Offset | Field | Size | Type | Description |
| :-- | :-- | :-- | :-- | :-- |
| 0 | Magic | 4 | `char[4]` | Must be `b"OBCB"` |
| 4 | Format Version | 2 | `uint16` | `0x0003`; readers reject any other value (§2.4) |
| 6 | State Tag | 1 | `uint8` | `0` Idle · `1` Armed · `2` Trial |
| 7 | Reserved | 1 | — | `0` |
| 8 | Blob Len | 4 | `uint32` | Total encoded length, incl. CRC; a multiple of 16 |
| 12 | Generation | 4 | `uint32` | Bumped on every arm; `0` for Idle |

`Generation` is a diagnostic breadcrumb, **not** a replay guard. It is carried for `Armed` and
`Trial`, and recorded inside the `Idle` payload's **Last Outcome** record (§2.2). Its one consumer
is the app's boot-outcome reconcile, which matches the recorded generation against the arm marker it
left behind. Nothing compares generations to *reject* a page. `Idle` pins the header field to `0`;
an arm from `Idle` takes its Last Outcome's generation plus one (`1` with no outcome), so the count
carries across arms (`Armed 1 → Idle (outcome 1) → Armed 2`). A restore records generation `0`,
which no arm uses, and the next arm counts from `1` again. A page that fails
its CRC frame decodes to `Idle` regardless of generation (§2.4).

### 2.2 Payload by State Tag

**Tag `0` — Idle** (`installed: Option<ImageHeader>, previous: Option<StagedRef>,
last_outcome: Option<LastOutcome>`): the header of the running image (for the UI and to seed a
rollback snapshot), the snapshot of the image before it, and the recorded outcome of the arm that
produced this `Idle`.

| Offset | Field | Size | Type | Description |
| :-- | :-- | :-- | :-- | :-- |
| 16 | Has Installed | 1 | `uint8` | `0` none · `1` a header follows |
| 17 | Installed Header | 64 | `ImageHeader` | Present only when Has Installed = 1 (§1.1) |
| … | Has Previous | 1 | `uint8` | `0` none · `1` a `StagedRef` follows |
| … | Previous | var | `StagedRef` | The image before `installed` (§2.3); present only when Has Previous = 1 |
| … | Has Outcome | 1 | `uint8` | `0` none · `1` a Last Outcome record follows |
| … | Outcome Kind | 1 | `uint8` | Present only when Has Outcome = 1: `0` Installed · `1` RolledBack · `2` StageRejected · `3` ArmAbandoned |
| … | Outcome Generation | 4 | `uint32` | Present only when Has Outcome = 1: the `Generation` of the arm this outcome belongs to |

The bootloader's engine (and the app's trial confirm) writes the **Last Outcome** record into the
`Idle` it lands on. `Installed` = the staged image is now running (a confirmed trial, or a trial
given up, §4.4); `RolledBack` = an unconfirmed trial was restored to its snapshot;
`StageRejected` = the staged image failed verification before the app slot was written;
`ArmAbandoned` = the bootloader gave up on an untouched `Armed` record for any other reason and
booted the intact old app (§4.4), or the app found an `Armed` record the bootloader never ran and
downgraded it by the same give-up rule. `Outcome Generation` lets the app's
boot-outcome reconcile bind the outcome to the arm marker it left before the install reboot.
`Has Outcome = 0` is a plain steady-state `Idle` or a fresh device. The record is absent from the
`Armed`/`Trial` payloads.

**Previous** is the snapshot the ladder's Restore flashes back (§4.3). The trial confirm moves the
`Trial` record's Rollback into it. A rollback, a restore, the give-up rule (§4.4), a `previous` that
fails its check, and an app FORMAT of the card leave it absent: the app drops it at the boot after
a FORMAT, when the card holds no rollback reserve.

**Tag `1` — Armed** (`update: StagedRef, rollback: Option<StagedRef>`): an update is staged; the
installer flashes it.

| Offset | Field | Size | Type | Description |
| :-- | :-- | :-- | :-- | :-- |
| 16 | Update | var | `StagedRef` | The staged image to install (§2.3) |
| … | Has Rollback | 1 | `uint8` | `0` none · `1` a `StagedRef` follows |
| … | Rollback | var | `StagedRef` | Snapshot of the outgoing image; present only when Has Rollback = 1 |

**Tag `2` — Trial** (`installed: ImageHeader, rollback: Option<StagedRef>`): a freshly-installed
image is on trial until the app confirms it (§4.1). A restore also writes this record, with the
restored snapshot as Rollback.

| Offset | Field | Size | Type | Description |
| :-- | :-- | :-- | :-- | :-- |
| 16 | Installed Header | 64 | `ImageHeader` | The running image's header (§1.1) |
| 80 | Has Rollback | 1 | `uint8` | `0` none · `1` a `StagedRef` follows |
| 81 | Rollback | var | `StagedRef` | Snapshot to restore on an unconfirmed trial |

After the payload the blob is zero-padded so that `blob_len` (payload end + 4-byte CRC, rounded up
to a 16-byte line) is a multiple of 16. The final 4 bytes at `blob_len − 4` are the whole-blob
CRC-32 over bytes `0 .. blob_len − 4`.

### 2.3 StagedRef (variable)

A staged image resolved to raw SD block extents.

| Offset | Field | Size | Type | Description |
| :-- | :-- | :-- | :-- | :-- |
| +0 | Header | 64 | `ImageHeader` | The staged image's OBCU header (§1.1), self-validating |
| +64 | Len | 4 | `uint32` | Total raw image length, bytes (matches `Image Len`) |
| +68 | Image CRC-32 | 4 | `uint32` | CRC-32/IEEE over the whole raw image — the verify-before-erase check |
| +72 | Extent Count | 2 | `uint16` | Number of extents, `0 … MAX_EXTENTS` |
| +74 | Extents | 8 × count | `Extent[]` | The block runs, in image order |

Each **Extent** is 8 bytes:

| Offset | Field | Size | Type | Description |
| :-- | :-- | :-- | :-- | :-- |
| +0 | Start Block | 4 | `uint32` | First **absolute** 512-byte SD block of the run |
| +4 | Blocks | 4 | `uint32` | Number of 512-byte blocks in the run |

**`MAX_EXTENTS` = 8.** A stored object holds at most eight extent ranges
([`flat-store-format.md`](flat-store-format.md) §5.3), and one range is one contiguous block run.
The armer errors out past this rather than truncating the chain, and the decoder rejects an Extent
Count above `MAX_EXTENTS`.

`Len` and `Image CRC-32` duplicate the embedded header's `Image Len` and `Image CRC-32`, so the
installer reads them without re-decoding the header. They **MUST match** them; decoders MUST reject
a `StagedRef` where either pair disagrees.

**What the extents cover.** The chain locates the **whole staged object**: the armer resolves the
container as-is, so the chain's byte stream begins with the object's own 64-byte OBCU header (§1.1)
followed by the raw image. Everything past `64 + Len` — the signature trailer (§1.3), and the
slack in the object's last extent — is ignored by the installer. `Len` / `Image CRC-32` remain
**raw-image** values: the installer's verify pass reads the leading 64 bytes only to check they
decode to exactly the `Header` recorded above, then CRCs the next `Len` bytes — and its flash pass
writes those same `Len` image bytes to the app slot. Both passes skip the container header and
ignore any trailer bytes in the final SD block.

**The rollback snapshot is unsigned.** The armer's copy of the running image, written from the app
slot into the **rollback reserve** ([`flat-store-format.md`](flat-store-format.md) §3.1, kind `8`)
before an install, is an **unsigned** container (`Sig Scheme` = `0`). The device cannot
reconstruct the original release signature from slot bytes, and nothing needs one: the snapshot
never passes through the armer's scan (§1.4), and the bootloader's rollback path validates it by
CRC. The `StagedRef` the armer records for the snapshot carries the same unsigned header, so the
installer's header-equality check still matches.

### 2.4 Decode rule

**`BootState::decode(&[u8]) -> BootState`** returns `Idle` with no field present
for **anything** but a clean read of a known format: too short, bad magic, a Format Version other
than `3` (§2.1), a `Blob Len` that is out of range or not a multiple of 16, a failed
whole-blob CRC, an unknown State Tag, an unknown Outcome Kind, an Extent Count over `MAX_EXTENTS`, a
`StagedRef` whose redundant `Len`/`Image CRC-32` disagree with its embedded header (§2.3), or a
nested `ImageHeader` whose own CRC fails. The bootloader always receives a sane state, also after a
torn write. What it does with that state is the ladder (§4.3).

---

## 3. Storage-blob stage carve

The microSD card is only reachable through Nordic's **sEMMC soft peripheral** — a
position-independent RISC-V image the FLPR coprocessor executes. The app embeds that image in its
own flash. The 32 KB bootloader cannot. It must not read the image out of the app slot, because the
install engine rewrites the slot while it streams the staged image from the card. The armer **stages
the blob into a dedicated RRAM carve** that the bootloader reads instead.

### 3.1 Layout

A fixed 20 480-byte (`obc_dfu::blobstage::STAGE_LEN`, five 4 KB RRAM pages) region directly **below
the BOOT_STATE page**, taken off the top of the app slot. Nothing else moves — the app base,
BOOT_STATE and SETTINGS keep their addresses:

```
0x0000_0000  obc-boot           32 KB
0x0000_8000  app slot         1976 KB
0x001F_6000  SEMMC_STAGE        20 KB   ← this section
0x001F_B000  BOOT_STATE page     4 KB   (§2)
0x001F_C000  SETTINGS page       4 KB
```

The board generates its linker map from `obc_dfu::layout`, and `obc-boot/memory.x` mirrors it. The carve
length matches the RAM carve the image executes in (`SEMMC_CARVE_BYTES`).

### 3.2 Contents

One 16-byte header line (the RRAMC write-line granularity), then the raw image bytes:

| Offset | Size | Field |
| --: | --: | :-- |
| 0 | 4 | Magic `"OBSB"` |
| 4 | 2 | Stage Version, `0x0002`, little-endian |
| 6 | 4 | Blob Len (bytes), little-endian |
| 10 | 4 | CRC-32/IEEE over the Blob Len blob bytes, little-endian |
| 14 | 2 | Reserved (zero) |
| 16 | Blob Len | The soft-peripheral image, byte-exact |

`blobstage::validate_stage` requires the magic, the version, the Blob Len and CRC of **the one
image a stage holds** (`blobstage::STAGED_IMAGE_LEN`, `STAGED_IMAGE_CRC32`: Nordic's sEMMC firmware
v1.0.0), and blob bytes that match that CRC. A bootloader is flashed once and its driver speaks one
image's register interface, so it runs no other image, and the armer, which reads the stage back
through the same validator, cannot arm with another. An app whose own driver moves to a newer
sEMMC image keeps these bytes for the stage.

The Stage Version changes with anything a reader must understand, which includes the image a stage
holds. A bootloader reads any other version as "nothing staged". Version 1 framed sEMMC firmware
v0.1.1 for the bootloaders before the image was pinned; an app and a bootloader on different sides
of that change abandon every arm (§3.4), and the app in the slot stays.

### 3.3 Armer ordering (normative)

The stage is written **before** the `Armed` page (§2), on the costs-nothing side of the arm's commit
point, which is that page write: blob body first (16-byte lines, zero-padded tail), the CRC-framed
header line **last**, readback-verified through the same validator the bootloader uses, and only
then the boot-state page write. A power cut anywhere before the page write leaves nothing armed; a
torn stage fails its CRC and reads as "never staged". Corollary: **a valid `Armed` or
`Trial`/`Rollback` page implies a valid stage carve.** The stage is idempotent — a re-arm with the
same sEMMC blob skips the write — and inert without a boot-state record, like the rollback snapshot.
A stage that cannot be written or verified aborts the arm (`ArmError::BlobStage`) with the page
untouched.

### 3.4 Bootloader validation (normative)

Before executing a staged image on the FLPR, the bootloader validates — in order — the §3.2 frame,
then the image's own `softperipheral_metadata_t` header (`blobstage::sp_geometry`): soft-peripheral
magic, metadata header version 2, comm id REGIF, not self-booting, the **sEMMC** `softperiph_id`
(`0xE33C` — a different soft peripheral must never be booted as an SD host), the internal footprint
consistency checks, and that the declared image fits the execution carve. The VRI offset is taken
from the validated metadata, never hard-coded.

An untouched record whose carve fails validation is given up (§4.4), and a restore jumps with the
page unchanged. A touched one parks (§4.3).

---

## 4. Failed-boot word and boot ladder

The bootloader is flashed once, so it ends every failure by itself. It counts the boots since the
running firmware last proved itself in a word of RAM that survives every reset but a power-on, and
picks its action from that count, the boot-state page and its attempt lines.

### 4.1 The word

16 bytes of no-init RAM at `0x2000_0000` (`obc_dfu::COUNT_WORD`). Neither the bootloader nor the
app links them.

| Offset | Field | Size | Type | Description |
| :-- | :-- | :-- | :-- | :-- |
| 0 | Magic | 4 | `char[4]` | Must be `b"OBCC"` |
| 4 | Attempts | 4 | `uint32` | The count |
| 8 | Report | 4 | `uint32` | What the entry that wrote the word did, for the app |
| 12 | CRC-32 | 4 | `uint32` | CRC-32/IEEE over bytes `0..12` |

Report values (`count::Report`):

| Value | Name | Meaning |
| :-- | :-- | :-- |
| `0` | `Plain` | Nothing to report |
| `1` | `Reverted` | A Rollback or a Restore put the older firmware in the slot |
| `2` | `RevertFailed` | The entry's rung was a Rollback or a Restore, and it jumps to the slot as it is: the card failed, the older image failed its check, or the give-up rule took over |

A reader takes any other value as `Plain`, and the count counts whatever the report holds.

At every entry the bootloader takes the count of this entry, **`count::at_entry(word, power_on)`**,
and writes it back with report `0`:

- after a power-on (`RESETREAS` reads `0`; the bootloader never clears it), or a word that fails
  its magic or CRC: `1`;
- else the stored count plus one; a result outside `1..=155` is `1`.

Before a jump it writes the word once more, **`count::before_jump(attempts, rung, outcome)`**. Every
other write carries report `0`, so a report lives for one boot.

Other writes:

| Writer | When | Count |
| :-- | :-- | :-- |
| bootloader | after it installs an image | `1` |
| bootloader | after a rollback or a restore, with report `1` | `4` |
| bootloader | a Rollback or a Restore that falls back to a jump, with report `2` | unchanged |
| app | the firmware proved itself: 10 minutes after its first frame on glass, with the panel still drawing | `0` |
| app | a restart the rider or the host asked for, power-off | `0` |
| app | its one automatic restart, for a panel lost in a ride or a card lost for 5 minutes, only when the count is `0` or `1`; the next boot reads `2` and does not restart by itself | `1` |
| app | safe mode's Previous (§4.5) on an `Idle` page, so the next entry restores | `4` |
| app | safe mode's Previous on a `Trial` page, so the next entry rolls back | `3` |

At the 10 minutes the app also confirms a trial (§2.2) and names an image the page does not: an
unsigned header over the linked image (the slot up to the end of `.data`'s load copy), with the
version `<package version>+<git hash>`, so an arm can snapshot it. An arm names it the same way
first, so a factory image has a rollback. Only an `Idle` page arms: until the keep confirms a
trial, its snapshot is the only one in reserve, so an arm is refused (`ArmError::NotKept`) and an
install request is answered `busy` with detail `unkept`. An arm whose naming write fails is refused
too, so no update is armed without a rollback. A fault, a panic, a watchdog reset
and a reset for a failure the app cannot recover from write nothing, so the next entry counts them.

### 4.2 Watchdog

The bootloader adopts the running WDT0 or starts it on every entry, with the shared configuration:
`WDT_TIMEOUT_TICKS` (24 s of the 32,768 Hz clock), running in sleep, paused under debug halt, one
reload register. Both images adopt a live configuration as it is. A watchdog reset counts as a
failed boot. The app feeds it in every waiting loop.

### 4.3 The ladder

The pure function **`ladder(state, attempts, lines, vectors_ok) -> Rung`** decides each entry,
before any write but the count. `vectors_ok` says that the slot's vector table looks bootable: an
initial SP in RAM, a reset vector that is odd and inside the slot.

| Page | 1–3 | 4 | 5 | 6–154 | 155 |
| :-- | :-- | :-- | :-- | :-- | :-- |
| `Idle` | Jump | Jump | Restore if Previous, else Jump | Park | Park |
| `Trial`, untouched | Jump | Rollback if the record has one, else Give up | Give up | Park | Park |
| `Armed`, untouched | 1: Install; 2–3: Give up | Give up | Give up | Park | Park |
| touched, with something to flash | finish: Install or Rollback | finish | finish | Park | Park, rewind |
| all eight lines set | Park | Park | Park | Park | Park, rewind |

- A count outside `1..=155` is `1`.
- An entry after a record's rung means an earlier entry died in that step.
- A touched `Trial` without Rollback follows the untouched row.
- A Jump or a Give up with `vectors_ok` false restores the page's snapshot instead: Restore on an
  `Idle` page with Previous, Rollback on a `Trial` page with Rollback, else Park.
- **Install** flashes the `Armed` record's update, writes `Trial`, sets the count to `1` and jumps.
- **Rollback** flashes the `Trial` record's Rollback, writes `Idle` naming it with Previous absent,
  sets the count to `4` and jumps.
- **Restore** checks the card driver, the card and Previous (header, image CRC) before any write.
  Only then it writes `Trial { installed, rollback: Previous }` and continues as a Rollback, so a
  power cut resumes it. A Previous that fails its check is dropped from the page.
- Install, Rollback and Restore carry `may_jump`, decided at entry: `true` only for an untouched
  record with `vectors_ok`. A failure may end in a jump, after the give-up rule (§4.4) or with the
  page unchanged for a restore, only while `may_jump` is true and no attempt line has been set
  since (`may_fall_back`). A failure after a line write always parks.
- A card that stays dead past the bootloader's retry budget is such a failure. A flash error parks
  at once.
- **Park** waits with the watchdog unfed and the panel pins low, so each watchdog reset enters
  again and counts on. **Rewind** at `155` first clears every attempt line of a touched record but
  the first, so the record stays touched and gets seven more slot writes after the hour of the
  band.
- Before every jump the bootloader checks the vector table again; a bad one parks, and the next
  entry's ladder restores or parks.

### 4.4 Give-up rule

An untouched record is given up on an invalid card driver, a card that stays dead past the
bootloader's retry budget, a failed image check, a failed RRAM write, or an entry after its rung.
The bootloader writes the `Idle` that names the image in the slot (**`BootState::give_up()`**) and
jumps:

| Record | `installed` | Previous | Last Outcome |
| :-- | :-- | :-- | :-- |
| `Armed` | the Rollback's header, if any | absent | `StageRejected` after a failed image check, else `ArmAbandoned` |
| `Trial` | its Installed Header | absent | `Installed` |

A touched record is never given up.

### 4.5 Safe mode

The app reads the word once at start and opens safe mode instead of its normal start on a report,
at a count of `4` or more, or when Back is held as it starts:
**`safe_mode(attempts, report, back_held) -> Option<SafeCause>`**. The cause is `Reverted` on
report `1`, `RevertFailed` on report `2`, else `Crashed` from a count of `4` and `BackHeld` below
it. The device shows the cause and a code: the cause's letter (`C`, `R`, `P`, `B`) and the count.

Safe mode starts the panel, mounts the card and parses nothing on it, and starts the storage task
and USB, so a computer can replace the map. It takes no install request: the link answers one
`busy / safeMode`. It writes no count, confirms no trial, names no image and forgets no Previous,
so a crash in it counts on. It offers two ways out:

- **Restart** writes `0` and resets.
- **Previous**, a hold, is offered when the page names an older image and the card is mounted:
  **`previous(state)`** gives Previous of an `Idle` page or Rollback of a `Trial` page, and the
  count it writes, so the next entry flashes that image back: `4` on `Idle` (the entry at `5`
  restores), `3` on `Trial` (the entry at `4` rolls back).

Neither acts while the store takes a transfer.

---

## Reference implementation

`firmware/obc-dfu` (`no_std`) implements every part of this document. `obc-boot` links it but never
calls the signature half, so no verifier symbol reaches the 32 KB bootloader image.
`host/obc-mkimage` generates keys and produces, signs and inspects §1 containers; `inspect` exits
non-zero on any failure.
