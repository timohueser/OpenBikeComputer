//! The Metadata object of the flat store: the ride archive rows, the trip progress records and the
//! navigator checkpoint. The input is that object's payload, committed to a populated card under
//! the CRC its catalog entry names, and then read and edited by everything the device runs on it.

use obc_flat_device::{crc32, STORE};
use obc_formats::trip_progress::{RouteVersion, TripProgress, MAX_DAYS};
use obc_storage::flat::sim::{FaultOnce, MediaOp, SparseDisk};
use obc_storage::flat::{
    metadata, personal_data, route_cleanup, DisplayName, EntryFlags, EntryMeta, FlatStore, Mutation, ObjectKind,
    PutSource, Revision, Store,
};

use crate::store_mount::populated_card;
use crate::Input;

type Card<'a> = FlatStore<&'a FaultOnce<&'a SparseDisk>>;

fn entries(store: &Card<'_>, kind: ObjectKind) -> Vec<EntryMeta> {
    Store::entries(store).filter_map(Result::ok).filter(|meta| meta.kind == kind).collect()
}

/// Puts `payload` on the card as the Metadata object. `false` when the store refuses it.
fn commit(store: &Card<'_>, payload: &[u8], payload_crc: u32) -> bool {
    let Ok(mut allocation) = Store::allocate(store, payload.len() as u64) else { return false };
    if Store::write(store, &mut allocation, payload).is_err() {
        store.cancel(allocation);
        return false;
    }
    let meta = EntryMeta {
        added_at_utc: 0,
        id: store.next_object_id(),
        revision: Revision(1),
        kind: ObjectKind::Metadata,
        flags: EntryFlags::NONE,
        payload_len: payload.len() as u64,
        payload_crc,
        name: DisplayName::new("").expect("an empty name"),
    };
    Store::commit(store, &[Mutation::Put { meta, source: PutSource::Fresh(allocation) }]).is_ok()
}

fn progress(route: u64) -> TripProgress {
    TripProgress {
        key: 0x7071,
        day: 1,
        day_route: RouteVersion { id: route, revision: 0 },
        metres: 1200,
        last_finished: Some(0),
        dates: [0; MAX_DAYS],
    }
}

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let sealed = input.u8() & 1 != 0;
    let fault = (input.u8(), input.u8());
    let payload = input.rest();

    let mut image = payload.to_vec();
    let _ = metadata::decode_rows(STORE, &mut image, |_| {});
    if payload.is_empty() {
        return;
    }

    let disk = populated_card();
    let card = FaultOnce::new(&disk);
    let store = FlatStore::mount(&card);
    // The reader checks the payload against the entry's CRC, so a sealed input names the right one.
    let payload_crc = if sealed { crc32(payload) } else { 0 };
    if !commit(&store, payload, payload_crc) {
        return;
    }
    if let Some(op) = [None, Some(MediaOp::Read), Some(MediaOp::Write), Some(MediaOp::Sync)][fault.0 as usize % 4] {
        card.fault_after(op, fault.1 as u32);
    }

    let mut rows = 0;
    let read = metadata::read_rows(&store, |_| rows += 1);
    assert!(read.is_err() || rows <= metadata::MAX_RIDES);
    let _ = metadata::census(&store, |_| {});
    let _ = metadata::read_progress(&store, |_| {});
    let _ = metadata::read_checkpoint(&store);
    let _ = metadata::reconcile(&store);

    let route = entries(&store, ObjectKind::Route).first().map(|meta| meta.id);
    if let Some(ride) = entries(&store, ObjectKind::Ride).iter().find(|meta| meta.flags == EntryFlags::NONE) {
        let _ = metadata::archive_ride(&store, STORE, ride.id, ride.revision, ride.payload_len, ride.payload_crc);
    }
    if let Some(route) = route {
        let _ = metadata::write_progress(&store, progress(route.0), |_| true);
        let _ = metadata::check_route_change(&store, route);
    }
    let _ = metadata::write_checkpoint(&store, STORE, store.sequence(), None, None);
    let _ = personal_data::next(&store);
    let _ = route_cleanup::next(&store, u32::MAX, route);
}

pub fn seeds() -> Vec<Vec<u8>> {
    // The images the device's own writers produce on the populated card: an archive row, then a
    // progress record on top of it.
    let disk = populated_card();
    let card = FaultOnce::new(&disk);
    let store = FlatStore::mount(&card);
    let mut images = Vec::new();
    let mut snapshot = |store: &Card<'_>| {
        let Some(meta) = entries(store, ObjectKind::Metadata).pop() else { return };
        let mut image = vec![0u8; meta.payload_len as usize];
        let handle = store.open(meta.id, Some(meta.revision)).expect("the metadata opens");
        let read = Store::read(store, &handle, 0, &mut image).expect("the metadata reads");
        store.close(handle);
        assert_eq!(read, image.len());
        images.push(image);
    };
    metadata::reconcile(&store).expect("an empty image");
    snapshot(&store);
    let ride = entries(&store, ObjectKind::Ride).into_iter().find(|meta| meta.flags == EntryFlags::NONE);
    let ride = ride.expect("the populated card holds a finished ride");
    metadata::archive_ride(&store, STORE, ride.id, ride.revision, ride.payload_len, ride.payload_crc)
        .expect("the ride archives");
    snapshot(&store);
    let route = entries(&store, ObjectKind::Route)[0].id;
    metadata::write_progress(&store, progress(route.0), |_| true).expect("the progress writes");
    snapshot(&store);

    let mut seeds = Vec::new();
    for image in &images {
        seeds.push([&[1, 0, 0][..], image].concat());
        seeds.push([&[1, 1, 2][..], image].concat());
    }
    seeds.push([&[0, 0, 0][..], &images[0]].concat());
    seeds
}
