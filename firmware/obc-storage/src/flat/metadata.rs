//! Durable proof that a client holds the exact finalized ride bytes.

use super::{
    BlockDevice, EntryFlags, EntryMeta, FlatStore, Mutation, ObjectId, ObjectKind, PutSource, Revision, Store,
    StoreError, StoreId,
};

use obc_formats::assistant::{NavigatorCheckpoint, PayloadFingerprint, CHECKPOINT_LEN, CHECKPOINT_VERSION};
use obc_formats::trip_progress::{TripProgress, MAX_RECORDS, RECORD_LEN};

pub const HEADER_LEN: usize = 32;
pub const ROW_LEN: usize = 40;
pub const MAX_RIDES: usize = 128;
pub const MAX_LEN: usize = HEADER_LEN + MAX_RIDES * ROW_LEN + CHECKPOINT_LEN + MAX_RECORDS * RECORD_LEN;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Capacity,
    WrongStore,
    DuplicateObject,
    Stale,
    Store(StoreError),
    /// Commit or committed read-back failed. Reopen the card before further metadata writes.
    RemountRequired,
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// A finalized ride archive proof, bound to exact source bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub id: ObjectId,
    pub revision: Revision,
    pub payload_len: u64,
    pub payload_crc: u32,
    pub timestamp: u32,
    pub kind: ObjectKind,
}

impl Row {
    fn valid(self) -> bool {
        self.id.0 != 0 && self.revision.0 != 0 && self.kind == ObjectKind::Ride
    }

    fn matches(self, entry: EntryMeta) -> bool {
        self.id == entry.id
            && self.revision == entry.revision
            && self.kind == entry.kind
            && self.payload_len == entry.payload_len
            && self.payload_crc == entry.payload_crc
            && entry.flags == EntryFlags::NONE
    }

    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let row = Self {
            id: ObjectId(u64::from_le_bytes(bytes[0..8].try_into().unwrap())),
            revision: Revision(u64::from_le_bytes(bytes[8..16].try_into().unwrap())),
            payload_len: u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
            payload_crc: u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
            timestamp: u32::from_le_bytes(bytes[28..32].try_into().unwrap()),
            kind: ObjectKind::decode(u16::from_le_bytes(bytes[32..34].try_into().unwrap()))
                .map_err(|_| Error::Invalid)?,
        };
        if !row.valid() || bytes[34..].iter().any(|&v| v != 0) {
            return Err(Error::Invalid);
        }
        Ok(row)
    }

    fn encode(self, bytes: &mut [u8]) {
        bytes.fill(0);
        bytes[0..8].copy_from_slice(&self.id.0.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.revision.0.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.payload_len.to_le_bytes());
        bytes[24..28].copy_from_slice(&self.payload_crc.to_le_bytes());
        bytes[28..32].copy_from_slice(&self.timestamp.to_le_bytes());
        bytes[32..34].copy_from_slice(&(self.kind as u16).to_le_bytes());
    }
}

/// An editable payload image, not evidence that edits are durable.
struct Image<'a> {
    buffer: &'a mut [u8],
    len: usize,
    base: Option<Option<EntryMeta>>,
}

impl<'a> Image<'a> {
    pub fn empty(store: StoreId, buffer: &'a mut [u8]) -> Result<Self, Error> {
        if buffer.len() < HEADER_LEN {
            return Err(Error::Capacity);
        }
        buffer[..HEADER_LEN].fill(0);
        buffer[..4].copy_from_slice(b"OBRM");
        buffer[4..6].copy_from_slice(&2u16.to_le_bytes());
        buffer[6..8].copy_from_slice(&(HEADER_LEN as u16).to_le_bytes());
        buffer[8..10].copy_from_slice(&(ROW_LEN as u16).to_le_bytes());
        buffer[16..32].copy_from_slice(&store.0);
        Ok(Self { buffer, len: HEADER_LEN, base: None })
    }

    pub fn decode(buffer: &'a mut [u8], len: usize) -> Result<Self, Error> {
        if len < HEADER_LEN || len > buffer.len() || len > MAX_LEN {
            return Err(Error::Invalid);
        }
        Layout::parse(len, &mut |offset, out| {
            out.copy_from_slice(&buffer[offset..offset + out.len()]);
            Ok(())
        })?;
        Ok(Self { buffer, len, base: None })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buffer[..self.len]
    }
    pub fn store_id(&self) -> StoreId {
        StoreId(self.buffer[16..32].try_into().unwrap())
    }
    pub fn rows(&self) -> impl Iterator<Item = Row> + '_ {
        self.bytes()[HEADER_LEN..self.rows_end()].as_chunks::<ROW_LEN>().0.iter().map(|b| Row::decode(b).unwrap())
    }

    fn rows_end(&self) -> usize {
        HEADER_LEN + u16::from_le_bytes(self.buffer[10..12].try_into().unwrap()) as usize * ROW_LEN
    }

    fn progress_start(&self) -> usize {
        self.rows_end() + u16::from_le_bytes(self.buffer[14..16].try_into().unwrap()) as usize
    }

    pub fn checkpoint(&self) -> Option<NavigatorCheckpoint> {
        NavigatorCheckpoint::decode(&self.bytes()[self.rows_end()..self.progress_start()])
    }

    /// The trip progress records, in write order.
    pub fn progress(&self) -> impl Iterator<Item = TripProgress> + '_ {
        let records = self.bytes()[self.progress_start()..].as_chunks::<RECORD_LEN>().0;
        records.iter().map(|b| TripProgress::decode(b).unwrap())
    }

    /// Replace every trip progress record. The keys must be unique and nonzero.
    #[cfg(test)]
    pub fn set_progress(&mut self, records: &[TripProgress]) -> Result<(), Error> {
        let start = self.progress_start();
        let unique = records.iter().enumerate().all(|(i, r)| r.key != 0 && records[..i].iter().all(|o| o.key != r.key));
        if records.len() > MAX_RECORDS || !unique {
            return Err(Error::Invalid);
        }
        if start + records.len() * RECORD_LEN > self.buffer.len() {
            return Err(Error::Capacity);
        }
        for (out, record) in self.buffer[start..].as_chunks_mut::<RECORD_LEN>().0.iter_mut().zip(records) {
            *out = record.encode();
        }
        self.len = start + records.len() * RECORD_LEN;
        Ok(())
    }

    pub fn set_checkpoint(&mut self, checkpoint: Option<NavigatorCheckpoint>) -> Result<(), Error> {
        let start = self.rows_end();
        let encoded = match checkpoint {
            Some(value) => Some(value.encode().ok_or(Error::Invalid)?),
            None => None,
        };
        let (old_end, new_end) = (self.progress_start(), start + encoded.map_or(0, |_| CHECKPOINT_LEN));
        let len = self.len - old_end + new_end;
        if len > self.buffer.len() {
            return Err(Error::Capacity);
        }
        self.buffer.copy_within(old_end..self.len, new_end);
        self.len = len;
        if let Some(bytes) = encoded {
            self.buffer[start..new_end].copy_from_slice(&bytes);
            self.buffer[12..14].copy_from_slice(&CHECKPOINT_VERSION.to_le_bytes());
            self.buffer[14..16].copy_from_slice(&(CHECKPOINT_LEN as u16).to_le_bytes());
        } else {
            self.buffer[12..16].fill(0);
        }
        Ok(())
    }

    pub fn set(&mut self, row: Row) -> Result<(), Error> {
        if !row.valid() {
            return Err(Error::Invalid);
        }
        let index = self.rows().position(|r| r.id >= row.id).unwrap_or(self.rows().count());
        let at = HEADER_LEN + index * ROW_LEN;
        let existing = self.rows().nth(index).filter(|r| r.id == row.id);
        let count = self.rows().filter(|r| r.kind == row.kind).count()
            + usize::from(existing.is_none_or(|old| old.kind != row.kind));
        let capacity = MAX_RIDES;
        if count > capacity || (existing.is_none() && self.len + ROW_LEN > self.buffer.len()) {
            return Err(Error::Capacity);
        }
        if existing.is_none() {
            self.buffer.copy_within(at..self.len, at + ROW_LEN);
            self.len += ROW_LEN;
            self.update_count(self.rows().count() + 1);
        }
        row.encode(&mut self.buffer[at..at + ROW_LEN]);
        Ok(())
    }

    fn update_count(&mut self, count: usize) {
        self.buffer[10..12].copy_from_slice(&(count as u16).to_le_bytes());
    }

    /// Remove stale rows only after a complete, successful catalog scan.
    pub fn reconcile<D: BlockDevice>(&mut self, store: &FlatStore<D>) -> Result<bool, Error> {
        if self.store_id() != store.store_id() {
            return Err(Error::WrongStore);
        }
        let mut keep = [false; MAX_RIDES];
        for entry in store.entries() {
            for (index, row) in self.rows().enumerate() {
                keep[index] |= row.matches(entry);
            }
        }
        if !store.entries_ok() {
            return Err(Error::Store(StoreError::Media));
        }
        let old_len = self.len;
        let rows_end = self.rows_end();
        let mut dest = HEADER_LEN;
        for (index, &keep) in keep.iter().take((rows_end - HEADER_LEN) / ROW_LEN).enumerate() {
            if keep {
                let at = HEADER_LEN + index * ROW_LEN;
                self.buffer.copy_within(at..at + ROW_LEN, dest);
                dest += ROW_LEN;
            }
        }
        self.buffer.copy_within(rows_end..old_len, dest);
        self.len = dest + old_len - rows_end;
        self.update_count((dest - HEADER_LEN) / ROW_LEN);
        Ok(self.len != old_len)
    }
}

fn check_mode<D: BlockDevice>(store: &FlatStore<D>) -> Result<(), Error> {
    if store.mode() == super::Mode::RemountRequired {
        return Err(Error::RemountRequired);
    }
    Ok(())
}

fn load_image<'a, D: BlockDevice>(store: &FlatStore<D>, buffer: &'a mut [u8]) -> Result<Image<'a>, Error> {
    check_mode(store)?;
    let head = singleton(store)?;
    let mut image = if let Some(head) = head {
        let len = usize::try_from(head.payload_len).map_err(|_| Error::Capacity)?;
        if len > buffer.len() || len > MAX_LEN {
            return Err(Error::Capacity);
        }
        read_payload(store, head, &mut buffer[..len])?;
        Image::decode(buffer, len)?
    } else {
        Image::empty(store.store_id(), buffer)?
    };
    if image.store_id() != store.store_id() {
        return Err(Error::WrongStore);
    }
    image.base = Some(head);
    Ok(image)
}

#[inline(never)]
fn publish_image<D: BlockDevice>(
    store: &FlatStore<D>,
    image: &mut Image<'_>,
    target: Option<EntryMeta>,
    checkpoint_edit: bool,
) -> Result<EntryMeta, Error> {
    check_mode(store)?;
    let identity = image.store_id();
    if identity != store.store_id() {
        return Err(Error::WrongStore);
    }
    let head = image.base.ok_or(Error::Stale)?;
    if singleton(store)? != head {
        return Err(Error::Stale);
    }
    let mut target_present = false;
    let mut found = [false; MAX_RIDES];
    for entry in store.entries() {
        target_present |= Some(entry) == target && entry.flags == EntryFlags::NONE;
        for (index, row) in image.rows().enumerate() {
            found[index] |= row.matches(entry);
        }
    }
    if !store.entries_ok() {
        return Err(Error::Store(StoreError::Media));
    }
    if found.iter().take(image.rows().count()).any(|&v| !v)
        || target.is_some_and(|target| !target_present || !image.rows().any(|row| row.matches(target)))
    {
        return Err(Error::Stale);
    }
    let accepted = if checkpoint_edit {
        validate_checkpoint(store, image.checkpoint())?;
        image
            .checkpoint()
            .map(|checkpoint| checkpoint_source(store, checkpoint.route))
            .transpose()?
            .filter(|entry| !entry.flags.has(EntryFlags::ASSISTANT_ACCEPTED))
            .map(|entry| EntryMeta { flags: EntryFlags::ASSISTANT_ACCEPTED, ..entry })
    } else {
        None
    };
    let (id, revision) = match head {
        Some(head) => (head.id, Revision(head.revision.0.checked_add(1).ok_or(Error::Invalid)?)),
        None => (store.next_object_id(), Revision(1)),
    };
    let meta = EntryMeta {
        added_at_utc: 0,
        id,
        revision,
        kind: ObjectKind::Metadata,
        flags: EntryFlags::NONE,
        payload_len: image.len as u64,
        payload_crc: obc_crc::crc32(image.bytes()),
        name: Default::default(),
    };
    if !store.has_open_capacity() {
        return Err(Error::Store(StoreError::Busy));
    }
    let sequence = store.sequence();
    let mut allocation = store.allocate(meta.payload_len)?;
    if let Err(error) = store.write(&mut allocation, image.bytes()) {
        store.cancel(allocation);
        return Err(error.into());
    }
    if store.store_id() != identity || store.sequence() != sequence {
        store.cancel(allocation);
        return Err(Error::Stale);
    }
    let put = Mutation::Put { meta, source: PutSource::Fresh(allocation) };
    let mut batch = heapless::Vec::<Mutation, 3>::new();
    if let Some(old) = head {
        batch.push(Mutation::Remove { id: old.id, revision: old.revision }).unwrap();
    }
    batch.push(put).unwrap();
    if let Some(meta) = accepted {
        batch.push(Mutation::Put { meta, source: PutSource::Amend }).unwrap();
    }
    let result = store.commit(&batch);
    if let Err(error) = result {
        if store.mode() == super::Mode::RemountRequired {
            return Err(Error::RemountRequired);
        }
        store.cancel(allocation);
        return Err(error.into());
    }
    verify_published(store, meta, image.bytes(), accepted)?;
    image.base = Some(Some(meta));
    Ok(meta)
}

#[inline(never)]
fn verify_published<D: BlockDevice>(
    store: &FlatStore<D>,
    meta: EntryMeta,
    bytes: &[u8],
    accepted: Option<EntryMeta>,
) -> Result<(), Error> {
    let handle = store.open(meta.id, Some(meta.revision));
    let verified = handle.and_then(|handle| {
        let mut block = [0u8; 512];
        let result = bytes.chunks(512).enumerate().try_for_each(|(i, want)| {
            let got = store.read(&handle, (i * 512) as u64, &mut block[..want.len()])?;
            if got != want.len() || &block[..got] != want {
                return Err(StoreError::Media);
            }
            Ok(())
        });
        store.close(handle);
        result
    });
    let acceptance_verified = accepted.is_none_or(|want| {
        let found = store.entries().any(|entry| entry == want);
        found && store.entries_ok()
    });
    if verified.is_err() || !acceptance_verified {
        store.require_remount();
        return Err(Error::RemountRequired);
    }
    Ok(())
}

fn singleton<D: BlockDevice>(store: &FlatStore<D>) -> Result<Option<EntryMeta>, Error> {
    let mut found = None;
    let mut duplicate = false;
    for entry in store.entries().filter(|e| e.kind == ObjectKind::Metadata && !e.flags.has(EntryFlags::RETAINED)) {
        duplicate |= found.is_some() || entry.flags != EntryFlags::NONE;
        found = Some(entry);
    }
    if !store.entries_ok() {
        return Err(Error::Store(StoreError::Media));
    }
    if duplicate {
        return Err(Error::DuplicateObject);
    }
    Ok(found)
}

fn read_payload<D: BlockDevice>(store: &FlatStore<D>, meta: EntryMeta, bytes: &mut [u8]) -> Result<(), Error> {
    let handle = store.open(meta.id, Some(meta.revision))?;
    let read = store.read(&handle, 0, bytes);
    store.close(handle);
    if read? != bytes.len() || obc_crc::crc32(bytes) != meta.payload_crc {
        return Err(Error::Invalid);
    }
    Ok(())
}

#[derive(Default)]
struct Layout {
    rows: usize,
    checkpoint_len: usize,
    records: usize,
}

struct Reader {
    head: EntryMeta,
    handle: super::Handle,
    layout: Layout,
    cache: [u8; 512],
    cached_at: usize,
}

type ReadAt<'a> = dyn FnMut(usize, &mut [u8]) -> Result<(), Error> + 'a;

impl Layout {
    #[inline(never)]
    fn parse(len: usize, read: &mut ReadAt<'_>) -> Result<(Self, StoreId), Error> {
        let mut bytes = [0; HEADER_LEN];
        let header = &mut bytes[..];
        read(0, header)?;
        let rows = u16::from_le_bytes(header[10..12].try_into().unwrap()) as usize;
        let version = u16::from_le_bytes(header[12..14].try_into().unwrap());
        let checkpoint_len = u16::from_le_bytes(header[14..16].try_into().unwrap()) as usize;
        let end = HEADER_LEN + rows * ROW_LEN + checkpoint_len;
        if &header[..4] != b"OBRM"
            || header[4..10] != [2, 0, 32, 0, 40, 0]
            || !matches!((version, checkpoint_len), (0, 0) | (CHECKPOINT_VERSION, CHECKPOINT_LEN))
            || len < end
            || !(len - end).is_multiple_of(RECORD_LEN)
            || (len - end) / RECORD_LEN > MAX_RECORDS
        {
            return Err(Error::Invalid);
        }
        let identity = StoreId(header[16..32].try_into().unwrap());
        let reader = Self { rows, checkpoint_len, records: (len - end) / RECORD_LEN };
        let mut record = [0; RECORD_LEN];
        if checkpoint_len != 0 {
            read(HEADER_LEN + rows * ROW_LEN, &mut record)?;
            if NavigatorCheckpoint::decode(&record).is_none() {
                return Err(Error::Invalid);
            }
        }
        let mut keys = [0; MAX_RECORDS];
        for i in 0..reader.records {
            read(end + i * RECORD_LEN, &mut record)?;
            let key = TripProgress::decode(&record).ok_or(Error::Invalid)?.key;
            if keys[..i].contains(&key) {
                return Err(Error::Invalid);
            }
            keys[i] = key;
        }
        let mut previous = ObjectId::NONE;
        for i in 0..rows {
            read(HEADER_LEN + i * ROW_LEN, &mut record[..ROW_LEN])?;
            let row = Row::decode(&record[..ROW_LEN])?;
            if row.id <= previous {
                return Err(Error::Invalid);
            }
            previous = row.id;
        }
        if rows > MAX_RIDES {
            return Err(Error::Capacity);
        }
        Ok((reader, identity))
    }
}

impl Reader {
    #[inline(never)]
    fn with<D: BlockDevice, T>(
        store: &FlatStore<D>,
        visit: impl FnOnce(Option<&mut Self>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        check_mode(store)?;
        let Some(head) = singleton(store)? else {
            return visit(None);
        };
        let len = usize::try_from(head.payload_len).map_err(|_| Error::Capacity)?;
        if len > MAX_LEN {
            return Err(Error::Capacity);
        }
        let handle = store.open(head.id, Some(head.revision))?;
        let mut reader = Self { head, handle, layout: Layout::default(), cache: [0; 512], cached_at: usize::MAX };
        let result = (|| {
            reader.validate(store, len)?;
            visit(Some(&mut reader))
        })();
        store.close(reader.handle);
        result
    }

    #[inline(never)]
    fn validate<D: BlockDevice>(&mut self, store: &FlatStore<D>, len: usize) -> Result<(), Error> {
        let mut crc = obc_crc::Crc32::new();
        for offset in (0..len).step_by(512) {
            self.fill(store, offset)?;
            crc.update(&self.cache[..(len - offset).min(512)]);
        }
        if crc.finalize() != self.head.payload_crc || len < HEADER_LEN {
            return Err(Error::Invalid);
        }
        let (layout, identity) = Layout::parse(len, &mut |offset, out| self.read(store, offset, out))?;
        if identity != store.store_id() {
            return Err(Error::WrongStore);
        }
        self.layout = layout;
        Ok(())
    }

    fn fill<D: BlockDevice>(&mut self, store: &FlatStore<D>, at: usize) -> Result<(), Error> {
        if self.cached_at != at {
            let want = (self.head.payload_len as usize - at).min(512);
            if store.read(&self.handle, at as u64, &mut self.cache[..want])? != want {
                return Err(Error::Invalid);
            }
            self.cached_at = at;
        }
        Ok(())
    }

    fn read<D: BlockDevice>(
        &mut self,
        store: &FlatStore<D>,
        mut offset: usize,
        mut out: &mut [u8],
    ) -> Result<(), Error> {
        while !out.is_empty() {
            let at = offset / 512 * 512;
            self.fill(store, at)?;
            let from = offset - at;
            let take = out.len().min(512 - from);
            out[..take].copy_from_slice(&self.cache[from..from + take]);
            offset += take;
            out = &mut out[take..];
        }
        Ok(())
    }

    fn row<D: BlockDevice>(&mut self, store: &FlatStore<D>, i: usize) -> Result<Row, Error> {
        let mut bytes = [0; ROW_LEN];
        self.read(store, HEADER_LEN + i * ROW_LEN, &mut bytes)?;
        Row::decode(&bytes)
    }

    fn checkpoint<D: BlockDevice>(&mut self, store: &FlatStore<D>) -> Result<Option<NavigatorCheckpoint>, Error> {
        if self.layout.checkpoint_len == 0 {
            return Ok(None);
        }
        let mut bytes = [0; CHECKPOINT_LEN];
        self.read(store, HEADER_LEN + self.layout.rows * ROW_LEN, &mut bytes)?;
        Ok(NavigatorCheckpoint::decode(&bytes))
    }

    fn progress<D: BlockDevice>(&mut self, store: &FlatStore<D>, i: usize) -> Result<TripProgress, Error> {
        let mut bytes = [0; RECORD_LEN];
        self.read(
            store,
            HEADER_LEN + self.layout.rows * ROW_LEN + self.layout.checkpoint_len + i * RECORD_LEN,
            &mut bytes,
        )?;
        TripProgress::decode(&bytes).ok_or(Error::Invalid)
    }
}

#[cfg(test)]
mod differential;
#[cfg(test)]
#[allow(dead_code)]
mod legacy;
#[cfg(test)]
mod tests;

/// Prune only from a complete catalog; absence does not create a metadata object.
#[inline(never)]
pub fn reconcile<D: BlockDevice>(store: &FlatStore<D>) -> Result<(), Error> {
    edit(store, Edit::Reconcile).map(|_| ())
}

/// Feed policy rows only after complete source validation and a durability barrier.
/// Stage callback values until success; a later streamed read can fail.
#[inline(never)]
pub fn read_rows<D: BlockDevice>(store: &FlatStore<D>, mut accept: impl FnMut(Row)) -> Result<(), Error> {
    Reader::with(store, |reader| {
        let mut keep = [false; MAX_RIDES];
        let mut reader = reader;
        let rows = reader.as_ref().map_or(0, |r| r.layout.rows);
        let mut i = 0;
        let mut row = if rows != 0 { Some(reader.as_mut().unwrap().row(store, 0)?) } else { None };
        for entry in store.entries() {
            while row.is_some_and(|row| row.id < entry.id) {
                i += 1;
                row = if i < rows { Some(reader.as_mut().unwrap().row(store, i)?) } else { None };
            }
            if let Some(row) = row {
                keep[i] |= row.matches(entry);
            }
        }
        if !store.entries_ok() {
            return Err(Error::Store(StoreError::Media));
        }
        durable(store)?;
        if let Some(reader) = reader {
            for (i, keep) in keep.iter().enumerate().take(rows) {
                if *keep {
                    accept(reader.row(store, i)?);
                }
            }
        }
        Ok(())
    })
}
/// Every proof row as the last commit left it, with no reconcile and no barrier. Policy reads
/// [`read_rows`]; this reads back what a receipt committed, so an observer sees the same identity
/// and stamp a remount would.
///
/// A card with no metadata object censuses as zero rows, the same answer as a card whose metadata
/// holds none. The returned [`StoreId`] is always the mounted store's: a foreign image is a
/// `WrongStore` error, never a row. Callback values are tentative until success.
#[inline(never)]
pub fn census<D: BlockDevice>(store: &FlatStore<D>, mut accept: impl FnMut(Row)) -> Result<StoreId, Error> {
    Reader::with(store, |reader| {
        if let Some(reader) = reader {
            for i in 0..reader.layout.rows {
                accept(reader.row(store, i)?);
            }
        }
        Ok(store.store_id())
    })
}

fn durable<D: BlockDevice>(store: &FlatStore<D>) -> Result<(), Error> {
    // A live-medium remount can read a gate whose previous final sync failed.
    if store.sync_media().is_err() {
        store.require_remount();
        return Err(Error::RemountRequired);
    }
    Ok(())
}
/// Persist possession of the exact current finalized ride. Duplicate receipts preserve the stamp
/// and make no commit. The serialized writer supplies exclusivity for the whole operation.
#[inline(never)]
pub fn archive_ride<D: BlockDevice>(
    store: &FlatStore<D>,
    expected: StoreId,
    id: ObjectId,
    revision: Revision,
    payload_len: u64,
    payload_crc: u32,
) -> Result<u32, Error> {
    if store.store_id() != expected || expected.0 == [0; 16] {
        return Err(Error::WrongStore);
    }
    if store.mode() == super::Mode::RemountRequired {
        return Err(Error::RemountRequired);
    }
    if id.0 == 0 || revision.0 == 0 || payload_len == 0 {
        return Err(Error::Stale);
    }
    let target = store.entries().find(|entry| {
        entry.id == id
            && entry.revision == revision
            && entry.kind == ObjectKind::Ride
            && entry.flags == EntryFlags::NONE
            && entry.payload_len == payload_len
            && entry.payload_crc == payload_crc
    });
    if !store.entries_ok() {
        return Err(Error::Store(StoreError::Media));
    }
    let target = target.ok_or(Error::Stale)?;
    edit(store, Edit::Archive(target))
}

/// The full immutable source tuple; its StoreId comes from the Metadata image.
pub fn fingerprint(entry: EntryMeta) -> PayloadFingerprint {
    PayloadFingerprint {
        object: entry.id.0,
        revision: entry.revision.0,
        length: entry.payload_len,
        crc: entry.payload_crc,
    }
}

fn checkpoint_source<D: BlockDevice>(store: &FlatStore<D>, source: PayloadFingerprint) -> Result<EntryMeta, Error> {
    let entry = source_head(store, ObjectId(source.object), ObjectKind::Route)?;
    if fingerprint(entry) != source {
        return Err(Error::Stale);
    }
    Ok(entry)
}

fn validate_checkpoint<D: BlockDevice>(
    store: &FlatStore<D>,
    checkpoint: Option<NavigatorCheckpoint>,
) -> Result<(), Error> {
    if let Some(checkpoint) = checkpoint {
        checkpoint_source(store, checkpoint.route)?;
        if let Some(original) = checkpoint.original {
            checkpoint_source(store, original)?;
        }
    }
    Ok(())
}

/// Serialize this with archive proof updates. No draft survives the call.
/// A changed prior checkpoint is stale even when an unrelated metadata write was reconciled.
#[inline(never)]
pub fn write_checkpoint<D: BlockDevice>(
    store: &FlatStore<D>,
    expected_store: StoreId,
    sequence: u64,
    expected: Option<NavigatorCheckpoint>,
    next: Option<NavigatorCheckpoint>,
) -> Result<(), Error> {
    check_scope(store, expected_store, sequence)?;
    edit(store, Edit::Checkpoint { expected, next }).map(|_| ())
}

/// Write one trip progress record by the bound rules of
/// [`record`](obc_formats::trip_progress::record); `stored` says whether a stored trip holds a key.
/// The record takes the current Revision of its day route, so a later replace voids its metres. A
/// start record that finds its key's record moves that record as stored.
#[inline(never)]
pub fn write_progress<D: BlockDevice>(
    store: &FlatStore<D>,
    mut new: TripProgress,
    stored: impl Fn(u64) -> bool,
) -> Result<(), Error> {
    new.day_route.revision = route_revision(store, new.day_route.id)?.unwrap_or(0);
    edit(store, Edit::Progress { new, stored: &stored }).map(|_| ())
}

enum Edit<'a> {
    Reconcile,
    Archive(EntryMeta),
    Checkpoint { expected: Option<NavigatorCheckpoint>, next: Option<NavigatorCheckpoint> },
    Progress { new: TripProgress, stored: &'a dyn Fn(u64) -> bool },
}

// All mutators share this buffer. The serialized storage writer owns the complete call.
#[inline(never)]
fn edit<D: BlockDevice>(store: &FlatStore<D>, edit: Edit<'_>) -> Result<u32, Error> {
    let mut bytes = [0; MAX_LEN];
    let mut image = load_image(store, &mut bytes)?;
    let (target, checkpoint_edit) = match edit {
        Edit::Reconcile => {
            if !image.reconcile(store)? {
                return Ok(0);
            }
            (None, false)
        }
        Edit::Archive(target) => {
            image.reconcile(store)?;
            if let Some(row) = image.rows().find(|row| row.matches(target)) {
                durable(store)?;
                return Ok(row.timestamp);
            }
            if !store.mode().writable() {
                return Err(Error::Store(StoreError::ReadOnly));
            }
            image.set(Row {
                id: target.id,
                revision: target.revision,
                payload_len: target.payload_len,
                payload_crc: target.payload_crc,
                timestamp: 0,
                kind: ObjectKind::Ride,
            })?;
            (Some(target), false)
        }
        Edit::Checkpoint { expected, next } => {
            if image.checkpoint() != expected {
                return Err(Error::Stale);
            }
            validate_checkpoint(store, next)?;
            if expected == next {
                verify_checkpoint_payloads(store, next)?;
                durable(store)?;
                return Ok(0);
            }
            image.reconcile(store)?;
            image.set_checkpoint(next)?;
            (None, true)
        }
        Edit::Progress { new, stored } => {
            image.reconcile(store)?;
            record_progress(&mut image, new, stored)?;
            (None, false)
        }
    };
    publish_image(store, &mut image, target, checkpoint_edit)?;
    Ok(0)
}

#[inline(never)]
fn record_progress(image: &mut Image<'_>, new: TripProgress, stored: &dyn Fn(u64) -> bool) -> Result<(), Error> {
    let start = image.progress_start();
    let mut encoded = new.encode();
    if new.last_finished.is_none() {
        if let Some(record) = image.progress().find(|record| record.key == new.key) {
            encoded = record.encode();
        }
    }
    if new.key == 0 {
        return Err(Error::Invalid);
    }
    let mut end = start;
    for at in (start..image.len).step_by(RECORD_LEN) {
        let key = u64::from_le_bytes(image.buffer[at..at + 8].try_into().unwrap());
        if key != new.key && stored(key) {
            image.buffer.copy_within(at..at + RECORD_LEN, end);
            end += RECORD_LEN;
        }
    }
    if (end - start) / RECORD_LEN == MAX_RECORDS {
        image.buffer.copy_within(start + RECORD_LEN..end, start);
        end -= RECORD_LEN;
    }
    if end + RECORD_LEN > image.buffer.len() {
        return Err(Error::Capacity);
    }
    image.buffer[end..end + RECORD_LEN].copy_from_slice(&encoded);
    image.len = end + RECORD_LEN;
    Ok(())
}

/// The trip progress records, in write order. A record whose day route has another Revision now
/// reads its metres as 0. Stage callback values until the read succeeds.
#[inline(never)]
pub fn read_progress<D: BlockDevice>(store: &FlatStore<D>, mut accept: impl FnMut(TripProgress)) -> Result<(), Error> {
    Reader::with(store, |reader| {
        if let Some(reader) = reader {
            for i in 0..reader.layout.records {
                let mut record = reader.progress(store, i)?;
                if route_revision(store, record.day_route.id)? != Some(record.day_route.revision) {
                    record.metres = 0;
                }
                accept(record);
            }
        }
        Ok(())
    })
}

fn route_revision<D: BlockDevice>(store: &FlatStore<D>, id: u64) -> Result<Option<u64>, Error> {
    match source_head(store, ObjectId(id), ObjectKind::Route) {
        Ok(entry) => Ok(Some(entry.revision.0)),
        Err(Error::Stale) => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_checkpoint_value<D: BlockDevice>(store: &FlatStore<D>) -> Result<Option<NavigatorCheckpoint>, Error> {
    Reader::with(store, |reader| reader.map_or(Ok(None), |reader| reader.checkpoint(store)))
}

/// A validated recovery offer. No checkpoint means ordinary boot behavior.
#[inline(never)]
pub fn read_checkpoint<D: BlockDevice>(store: &FlatStore<D>) -> Result<Option<NavigatorCheckpoint>, Error> {
    let checkpoint = read_checkpoint_value(store)?;
    if let Some(checkpoint) = checkpoint {
        if !checkpoint_source(store, checkpoint.route)?.flags.has(EntryFlags::ASSISTANT_ACCEPTED) {
            return Err(Error::Invalid);
        }
    }
    validate_checkpoint(store, checkpoint)?;
    verify_checkpoint_payloads(store, checkpoint)?;
    durable(store)?;
    Ok(checkpoint)
}

#[inline(never)]
fn verify_checkpoint_payloads<D: BlockDevice>(
    store: &FlatStore<D>,
    checkpoint: Option<NavigatorCheckpoint>,
) -> Result<(), Error> {
    if let Some(checkpoint) = checkpoint {
        for source in [Some(checkpoint.route), checkpoint.original].into_iter().flatten() {
            let handle = store.open(ObjectId(source.object), Some(Revision(source.revision)))?;
            let verified = (|| {
                let mut crc = obc_crc::Crc32::new();
                let mut block = [0; 512];
                let mut offset = 0;
                while offset < source.length {
                    let want = (source.length - offset).min(block.len() as u64) as usize;
                    if store.read(&handle, offset, &mut block[..want])? != want {
                        return Err(Error::Invalid);
                    }
                    crc.update(&block[..want]);
                    offset += want as u64;
                }
                if crc.finalize() != source.crc {
                    return Err(Error::Invalid);
                }
                Ok(())
            })();
            store.close(handle);
            verified?;
        }
    }
    Ok(())
}

/// Explicit removal/replacement must preserve an accepted journey's sources.
#[inline(never)]
pub fn check_route_change<D: BlockDevice>(store: &FlatStore<D>, id: ObjectId) -> Result<(), Error> {
    let route = store.entries().any(|entry| entry.id == id && entry.kind == ObjectKind::Route);
    if !store.entries_ok() {
        return Err(Error::Store(StoreError::Media));
    }
    if !route {
        return Ok(());
    }
    let checkpoint = read_checkpoint_value(store)?;
    if checkpoint.is_some_and(|c| c.route.object == id.0 || c.original.is_some_and(|o| o.object == id.0)) {
        return Err(Error::Store(StoreError::Busy));
    }
    Ok(())
}

fn source_head<D: BlockDevice>(store: &FlatStore<D>, id: ObjectId, kind: ObjectKind) -> Result<EntryMeta, Error> {
    let entry = store.entries().find(|entry| entry.id == id && entry.kind == kind && entry.flags.is_route_head());
    if !store.entries_ok() {
        return Err(Error::Store(StoreError::Media));
    }
    entry.ok_or(Error::Stale)
}

pub fn check_scope<D: BlockDevice>(store: &FlatStore<D>, expected: StoreId, sequence: u64) -> Result<(), Error> {
    if store.store_id() != expected {
        return Err(Error::WrongStore);
    }
    if store.mode() == super::Mode::RemountRequired {
        return Err(Error::RemountRequired);
    }
    if store.sequence() != sequence {
        return Err(Error::Stale);
    }
    Ok(())
}

// Keep the full metadata image out of the storage dispatcher frame.
#[inline(never)]
pub(crate) fn protected_routes<D: BlockDevice>(store: &FlatStore<D>) -> Result<[Option<ObjectId>; 2], Error> {
    Ok(read_checkpoint_value(store)?
        .map_or([None, None], |c| [Some(ObjectId(c.route.object)), c.original.map(|o| ObjectId(o.object))]))
}
