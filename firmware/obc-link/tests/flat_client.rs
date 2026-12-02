#![cfg(feature = "client")]

use obc_flat_device::{blocks_for, crc32, formatted_card, Device, Reaction, STORE, TOTAL_BLOCKS};
use obc_link::flat::{
    client::{Action, Client, Error, Event, Options, Outcome, QueryOutcome},
    wire::*,
    ArchiveSource, Ceilings, Channel, DisplayName, Link, ObjectId, ObjectKind, Revision, StorageInfo, StoreId,
};
use obc_storage::flat::sim::SparseDisk;

struct Session<'a> {
    client: Client,
    device: Device<&'a SparseDisk>,
    source: Vec<u8>,
    sink: Vec<u8>,
    progress: Vec<(u64, u64)>,
    answer_first: bool,
    lose_commit: bool,
    cancel_after: Option<u64>,
    mutate_listing: bool,
    allow_arm: bool,
    now: u64,
}

impl<'a> Session<'a> {
    fn new(disk: &'a SparseDisk) -> Self {
        let ceilings = Ceilings::new(256, 128).unwrap();
        Self {
            client: Client::new(ceilings, Options::default()),
            device: Device::boot_on(disk, Link::Ble, ceilings),
            source: Vec::new(),
            sink: Vec::new(),
            progress: Vec::new(),
            answer_first: true,
            lose_commit: false,
            cancel_after: None,
            mutate_listing: false,
            allow_arm: false,
            now: 0,
        }
    }

    fn deliver(&mut self, reaction: Reaction) {
        match reaction {
            Reaction::Send { channel: Channel::Control, bytes } | Reaction::SendAndReboot { bytes } => {
                if self.lose_commit
                    && matches!(
                        decode_response(&bytes).unwrap().1,
                        Response::Put(_)
                            | Response::Remove(_)
                            | Response::ArchiveRide(_)
                            | Response::Arm { .. }
                            | Response::InstallRequested
                    )
                {
                    self.lose_commit = false;
                    self.device.link_down(Link::Ble);
                    self.client.event(Event::LinkLost, self.now);
                } else {
                    if self.mutate_listing
                        && matches!(decode_response(&bytes).unwrap().1, Response::List(page) if page.more)
                    {
                        self.mutate_listing = false;
                        self.device.seed(ObjectKind::Route as u16, &[1, 2], "new route");
                    }
                    self.client.event(Event::Control(&bytes), self.now);
                }
            }
            Reaction::Send { channel: Channel::Stream, bytes } => self.client.event(Event::Stream(&bytes), self.now),
            Reaction::Idle => {}
            Reaction::Close(_) => panic!("client emitted an unanswerable frame"),
        }
    }

    fn run(&mut self, request: Request) -> Result<Outcome, Error> {
        self.progress.clear();
        self.client.start(request, self.now).unwrap();
        self.pump()
    }

    fn step(&mut self) -> Option<Result<Outcome, Error>> {
        self.now += 1;
        if let Some(action) = self.client.next_action() {
            match action {
                Action::Send { token, channel, record } => {
                    let reaction = match channel {
                        Channel::Control if self.allow_arm => self.device.on_control_with(
                            Link::Ble,
                            &mut obc_flat_device::AllowArm { reserve: 4096 },
                            &record,
                        ),
                        Channel::Control => self.device.on_control(&record),
                        Channel::Stream => self.device.on_stream(&record),
                    };
                    if self.answer_first {
                        self.deliver(reaction);
                        self.client.event(Event::Written(token), self.now);
                    } else {
                        self.client.event(Event::Written(token), self.now);
                        self.deliver(reaction);
                    }
                }
                Action::ReadSource { token, offset, max_len } => {
                    let start = offset as usize;
                    let bytes = &self.source[start..(start + max_len).min(self.source.len())];
                    self.client.event(Event::Source { token, offset, bytes }, self.now);
                }
                Action::WriteSink { token, offset, bytes } => {
                    assert_eq!(offset, self.sink.len() as u64);
                    self.sink.extend_from_slice(&bytes);
                    self.client.event(Event::SinkWritten { token, offset, len: bytes.len() }, self.now);
                }
                Action::ResetSink => self.sink.clear(),
                Action::Progress { done, total } => {
                    self.progress.push((done, total));
                    if self.cancel_after.is_some_and(|limit| done >= limit) {
                        self.cancel_after = None;
                        self.client.event(Event::Cancel, self.now);
                    }
                }
                Action::ResetChannels => {}
                Action::Restore => {
                    let ceilings = self.device.ceilings();
                    self.device.link_up(Link::Ble, ceilings);
                    self.client.event(Event::Restored(ceilings), self.now);
                }
                Action::Complete(result) => return Some(result),
            }
        } else {
            let reaction = self.device.poll();
            self.deliver(reaction);
            self.client.event(Event::Tick, self.now);
        }
        None
    }

    fn pump(&mut self) -> Result<Outcome, Error> {
        for _ in 0..10_000 {
            if let Some(result) = self.step() {
                return result;
            }
        }
        panic!("client did not complete");
    }

    fn query_result(&mut self) -> (obc_link::flat::client::QueryId, Result<QueryOutcome, Error>) {
        for _ in 0..10_000 {
            if let Some(result) = self.client.next_query_result() {
                return result;
            }
            assert!(self.step().is_none());
        }
        panic!("query did not complete");
    }
}

fn put(id: ObjectId, expected: Revision, bytes: &[u8]) -> Request {
    Request::Put(PutRequest {
        id,
        expected,
        payload_len: bytes.len() as u64,
        payload_crc: crc32(bytes),
        kind: ObjectKind::Route,
        name: DisplayName::new("A route").unwrap(),
    })
}

fn first_put(session: &mut Session<'_>) -> TransferResponse {
    session.source = (0..900).map(|n| n as u8).collect();
    let request = put(ObjectId::NONE, Revision::HEAD, &session.source);
    let Outcome::Put(result) = session.run(request).unwrap() else {
        panic!("PUT result");
    };
    result
}

#[test]
fn storage_info_reports_card_capacity_and_changes_by_whole_extents() {
    for extents in [1, 8_192] {
        let blocks = blocks_for(extents) + 1;
        let disk = formatted_card(blocks, 1);
        let mut session = Session::new(&disk);
        let extent_bytes = 1 << 20;
        let initial = StorageInfo {
            store: StoreId(STORE.0),
            sequence: 1,
            total_bytes: blocks * 512,
            free_bytes: u64::from(extents) * extent_bytes,
        };
        assert_eq!(session.run(Request::StorageInfo), Ok(Outcome::StorageInfo(Some(initial))));

        let put = first_put(&mut session);
        let used = StorageInfo { sequence: 2, free_bytes: initial.free_bytes - extent_bytes, ..initial };
        assert_eq!(session.run(Request::StorageInfo), Ok(Outcome::StorageInfo(Some(used))));

        session.run(Request::Remove(RemoveRequest { id: put.id, expected: put.revision })).unwrap();
        assert_eq!(
            session.run(Request::StorageInfo),
            Ok(Outcome::StorageInfo(Some(StorageInfo { sequence: 3, ..initial })))
        );
    }
}

#[test]
fn real_card_upload_download_status_and_remove_preserve_bytes() {
    let disk = formatted_card(TOTAL_BLOCKS, 1);
    for answer_first in [false, true] {
        let mut s = Session::new(&disk);
        s.answer_first = answer_first;
        let result = first_put(&mut s);
        assert_eq!(s.progress.last(), Some(&(900, 900)));
        assert!(s.progress.windows(2).all(|p| p[0].0 < p[1].0));
        assert_eq!(s.device.read_object(result.id.0, result.revision.0), Some(s.source.clone()));
        let get = s.run(Request::Get(GetRequest { id: result.id, revision: result.revision })).unwrap();
        assert_eq!(get, Outcome::Get(result));
        assert_eq!(s.sink, s.source);
        assert!(matches!(
            s.run(Request::Status(StatusRequest { id: result.id, revision: result.revision })),
            Ok(Outcome::Status(StatusResponse { state: ObjectState::Committed, .. }))
        ));
        assert!(matches!(
            s.run(Request::Remove(RemoveRequest { id: result.id, expected: result.revision })),
            Ok(Outcome::Remove { sequence: Some(_) })
        ));
        assert!(s.device.read_object(result.id.0, 0).is_none());
    }
}

#[test]
fn lost_create_replace_and_remove_answers_reconcile_on_the_card() {
    let disk = formatted_card(TOTAL_BLOCKS, 3);
    let mut s = Session::new(&disk);
    s.lose_commit = true;
    let initial = first_put(&mut s);
    s.source = vec![73; 445];
    s.lose_commit = true;
    let request = put(initial.id, initial.revision, &s.source);
    let Outcome::Put(replacement) = s.run(request).unwrap() else {
        panic!("recovered PUT");
    };
    assert_eq!(replacement.revision, Revision(2));
    assert_eq!(s.device.read_object(initial.id.0, 0), Some(s.source.clone()));
    s.lose_commit = true;
    assert_eq!(
        s.run(Request::Remove(RemoveRequest { id: initial.id, expected: replacement.revision })),
        Ok(Outcome::Remove { sequence: None })
    );
}

#[test]
fn formatting_and_archive_receipt_use_the_existing_engine() {
    let disk = formatted_card(TOTAL_BLOCKS, 4);
    let mut s = Session::new(&disk);
    let id = s.device.finish_recording(&[1, 2, 3], "ride");
    let source = ArchiveSource {
        store: StoreId(STORE.0),
        id: ObjectId(id.id.0),
        revision: Revision(id.revision.0),
        payload_len: 3,
        payload_crc: crc32(&[1, 2, 3]),
    };
    s.lose_commit = true;
    assert!(matches!(s.run(Request::ArchiveRide(source)), Ok(Outcome::ArchiveRide(_))));
    let replacement = StoreId([0x31; 16]);
    assert_eq!(
        s.run(Request::Format(FormatRequest { expected: StoreId(STORE.0), replacement })),
        Ok(Outcome::Format(replacement))
    );
    assert_eq!(s.client.store_id(), Some(replacement));
}

#[test]
fn all_request_types_round_trip_through_the_shared_codec() {
    let id = ObjectId(2);
    let revision = Revision(3);
    let store = StoreId([7; 16]);
    let requests = [
        Request::List(ListRequest {
            kind: Some(ObjectKind::Route),
            cursor: Some(ListCursor { id, revision, sequence: 4 }),
        }),
        Request::Status(StatusRequest { id, revision }),
        Request::Get(GetRequest { id, revision }),
        put(id, revision, &[4, 5]),
        Request::Remove(RemoveRequest { id, expected: revision }),
        Request::Cancel(CancelRequest { transfer: RequestId(6) }),
        Request::Arm(ArmRequest { package: id, expected: revision }),
        Request::Format(FormatRequest { expected: store, replacement: StoreId([8; 16]) }),
        Request::ArchiveRide(ArchiveSource { store, id, revision, payload_len: 2, payload_crc: 5 }),
        Request::RequestInstall(PackageRef { store, id, revision }),
    ];
    for request in requests {
        let mut bytes = [0; MAX_REQUEST_LEN];
        let len = encode_request(&mut bytes, RequestId(22), request).unwrap();
        assert_eq!(decode_request(&bytes[..len]).unwrap().1, request);
        for short in 0..len {
            assert!(decode_request(&bytes[..short]).is_err());
        }
    }
}

#[test]
fn firmware_install_requires_the_put_receipt_and_never_replays_a_lost_acknowledgement() {
    let disk = formatted_card(TOTAL_BLOCKS, 7);
    let mut s = Session::new(&disk);
    s.client = Client::new(s.device.ceilings(), Options { reconnect_attempts: 0, ..Options::default() });
    s.allow_arm = true;
    s.source = vec![1, 2, 3];
    let Request::Put(mut upload) = put(ObjectId::NONE, Revision::HEAD, &s.source) else { unreachable!() };
    upload.kind = ObjectKind::UpdatePackage;
    let Outcome::Put(ack) = s.run(Request::Put(upload)).unwrap() else { panic!("missing PUT receipt") };
    let receipt = PackageRef { store: ack.store.unwrap(), id: ack.id, revision: ack.revision };
    s.device.seed(ObjectKind::UpdatePackage as u16, &[4, 5], "competing update");
    assert_eq!(s.run(Request::RequestInstall(receipt)), Ok(Outcome::InstallRequested));
    s.lose_commit = true;
    assert_eq!(s.run(Request::RequestInstall(receipt)), Err(Error::OutcomeUnknown));
    s.device.link_up(Link::Ble, s.device.ceilings());
    s.client = Client::new(s.device.ceilings(), Options::default());
    s.lose_commit = true;
    assert_eq!(s.run(Request::Put(upload)), Err(Error::OutcomeUnknown));
    s.client.set_timeout_ms(Some(10)).unwrap();
    s.client.start(Request::RequestInstall(receipt), s.now).unwrap();
    let (token, _) = take_control(&mut s.client);
    s.client.event(Event::Written(token), s.now);
    s.client.event(Event::Tick, s.now + 11);
    assert_eq!(s.client.next_action(), Some(Action::ResetChannels));
    assert_eq!(s.client.next_action(), Some(Action::Complete(Err(Error::OutcomeUnknown))));
}

#[test]
fn arm_reports_the_engine_handoff_and_does_not_repeat_an_unknown_outcome() {
    for lost_answer in [false, true] {
        let disk = formatted_card(TOTAL_BLOCKS, 7);
        let mut s = Session::new(&disk);
        let package = s.device.seed(ObjectKind::UpdatePackage as u16, &[1, 2, 3], "update");
        s.allow_arm = true;
        s.lose_commit = lost_answer;
        let result =
            s.run(Request::Arm(ArmRequest { package: ObjectId(package.id.0), expected: Revision(package.revision.0) }));
        if lost_answer {
            assert_eq!(result, Err(Error::OutcomeUnknown));
        } else {
            assert!(matches!(result, Ok(Outcome::Arm { reserve, .. }) if reserve.0 != 0));
        }
        let Outcome::Catalog { entries, .. } =
            s.run(Request::List(ListRequest { kind: Some(ObjectKind::RollbackReserve), cursor: None })).unwrap()
        else {
            panic!("reserve catalogue");
        };
        assert_eq!(entries.len(), 1);
    }
}

#[test]
fn cancelled_replacement_preserves_the_old_object_and_reuses_the_link() {
    let disk = formatted_card(TOTAL_BLOCKS, 5);
    let mut s = Session::new(&disk);
    let initial = first_put(&mut s);
    let old = s.source.clone();
    s.source = vec![41; 1500];
    s.cancel_after = Some(224);
    let request = put(initial.id, initial.revision, &s.source);
    assert_eq!(s.run(request), Err(Error::Cancelled));
    assert_eq!(s.device.read_object(initial.id.0, 0), Some(old));
    assert!(s.device.is_quiet());
    assert!(matches!(s.run(request), Ok(Outcome::Put(_))));
    assert_eq!(s.device.read_object(initial.id.0, 0), Some(s.source));
}

#[test]
fn invalid_source_crc_cancels_before_the_last_frame_can_commit() {
    let disk = formatted_card(TOTAL_BLOCKS, 8);
    let mut s = Session::new(&disk);
    let old = first_put(&mut s);
    let installed = s.source.clone();
    s.source = vec![24; 300];
    let Request::Put(mut request) = put(old.id, old.revision, &s.source) else {
        unreachable!();
    };
    request.payload_crc ^= 1;
    assert_eq!(s.run(Request::Put(request)), Err(Error::Checksum));
    assert_eq!(s.device.read_object(old.id.0, 0), Some(installed));
    assert!(s.device.is_quiet());
}

#[test]
fn a_multi_page_catalog_lists_in_order_and_restarts_when_a_commit_lands_mid_listing() {
    let disk = formatted_card(TOTAL_BLOCKS, 6);
    let mut s = Session::new(&disk);
    for _ in 0..4 {
        first_put(&mut s);
    }
    let list = |s: &mut Session<'_>| {
        let Outcome::Catalog { store, entries, .. } =
            s.run(Request::List(ListRequest { kind: Some(ObjectKind::Route), cursor: None })).unwrap()
        else {
            panic!("LIST result");
        };
        assert_eq!(store, StoreId(STORE.0));
        assert!(entries.windows(2).all(|pair| pair[0].id < pair[1].id));
        entries.len()
    };
    assert_eq!(list(&mut s), 4);
    s.mutate_listing = true;
    assert_eq!(list(&mut s), 5, "the listing restarts and includes the new route");
}

fn take_control(client: &mut Client) -> (u64, Vec<u8>) {
    loop {
        match client.next_action().expect("control action") {
            Action::Send { token, channel: Channel::Control, record } => return (token, record),
            Action::ResetSink | Action::Progress { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
    }
}

fn introduced() -> Client {
    let mut client = Client::new(Ceilings::new(256, 128).unwrap(), Options::default());
    client.start(Request::List(ListRequest { kind: None, cursor: None }), 0).unwrap();
    let (token, request) = take_control(&mut client);
    client.event(Event::Written(token), 1);
    let id = decode_request(&request).unwrap().0.request;
    let mut response = [0; 256];
    let writer = ListWriter::start(&mut response, 256, StoreId([1; 16]), 1).unwrap();
    let len = writer.finish(&mut response, id, false).unwrap();
    client.event(Event::Control(&response[..len]), 2);
    assert!(matches!(client.next_action(), Some(Action::Complete(Ok(Outcome::Catalog { .. })))));
    client
}

#[test]
fn legacy_storage_info_refusal_does_not_interrupt_a_catalog_query() {
    let mut client = introduced();
    let refusal = Refusal::new(ErrorCode::Unsupported, detail::unsupported::OPCODE);
    client.start(Request::StorageInfo, 3).unwrap();
    let (token, request) = take_control(&mut client);
    client.event(Event::Written(token), 4);
    assert_eq!(&request[..12], b"OBC4\x04\x0a\0\0\0\0\0\0");
    assert_eq!(request.len(), HEADER_LEN);
    let storage_id = decode_request(&request).unwrap().0.request;

    let query = client.query_catalog(None, None, 5).unwrap();
    let (token, request) = take_control(&mut client);
    client.event(Event::Written(token), 6);
    let catalog_id = decode_request(&request).unwrap().0.request;
    let mut response = [0; 256];
    let len = encode_error(&mut response, Opcode::List, storage_id, &refusal).unwrap();
    client.event(Event::Control(&response[..len]), 7);
    assert_eq!(client.next_action(), Some(Action::Complete(Ok(Outcome::StorageInfo(None)))));
    assert!(client.next_action().is_none());

    let writer = ListWriter::start(&mut response, 256, StoreId([1; 16]), 1).unwrap();
    let len = writer.finish(&mut response, catalog_id, false).unwrap();
    client.event(Event::Control(&response[..len]), 8);
    assert_eq!(
        client.next_query_result(),
        Some((query, Ok(QueryOutcome::Catalog { store: StoreId([1; 16]), sequence: 1, entries: vec![] })))
    );
}

#[test]
fn storage_info_refuses_a_different_card() {
    let mut client = introduced();
    let previous = StoreId([1; 16]);
    let current = StoreId([2; 16]);
    client.start_scoped(Request::StorageInfo, Some(previous), 3).unwrap();
    let (token, request) = take_control(&mut client);
    client.event(Event::Written(token), 4);
    let id = decode_request(&request).unwrap().0.request;
    let mut response = [0; 256];
    let info = StorageInfo { store: current, sequence: 1, total_bytes: 4 << 20, free_bytes: 2 << 20 };
    let len = encode_storage_info(&mut response, id, info).unwrap();
    client.event(Event::Control(&response[..len]), 5);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Complete(Err(Error::StoreChanged { previous, current }))));
    assert_eq!(client.store_id(), Some(previous));
}

#[test]
fn download_waits_for_independent_channel_delivery_and_checks_crc() {
    for response_first in [false, true] {
        for corrupt_crc in [false, true] {
            let mut client = introduced();
            client.start(Request::Get(GetRequest { id: ObjectId(5), revision: Revision(2) }), 3).unwrap();
            let (token, request) = take_control(&mut client);
            client.event(Event::Written(token), 4);
            let id = decode_request(&request).unwrap().0.request;
            let payload = [4, 5, 6];
            let mut reply = [0; 64];
            let crc = crc32(&payload) ^ u32::from(corrupt_crc);
            let len = encode_get(&mut reply, id, Revision(2), 3, crc).unwrap();
            let mut stream = [0; 19];
            write_stream(&mut stream, id, 0, 3).unwrap();
            stream[16..].copy_from_slice(&payload);
            if response_first {
                client.event(Event::Control(&reply[..len]), 5);
            }
            client.event(Event::Stream(&stream), 6);
            let Some(Action::WriteSink { token, offset: 0, bytes }) = client.next_action() else {
                panic!("sink write");
            };
            assert_eq!(bytes, payload);
            if !response_first {
                client.event(Event::Control(&reply[..len]), 7);
            }
            assert!(client.is_busy());
            client.event(Event::SinkWritten { token, offset: 0, len: 3 }, 8);
            if corrupt_crc {
                let (_, cancel) = take_control(&mut client);
                let cancel_id = decode_request(&cancel).unwrap().0.request;
                let len = encode_cancel(&mut reply, cancel_id, false).unwrap();
                client.event(Event::Control(&reply[..len]), 9);
                assert!(matches!(client.next_action(), Some(Action::ResetSink)));
                assert!(matches!(client.next_action(), Some(Action::ResetChannels)));
                assert_eq!(client.next_action(), Some(Action::Complete(Err(Error::Checksum))));
            } else {
                assert_eq!(client.next_action(), Some(Action::Progress { done: 3, total: 3 }));
                assert!(matches!(client.next_action(), Some(Action::Complete(Ok(Outcome::Get(_))))));
            }
        }
    }
}

#[test]
fn refusal_during_reconnect_does_not_determine_whether_the_install_prompt_opened() {
    let mut client = introduced();
    let receipt = PackageRef { store: StoreId([1; 16]), id: ObjectId(2), revision: Revision(1) };
    client.start(Request::RequestInstall(receipt), 3).unwrap();
    let (token, _) = take_control(&mut client);
    client.event(Event::Written(token), 4);
    client.event(Event::LinkLost, 5);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Restore));
    client.event(Event::Restored(Ceilings::new(256, 128).unwrap()), 6);
    let (_, request) = take_control(&mut client);
    let id = decode_request(&request).unwrap().0.request;
    let mut bytes = [0; 64];
    let len = encode_error(&mut bytes, Opcode::List, id, &Refusal::plain(ErrorCode::Busy)).unwrap();
    client.event(Event::Control(&bytes[..len]), 7);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Complete(Err(Error::OutcomeUnknown))));
}

#[test]
fn restored_identity_change_stops_a_pending_operation() {
    let mut client = introduced();
    client.start(Request::Remove(RemoveRequest { id: ObjectId(2), expected: Revision(1) }), 3).unwrap();
    take_control(&mut client);
    client.event(Event::LinkLost, 4);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Restore));
    client.event(Event::Restored(Ceilings::new(256, 128).unwrap()), 5);
    let (_, request) = take_control(&mut client);
    let id = decode_request(&request).unwrap().0.request;
    let mut bytes = [0; 256];
    let writer = ListWriter::start(&mut bytes, 256, StoreId([2; 16]), 1).unwrap();
    let len = writer.finish(&mut bytes, id, false).unwrap();
    client.event(Event::Control(&bytes[..len]), 6);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(
        client.next_action(),
        Some(Action::Complete(Err(Error::StoreChanged { previous: StoreId([1; 16]), current: StoreId([2; 16]) })))
    );
}

#[test]
fn timeouts_and_stale_request_ids_do_not_complete_another_operation() {
    let mut client = introduced();
    client.start(Request::Status(StatusRequest { id: ObjectId(5), revision: Revision(2) }), 3).unwrap();
    let (_, request) = take_control(&mut client);
    let id = decode_request(&request).unwrap().0.request;
    let mut reply = [0; 64];
    let len = encode_status(&mut reply, RequestId(id.0 - 1), &StatusResponse::absent()).unwrap();
    client.event(Event::Control(&reply[..len]), 4);
    assert!(client.next_action().is_none());
    client.event(Event::Tick, 15_004);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Complete(Err(Error::Timeout))));
    let before = reply;
    for short in 0..len {
        assert!(decode_response(&before[..short]).is_err());
    }
    reply[10] = 1;
    assert!(decode_response(&reply[..len]).is_err());
}

#[test]
fn cancel_that_loses_the_commit_race_waits_for_the_authoritative_result() {
    for answer_arrives in [false, true] {
        let mut client = introduced();
        let bytes = [9];
        client.start(put(ObjectId(2), Revision(1), &bytes), 3).unwrap();
        let (token, request) = take_control(&mut client);
        let put_id = decode_request(&request).unwrap().0.request;
        client.event(Event::Written(token), 4);
        let Some(Action::ReadSource { token, offset, .. }) = client.next_action() else {
            panic!("source read");
        };
        client.event(Event::Source { token, offset, bytes: &bytes }, 5);
        assert!(matches!(client.next_action(), Some(Action::Send { channel: Channel::Stream, .. })));
        client.event(Event::Cancel, 6);
        let (_, cancel) = take_control(&mut client);
        let cancel_id = decode_request(&cancel).unwrap().0.request;
        let mut response = [0; 64];
        let len = encode_cancel(&mut response, cancel_id, false).unwrap();
        client.event(Event::Control(&response[..len]), 7);
        assert!(client.is_busy());
        assert!(client.next_action().is_none());
        if answer_arrives {
            let len = encode_put(&mut response, put_id, ObjectId(2), Revision(2), 1, crc32(&bytes), None).unwrap();
            client.event(Event::Control(&response[..len]), 8);
            assert!(matches!(client.next_action(), Some(Action::Complete(Ok(Outcome::Put(_))))));
        } else {
            client.event(Event::Tick, 2007);
            assert_eq!(client.next_action(), Some(Action::ResetChannels));
            assert_eq!(client.next_action(), Some(Action::Complete(Err(Error::OutcomeUnknown))));
        }
    }
}

fn retired_source() -> (Client, u64) {
    let mut client = introduced();
    client.start(put(ObjectId(2), Revision(1), &[9]), 3).unwrap();
    let (token, request) = take_control(&mut client);
    let put_id = decode_request(&request).unwrap().0.request;
    client.event(Event::Written(token), 4);
    let Some(Action::ReadSource { token: source_token, .. }) = client.next_action() else {
        panic!("source read");
    };
    client.event(Event::Cancel, 5);
    let (_, cancel) = take_control(&mut client);
    let cancel_id = decode_request(&cancel).unwrap().0.request;
    let mut response = [0; 64];
    let len = encode_error(
        &mut response,
        Opcode::Put,
        put_id,
        &Refusal::new(ErrorCode::Cancelled, detail::cancelled::BY_CLIENT),
    )
    .unwrap();
    client.event(Event::Control(&response[..len]), 6);
    let len = encode_cancel(&mut response, cancel_id, true).unwrap();
    client.event(Event::Control(&response[..len]), 7);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Complete(Err(Error::Cancelled))));
    (client, source_token)
}

#[test]
fn retired_source_and_failure_tokens_cannot_interrupt_another_operation_kind() {
    for request in [
        Request::Get(GetRequest { id: ObjectId(3), revision: Revision(1) }),
        Request::Status(StatusRequest { id: ObjectId(3), revision: Revision(1) }),
        Request::List(ListRequest { kind: None, cursor: None }),
    ] {
        let (mut client, stale_token) = retired_source();
        client.start(request, 8).unwrap();
        let (current_token, _) = take_control(&mut client);
        client.event(Event::Source { token: stale_token, offset: 0, bytes: &[9] }, 9);
        client.event(Event::IoFailed(stale_token), 10);
        assert!(client.is_busy());
        assert!(client.next_action().is_none());
        client.event(Event::IoFailed(current_token), 11);
        // A current failure is still actionable, unlike the retired callbacks.
        assert!(client.next_action().is_some());
    }
}

fn answer_list(client: &mut Client, request: &[u8], store: StoreId, now: u64) {
    let (header, decoded) = decode_request(request).unwrap();
    assert!(matches!(decoded, Request::List(_)));
    let mut response = [0; 256];
    let writer = ListWriter::start(&mut response, 256, store, 1).unwrap();
    let len = writer.finish(&mut response, header.request, false).unwrap();
    client.event(Event::Control(&response[..len]), now);
}

#[test]
fn idle_reconnect_reintroduces_identity_before_a_scoped_read_or_mutation() {
    for request in [
        Request::Get(GetRequest { id: ObjectId(3), revision: Revision(1) }),
        Request::Remove(RemoveRequest { id: ObjectId(3), expected: Revision(1) }),
    ] {
        let mut client = introduced();
        client.event(Event::LinkLost, 3);
        assert_eq!(client.store_id(), None);
        assert_eq!(client.start_scoped(request, Some(StoreId([1; 16])), 4), Err(Error::LinkLost));
        client.event(Event::Restored(Ceilings::new(256, 128).unwrap()), 5);
        client.start_scoped(request, Some(StoreId([1; 16])), 6).unwrap();
        let (_, identity) = take_control(&mut client);
        answer_list(&mut client, &identity, StoreId([2; 16]), 7);
        if matches!(request, Request::Get(_)) {
            assert_eq!(client.next_action(), Some(Action::ResetSink));
        }
        assert_eq!(client.next_action(), Some(Action::ResetChannels));
        assert_eq!(
            client.next_action(),
            Some(Action::Complete(Err(Error::StoreChanged { previous: StoreId([1; 16]), current: StoreId([2; 16]) })))
        );
        assert!(!client.is_busy());
        assert!(client.next_action().is_none());
    }
}

#[test]
fn first_scoped_listing_checks_identity_without_a_cached_store() {
    let mut client = Client::new(Ceilings::new(256, 128).unwrap(), Options::default());
    client.start_scoped(Request::List(ListRequest { kind: None, cursor: None }), Some(StoreId([1; 16])), 0).unwrap();
    let (_, request) = take_control(&mut client);
    answer_list(&mut client, &request, StoreId([2; 16]), 1);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(
        client.next_action(),
        Some(Action::Complete(Err(Error::StoreChanged { previous: StoreId([1; 16]), current: StoreId([2; 16]) })))
    );
    assert_eq!(client.store_id(), None);
}

#[test]
fn first_introduction_pins_identity_for_loss_reconciliation() {
    let mut client = Client::new(Ceilings::new(256, 128).unwrap(), Options::default());
    client.start(put(ObjectId(2), Revision(1), &[9]), 0).unwrap();
    let (_, first) = take_control(&mut client);
    answer_list(&mut client, &first, StoreId([1; 16]), 1);
    let (_, put) = take_control(&mut client);
    assert!(matches!(decode_request(&put).unwrap().1, Request::Put(_)));
    client.event(Event::LinkLost, 2);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Restore));
    client.event(Event::Restored(Ceilings::new(256, 128).unwrap()), 3);
    let (_, restored) = take_control(&mut client);
    answer_list(&mut client, &restored, StoreId([2; 16]), 4);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(
        client.next_action(),
        Some(Action::Complete(Err(Error::StoreChanged { previous: StoreId([1; 16]), current: StoreId([2; 16]) })))
    );
}

#[test]
fn independent_pages_and_status_complete_beside_a_live_get() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    let installed = first_put(&mut s);
    for _ in 0..3 {
        s.device.seed(ObjectKind::Route as u16, &[1, 2], "another route");
    }
    s.client.start(Request::Get(GetRequest { id: installed.id, revision: installed.revision }), s.now).unwrap();
    assert!(s.step().is_none()); // ResetSink
    assert!(s.step().is_none()); // GET control request
    let transfer = s.client.active_transfer_id().unwrap();
    let page_id = s.client.query(Request::List(ListRequest { kind: None, cursor: None }), None, s.now).unwrap();
    let status_id = s
        .client
        .query(Request::Status(StatusRequest { id: installed.id, revision: installed.revision }), None, s.now)
        .unwrap();
    let (id, result) = s.query_result();
    assert_eq!(id, page_id);
    let QueryOutcome::Page { store, sequence, more, entries } = result.unwrap() else {
        panic!("page");
    };
    assert_eq!(store, StoreId(STORE.0));
    assert!(more);
    assert_eq!(entries.len(), 2);
    assert_eq!(s.client.active_transfer_id(), Some(transfer));
    let (id, result) = s.query_result();
    assert_eq!(id, status_id);
    assert!(matches!(result, Ok(QueryOutcome::Status(StatusResponse { state: ObjectState::Committed, .. }))));
    let cursor = ListCursor { id: entries.last().unwrap().id, revision: entries.last().unwrap().revision, sequence };
    let next = s.client.query(Request::List(ListRequest { kind: None, cursor: Some(cursor) }), None, s.now).unwrap();
    let (id, result) = s.query_result();
    assert_eq!(id, next);
    assert!(matches!(result, Ok(QueryOutcome::Page { sequence: actual, entries, .. })
        if actual == sequence && entries.len() == 2 && entries[0].id > cursor.id));
    assert!(matches!(s.pump(), Ok(Outcome::Get(_))));
    assert_eq!(s.sink, s.source);
    assert_eq!(s.client.next_deadline_ms(), None);
    assert_eq!(s.client.active_transfer_id(), None);
}

#[test]
fn query_scope_is_checked_before_send_and_during_first_introduction() {
    for request in [
        Request::Status(StatusRequest { id: ObjectId(1), revision: Revision(1) }),
        Request::Cancel(CancelRequest { transfer: RequestId(u32::MAX) }),
    ] {
        let disk = formatted_card(TOTAL_BLOCKS, 23);
        let mut s = Session::new(&disk);
        let previous = StoreId([0xab; 16]);
        let id = s.client.query(request, Some(previous), 0).unwrap();
        assert_eq!(s.query_result(), (id, Err(Error::StoreChanged { previous, current: StoreId(STORE.0) })));
        assert_eq!(s.client.store_id(), None);
        assert_eq!(s.client.next_action(), None);
        let id = s
            .client
            .query(Request::List(ListRequest { kind: None, cursor: None }), Some(StoreId(STORE.0)), s.now)
            .unwrap();
        assert!(matches!(s.query_result(), (actual, Ok(QueryOutcome::Page { .. })) if actual == id));
        assert_eq!(
            s.client.query(request, Some(previous), s.now),
            Err(Error::StoreChanged { previous, current: StoreId(STORE.0) })
        );
        assert_eq!(s.client.next_action(), None);
        let id = s.client.query(request, None, s.now).unwrap();
        assert!(
            matches!(s.query_result(), (actual, Ok(QueryOutcome::Status(_) | QueryOutcome::Cancel(false))) if actual == id)
        );
    }
}

#[test]
fn query_timeouts_and_stale_write_failures_do_not_terminate_the_get() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    let installed = first_put(&mut s);
    let now = s.now;
    let first = s.client.query(Request::List(ListRequest { kind: None, cursor: None }), None, now).unwrap();
    let Action::Send { token: first_token, .. } = s.client.next_action().unwrap() else {
        panic!("query send");
    };
    let second = s.client.query(Request::List(ListRequest { kind: None, cursor: None }), None, now + 10).unwrap();
    let Action::Send { token: second_token, record, .. } = s.client.next_action().unwrap() else {
        panic!("query send");
    };
    s.client.start(Request::Get(GetRequest { id: installed.id, revision: installed.revision }), now + 20).unwrap();
    assert_eq!(s.client.next_deadline_ms(), Some(now + 15_000));
    s.client.event(Event::Tick, now + 15_000);
    assert_eq!(s.client.next_query_result(), Some((first, Err(Error::Timeout))));
    assert!(s.client.is_busy());
    assert_eq!(s.client.next_deadline_ms(), Some(now + 15_010));
    s.client.event(Event::IoFailed(first_token), now + 15_001);
    assert!(s.client.is_busy());
    let reaction = s.device.on_control(&record);
    s.deliver(reaction);
    assert!(matches!(s.client.next_query_result(), Some((actual, Ok(QueryOutcome::Page { .. }))) if actual == second));
    s.client.event(Event::IoFailed(second_token), now + 15_002);
    assert!(matches!(s.pump(), Ok(Outcome::Get(_))));
    assert_eq!(s.sink, s.source);
}

#[test]
fn upload_window_is_bounded_and_only_contiguous_real_completions_advance_progress() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    s.client.set_upload_window(8, 32).unwrap();
    s.source = (0..5_000).map(|n| n as u8).collect();
    s.client.start(put(ObjectId::NONE, Revision::HEAD, &s.source), 0).unwrap();
    let mut pending = Vec::new();
    while let Some(action) = s.client.next_action() {
        match action {
            Action::Send { token, channel: Channel::Stream, record } => {
                let reaction = s.device.on_stream(&record);
                s.deliver(reaction);
                pending.push(token);
            }
            Action::Send { token, channel: Channel::Control, record } => {
                let reaction = s.device.on_control(&record);
                s.deliver(reaction);
                s.client.event(Event::Written(token), s.now);
            }
            Action::ReadSource { token, offset, max_len } => {
                assert_eq!(max_len, 8 * (128 - STREAM_HEADER_LEN));
                let bytes = &s.source[offset as usize..offset as usize + max_len];
                s.client.event(Event::Source { token, offset, bytes }, s.now);
            }
            Action::Progress { done, total } => s.progress.push((done, total)),
            _ => panic!("unexpected upload action"),
        }
    }
    assert_eq!(pending.len(), 32);
    assert_eq!(s.progress, vec![(0, 5_000)]);
    for token in pending.iter().rev().take(31) {
        s.client.event(Event::Written(*token), s.now);
        assert_eq!(s.client.next_action(), None);
    }
    s.client.event(Event::Written(pending[0]), s.now);
    assert_eq!(
        s.client.next_action(),
        Some(Action::Progress { done: 32 * (128 - STREAM_HEADER_LEN) as u64, total: 5_000 })
    );
    assert!(matches!(s.pump(), Ok(Outcome::Put(_))));
    assert_eq!(s.progress.iter().filter(|(done, _)| *done == 5_000).count(), 1);
    assert!(s.progress.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    let Outcome::Catalog { entries, .. } = s.run(Request::List(ListRequest { kind: None, cursor: None })).unwrap()
    else {
        panic!("catalog");
    };
    assert_eq!(s.device.read_object(entries[0].id.0, 0), Some(s.source.clone()));
}

#[test]
fn a_single_page_query_preserves_cursor_refusal_without_restarting_the_catalog() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    for _ in 0..4 {
        s.device.seed(ObjectKind::Route as u16, &[1, 2], "another route");
    }
    s.client.query(Request::List(ListRequest { kind: None, cursor: None }), None, 0).unwrap();
    let (_, result) = s.query_result();
    let QueryOutcome::Page { sequence, more: true, entries, .. } = result.unwrap() else {
        panic!("first page");
    };
    let last = entries.last().unwrap();
    let cursor = ListCursor { id: last.id, revision: last.revision, sequence };
    s.device.seed(ObjectKind::Route as u16, &[3, 4], "new route");
    let id = s.client.query(Request::List(ListRequest { kind: None, cursor: Some(cursor) }), None, s.now).unwrap();
    assert!(
        matches!(s.query_result(), (actual, Err(Error::Remote(Refusal { code: ErrorCode::CatalogChanged, .. }))) if actual == id)
    );
    assert_eq!(s.client.next_action(), None);
}

#[test]
fn cancelled_upload_with_authoritative_commit_preserves_an_unsent_query() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    s.client.set_upload_window(8, 32).unwrap();
    s.source = (0..900).map(|n| n as u8).collect();
    s.client.start(put(ObjectId::NONE, Revision::HEAD, &s.source), 0).unwrap();
    let mut commit = None;
    while let Some(action) = s.client.next_action() {
        match action {
            Action::Send { token, channel, record } => {
                let reaction = match channel {
                    Channel::Control => s.device.on_control(&record),
                    Channel::Stream => s.device.on_stream(&record),
                };
                if matches!(&reaction, Reaction::Send { channel: Channel::Control, bytes }
                    if matches!(decode_response(bytes).unwrap().1, Response::Put(_)))
                {
                    commit = Some(reaction);
                } else {
                    s.deliver(reaction);
                }
                s.client.event(Event::Written(token), s.now);
            }
            Action::ReadSource { token, offset, max_len } => {
                let start = offset as usize;
                let bytes = &s.source[start..start + max_len];
                s.client.event(Event::Source { token, offset, bytes }, s.now);
            }
            Action::Progress { .. } => {}
            _ => panic!("unexpected upload action"),
        }
    }
    let query = s.client.query(Request::List(ListRequest { kind: None, cursor: None }), None, s.now).unwrap();
    s.client.event(Event::Cancel, s.now);
    s.deliver(commit.expect("device commits before cancellation"));
    let Outcome::Put(installed) = s.pump().unwrap() else {
        panic!("authoritative commit");
    };
    assert!(matches!(s.client.next_query_result(), Some((id, Ok(QueryOutcome::Page { entries, .. })))
        if id == query && entries.iter().any(|entry| entry.id == installed.id)));
    assert_eq!(s.client.next_query_result(), None);
    assert_eq!(s.client.next_deadline_ms(), None);
    assert_eq!(s.device.read_object(installed.id.0, 0), Some(s.source.clone()));
}

#[test]
fn complete_catalog_restarts_changed_pages_beside_a_live_get() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    let installed = first_put(&mut s);
    for _ in 0..3 {
        s.device.seed(ObjectKind::Route as u16, &[1, 2], "another route");
    }
    s.client.start(Request::Get(GetRequest { id: installed.id, revision: installed.revision }), s.now).unwrap();
    assert!(s.step().is_none());
    assert!(s.step().is_none());
    let transfer = s.client.active_transfer_id().unwrap();
    s.mutate_listing = true;
    let query = s.client.query_catalog(Some(ObjectKind::Route), Some(StoreId(STORE.0)), s.now).unwrap();
    let (id, result) = s.query_result();
    let QueryOutcome::Catalog { store, sequence, entries } = result.unwrap() else {
        panic!("complete catalogue");
    };
    assert_eq!(id, query);
    assert_eq!(store, StoreId(STORE.0));
    assert_eq!(entries.len(), 5);
    assert!(entries.windows(2).all(|pair| pair[0].id < pair[1].id));
    assert_eq!(s.client.active_transfer_id(), Some(transfer));
    assert!(!s.client.cancel_query(query));
    assert!(matches!(s.pump(), Ok(Outcome::Get(_))));
    assert_eq!(s.sink, s.source);
    let Outcome::Catalog { sequence: primary_sequence, entries: primary_entries, .. } =
        s.run(Request::List(ListRequest { kind: Some(ObjectKind::Route), cursor: None })).unwrap()
    else {
        panic!("primary catalogue");
    };
    assert_eq!((sequence, entries), (primary_sequence, primary_entries));
}

#[test]
fn complete_catalog_runs_while_an_upload_awaits_its_real_source() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    for _ in 0..4 {
        s.device.seed(ObjectKind::Route as u16, &[1, 2], "another route");
    }
    s.source = (0..900).map(|n| n as u8).collect();
    s.client.start(put(ObjectId::NONE, Revision::HEAD, &s.source), 0).unwrap();
    let source = loop {
        match s.client.next_action().expect("upload setup") {
            Action::Send { token, record, channel: Channel::Control } => {
                let reply = s.device.on_control(&record);
                s.deliver(reply);
                s.client.event(Event::Written(token), s.now);
            }
            Action::Progress { .. } => {}
            Action::ReadSource { token, offset, max_len } => break (token, offset, max_len),
            _ => panic!("unexpected upload setup action"),
        }
    };
    let query = s.client.query_catalog(Some(ObjectKind::Route), Some(StoreId(STORE.0)), s.now).unwrap();
    assert!(matches!(s.query_result(), (id, Ok(QueryOutcome::Catalog { entries, .. }))
        if id == query && entries.len() == 4));
    assert!(s.client.is_busy());
    let (token, offset, max_len) = source;
    let bytes = &s.source[offset as usize..offset as usize + max_len];
    s.client.event(Event::Source { token, offset, bytes }, s.now);
    let Outcome::Put(installed) = s.pump().unwrap() else {
        panic!("upload");
    };
    assert_eq!(s.device.read_object(installed.id.0, 0), Some(s.source.clone()));
}

#[test]
fn complete_catalog_runs_while_a_remove_reply_is_pending() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    let installed = first_put(&mut s);
    for _ in 0..3 {
        s.device.seed(ObjectKind::Route as u16, &[1, 2], "another route");
    }
    s.client.start(Request::Remove(RemoveRequest { id: installed.id, expected: installed.revision }), s.now).unwrap();
    let Action::Send { token, record, channel: Channel::Control } = s.client.next_action().unwrap() else {
        panic!("remove request");
    };
    let reply = s.device.on_control(&record);
    s.client.event(Event::Written(token), s.now);
    let query = s.client.query_catalog(Some(ObjectKind::Route), Some(StoreId(STORE.0)), s.now).unwrap();
    assert!(matches!(s.query_result(), (id, Ok(QueryOutcome::Catalog { entries, .. }))
        if id == query && entries.len() == 3 && entries.iter().all(|entry| entry.id != installed.id)));
    assert!(s.client.is_busy());
    s.deliver(reply);
    assert!(matches!(s.pump(), Ok(Outcome::Remove { .. })));
    assert_eq!(s.device.read_object(installed.id.0, 0), None);
}

#[test]
fn cancelling_a_catalog_page_preserves_other_queries_and_the_get() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    let installed = first_put(&mut s);
    for _ in 0..3 {
        s.device.seed(ObjectKind::Route as u16, &[1, 2], "another route");
    }
    s.client.start(Request::Get(GetRequest { id: installed.id, revision: installed.revision }), s.now).unwrap();
    assert!(s.step().is_none());
    assert!(s.step().is_none());
    let transfer = s.client.active_transfer_id();
    let cancelled = s.client.query_catalog(None, None, s.now).unwrap();
    let (token, record) = loop {
        match s.client.next_action().expect("catalogue first page") {
            Action::Send { token, record, channel: Channel::Control } => break (token, record),
            Action::WriteSink { token, offset, bytes } => {
                assert_eq!(offset, s.sink.len() as u64);
                s.sink.extend_from_slice(&bytes);
                s.client.event(Event::SinkWritten { token, offset, len: bytes.len() }, s.now);
            }
            Action::Progress { done, total } => s.progress.push((done, total)),
            _ => panic!("unexpected catalogue setup action"),
        }
    };
    let Reaction::Send { bytes, channel: Channel::Control } = s.device.on_control(&record) else {
        panic!("catalogue response");
    };
    s.client.event(Event::Control(&bytes), s.now);
    let other = s.client.query_catalog(Some(ObjectKind::Route), None, s.now).unwrap();
    assert!(s.client.cancel_query(cancelled));
    assert!(!s.client.cancel_query(cancelled));
    assert_eq!(s.client.next_query_result(), Some((cancelled, Err(Error::Cancelled))));
    s.client.event(Event::Control(&bytes), s.now);
    s.client.event(Event::Written(token), s.now);
    s.client.event(Event::IoFailed(token), s.now);
    assert!(matches!(s.query_result(), (id, Ok(QueryOutcome::Catalog { entries, .. }))
        if id == other && entries.len() == 4));
    assert_eq!(s.client.next_query_result(), None);
    assert_eq!(s.client.active_transfer_id(), transfer);
    assert_eq!(s.client.store_id(), Some(StoreId(STORE.0)));
    assert!(matches!(s.pump(), Ok(Outcome::Get(_))));
    assert_eq!(s.sink, s.source);
}

#[test]
fn complete_catalog_scope_and_restart_limit_do_not_change_the_primary() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    let previous = StoreId([0xab; 16]);
    let query = s.client.query_catalog(None, Some(previous), 0).unwrap();
    assert_eq!(s.query_result(), (query, Err(Error::StoreChanged { previous, current: StoreId(STORE.0) })));
    assert_eq!(s.client.store_id(), None);
    s.client = Client::new(s.device.ceilings(), Options { list_restarts: 0, ..Options::default() });
    let installed = first_put(&mut s);
    assert_eq!(
        s.client.query_catalog(None, Some(previous), s.now),
        Err(Error::StoreChanged { previous, current: StoreId(STORE.0) })
    );
    assert_eq!(s.client.next_action(), None);
    for _ in 0..3 {
        s.device.seed(ObjectKind::Route as u16, &[1, 2], "another route");
    }
    s.client.start(Request::Get(GetRequest { id: installed.id, revision: installed.revision }), s.now).unwrap();
    assert!(s.step().is_none());
    assert!(s.step().is_none());
    s.mutate_listing = true;
    let query = s.client.query_catalog(None, None, s.now).unwrap();
    assert_eq!(s.query_result(), (query, Err(Error::CatalogChanged)));
    assert!(s.client.is_busy());
    assert!(matches!(s.pump(), Ok(Outcome::Get(_))));
    assert_eq!(s.sink, s.source);
}

#[test]
fn cancel_query_reports_the_peer_and_waits_for_the_primary_terminal_response() {
    for upload in [false, true] {
        let disk = formatted_card(TOTAL_BLOCKS, 23);
        let mut s = Session::new(&disk);
        let installed = first_put(&mut s);
        let old = s.source.clone();
        let request = if upload {
            s.source = vec![87; 900];
            put(installed.id, installed.revision, &s.source)
        } else {
            Request::Get(GetRequest { id: installed.id, revision: installed.revision })
        };
        s.client.start(request, s.now).unwrap();
        assert!(s.step().is_none());
        assert!(s.step().is_none());
        let transfer = s.client.active_transfer_id().unwrap();
        let status = s
            .client
            .query(Request::Status(StatusRequest { id: installed.id, revision: installed.revision }), None, s.now)
            .unwrap();
        let cancel = s.client.query(Request::Cancel(CancelRequest { transfer }), None, s.now).unwrap();
        assert!(matches!(s.query_result(), (id, Ok(QueryOutcome::Status(_))) if id == status));
        assert_eq!(s.query_result(), (cancel, Ok(QueryOutcome::Cancel(true))));
        assert!(s.client.is_busy());
        assert_eq!(s.pump(), Err(Error::Cancelled));
        assert_eq!(s.device.read_object(installed.id.0, 0), Some(old));
        assert_eq!(s.client.next_query_result(), None);
        assert_eq!(s.client.next_deadline_ms(), None);
    }
}

#[test]
fn unknown_cancel_query_is_false_and_does_not_cancel_the_get() {
    let disk = formatted_card(TOTAL_BLOCKS, 23);
    let mut s = Session::new(&disk);
    let installed = first_put(&mut s);
    s.client.start(Request::Get(GetRequest { id: installed.id, revision: installed.revision }), s.now).unwrap();
    assert!(s.step().is_none());
    assert!(s.step().is_none());
    let transfer = s.client.active_transfer_id();
    let cancelled =
        s.client.query(Request::Cancel(CancelRequest { transfer: RequestId(u32::MAX - 1) }), None, s.now).unwrap();
    assert!(s.client.cancel_query(cancelled));
    assert_eq!(s.client.next_query_result(), Some((cancelled, Err(Error::Cancelled))));
    let unknown =
        s.client.query(Request::Cancel(CancelRequest { transfer: RequestId(u32::MAX) }), None, s.now).unwrap();
    assert_eq!(s.query_result(), (unknown, Ok(QueryOutcome::Cancel(false))));
    assert_eq!(s.client.active_transfer_id(), transfer);
    assert!(matches!(s.pump(), Ok(Outcome::Get(_))));
    assert_eq!(s.sink, s.source);
}

#[test]
fn cancel_query_keeps_a_false_peer_answer_when_a_put_commit_wins_the_race() {
    for commit_first in [false, true] {
        let disk = formatted_card(TOTAL_BLOCKS, 23);
        let mut s = Session::new(&disk);
        s.client.set_upload_window(8, 32).unwrap();
        s.source = (0..900).map(|n| n as u8).collect();
        s.client.start(put(ObjectId::NONE, Revision::HEAD, &s.source), 0).unwrap();
        let mut commit = None;
        while let Some(action) = s.client.next_action() {
            match action {
                Action::Send { token, channel, record } => {
                    let reply = match channel {
                        Channel::Control => s.device.on_control(&record),
                        Channel::Stream => s.device.on_stream(&record),
                    };
                    if matches!(&reply, Reaction::Send { channel: Channel::Control, bytes }
                        if matches!(decode_response(bytes).unwrap().1, Response::Put(_)))
                    {
                        commit = Some(reply);
                    } else {
                        s.deliver(reply);
                    }
                    s.client.event(Event::Written(token), s.now);
                }
                Action::ReadSource { token, offset, max_len } => {
                    let start = offset as usize;
                    let bytes = &s.source[start..start + max_len];
                    s.client.event(Event::Source { token, offset, bytes }, s.now);
                }
                Action::Progress { .. } => {}
                _ => panic!("unexpected upload action"),
            }
        }
        let transfer = s.client.active_transfer_id().unwrap();
        let cancel = s.client.query(Request::Cancel(CancelRequest { transfer }), None, s.now).unwrap();
        if commit_first {
            s.deliver(commit.take().unwrap());
        }
        assert_eq!(s.query_result(), (cancel, Ok(QueryOutcome::Cancel(false))));
        if let Some(commit) = commit {
            assert!(s.client.is_busy());
            s.deliver(commit);
        }
        let Outcome::Put(installed) = s.pump().unwrap() else {
            panic!("authoritative commit");
        };
        assert_eq!(s.device.read_object(installed.id.0, 0), Some(s.source.clone()));
    }
}

#[test]
fn aborting_the_cancel_waiter_keeps_its_real_primary_cancellation_intent() {
    for delivery in 0..3 {
        let disk = formatted_card(TOTAL_BLOCKS, 23);
        let mut s = Session::new(&disk);
        let installed = first_put(&mut s);
        s.client.start(Request::Get(GetRequest { id: installed.id, revision: installed.revision }), s.now).unwrap();
        assert!(s.step().is_none());
        assert!(s.step().is_none());
        let transfer = s.client.active_transfer_id().unwrap();
        let cancel = s.client.query(Request::Cancel(CancelRequest { transfer }), None, s.now).unwrap();
        let reply = if delivery > 0 {
            let Action::Send { token, record, channel: Channel::Control } = s.client.next_action().unwrap() else {
                panic!("cancel request");
            };
            let reply = s.device.on_control(&record);
            if delivery == 2 {
                s.client.event(Event::Written(token), s.now);
            }
            Some((token, reply))
        } else {
            None
        };
        assert!(s.client.cancel_query(cancel));
        assert!(!s.client.cancel_query(cancel));
        assert_eq!(s.client.next_query_result(), Some((cancel, Err(Error::Cancelled))));
        if let Some((token, reply)) = reply {
            s.deliver(reply);
            s.client.event(Event::Written(token), s.now);
        }
        assert_eq!(s.pump(), Err(Error::Cancelled));
        assert_eq!(s.client.next_query_result(), None);
        assert_eq!(s.client.store_id(), Some(StoreId(STORE.0)));
        assert_eq!(s.client.next_deadline_ms(), None);
        assert!(s.device.is_quiet());
    }
}

#[test]
fn idle_timeout_policy_is_opt_in_and_preserves_cancellation() {
    let mut client = introduced();
    client.set_timeout_ms(None).unwrap();
    client.start(Request::Status(StatusRequest { id: ObjectId(5), revision: Revision(2) }), 3).unwrap();
    let (token, _) = take_control(&mut client);
    client.event(Event::Written(token), 4);
    assert_eq!(client.next_deadline_ms(), None);
    assert_eq!(client.set_timeout_ms(Some(10)), Err(Error::Busy));
    client.event(Event::Tick, 1_000_000);
    assert!(client.is_busy());
    assert_eq!(client.next_action(), None);
    client.event(Event::IoFailed(token), 1_000_001);
    assert!(client.is_busy()); // The settled write token is stale.
    client.event(Event::Cancel, 1_000_002);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Complete(Err(Error::Cancelled))));
    client.set_timeout_ms(Some(10)).unwrap();
    client.start(Request::Status(StatusRequest { id: ObjectId(5), revision: Revision(2) }), 1_000_003).unwrap();
    take_control(&mut client);
    assert_eq!(client.next_deadline_ms(), Some(1_000_013));
    client.event(Event::Tick, 1_000_013);
    assert_eq!(client.next_action(), Some(Action::ResetChannels));
    assert_eq!(client.next_action(), Some(Action::Complete(Err(Error::Timeout))));
}

#[test]
fn receive_expectations_follow_settled_writes_and_correlated_answers() {
    let disk = formatted_card(TOTAL_BLOCKS, 81);
    let mut session = Session::new(&disk);
    let query = session.client.query(Request::List(ListRequest { kind: None, cursor: None }), None, 0).unwrap();
    assert!(!session.client.awaiting_control());
    assert!(!session.client.awaiting_stream());
    let Action::Send { token, record, channel: Channel::Control } = session.client.next_action().unwrap() else {
        panic!("query announces on control");
    };
    let Reaction::Send { channel: Channel::Control, bytes } = session.device.on_control(&record) else {
        panic!("device answers the page");
    };
    session.client.event(Event::Written(token), 1);
    assert!(session.client.awaiting_control());
    let mut late = bytes.clone();
    late[12..16].copy_from_slice(&999_u32.to_le_bytes());
    session.client.event(Event::Control(&late), 2);
    assert!(session.client.awaiting_control());
    session.client.event(Event::Control(&bytes), 3);
    assert!(!session.client.awaiting_control());
    assert_eq!(session.client.next_query_result().unwrap().0, query);

    let entry = session.device.seed(ObjectKind::Route as u16, &[8, 9, 10], "Ridge");
    session
        .client
        .start(Request::Get(GetRequest { id: ObjectId(entry.id.0), revision: Revision(entry.revision.0) }), 4)
        .unwrap();
    assert!(matches!(session.client.next_action(), Some(Action::ResetSink)));
    let Action::Send { token, record, .. } = session.client.next_action().unwrap() else { panic!("GET announce") };
    assert!(!session.client.awaiting_control());
    assert!(!session.client.awaiting_stream());
    let stream = session.device.on_control(&record);
    assert!(matches!(stream, Reaction::Send { channel: Channel::Stream, .. }));
    let answer = session.device.poll();
    assert!(matches!(answer, Reaction::Send { channel: Channel::Control, .. }));
    session.client.event(Event::Written(token), 5);
    assert!(session.client.awaiting_control());
    assert!(session.client.awaiting_stream());
    // Independent channels may deliver the final control answer before the queued stream.
    session.deliver(answer);
    assert!(!session.client.awaiting_control());
    assert!(session.client.awaiting_stream());
    session.deliver(stream);
    assert!(!session.client.awaiting_stream());
    let Action::WriteSink { token, offset, bytes } = session.client.next_action().unwrap() else { panic!("GET sink") };
    session.client.event(Event::SinkWritten { token, offset, len: bytes.len() }, 6);
    assert!(!session.client.awaiting_control());
    assert!(!session.client.awaiting_stream());
    assert!((0..4).any(|_| matches!(session.client.next_action(), Some(Action::Complete(_)))));
}
