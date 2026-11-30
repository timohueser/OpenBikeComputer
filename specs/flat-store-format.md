# Flat store on-card format

The flat store owns the raw SD card without a partition table or filesystem. A fixed 2 MiB region
precedes the array of equal extents. The fixed
layout and the recorded extent size determine every address. §8 scales the extent size to the card
and §4 stores it.

- Version: format version 1. A decoder refuses an unknown format version. There is no migration:
  an old card is re-initialized (§8).
- Writers: `firmware/obc-storage` (`src/flat/`), on the device and in the simulator
  (`sim/flat-device`).
- Readers: `firmware/obc-storage` (`src/flat/`).
- Code authority: `firmware/obc-storage/src/flat/layout.rs` (geometry constants and address
  arithmetic).
- Test vectors: §4.1, §5.7 and §7.5, pinned by `firmware/obc-storage/src/flat/vectors.rs`.
- Related: [flat store seam and protocol v4](flat-store-protocol.md),
  [ride archive metadata](ride-archive-metadata.md).

The rule of the format: an object never changes. New bytes get new space. One commit makes the new
bytes visible and makes the old bytes free. The active ride is the one exception, and §7 is its one
mechanism.

## Conventions

- Integers are unsigned little-endian unless a field says signed, which is two's complement at the
  stated width. Byte offsets are zero-based.
- Reserved **fields inside a record** are written as zero and MUST be zero when read. Space
  **outside** any record (the region tail of §2, the superblock pad of §4, the catalog tails of
  §5.1) holds whatever an earlier commit or an earlier card left there: nothing reads it, no CRC
  covers it, and initialization does not zero it.
- `MUST`, `MUST NOT`, `SHOULD` and `MAY` have their RFC 2119 meanings.
- A decoder rejects an unknown magic, an unknown format version, a count above its stated capacity,
  a range that leaves the extent area, or arithmetic overflow **before** it uses any derived
  address.
- CRC fields are CRC-32/IEEE: reflected polynomial `0xEDB88320`, initial value and xor-out
  `0xFFFFFFFF`, check value `crc32("123456789") = 0xCBF43926`. The one implementation is
  [`obc-crc`](../firmware/obc-crc); no other polynomial or parameterisation appears in this format.
  A CRC field reads as zero while the bytes it covers are checksummed. CRC detects accidental
  corruption; it is not identity, authentication, or an idempotency proof.

## 1. Media fault model

A 512-byte block write is **not** all-or-nothing. A power cut during programming may corrupt any
block inside the media **program page** being programmed. The program page `P` is a format constant
of **16,384 bytes**, and every region boundary and record stride below is a multiple of it, measured
from physical LBA 0. A write may corrupt blocks inside the page it is programming and does not
corrupt blocks in another page.

A **multi-block write command** is not a unit of atomicity either. A cut inside one leaves an
arbitrary **subset** of its blocks on the card, and the block being programmed is corrupted by the
page rule above (or no block is, if the command stopped cleanly between two blocks). A store may
issue a region's blocks in as few commands as it likes. A record is all-or-nothing only through its
CRC and, when it is too large for one write, its gate. Never through the command count.

Two consequences apply throughout:

- A ride-journal tail is one program page, and its header is a gate in a different program page
  (§7).
- A record too large to write in one shot needs a **gate**: a separate, later, single-block write
  that certifies the body. The gate sits in a page of its own, so programming it cannot damage the
  body it certifies. This is the catalog (§5).

## 2. Card geometry

The store owns the whole card from LBA 0. Blocks are 512 bytes. The first 2 MiB is the fixed region;
the extent area is everything after it.

| LBA range | Blocks | Size | Region |
| :-- | --: | --: | :-- |
| `0 .. 32` | 32 | 16 KiB | superblock copy A (§4) |
| `32 .. 64` | 32 | 16 KiB | superblock copy B (§4) |
| `64 .. 576` | 512 | 256 KiB | catalog copy A (§5) |
| `576 .. 1088` | 512 | 256 KiB | catalog copy B (§5) |
| `1088 .. 1600` | 512 | 256 KiB | ride journal, 16 tail slots × 16 KiB (§7) |
| `1600 .. 2112` | 512 | 256 KiB | 16 page-isolated ride-journal headers (§7) |
| `2112 .. 4096` | 1984 | 992 KiB | reserved; never written and never read |
| `4096 .. ` | — | rest of card | extent area, extents of the recorded size (§6) |

Every boundary is a multiple of 16,384 bytes, so no two regions share a program page, and the
extent area starts on a **2 MiB** boundary. §6 and §6.1 rely on this at every size §8 can pick. An
extent does not begin on a multiple of its own size: at 8 MiB extents, extent 0 still begins at
absolute 2 MiB.

**Block 0 is not an MBR.** Its bytes `510..511` are zero (§4 puts the superblock CRC at `504..508`
for this reason), so a host sees an unformatted device and not a partition table it might try to
repair.

## 3. Identity

Three identities, and no others. Uncommitted bytes are anonymous, and the catalog is the only
durable record of a result.

| Identity | Width | Scope |
| :-- | --: | :-- |
| `StoreId` | 16 bytes | the card. The formatting client supplies a fresh identity at initialization. It stays fixed until the next format, which invalidates the client cache. |
| `ObjectId` | `u64` | store-global, allocated from the catalog header's monotonic cursor, **never reused**. `0` is reserved and names no object. |
| `Revision` | `u64` | per object. `1` for the commit that creates it, `+1` for every commit that replaces it. A writer refuses revision `u64::MAX`. A catalog containing it mounts read-only. |

An object is identified by `ObjectId` alone. `Revision` is the compare-and-swap token every mutation
carries, and the discriminator between the two entries an object may have while a previous revision
is retained (§5.3).

### 3.1 Object kinds

`kind` is a `u16`. This section is the sole authority for the values; the wire contract carries the
same numbers and defines no others.

| Value | Kind | Notes |
| --: | :-- | :-- |
| 0 | invalid | never encoded |
| 1 | route | OBCR payload |
| 2 | trip | the days of a trip, one route each |
| 3 | ride | produced by the device; the one growing object (§7) |
| 5 | map shard | one OBCM object, carrying its terrain inside it (`obcm-map.md` §1.3) |
| 6 | map set manifest | **retired.** No producer writes this kind; the value is not reissued |
| 7 | update package | OBCU image |
| 8 | firmware rollback reserve | extents owned by the store, bytes written by the update path (§5.3) |
| 9 | metadata | device-owned ride archive proofs; [contract](ride-archive-metadata.md) |

## 4. Superblock

Two copies, A and B, of identical bytes. Initialization writes the superblock **once**; nothing in
normal operation updates it, so it carries no gate and no sequence. A mount takes copy A when it
validates and copy B otherwise.

The body is block 0 of the copy. Blocks `1..32` of the copy are outside the record: never written,
never read.

| Offset | Size | Field |
| --: | --: | :-- |
| 0 | 4 | magic `FSSB` (`46 53 53 42`) |
| 4 | 2 | format version, `1` |
| 6 | 2 | zero |
| 8 | 16 | `StoreId` |
| 24 | 8 | total card blocks observed at initialization |
| 32 | 1 | extent size, as the base-2 logarithm of its bytes: `20..=31` |
| 33 | 471 | zero |
| 504 | 4 | CRC-32 over bytes `0..504` |
| 508 | 4 | zero |

The block count and the extent size are the card's **geometry**. Everything else about the layout is
a constant of format version 1. Initialization writes the extent size once and every mount reads it;
nothing derives it a second time.

The size is a **logarithm**, so the field cannot name a size that is not a power of two. A
superblock that breaks either rule below is not a superblock, the same as a failed CRC:

- the recorded value is outside `20..=31`: below the 1 MiB minimum, or above the 2 GiB ceiling at
  which `65,536 × E` is 128 TiB, more than any SD standard defines;
- the recorded size does not cover the recorded card in the 65,536 extents §6's index can name. §8
  never produces such a card, so this is forgery or corruption.

A superblock is otherwise valid when its magic, version and CRC all check. The extent *count* is not
stored: §6 recomputes it from the block count and the recorded size at every mount.

If a mount observes a card larger than `total card blocks`, the surplus is unused. A card smaller
than that value is refused as damaged or swapped, never truncated.

### 4.1 Vectors

Two cards, both with `StoreId = 8F2C41D96B074EA3B1559C207DE83466`.

A 32 GB card: 62,914,560 blocks, 30 GiB. §8 gives it the 1 MiB minimum (`log2 = 20 = 0x14`), and §6
recomputes 30,718 extents.

```
0000  46 53 53 42 01 00 00 00 8F 2C 41 D9 6B 07 4E A3
0010  B1 55 9C 20 7D E8 34 66 00 00 C0 03 00 00 00 00
0020  14 ..                                     (zero to 504)
01F8  B7 4C 74 53 00 00 00 00
```

CRC-32 over bytes `0..504` is `0x53744CB7`.

A 128 GiB card: 268,435,456 blocks. A fixed 1 MiB extent would need 131,070 extents, more than the
index names. §8 gives it 2 MiB extents (`log2 = 21 = 0x15`), and §6 recomputes 65,535.

```
0000  46 53 53 42 01 00 00 00 8F 2C 41 D9 6B 07 4E A3
0010  B1 55 9C 20 7D E8 34 66 00 00 00 10 00 00 00 00
0020  15 ..                                     (zero to 504)
01F8  2D E7 37 E3 00 00 00 00
```

CRC-32 over bytes `0..504` is `0xE337E72D`.

## 5. Catalog

The catalog names every object that exists and the extents each one occupies, and nothing else. The
free-extent bitmap is its complement, recomputed at mount; there is no free list on the card.

Two copies alternate. One commit writes the inactive copy and then its gate; the gate is the moment
the new bytes become the truth.

### 5.1 Copy layout

Each copy is 256 KiB = 512 blocks = 16 program pages.

| Blocks (copy-relative) | Bytes | Content |
| :-- | :-- | :-- |
| `0` | `0 .. 512` | catalog header (§5.2) |
| `1 .. 480` | `512 .. 245760` | entry array, 1916 × 128 bytes (§5.3) |
| `480` | `245760 .. 246272` | gate sector (§5.4) |
| `481 .. 512` | `246272 .. 262144` | outside the record: never written, never read |

The **body** is the header followed by exactly `entry count` entries (`512 + entry_count × 128`
bytes) and nothing else. Bytes of the entry array beyond the live prefix are whatever an earlier
commit left there; nothing reads them and no CRC covers them. So a commit writes
`1 + ceil(entry_count / 4)` blocks, not 480 (§5.5).

The gate occupies a program page of its own (blocks `480..512`), so programming the gate cannot
damage the last entries of the body it certifies.

Entry capacity is `479 × 4 = 1916`, and `512 + 1916 × 128 = 245,760` bytes fills blocks `0..480`
exactly.

### 5.2 Header

| Offset | Size | Field |
| --: | --: | :-- |
| 0 | 4 | magic `FSCT` (`46 53 43 54`) |
| 4 | 2 | format version, `1` |
| 6 | 2 | entry stride, `128` |
| 8 | 16 | `StoreId` |
| 24 | 8 | commit sequence |
| 32 | 8 | next `ObjectId` to allocate |
| 40 | 2 | entry count, `0..=1916` |
| 42 | 470 | zero |

The commit sequence starts at `1` at initialization and increments by exactly one per commit. It is
store-global and never wraps. A client uses it to tell whether its cached listing is stale. It is a
staleness hint, not a version a client may pin bytes to (§5.5 step 2).

`next ObjectId` is strictly greater than every `ObjectId` in the array and is never rewound; a
removed object does not return its id. A commit that **creates** an object must name an id at or
beyond the cursor, and one below it is refused: a reader's hold is keyed by `(ObjectId, Revision)`,
and a re-created key over different extents would serve a removed object's bytes under a live
identity.

The header carries no CRC of its own: it is part of the body, and the gate certifies the body.

### 5.3 Entry

Exactly 128 bytes. One entry names one revision of one object.

| Offset | Size | Field |
| --: | --: | :-- |
| 0 | 2 | kind (§3.1), nonzero |
| 2 | 2 | flags (below) |
| 4 | 1 | range count, `1..=8` |
| 5 | 1 | display-name length, `0..=48` |
| 6 | 2 | zero |
| 8 | 8 | `ObjectId`, nonzero |
| 16 | 8 | `Revision`, nonzero |
| 24 | 8 | payload length in bytes |
| 32 | 4 | payload CRC-32 over the whole payload |
| 36 | 4 | route added time, UTC Unix seconds; `0` = unknown |
| 40 | 32 | 8 × extent range: `u16 first extent`, `u16 extent count` |
| 72 | 48 | display name, UTF-8, unused bytes zero |
| 120 | 8 | zero |

Ranges `range count .. 8` are all zero. Each live range has a nonzero extent count, lies wholly
inside the extent area, and does not overlap any other range of any entry. The mount that builds the
free bitmap (§5.6) checks this and fails the copy if it does not hold. Ranges are in payload order:
range `i` carries the payload bytes that follow range `i-1`.

The ranges MUST cover at least `ceil(payload length / E)` extents, where `E` is the card's recorded
extent size (§4, §6). They may cover more only while the `RECORDING` or `RESERVED` flag is set. The
commit that publishes any other entry trims it to its payload, so the tail of the last extent is the
only slack an ordinary object carries. A **zero-length object is therefore unrepresentable** without
one of those flags: `range count` is at least `1` and every live range holds at least one extent. An
object with no bytes is a `Remove`, not a `Put`.

Flags:

| Bit | Name | Meaning |
| --: | :-- | :-- |
| 0 | `RECORDING` | the active ride. Payload length and CRC are the values of the last commit, not of the current recording; the ride journal (§7) is authoritative for what is beyond them. At most one entry in the catalog carries it. |
| 1 | `RETAINED` | a non-head revision kept by the store. |
| 2 | `RESERVED` | the entry owns extents and the store does not write the payload. Only kind 8 uses it; the device's update path writes those bytes and the bootloader reads them. Payload length is zero and `read` on it is refused. |
| 3 | `ASSISTANT_ACCEPTED` | the exact immutable Route payload was accepted by Navigator. It is valid only for Route entries without `RECORDING` or `RESERVED`. |

Bits `4..15` are zero. The acceptance flag is set by an `Amend` with unchanged ObjectId,
revision, payload length, and CRC in the checkpoint transaction described in
[Ride archive metadata](ride-archive-metadata.md). A fresh payload cannot carry this flag.
Catalog copying preserves it. Clearing the checkpoint does not clear acceptance.

**Display name** is the name a menu shows. It is UTF-8, at most 48 bytes, and the store does not
normalise, trim or case-fold it. An empty name (length `0`) is legal: a ride has none until it is
finalised.

**Ordering and uniqueness.** Entries are sorted ascending by `(ObjectId, Revision)` and the pair is
unique. A lookup finds the first matching object by binary search over the live prefix, then checks
at most two entries for its revisions. The byte image of the catalog is a function of the store's state.

For one `ObjectId` the array holds either one entry, or exactly two of which precisely one carries
`RETAINED`. The entry without `RETAINED` is the **head** and has the greater `Revision`, so the
retained one sorts *before* it. Every entry of one `ObjectId` has the same kind. A copy that violates
any of this is structurally invalid.

### 5.4 Gate sector

The gate is the commit. It is one 512-byte block, written and synchronized after the body is
synchronized, and it is the only thing that makes the body it names authoritative.

| Offset | Size | Field |
| --: | --: | :-- |
| 0 | 4 | magic `FSCG` (`46 53 43 47`) |
| 4 | 2 | format version, `1` |
| 6 | 2 | copy index: `0` for A, `1` for B |
| 8 | 16 | `StoreId` |
| 24 | 8 | commit sequence, equal to the body's |
| 32 | 2 | entry count, equal to the body's |
| 34 | 2 | zero |
| 36 | 4 | body CRC-32 over the `512 + entry_count × 128` body bytes |
| 40 | 464 | zero |
| 504 | 4 | gate CRC-32 over bytes `0..504` |
| 508 | 4 | zero |

Gate validity has two tiers, because selecting a copy and trusting one are different questions and
the body read sits between them.

A gate is **well-formed** when its magic and version are known, its copy index equals its physical
position, its `StoreId` equals the superblock's, its gate CRC checks, and its entry count is within
capacity. These five depend only on the 512 gate bytes, so the two gate reads of §5.6 step 2 decide
them, and copy selection and the sequence high-water mark use only well-formed gates. No field of a
gate that is not well-formed is ever read, so garbage in a dead gate's sequence field cannot poison
the high-water mark or burn sequence space.

A gate is **valid** when it is well-formed **and** its body CRC equals a fresh CRC of the body it
describes. Only a valid gate certifies a catalog. There is no partially valid gate and no repair
path. The gate CRC covers the body-CRC field, so the body CRC has no mirror or complement.

**Invalidating** a gate means writing 512 zero bytes over exactly that block and synchronizing. An
all-zero gate fails magic and CRC, so invalidation needs neither a sentinel value nor a
read-modify-write.

### 5.5 Commit

A commit is the only durable state transition an object undergoes. Payload bytes are written and
synchronized **before** it begins. Extents that hold uncommitted bytes are held in RAM only, so a
cut at any point before step 3 leaves those bytes anonymous and their extents free at the next
mount.

Let `A` be the copy the store is **currently serving** (the one mount selected in §5.6, or the one
the last commit wrote) and `B` the other. The target follows the served copy, not the gate
sequences: mount falls back to the older copy when the newer one's gate is well-formed but its body
fails, and a commit that then overwrote the served copy would leave the card with no valid catalog.

1. Invalidate `B`'s gate; synchronize.
2. Write `B`'s body (one header block, then `ceil(entry_count / 4)` entry blocks) with a commit
   sequence one greater than the highest any gate on this card has carried; synchronize. That
   high-water mark comes from every **well-formed** gate mount saw (§5.4), not only from the one
   whose body validated, so a fallback alone cannot make the sequence repeat. It is not global
   uniqueness: step 1 erases the gate that carried the mark, so a cut inside the commit after a
   fallback can still reissue a sequence. The sequence is a staleness hint, not a version a client
   may pin bytes to. A card whose high-water mark has reached `u64::MAX` is read-only, whether the
   mark was there at mount or the commit that reached it has just landed. Reads are still served,
   as for an exhausted `Revision` (§3).
3. Write `B`'s gate; synchronize.

After step 3 succeeds, the store's truth is `B`. A cut before gate publication leaves `A` valid
and the new payload anonymous. A cut during the gate write or its synchronization can leave either
`A` or a complete `B` authoritative. A torn gate fails its CRC and does not certify the new body.

A reported error from the final gate write or its synchronization does not prove that publication
failed. The mounted store MUST enter `RemountRequired` and preserve its served catalog, reservations,
and held extents until a fresh mount selects durable authority. It MUST refuse allocation, payload
writes and patches, commits, journal checkpoints, and formatting. Cancellation MUST NOT return an
allocation to the free map. Closing a handle releases its hold but MUST NOT reclaim extents from the
uncertain catalog. Already open handles can still read their exact pinned bytes.

Fresh opens and catalog listings MUST refuse authority in this mode, including an empty listing or
an iterator created before the failure. The wire reports `readOnly` / `catalogUnreadable`
([protocol](flat-store-protocol.md) §3.9). Errors before the final gate publication keep their
ordinary retry and cancellation behavior.

Step 1 exists because `B`'s old gate names an old entry count and an old body CRC, which a partially
rewritten body can satisfy in the prefix that count selects. Invalidating first makes "body not yet
certified" the only intermediate state.

The cost is `ceil(n/4) + 3` block **writes** and three synchronizations, and two passes over the
array's `ceil(n/4)` blocks: one to check everything the batch would write against §5.3 before the
card is touched, one to write it.

The block count is normative; the time it takes is not. A store may issue these blocks in as few
multi-block commands as it likes. This section fixes the blocks, their addresses, their contents,
and their order relative to the three synchronizations. A cut inside a wide command is still a cut,
and §1 isolates per program page whatever command was programming it.

### 5.6 Mount

1. Read superblock A block 0; on failure read superblock B. Neither valid ⇒ the card is not a flat
   store: initialization (§8) is the only transition, and it is destructive and explicit. Validity
   here includes §4's two geometry rules. The mount takes from the winning copy the extent size that
   every address below is computed from, §6's count included.
2. Read both gate blocks (2 reads) and consider only the **well-formed** ones (§5.4). The highest
   commit sequence any of them carries is the sequence high-water mark §5.5 continues from. No
   well-formed gate ⇒ read-only, evidence preserved: a valid superblock implies a catalog was
   written (§8) and §5.5 never leaves both gates ill-formed, so this is media damage. Two
   well-formed gates at equal sequences is also corruption and mounts read-only. Otherwise order
   them by sequence, greatest first.
3. Promote to **valid**: read the leading candidate's body (`1 + ceil(entry_count / 4)` blocks)
   and check the body CRC and every structural rule of §5.3. On failure, fall back to the next
   candidate and repeat. None valid ⇒ read-only, evidence preserved, no repair. The copy that
   succeeds is the one the store **serves**, and §5.5's next commit targets the other one.
4. Build the free-extent bitmap: every extent free, then mark the ranges of every entry used. An
   overlap is a structural failure of that copy.
5. If exactly one entry carries `RECORDING`, read the 16 ride-journal headers and validate candidate
   tail slots to recover the ride (§7.3). Otherwise the journal is not read at all.

Those five steps are the whole of mount. There is **no journal replay** (the catalog copy *is* the
commit), **no garbage collection** (an extent is free exactly when no entry names it) and **no
recovery scan** (nothing on the card can be committed that the winning gate does not describe). With
no recording and no fallback, a mount reads 3 blocks plus the live catalog prefix (261 blocks at
1,025 entries). As in §5.5, the block count is normative and the time is not.

A rollback reserve remains allocated across mount. When the device publishes a new rollback
snapshot, the same commit removes stale reserves ([`flat-store-protocol.md`](flat-store-protocol.md) §4).

### 5.7 Vectors

A catalog holding two entries: route `ObjectId 1` at `Revision 3`, and a ride recording under
`ObjectId 2` at `Revision 1`. `StoreId` as in §4.1; commit sequence `7`; next `ObjectId` `3`.

Header, block 0 of the copy (bytes `42..512` are zero):

```
0000  46 53 43 54 01 00 80 00 8F 2C 41 D9 6B 07 4E A3
0010  B1 55 9C 20 7D E8 34 66 07 00 00 00 00 00 00 00
0020  03 00 00 00 00 00 00 00 02 00 00 00 00 00 00 00
```

Entry 0: route, 1 range (extent 12, 1 extent), 42,137 bytes, payload CRC `0x9C4A7E21`, name
`"Grimsel Loop"`:

```
0000  01 00 00 00 01 0C 00 00 01 00 00 00 00 00 00 00
0010  03 00 00 00 00 00 00 00 99 A4 00 00 00 00 00 00
0020  21 7E 4A 9C 00 00 00 00 0C 00 01 00 00 00 00 00
0030  00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
0040  00 00 00 00 00 00 00 00 47 72 69 6D 73 65 6C 20
0050  4C 6F 6F 70 00 00 00 00 00 00 00 00 00 00 00 00
0060  00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
0070  00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

Entry 1: ride, `RECORDING`, 1 range (extent 13, 32 extents, a 32 MiB reserve on this card's 1 MiB
extents), length and CRC zero, no name:

```
0000  03 00 01 00 01 00 00 00 02 00 00 00 00 00 00 00
0010  01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
0020  00 00 00 00 00 00 00 00 0D 00 20 00 00 00 00 00
0030  ..                                        (zero to 128)
```

The body is those 768 bytes (`512 + 2 × 128`); its CRC-32 is `0x9C1D23F9`.

Gate of copy A:

```
0000  46 53 43 47 01 00 00 00 8F 2C 41 D9 6B 07 4E A3
0010  B1 55 9C 20 7D E8 34 66 07 00 00 00 00 00 00 00
0020  02 00 00 00 F9 23 1D 9C 00 00 00 00 00 00 00 00
0030  ..                                        (zero to 504)
01F8  B8 31 55 93 00 00 00 00
```

Gate CRC-32 over bytes `0..504` is `0x935531B8`.

## 6. Extent area

The extent area begins at LBA 4096 and is a flat array of equal extents of `E` bytes, `E / 512`
blocks each. Extent `k` begins at LBA `4096 + (E / 512) × k`.

`E` is **not** a constant of this format. Initialization chooses it once, by the rule of §8, and
records it in the superblock, the only place it is written. Every card of 64 GiB or less gets the
1 MiB minimum. `E` is always a power of two between 1 MiB and 2 GiB, so `E / 512` is a whole number
of blocks and a multiple of the 16,384-byte program page.

```
extent_count = max(0, total_card_blocks - 4096) / (E / 512)      // integer division
```

`extent_count` MUST be at most 65,536, the count the entry's `u16` extent index names. §8's rule
guarantees it for every card initialization accepts. §4's decoder refuses a superblock that violates
it and does not cap the count, because the capped tail would be space the superblock claims and no
index reaches.

**The index is fixed and the grain scales.** 65,536 extents is an 8 KiB resident free bitmap at
every card size. The cost is granularity: on a card above 64 GiB an object wastes up to `E - 1`
bytes in the tail of its last extent, and there is **no sub-extent allocator**. An object is a whole
number of extents or it is nothing.

### 6.1 Addressing

An object's payload is the concatenation of its ranges in order. With ranges `(f_i, c_i)` and
cumulative byte starts `s_0 = 0`, `s_{i+1} = s_i + c_i × E`, payload offset `o` lies in the range `i`
with `s_i <= o < s_{i+1}`, and

```
lba   = 4096 + (E / 512) * f_i + (o - s_i) / 512
inner = (o - s_i) % 512
```

That is the whole read path: at most eight comparisons and two divisions by constants, no
indirection block, no chain walk, no cache.

The extent area starts on a 2 MiB boundary and `E` is a power of two of at least 1 MiB, so every
extent begins on a program page and every `s_i` is a multiple of one. Therefore **any payload offset
that is a multiple of 16,384 maps to a page-aligned LBA**, at every `E`. §7 relies on that.

Example, with the route entry of §5.7 (range `(12, 1)`) on that card's `E` of 1 MiB: payload offset
40,960 is in range 0, so `lba = 4096 + 2048 × 12 + 40960 / 512 = 4096 + 24576 + 80 = 28,752`, inner
offset 0. The same entry on a card of 2 MiB extents puts it at `4096 + 4096 × 12 + 80 = 53,328`: an
extent index means what the card's superblock says it means, and nothing in the entry changes.

### 6.2 Allocation

Allocation is first-fit over the free bitmap, in ascending extent order, and the result is at most 8
ranges. An allocation that cannot be expressed in 8 ranges is **refused**: the caller sees a
refusal, never a partial object and never a rewritten card. The worst case of fragmentation is a
refused allocation, never corruption. There is no object mover in format version 1.

An allocation is RAM state until the commit that names its extents in an entry. It is released by an
explicit cancel, by the store's drop, and by mount, which rebuilds the bitmap from the catalog and
so cannot see it.

**Extents named by no entry are free, immediately.** A commit that replaces an object frees the old
extents at the moment its gate lands. The one exception is a reader: while an open handle names an
entry, the store keeps that entry's extents out of the allocator even after a commit has removed it,
and returns them when the last handle closes. This hold is RAM-only and has no durable record: after
a reboot the extents are free, and no reader is left.

Finding which of a closing hold's extents the catalog still names is a read, and a read can fail. A
failed read is not evidence that an entry is gone: those extents stay allocated until an entry that
names them is removed, or until the next mount rebuilds the bitmap from the catalog. Handing out an
extent that a live entry names would put two objects on the same bytes, an overlap that only a mount
detects, after which the catalog copy that carries it is unreadable.

## 7. Ride journal

A ride grows for hours. The journal is the only place in this format where bytes become durable
without a commit.

The region holds 16 **16 KiB tail slots** followed by 16 page-isolated headers. Each slot is a full
snapshot of the ride bytes after the flushed payload prefix; the recorder does not keep that
snapshot in RAM. Tail slot `k` is the 32 blocks at LBA `1088 + 32 × k`; its header is block 0 of
the program page at `1600 + 32 × k`. No header shares a program page with a tail or another header.
A checkpoint writes and synchronizes the tail first, then writes and synchronizes the header. The
header is the gate, and its CRC covers itself plus the full tail slot.

### 7.1 Slot

The header is a 512-byte record in its own program page:

| Offset | Size | Field |
| --: | --: | :-- |
| 0 | 4 | magic `FSRJ` (`46 53 52 4A`) |
| 4 | 2 | format version, `1` |
| 6 | 2 | slot index, `0..=15`, equal to its physical position |
| 8 | 16 | `StoreId` |
| 24 | 8 | ride `ObjectId` |
| 32 | 8 | ride entry `Revision` |
| 40 | 8 | checkpoint sequence, from `1`; `sequence mod 16` equals the slot index |
| 48 | 8 | flushed length, a multiple of 16,384 |
| 56 | 4 | tail length, `0..=16384` |
| 60 | 4 | payload CRC-32 over `[0, flushed length + tail length)` |
| 64 | 32 | 8 × extent range, copied verbatim from the ride's catalog entry |
| 96 | 96 | opaque, versioned recorder resume image |
| 192 | 2 | flags: bit 0 `PROOF`; all other bits zero |
| 194 | 6 | zero |
| 200 | 8 | referenced proof sequence for a logical rollover gate; zero otherwise |
| 208 | 296 | zero |
| 504 | 4 | slot CRC-32 over this header with the field zero, followed by the full 16,384-byte tail slot |
| 508 | 4 | zero |

The corresponding 16,384-byte tail slot contains the tail bytes followed by zero to the end of the
page. Space after the 512-byte header record in its isolated page is outside the record and is never
read.

For a logical slot, the ride's payload at this checkpoint is `extents[0 .. flushed length]` followed
by the slot's first `tail length` tail bytes. The total is `flushed length + tail length`; it is
derived, not stored. The 96-byte resume image belongs to the recorder: storage preserves it
byte-for-byte and CRC-protects it as part of precisely this logical checkpoint, but never decodes
it.

A `PROOF` slot has exactly 16,384 tail bytes, a zero referenced-proof sequence and a zero resume
image. It is immutable source evidence for one payload-page copy and is **never itself a logical
checkpoint**. A non-proof slot normally has a zero referenced-proof sequence. During rollover it
instead names the immediately preceding proof sequence (`proof + 1 == logical sequence`); recovery
requires both records before it can expose that logical slot.

The extent ranges are copied into the slot as a **cross-check**; recovery already has the catalog
entry. A slot whose ranges differ from that entry's is rejected, so a slot left by an earlier ride
over reused extents is not read as this one's.

### 7.2 Recording

Ride start is one commit: allocate a **32 MiB reserve** (`ceil(32 MiB / E)` extents, 32 of them on
a card of the 1 MiB minimum, roughly 400 hours at the ride payload's byte rate) and put an entry of
kind `ride` with `RECORDING` set, length and CRC zero. No further commit happens until the ride
ends, so the reserve is taken up front, and a start that cannot get it in 8 ranges fails.

A checkpoint comes due after **10 seconds**. After a checkpoint write fails, the recorder waits
30 seconds before retrying it.

1. The recorder lends only the points appended since the last checkpoint that returned success,
   together with the running payload CRC and resume image. The production bound is sixteen 20-byte
   samples plus the 154-byte final footer ([ride object](ble-interface.md) §7.2): **474 bytes**,
   independent of the durable tail length.
2. Storage reads the previous logical slot in bounded chunks, folds its CRC while copying it into the
   next slot, appends the lent bytes, and zero-pads to 16,384 bytes. A bad source CRC refuses the
   checkpoint before its header is written. If the reconstructed tail is shorter than 16,384 bytes,
   synchronize it, then write and synchronize its page-isolated header. The checkpoint is complete.
3. If the reconstructed tail reaches 16,384 bytes, first write and synchronize a `PROOF` tail slot
   containing **exactly its first 16,384 bytes**, then write and synchronize that proof header.
4. Before touching the payload page, write and synchronize the next, **logical** slot: advance its
   flushed length by 16,384, put the remainder (possibly empty) in its tail, copy the checkpoint's
   payload CRC and resume image, and name the proof sequence in its header.
5. Only after both gates are durable, copy the proof slot's identical 16,384 bytes to the payload page
   at the old flushed length and synchronize. A successful call consumes the complete lent append;
   the recorder clears its 474-byte buffer. The seam admits at most one page crossing per call, so
   this is at most one proof/logical pair.

The rare boundary is a **two-slot rollover**, including when the remainder is empty: one checkpoint
sequence gates the exact full page and the next gates the aligned, recorder-visible state. Checkpoint
sequence counts durable headers, not timer ticks. In ordinary riding this extra slot is consumed only
when the tail crosses a 16 KiB boundary.

Checkpoint sequence never wraps. Before writing any tail or header, the writer verifies that the
ordinary slot's following sequence—or both rollover slots and their following sequence—is
representable. Exhaustion refuses without touching media. Recovery likewise rejects a restamped
logical slot at `u64::MAX`, because no writer following this rule can have produced it.

The two headers before the payload write keep write-once exact without exposing a recorder-invalid
16,384-byte boundary (the ride sample is 20 bytes). Every payload page is byte-for-byte present in a
valid proof before its extent page is touched, and the paired logical gate preserves the spill,
payload CRC and resume state. A cut before the logical gate falls back to the previous logical
checkpoint; a lone proof never advances recovery. A cut during or after the payload write selects
the logical gate only after recovery has verified the proof and completed or repaired the page from
those **same bytes**.

Within each slot transaction, the tail precedes its header. A cut while replacing a tail may leave
the old header intact, but its CRC no longer matches the tail and recovery skips it. A cut while
writing the header tears only that header's isolated page. Only after the final synchronization can
the new header/tail pair be selected.

A checkpoint that fails before its logical gate leaves the caller holding the exact bounded append and
retries from the last call that reported success. The recorder accepts no more samples while that call
is unresolved. If the proof and logical gates are durable but the payload copy fails, the resident
store records that pending proof: the exact retry first completes the identical copy without rewriting
either authoritative header, recognizes that the logical gate already includes the append, and returns
success without applying it twice. The recorder must not recompute its resume image or append the final
footer until that exact retry succeeds. It may instead discard the ride with an atomic catalog remove;
the proof and payload bytes are then unreachable. A reboot follows the same repair rule from the two
headers.

An ordinary checkpoint therefore performs at most one bounded 16 KiB source read and one 16 KiB slot
write, plus its header gate; rollover performs the fixed proof/logical pair and one payload-page
copy.

The binding limit on the tail is the slot's 16,384-byte page, not the `u32` field that measures it.
Step 2 leaves at most 16,383 bytes behind, so every possible page remainder fits; no header inside
the tail page consumes payload capacity. A header claiming a tail above 16,384 is invalid.

Ride end: flush whatever the tail still holds (a partial page, whose bytes are all in the last slot,
so a cut during it is recovered by comparing each destination block and repairing only mismatches),
then one commit that clears `RECORDING`, sets the final length and payload CRC, and trims the ranges
to `ceil(length / E)` extents, freeing the rest of the reserve. The 16 slot headers are then zeroed.
A cut during that zeroing is harmless: no entry carries `RECORDING`, so §5.6 never reads them.

Finish I/O is independent of ride length: the store validates and copies only the selected 16 KiB
tail slot, commits one catalog, then clears the fixed header ring. No finish-time conversion or
prefix scan is permitted.

### 7.3 Recovery

Read the 16 headers. A logical slot is a candidate when its magic, version, slot index, `StoreId` and
tail-length bound all check, its `ObjectId`, `Revision` and ranges equal those of the entry carrying
`RECORDING`, and its CRC checks over the header plus its full tail page. A proof is never a candidate.
A logical slot that references a proof is a candidate only if that exact proof header and tail also
validate, its old flushed length is exactly one page behind, and recovery has compared and, when
needed, copied and synchronized the proof bytes at that payload offset. A repair read, write or sync
failure makes the mount fail closed; it does not fall back to an empty or older ride and it is retried
on the next boot. Take the valid logical candidate with the greatest checkpoint sequence. Recovery
reads all 16 one-block headers but reads tail pages only from newest to oldest until one validates,
and only when an entry says a ride was recording.

**The payload CRC is a seed, not a verification obligation.** It gives the resumed session the
running CRC, so the commit that ends the ride can state the whole ride's CRC without re-reading it.
A recovery MAY re-read `extents[0 .. flushed length]` and check the CRC of that prefix followed by
the tail against the field, and a host harness should. A device MUST NOT make that read a
precondition of mounting: a full-prefix read on every boot is the recovery scan this format does not
have. A device that does check SHOULD bound the read to the last flushed page, which is the only
region a cut can have damaged.

Recovery leaves the durable tail snapshot store-owned and hands the recorder only the recovered total
length, payload CRC and opaque resume image; its append buffer starts empty. Random access to recovered
bytes remains available for the fixed-size validation reads needed by continuation or finalisation.
**Recording resumes at checkpoint sequence `recovered + 1`**, never at `1`: a restarted count would
leave stale slots of the same ride with greater sequences, and the next recovery would roll the ride
back to one of them.

A catalog entry carrying `RECORDING` with no valid logical slot is the durable state between the ride
start commit and its first checkpoint. Recovery exposes it as a zero-length ride at checkpoint
sequence zero, with zero CRC and zero resume image, so the recorder can continue or discard it. An
unpaired proof does not change that state.

### 7.4 Loss cap

Every power cut loses at most the points recorded since the newest **valid** slot. A cut that tears
the slot being written costs the interval before it as well. With checkpoints on the 10-second cadence, the bound is
**two intervals, about 20 seconds of track**. Media failures can extend the time between durable
checkpoints (§7.2). Earlier bytes survive because a payload page is only written from bytes a slot
already holds.

### 7.5 Vector

Slot 9 of a ride under `ObjectId 2`, `Revision 1`, checkpoint sequence 41, 245,760 bytes flushed (15
pages), 3,712 bytes of tail, ranges as in §5.7. The tail bytes of this vector are
`tail[i] = (i × 7 + 3) mod 256` for `i < 3712` and zero after.

Header record:

```
0000  46 53 52 4A 01 00 09 00 8F 2C 41 D9 6B 07 4E A3
0010  B1 55 9C 20 7D E8 34 66 02 00 00 00 00 00 00 00
0020  01 00 00 00 00 00 00 00 29 00 00 00 00 00 00 00
0030  00 C0 03 00 00 00 00 00 80 0E 00 00 C7 03 1B 5E
0040  0D 00 20 00 00 00 00 00 00 00 00 00 00 00 00 00
0050  ..                                        (zero to 504)
01F8  EF 78 91 7D 00 00 00 00
```

Tail slot:

```
0000  03 0A 11 18 1F 26 2D 34 3B 42 49 50 57 5E 65 6C
0010  ..                                        (tail to 3712, then zero to 16384)
```

The slot CRC-32 over the header with bytes `504..508` zero followed by the 16,384-byte tail slot is
`0x7D9178EF`. The payload CRC field `0x5E1B03C7` is a declared value covering payload bytes
`[0, 249472)`, which this vector does not carry.

## 8. Initialization

Initialization is explicit, destructive, and the only transition into this format. A card that is not
already a valid flat store is never written to implicitly.

1. Take the fresh `StoreId` supplied by the caller ([protocol §3.10](flat-store-protocol.md#310-format))
   and choose the extent size from the observed card capacity:

   ```
   E = max(1 MiB, ceil(total_card_blocks × 512 / 65,536)) rounded up to a power of two
   ```

   §4 records this value and §6 computes every address from it. The rule divides by the whole card,
   not by the extent area, so `E` is conservative and `extent_count` is strictly below 65,536.
   Initialization refuses a card past `65,536 × 2 GiB` (128 TiB), which no SD standard defines: a
   superblock whose size cannot cover its own card would not mount.
2. Zero block 0 of superblock copy A and of copy B; synchronize.
3. Zero the gate block of catalog copy B; synchronize.
4. Zero the 16 page-isolated ride-journal header records; synchronize.
5. Write catalog copy A's body (header with commit sequence `1`, next `ObjectId` `1`, entry count
   `0`), then its gate; synchronize each.
6. Write superblock copy A, then copy B, both carrying `E`; synchronize.

**The superblocks are destroyed first and written last, and that bracket is the invariant.** A valid
superblock implies a valid catalog: a cut anywhere after step 2 and before step 6 leaves a card that §5.6
step 1 classifies as *not a flat store*, which is the destructive-initialization path and not a
data-loss one. Step 2 makes this hold when the card is **already** a flat store (re-initialization
is the ordinary case): without it, the old superblock at LBA 0 would validate up to step 6, and a cut
in between would leave a card that mounts with a valid `StoreId` and no catalog.

A mount after step 6 finds copy A valid and copy B ill-formed, an empty catalog, and every extent
free. There is no migration path from any other layout: an old card is re-initialized, and every
object on it is gone.

## 9. Capacities

Format constants and product limits, gathered for reference. Each is normative in the section that
defines it, not here.

| Limit | Value |
| :-- | --: |
| Program page | 16,384 bytes |
| Extent size | card-scaled (§8): 1 MiB minimum, 2 GiB maximum, a power of two |
| Extent-area start | LBA 4096 |
| Extents addressable | 65,536 — 64 GiB of extent area at the minimum, 128 TiB at the maximum |
| Free bitmap, resident | 8 KiB, at every extent size |
| Catalog copies | 2 × 256 KiB |
| Catalog entries | 1916 |
| Catalog entry | 128 bytes |
| Extent ranges per object | 8 |
| Display name | 48 UTF-8 bytes |
| Ride journal tail slots | 16 × 16 KiB |
| Ride journal headers | 16 × 512-byte records, each isolated in one 16 KiB page |
| Ride journal tail per slot | 16,384 bytes |
| Ride checkpoint cadence | 10 s |
| Ride recorder append buffer | 474 bytes (16 × 20-byte samples + 154-byte footer) |
| Ride reserve at start | 32 MiB (32 extents at the 1 MiB minimum) |
| Rides recording at once | 1 |
| Retained previous revisions per object | 1 |
| Commits per second, design budget | ~1 |

## 10. Route upload age

Catalog entry bytes `36..40` store the route added time as a little-endian `u32`.
A fresh route publication records the trusted device UTC time. An unknown clock records zero.
An amendment preserves the date. A fresh replacement starts a new age. Non-route objects use zero.
The field is device-local and is not part of the protocol LIST metadata or route content CRC.
Explicit cleanup skips routes with unknown dates, the active route and any route named by the
durable journey checkpoint. It removes other routes older than the confirmed cutoff using their
catalog timestamps.
