//! The flat store on a card that an outsider wrote. The input patches blocks of a valid, populated
//! card; the sealed mode then makes every checksum right again, so the patch reaches the checks
//! behind the checksums. The harness mounts the card and walks what the device does with a mounted
//! card: the catalog, each object, the recovered ride, and a commit.

use std::sync::OnceLock;

use obc_flat_device::{blank_card, blocks_for, crc32, formatted_card, Device, TOTAL_BLOCKS};
use obc_formats::io::ByteSource;
use obc_storage::flat::sim::{FaultOnce, MediaOp, SparseDisk};
use obc_storage::flat::{
    catalog_read, catalog_state_matches, decode_catalog_identity, decode_media_identity, media_identity_matches,
    metadata, personal_data, route_cleanup, BlockRun, DisplayName, EntryFlags, EntryMeta, FlatStore, Mutation,
    ObjectKind, PutSource, Revision, RideCheckpoint, Store, CATALOG_GATE_BLOCKS, MAX_RANGES, RIDE_RESUME_LEN,
    SUPERBLOCK_BLOCKS,
};

use crate::Input;

const BLOCK: usize = 512;
/// The card is as large as the most extents a superblock may name, and the store on it uses the
/// first 64 MiB, so a patched superblock can claim any geometry up to the format's limit.
const CARD_BLOCKS: u64 = blocks_for(65_536);
/// Entries walked and bytes read per object: a patched length may claim the whole card.
const WALK: usize = 32;
const READ_CAP: u64 = 64 * 1024;

fn payload(len: usize, salt: u8) -> Vec<u8> {
    (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(salt)).collect()
}

/// The blocks of a card that holds one of each thing a mount has to understand: a route with a
/// retained revision, a trip, a finished ride, and a ride that was recording when the power went.
pub(crate) fn populated_blocks() -> &'static [(u64, [u8; BLOCK])] {
    static BLOCKS: OnceLock<Vec<(u64, [u8; BLOCK])>> = OnceLock::new();
    BLOCKS.get_or_init(|| {
        let disk = formatted_card(TOTAL_BLOCKS, 7);
        let mut device = Device::boot(&disk);
        let route = device.seed(ObjectKind::Route as u16, &payload(300, 1), "route");
        device.seed_retained(route.id.0, &payload(200, 2), "route");
        device.seed(ObjectKind::Trip as u16, &payload(90, 3), "trip");
        device.finish_recording(&payload(9_000, 4), "ride");
        // Three checkpoints, so the ride has flushed pages and a journal tail.
        let recording = device.seed_reserved(ObjectKind::Ride as u16, 1 << 20, EntryFlags::RECORDING, "");
        let bytes = payload(27_000, 5);
        for end in [9_000, 18_000, 27_000] {
            let checkpoint = RideCheckpoint {
                id: recording.id,
                revision: recording.revision,
                append: &bytes[end - 9_000..end],
                payload_crc: crc32(&bytes[..end]),
                resume: &[7; RIDE_RESUME_LEN],
            };
            Store::journal(&device.store, checkpoint).expect("the checkpoint journals");
        }
        drop(device);

        let mut written: Vec<u64> =
            disk.write_log().into_iter().flat_map(|(_, first, count)| first..first + count).collect();
        written.sort_unstable();
        written.dedup();
        written.into_iter().map(|lba| (lba, disk.block(lba))).collect()
    })
}

pub(crate) fn populated_card() -> SparseDisk {
    let disk = blank_card(CARD_BLOCKS, 7);
    for (lba, block) in populated_blocks() {
        disk.install(*lba, block);
    }
    disk
}

/// Reads an object's first and last bytes through `read`, which answers how many bytes it gave.
fn read_ends(len: u64, mut read: impl FnMut(u64, &mut [u8]) -> Option<usize>) {
    let mut buf = [0u8; 4096];
    for start in [0, len.saturating_sub(READ_CAP)] {
        let mut at = start;
        while at < len.min(start + READ_CAP) {
            match read(at, &mut buf) {
                Some(n) if n > 0 => at += n as u64,
                _ => return,
            }
        }
    }
}

/// What the device does with a mounted card, whatever state the mount found it in.
pub(crate) fn walk(store: &FlatStore<&FaultOnce<&SparseDisk>>, disk: &SparseDisk) {
    let state = store.mounted_media_state();
    let _ = (store.mode(), store.sequence(), store.entry_count(), store.free_extents(), store.extent_size());

    let entries: Vec<EntryMeta> = Store::entries(store).take(WALK).map_while(Result::ok).collect();
    for meta in &entries {
        if let Ok(handle) = store.open(meta.id, Some(meta.revision)) {
            let len = store.handle_len(&handle).unwrap_or(0);
            read_ends(len, |at, buf| Store::read(store, &handle, at, buf).ok());
            store.close(handle);
        }
        let mut runs = [BlockRun { start_block: 0, blocks: 0 }; MAX_RANGES];
        if let Ok(count) = store.block_runs(meta.id, meta.revision, &mut runs) {
            // The bootloader reads these runs raw, with no store to check them.
            for run in &runs[..count] {
                assert!(run.start_block + run.blocks <= CARD_BLOCKS, "{run:?} leaves the card");
            }
        }
        let _ = store.with_source(meta.id, None, |source| {
            let mut head = [0u8; 64];
            let n = (source.len() as usize).min(head.len());
            let _ = source.read_at(0, &mut head[..n]);
        });
        let _ = store.current_revision(meta.id);
    }

    if let Some(ride) = store.recovered_ride() {
        read_ends(ride.payload_len(), |at, buf| store.read_recovered(at, buf).ok());
    }
    for kind in [ObjectKind::Route, ObjectKind::Trip, ObjectKind::Ride] {
        let mut heads = [catalog_read::Head::EMPTY; 8];
        let _ = catalog_read::scan(store, kind, &mut heads, &mut |_, _, source| {
            let mut head = [0u8; 16];
            source.read_at(0, &mut head[..(source.len() as usize).min(16)])
        });
    }
    let _ = metadata::read_rows(store, |_| {});
    let _ = metadata::read_progress(store, |_| {});
    let _ = metadata::read_checkpoint(store);
    let _ = metadata::reconcile(store);
    let _ = personal_data::next(store);
    let _ = route_cleanup::next(store, u32::MAX, None);

    // A commit on this card: a new object, and the first entry removed.
    if let Ok(mut allocation) = Store::allocate(store, 3000) {
        let bytes = payload(3000, 6);
        let wrote = Store::write(store, &mut allocation, &bytes);
        let meta = EntryMeta {
            added_at_utc: 0,
            id: store.next_object_id(),
            revision: Revision(1),
            kind: ObjectKind::Route,
            flags: EntryFlags::NONE,
            payload_len: bytes.len() as u64,
            payload_crc: crc32(&bytes),
            name: DisplayName::new("new").expect("a short name"),
        };
        match wrote {
            Ok(()) => {
                let _ = Store::commit(store, &[Mutation::Put { meta, source: PutSource::Fresh(allocation) }]);
            }
            Err(_) => store.cancel(allocation),
        }
    }
    if let Some(first) = entries.first() {
        let _ = Store::commit(store, &[Mutation::Remove { id: first.id, revision: first.revision }]);
    }

    // What a hot reinsert of the same card must find again.
    let gates = [0, 1].map(|copy| decode_catalog_identity(&disk.block(CATALOG_GATE_BLOCKS[copy]), copy, state.store));
    let _ = catalog_state_matches(state, gates);
}

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let sealed = input.u8() & 1 != 0;
    let fault = (input.u8(), input.u8());
    let disk = populated_card();
    while !input.0.is_empty() {
        let (lba, at, len) = (input.u16() as u64, input.u16() as usize % BLOCK, input.u8() as usize);
        let bytes = input.take(len);
        let mut block = disk.block(lba);
        let end = (at + bytes.len()).min(BLOCK);
        block[at..end].copy_from_slice(&bytes[..end - at]);
        disk.install(lba, &block);
    }
    if sealed {
        disk.reseal();
    }

    for lba in SUPERBLOCK_BLOCKS {
        let identity = decode_media_identity(&disk.block(lba), CARD_BLOCKS);
        // A superblock that decodes names a card no larger than this one, in extents an index reaches.
        assert!(identity.is_none_or(|identity| identity.total_blocks <= CARD_BLOCKS && identity.extent_count <= 65_536));
    }
    let card = FaultOnce::new(&disk);
    if let Some(op) = [None, Some(MediaOp::Read), Some(MediaOp::Write), Some(MediaOp::Sync)][fault.0 as usize % 4] {
        card.fault_after(op, fault.1 as u32);
    }
    let store = FlatStore::mount(&card);
    if let Some(identity) = decode_media_identity(&disk.block(SUPERBLOCK_BLOCKS[0]), CARD_BLOCKS) {
        let _ = media_identity_matches(store.mounted_media_state(), identity);
    }
    walk(&store, &disk);
}

pub fn seeds() -> Vec<Vec<u8>> {
    // The untouched card, raw and sealed, then one patch at the start of each metadata record: a
    // superblock copy, a catalog header, the first entries, a gate, a journal slot header and tail.
    let mut seeds = vec![vec![0, 0, 0], vec![1, 0, 0], vec![1, 1, 9], vec![0, 2, 3]];
    let journal = 1088u16;
    for lba in [0u16, 32, 64, 65, 66, 576, 577, CATALOG_GATE_BLOCKS[0] as u16, CATALOG_GATE_BLOCKS[1] as u16] {
        for (at, patch) in [(24u16, [0xFFu8, 0xFF]), (40, [3, 0]), (96, [0x40, 0])] {
            seeds.push([&[1, 0, 0][..], &lba.to_le_bytes(), &at.to_le_bytes(), &[2], &patch].concat());
        }
    }
    for slot in 0..3u16 {
        for lba in [journal + 32 * slot, journal + 32 * 16 + 32 * slot] {
            seeds.push([&[1, 0, 0][..], &lba.to_le_bytes(), &48u16.to_le_bytes(), &[4, 0, 0x40, 0, 0]].concat());
        }
    }
    // Both superblock copies claim the whole card: 65,536 extents.
    let claim = CARD_BLOCKS.to_le_bytes();
    let mut whole = vec![1, 0, 0];
    for lba in SUPERBLOCK_BLOCKS {
        whole.extend_from_slice(&[lba as u8, 0, 24, 0, 8]);
        whole.extend_from_slice(&claim);
    }
    seeds.push(whole);
    seeds
}
