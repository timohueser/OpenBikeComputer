//! Fixtures the test modules share.

use super::{
    BlockDevice, DisplayName, EntryFlags, EntryMeta, FlatStore, Mutation, ObjectKind, PutSource, Revision, Store,
};

/// Commit `bytes` as revision 1 of a new, unnamed object.
pub(crate) fn publish<D: BlockDevice>(store: &FlatStore<D>, kind: ObjectKind, bytes: &[u8]) -> EntryMeta {
    publish_named(store, kind, "", bytes)
}

pub(crate) fn publish_named<D: BlockDevice>(
    store: &FlatStore<D>,
    kind: ObjectKind,
    name: &str,
    bytes: &[u8],
) -> EntryMeta {
    let mut allocation = store.allocate(bytes.len() as u64).expect("the extents are free");
    store.write(&mut allocation, bytes).expect("the payload fits");
    let meta = EntryMeta {
        added_at_utc: 0,
        id: store.next_object_id(),
        revision: Revision(1),
        kind,
        flags: EntryFlags::NONE,
        payload_len: bytes.len() as u64,
        payload_crc: obc_crc::crc32(bytes),
        name: DisplayName::new(name).expect("a short name"),
    };
    store.commit(&[Mutation::Put { meta, source: PutSource::Fresh(allocation) }]).expect("the commit lands");
    meta
}
