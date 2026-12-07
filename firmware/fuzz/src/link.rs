//! The link engine over a formatted card, with the board's record framing in front: the USB
//! reassembler and map batch stage, and the BLE stream assembler. The input is a list of
//! operations, so one input is a session: raw records, a well-formed upload fed in pieces, polls,
//! link loss, a stall, a card fault.

use obc_flat_device::{crc32, formatted_card, AllowArm, TOTAL_BLOCKS, USB_RECORD_CEILING};
use obc_link::flat::records::{buffer_len, Reassembler, PREFIX_LEN};
use obc_link::flat::store::{OpenPolicy, Store};
use obc_link::flat::vectors::{fixtures, Category};

use obc_link::flat::wire::{
    encode_request, write_stream, PutRequest, Request, RequestId, StreamAssembly, StreamFrame, StreamRecordAssembler,
    MAX_REQUEST_LEN, STREAM_HEADER_LEN,
};
use obc_link::flat::{
    CancelCause, Ceilings, Channel, DisplayName, Engine, Link, ObjectId, ObjectKind, Reaction, Revision, UploadEnd,
    UsbMapBatch,
};
use obc_storage::flat::sim::{FaultOnce, MediaOp, SparseDisk};
use obc_storage::flat::FlatStore;

use crate::Input;

type Card<'a> = FlatStore<&'a FaultOnce<&'a SparseDisk>>;

/// `ENGINE_STAGE` of the board crate.
const STAGE: usize = 512;
/// One bank of the USB map stage. The board's is 64 KiB; this one is small so that an upload of
/// a few kilobytes swaps banks.
const BANK: usize = 1024;
/// The largest packet one USB read delivers.
const ARMED: usize = 512;
/// The BLE adapter's record buffer.
const BLE_BUFFER: usize = 1024;
/// More records than any transfer here can owe: a pump that passes it never goes quiet.
const PUMP_LIMIT: usize = 4096;

const KINDS: [ObjectKind; 8] = [
    ObjectKind::Route,
    ObjectKind::Trip,
    ObjectKind::Ride,
    ObjectKind::MapShard,
    ObjectKind::MapSetManifest,
    ObjectKind::UpdatePackage,
    ObjectKind::RollbackReserve,
    ObjectKind::Metadata,
];

/// An upload the harness opened with a right length and CRC, and how far it has fed it.
struct Upload {
    request: RequestId,
    kind: ObjectKind,
    payload: Vec<u8>,
    sent: usize,
}

/// The board's USB map stage: the records of a map shard land in a bank, and a full bank goes to
/// the engine as one batch.
struct MapStage {
    request: RequestId,
    declared: u64,
    received: u64,
    bank: usize,
    fill: usize,
    banks: [[u8; BANK]; 2],
}

struct Session<'a> {
    store: &'a Card<'a>,
    engine: Engine<Card<'a>, STAGE>,
    link: Link,
    ceilings: Ceilings,
    arm: bool,
    out: Vec<u8>,
    upload: Option<Upload>,
    map: Option<MapStage>,
    next_request: u32,
}

impl Session<'_> {
    /// Checks one reaction and pumps the engine until it is quiet, as both adapters do.
    fn settle(&mut self, first: Reaction) {
        let mut reaction = first;
        for _ in 0..PUMP_LIMIT {
            match reaction {
                Reaction::Idle | Reaction::Close(_) => break,
                Reaction::Send { channel, len } => {
                    let ceiling = match channel {
                        Channel::Control => self.ceilings.control(),
                        Channel::Stream => self.ceilings.stream(),
                    };
                    assert!(len <= ceiling, "a {len} B record on a {channel:?} channel that carries {ceiling} B");
                }
                Reaction::SendAndReboot { len } => {
                    assert!(len <= self.ceilings.control());
                    break;
                }
            }
            reaction = self.engine.poll(self.link, self.store, &mut self.out);
        }
        assert!(
            matches!(reaction, Reaction::Idle | Reaction::Close(_) | Reaction::SendAndReboot { .. }),
            "the pump never went quiet"
        );
        if let Some((_, UploadEnd::Committed { id, .. })) = self.engine.take_upload_end() {
            self.committed(id);
        }
        if self.engine.live_upload().is_none() {
            self.map = None;
        }
    }

    /// A committed upload that the harness fed whole must read back as the bytes it sent.
    fn committed(&mut self, id: ObjectId) {
        let Some(upload) = self.upload.take() else { return };
        if upload.sent != upload.payload.len() {
            return;
        }
        let Ok(handle) = self.store.open(id, None) else { return };
        let mut stored = vec![0u8; upload.payload.len()];
        let mut at = 0;
        while at < stored.len() {
            match Store::read(self.store, &handle, at as u64, &mut stored[at..]) {
                Ok(n) if n > 0 => at += n,
                _ => break,
            }
        }
        self.store.close(handle);
        // A card fault may cut the read short; what was read must still be the upload.
        assert!(stored[..at] == upload.payload[..at], "a committed {:?} reads back different", upload.kind);
    }

    fn control(&mut self, record: &[u8]) {
        let reaction = if self.arm {
            self.engine.on_control(self.link, self.store, &mut AllowArm { reserve: 4096 }, record, &mut self.out)
        } else {
            self.engine.on_control(self.link, self.store, &mut OpenPolicy, record, &mut self.out)
        };
        self.settle(reaction);
    }

    /// One whole stream record, through the board's USB map stage when a map shard is uploading.
    fn stream(&mut self, record: &[u8]) {
        if self.link == Link::Usb && self.map.is_none() {
            let frame = StreamFrame::split(record).map(|(frame, _)| frame.transfer);
            let declared = frame.and_then(|id| self.engine.upload_declared_len(Link::Usb, id, ObjectKind::MapShard));
            if let (Some(request), Some(declared)) = (frame, declared) {
                self.map = Some(MapStage { request, declared, received: 0, bank: 0, fill: 0, banks: [[0; BANK]; 2] });
            }
        }
        let reaction = match self.staged(record) {
            Some(reaction) => reaction,
            None => self.engine.on_stream(self.link, self.store, &mut OpenPolicy, record, &mut self.out),
        };
        self.settle(reaction);
    }

    /// `None` hands the record to the engine as it is: the stage takes only the record it expects.
    fn staged(&mut self, record: &[u8]) -> Option<Reaction> {
        let stage = self.map.as_mut()?;
        let (frame, payload) = StreamFrame::split(record)?;
        if frame.transfer != stage.request {
            return Some(Reaction::Idle);
        }
        if frame.offset != stage.received
            || stage.received + payload.len() as u64 > stage.declared
            || payload.len() > BANK - stage.fill
        {
            return None;
        }
        stage.banks[stage.bank][stage.fill..stage.fill + payload.len()].copy_from_slice(payload);
        stage.fill += payload.len();
        stage.received += payload.len() as u64;
        if stage.fill < BANK && stage.received < stage.declared {
            return Some(Reaction::Idle);
        }
        let batch = UsbMapBatch::new(
            stage.request,
            stage.received - stage.fill as u64,
            stage.fill,
            stage.bank,
            &mut stage.banks[stage.bank],
        );
        let reaction = self.engine.on_usb_map_batch(self.store, &mut OpenPolicy, batch, &mut self.out);
        stage.bank ^= 1;
        stage.fill = 0;
        Some(reaction)
    }

    /// Bytes as the transport delivers them, in reads of `piece`: the reassembler of the link turns
    /// them into records. A framing fault ends the record stream, which the adapters report as a
    /// lost link.
    fn transport(&mut self, bytes: &[u8], piece: usize) {
        let mut faulted = false;
        match self.link {
            Link::Usb => {
                let mut reader = Reassembler::new(USB_RECORD_CEILING);
                let mut buf = vec![0u8; buffer_len(USB_RECORD_CEILING, ARMED)];
                for read in bytes.chunks(piece.clamp(1, ARMED)) {
                    let at = reader.read_offset(&mut buf, ARMED);
                    buf[at..at + read.len()].copy_from_slice(read);
                    reader.filled(read.len());
                    loop {
                        match reader.take(&buf) {
                            Ok(Some((start, len))) => {
                                let record = buf[start..start + len].to_vec();
                                self.stream(&record);
                            }
                            Ok(None) => break,
                            Err(_) => {
                                faulted = true;
                                break;
                            }
                        }
                    }
                    if faulted {
                        break;
                    }
                }
            }
            Link::Ble => {
                let mut assembler = StreamRecordAssembler::new();
                let mut record = [0u8; BLE_BUFFER];
                'sdu: for sdu in bytes.chunks(piece.max(1)) {
                    let mut consumed = 0;
                    while consumed < sdu.len() {
                        let (used, state) = assembler.push(&mut record, &sdu[consumed..]);
                        consumed += used;
                        match state {
                            StreamAssembly::NeedMore => {}
                            StreamAssembly::Complete(len) => {
                                let whole = record[..len].to_vec();
                                self.stream(&whole);
                                assembler.reset();
                            }
                            StreamAssembly::TooLarge(_) => {
                                faulted = true;
                                break 'sdu;
                            }
                        }
                    }
                }
            }
        }
        if faulted {
            self.engine.on_link_lost(self.link, self.store);
            self.engine.on_link_up(self.link, self.store, self.ceilings);
            self.upload = None;
            self.map = None;
        }
    }

    /// Opens an upload whose declared length and CRC are those of `payload`.
    fn put(&mut self, kind: ObjectKind, id: u8, expected: u8, payload: &[u8]) {
        self.next_request += 1;
        let request = RequestId(self.next_request);
        let put = PutRequest {
            id: ObjectId(id as u64),
            expected: Revision(expected as u64),
            payload_len: payload.len() as u64,
            payload_crc: crc32(payload),
            kind,
            name: DisplayName::new("fuzz").expect("a short name"),
        };
        let mut record = [0u8; MAX_REQUEST_LEN];
        // The encoder refuses a request that the device would not decode; the raw operations send those.
        let Some(len) = encode_request(&mut record, request, Request::Put(put)) else { return };
        self.upload = Some(Upload { request, kind, payload: payload.to_vec(), sent: 0 });
        self.map = None;
        self.control(&record[..len]);
    }

    /// The next `chunk` bytes of the open upload, as one right stream record.
    fn feed(&mut self, chunk: usize) {
        let Some(upload) = self.upload.as_mut() else { return };
        let room = self.ceilings.stream() - STREAM_HEADER_LEN;
        let len = chunk.clamp(1, room).min(upload.payload.len() - upload.sent);
        if len == 0 {
            return;
        }
        let mut record = vec![0u8; STREAM_HEADER_LEN + len];
        record[STREAM_HEADER_LEN..].copy_from_slice(&upload.payload[upload.sent..upload.sent + len]);
        write_stream(&mut record, upload.request, upload.sent as u64, len).expect("the record fits");
        upload.sent += len;
        self.stream(&record);
    }
}

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let config = input.u8();
    let disk = formatted_card(TOTAL_BLOCKS, 7);
    let card = FaultOnce::new(&disk);
    let store = FlatStore::mount(&card);

    let link = if config & 1 == 0 { Link::Ble } else { Link::Usb };
    let ceilings = match link {
        Link::Usb => Ceilings::for_usb(USB_RECORD_CEILING),
        Link::Ble => Ceilings::for_ble(23 + input.u8() as usize, input.u16() as usize, BLE_BUFFER),
    };
    // A link below the protocol floor is one the adapter refuses to bring up.
    let Some(ceilings) = ceilings else { return };
    let mut session = Session {
        store: &store,
        engine: Engine::new(),
        link,
        ceilings,
        arm: config & 2 != 0,
        out: vec![0u8; USB_RECORD_CEILING + 64],
        upload: None,
        map: None,
        next_request: 0x1000,
    };
    session.engine.on_link_up(link, session.store, ceilings);

    let mut now_ms = 0u32;
    while !input.0.is_empty() {
        match input.u8() % 9 {
            0 => {
                let len = input.u8() as usize;
                session.control(input.take(len));
            }
            1 => {
                let len = input.u16() as usize % 1200;
                session.stream(input.take(len));
            }
            2 => {
                let piece = 1 + input.u8() as usize * 4;
                let len = input.u16() as usize % 2400;
                session.transport(input.take(len), piece);
            }
            3 => {
                let (kind, id, expected) = (KINDS[input.u8() as usize % KINDS.len()], input.u8(), input.u8());
                let len = input.u16() as usize % 4096;
                session.put(kind, id, expected, input.take(len));
            }
            4 => {
                let chunk = input.u16() as usize;
                session.feed(chunk);
            }
            5 => {
                session.engine.on_link_lost(link, session.store);
                session.engine.on_link_up(link, session.store, ceilings);
                session.map = None;
            }
            6 => {
                now_ms = now_ms.wrapping_add(input.u16() as u32 * 16);
                let _ = session.engine.watch_stall(session.store, now_ms);
                session.settle(Reaction::Idle);
            }
            7 => {
                let cause = if input.u8() & 1 == 0 { CancelCause::Device } else { CancelCause::LinkLost };
                let _ = session.engine.cancel_live(session.store, cause);
                session.settle(Reaction::Idle);
            }
            _ => {
                let op = [MediaOp::Read, MediaOp::Write, MediaOp::Sync][input.u8() as usize % 3];
                card.fault_after(op, input.u8() as u32);
            }
        }
    }
}

pub fn seeds() -> Vec<Vec<u8>> {
    // The spec's own vectors: each control record as operation 0, each stream record as operation 1
    // and again behind the USB length prefix as operation 2.
    let mut seeds = Vec::new();
    for fixture in fixtures() {
        let bytes = &fixture.bytes;
        if bytes.len() > 255 {
            continue;
        }
        match fixture.category {
            Category::Stream => {
                seeds.push([&[0, 0, 0, 0, 1][..], &(bytes.len() as u16).to_le_bytes(), bytes].concat());
                let mut prefixed = (bytes.len() as u32).to_le_bytes().to_vec();
                prefixed.extend_from_slice(bytes);
                prefixed.resize(PREFIX_LEN + bytes.len().next_multiple_of(4), 0);
                seeds.push([&[1, 2, 16][..], &(prefixed.len() as u16).to_le_bytes(), &prefixed].concat());
            }
            _ => seeds.push([&[0, 221, 0, 4, 0, bytes.len() as u8][..], bytes].concat()),
        }
    }

    // A whole session on each link: upload a route in three pieces, list, read it back, remove it,
    // with a card fault and a stall on the way.
    let payload: Vec<u8> = (0..700u32).map(|i| (i * 7) as u8).collect();
    for (config, kind) in [(0u8, 0u8), (1, 0), (1, 3), (3, 5)] {
        let mut session = vec![config];
        if config & 1 == 0 {
            session.extend_from_slice(&[221, 0, 4]);
        }
        session.extend_from_slice(&[3, kind, 0, 0]);
        session.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        session.extend_from_slice(&payload);
        session.extend_from_slice(&[4, 44, 1, 6, 10, 0, 4, 0, 1, 8, 1, 200, 4, 0, 4]);
        for name in ["list-first-page-request", "get-request-head", "remove-request"] {
            if let Some(fixture) = fixtures().into_iter().find(|fixture| fixture.name.contains(name)) {
                session.extend_from_slice(&[0, fixture.bytes.len() as u8]);
                session.extend_from_slice(&fixture.bytes);
            }
        }
        session.extend_from_slice(&[5, 7, 0]);
        seeds.push(session);
    }
    seeds
}
