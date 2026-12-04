//! The ATT decoder of the BLE host: every PDU a connected peer sends goes through it, before any
//! pairing. A decoded response walks its items, which are decoded as they are read.

use trouble_host::att::{Att, AttRsp, AttServer};

pub fn run(data: &[u8]) {
    let Ok(Att::Server(AttServer::Response(rsp))) = Att::decode(data) else {
        return;
    };
    match rsp {
        AttRsp::FindByTypeValue { mut it } => while let Some(Ok(_)) = it.next() {},
        AttRsp::FindInformation { mut it } => while let Some(Ok(_)) = it.next() {},
        AttRsp::ReadByType { mut it } | AttRsp::ReadByGroupType { mut it } => while let Some(Ok(_)) = it.next() {},
        _ => {}
    }
}

pub fn seeds() -> Vec<Vec<u8>> {
    let uuid128: Vec<u8> = (0..16).collect();
    vec![
        // Requests: Exchange MTU, Read, Write, Read By Type with a 16-bit UUID.
        vec![0x02, 0xF7, 0x00],
        vec![0x0A, 0x03, 0x00],
        vec![0x12, 0x03, 0x00, 0x01, 0x02],
        vec![0x08, 0x01, 0x00, 0xFF, 0xFF, 0x03, 0x28],
        // Read By Group Type with a 128-bit UUID, and a Read one byte short.
        [&[0x10, 0x01, 0x00, 0xFF, 0xFF][..], &uuid128].concat(),
        vec![0x0A, 0x03],
        // Read Multiple with less than one handle, a Write Command, Find By Type Value.
        vec![0x0E, 0x05],
        vec![0x52, 0x03, 0x00, 0x01],
        vec![0x06, 0x01, 0x00, 0xFF, 0xFF, 0x00, 0x28, 0x0D, 0x18],
        // Responses: Error, Read By Type with an item length below the handle, Find Information.
        vec![0x01, 0x0A, 0x03, 0x00, 0x0A],
        vec![0x09, 0x01, 0x01, 0x00, 0x02, 0x00],
        vec![0x05, 0x01, 0x01, 0x00, 0x00, 0x28],
        // Notification.
        vec![0x1B, 0x03, 0x00, 0x01, 0x02],
    ]
}
