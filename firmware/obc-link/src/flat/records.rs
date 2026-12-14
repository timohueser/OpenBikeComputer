//! USB record reassembly, as a pure state machine over a caller's buffer.
//!
//! The USB binding frames every record as `record_length u32`, exactly that many frame bytes, and
//! zero padding to the next four-byte boundary. The alignment keeps the frame's 16-byte header and
//! every following payload word aligned when records are concatenated. Packet boundaries carry no
//! protocol meaning: a record may span packets, several may arrive in one read, and a read may end
//! mid-prefix.
//!
//! The arithmetic lives here, where it is tested; the endpoint and the buffer stay on the board.

/// Why a record stream could not continue. Each of these is `invalidFrame` and resets the stream.
///
/// Truncation is not here: a short read cannot be told from a record still arriving, so it is
/// [`Reassembler::take`] answering `None` rather than a fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordFault {
    /// A zero `record_length`, which the binding forbids outright.
    ZeroLength,
    /// A `record_length` above this channel's ceiling.
    OverCeiling { declared: usize, ceiling: usize },
    /// The binding-level bytes that align the next record were not zero.
    NonZeroPadding,
}

/// The USB binding version advertised in `bInterfaceProtocol` and `bcdDevice`.
///
/// It is separate from the application-protocol major: changing record framing is a USB-binding
/// break, and it does not change the frames BLE and USB carry.
pub const USB_BINDING_MAJOR: u8 = 5;

/// The `record_length` prefix, in bytes.
pub const PREFIX_LEN: usize = 4;

/// The record alignment the USB binding guarantees.
pub const RECORD_ALIGNMENT: usize = 4;

/// Frame bytes plus the binding-level zero padding that follows them.
pub const fn padded_len(frame_len: usize) -> usize {
    (frame_len + (RECORD_ALIGNMENT - 1)) & !(RECORD_ALIGNMENT - 1)
}

/// The buffer one reader needs: a whole padded record, its prefix, and one armed read on top.
///
/// The `+ armed` term makes compaction sufficient. A partial record can be one byte short of a
/// whole one, and the free tail must still take a full armed transfer, or the driver refuses the
/// read and the reader stalls with the peer still sending.
pub const fn buffer_len(ceiling: usize, armed: usize) -> usize {
    PREFIX_LEN + padded_len(ceiling) + armed
}

/// Reassembles records out of a byte stream. It owns no bytes: on the device the caller's buffer is
/// a `static` the endpoint reads into directly.
#[derive(Debug, Clone, Copy)]
pub struct Reassembler {
    ceiling: usize,
    filled: usize,
    /// Where the next unparsed record starts.
    at: usize,
}

impl Reassembler {
    pub const fn new(ceiling: usize) -> Self {
        Reassembler { ceiling, filled: 0, at: 0 }
    }

    /// Forget everything buffered. A new configuration starts a new record stream, and a framing
    /// fault requires this before teardown is reported to the engine.
    pub fn reset(&mut self) {
        self.filled = 0;
        self.at = 0;
    }

    pub const fn buffered(&self) -> usize {
        self.filled - self.at
    }

    /// Where the next read should land, compacting first if the free tail cannot take a whole armed
    /// transfer. The caller reads into `buf[offset..]`.
    ///
    /// Every consumed wire span is a multiple of four, so a partial record starts word aligned and
    /// stays so when compaction moves it back to offset zero.
    pub fn read_offset(&mut self, buf: &mut [u8], armed: usize) -> usize {
        if buf.len() - self.filled < armed {
            buf.copy_within(self.at..self.filled, 0);
            self.filled -= self.at;
            self.at = 0;
        }
        self.filled
    }

    /// Record that `n` bytes landed at the offset [`read_offset`](Self::read_offset) gave.
    pub fn filled(&mut self, n: usize) {
        self.filled += n;
    }

    /// The next whole record, as `(start, len)` into the caller's buffer.
    ///
    /// `Ok(None)` means more bytes are needed. It is not a fault: a record still arriving and a
    /// record that will never finish are the same thing until the endpoint says otherwise.
    pub fn take(&mut self, buf: &[u8]) -> Result<Option<(usize, usize)>, RecordFault> {
        if self.buffered() < PREFIX_LEN {
            return Ok(None);
        }
        let len = u32::from_le_bytes([buf[self.at], buf[self.at + 1], buf[self.at + 2], buf[self.at + 3]]) as usize;
        if len == 0 {
            return Err(RecordFault::ZeroLength);
        }
        if len > self.ceiling {
            return Err(RecordFault::OverCeiling { declared: len, ceiling: self.ceiling });
        }
        let padded = padded_len(len);
        if self.buffered() < PREFIX_LEN + padded {
            return Ok(None);
        }
        let start = self.at + PREFIX_LEN;
        if buf[start + len..start + padded].iter().any(|&byte| byte != 0) {
            return Err(RecordFault::NonZeroPadding);
        }
        self.at += PREFIX_LEN + padded;
        Ok(Some((start, len)))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    fn xorshift(state: &mut u64) -> usize {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        (*state >> 16) as usize
    }

    /// Packet boundaries carry no meaning: whatever the record lengths, the ceiling and the size of
    /// each read, the records come out whole and in order, and the buffer always
    /// takes one more armed read. A read may end inside the prefix, inside the padding, on a
    /// boundary, or after several records; a record may be exactly the ceiling.
    #[test]
    fn any_stream_of_records_survives_any_chunking_in_a_buffer_of_buffer_len() {
        for seed in 1..=300u64 {
            let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let ceiling = 1 + xorshift(&mut rng) % 64;
            let armed = 1 + xorshift(&mut rng) % 48;
            let records: Vec<Vec<u8>> = (0..1 + xorshift(&mut rng) % 12)
                .map(|_| {
                    let len =
                        if xorshift(&mut rng).is_multiple_of(4) { ceiling } else { 1 + xorshift(&mut rng) % ceiling };
                    (0..len).map(|_| xorshift(&mut rng) as u8).collect()
                })
                .collect();
            let mut stream: Vec<u8> = Vec::new();
            for record in &records {
                stream.extend_from_slice(&(record.len() as u32).to_le_bytes());
                stream.extend_from_slice(record);
                stream.resize(stream.len() + padded_len(record.len()) - record.len(), 0);
            }

            let mut buf = vec![0xEEu8; buffer_len(ceiling, armed)];
            let mut r = Reassembler::new(ceiling);
            let mut got: Vec<Vec<u8>> = Vec::new();
            let mut rest = stream.as_slice();
            while !rest.is_empty() {
                let at = r.read_offset(&mut buf, armed);
                assert!(buf.len() - at >= armed, "seed {seed}: no room for an armed read at {at}");
                let n = (1 + xorshift(&mut rng) % armed).min(rest.len());
                buf[at..at + n].copy_from_slice(&rest[..n]);
                r.filled(n);
                rest = &rest[n..];
                while let Some((start, len)) = r.take(&buf).unwrap_or_else(|fault| panic!("seed {seed}: {fault:?}")) {
                    assert!(got.len() < records.len(), "seed {seed}: a record nobody sent");
                    got.push(buf[start..start + len].to_vec());
                }
            }
            assert_eq!(got, records, "seed {seed}");
            assert_eq!(r.buffered(), 0, "seed {seed}: the stream ended on a boundary");
        }
    }

    /// Both faults are `invalidFrame` on the wire, but a device whose log cannot tell them apart
    /// cannot tell a broken client from a client talking to the wrong channel.
    #[test]
    fn a_zero_and_an_over_ceiling_length_are_distinguishable_faults() {
        const CEILING: usize = 64;
        let mut buf = vec![0u8; buffer_len(CEILING, 16)];
        let mut r = Reassembler::new(CEILING);
        buf[0..PREFIX_LEN].copy_from_slice(&0u32.to_le_bytes());
        r.filled(PREFIX_LEN);
        assert_eq!(r.take(&buf), Err(RecordFault::ZeroLength));

        let mut r = Reassembler::new(CEILING);
        buf[0..PREFIX_LEN].copy_from_slice(&65u32.to_le_bytes());
        r.filled(PREFIX_LEN);
        assert_eq!(r.take(&buf), Err(RecordFault::OverCeiling { declared: 65, ceiling: CEILING }));

        // A length exactly at the ceiling is legal, which is the boundary a `>=` would break.
        let mut r = Reassembler::new(CEILING);
        buf[0..PREFIX_LEN].copy_from_slice(&(CEILING as u32).to_le_bytes());
        r.filled(PREFIX_LEN + CEILING);
        assert_eq!(r.take(&buf), Ok(Some((PREFIX_LEN, CEILING))));
    }

    /// Padding belongs to the binding, not the frame.
    #[test]
    fn nonzero_alignment_padding_is_a_framing_fault() {
        let mut buf = vec![0u8; buffer_len(64, 16)];
        let mut r = Reassembler::new(64);
        buf[0..PREFIX_LEN].copy_from_slice(&1u32.to_le_bytes());
        buf[PREFIX_LEN] = 0xaa;
        buf[PREFIX_LEN + 1] = 1;
        r.filled(PREFIX_LEN + padded_len(1));
        assert_eq!(r.take(&buf), Err(RecordFault::NonZeroPadding));
    }

    /// The worst case [`buffer_len`] is sized for: a partial record one byte short of the ceiling.
    #[test]
    fn compaction_always_leaves_room_for_one_armed_read() {
        const CEILING: usize = 64;
        const ARMED: usize = 16;
        let mut buf = vec![0u8; buffer_len(CEILING, ARMED)];
        let mut r = Reassembler::new(CEILING);

        let at = r.read_offset(&mut buf, ARMED);
        assert_eq!(at, 0);
        buf[0..PREFIX_LEN].copy_from_slice(&4u32.to_le_bytes());
        r.filled(PREFIX_LEN + 4);
        assert_eq!(r.take(&buf).expect("well formed"), Some((PREFIX_LEN, 4)));

        let partial = PREFIX_LEN + padded_len(CEILING) - 1;
        let at = r.read_offset(&mut buf, partial);
        buf[at..at + PREFIX_LEN].copy_from_slice(&(CEILING as u32).to_le_bytes());
        r.filled(partial);
        assert_eq!(r.take(&buf).expect("well formed"), None, "one byte short of whole");

        let at = r.read_offset(&mut buf, ARMED);
        assert_eq!(at, partial, "the partial record moved to the front");
        assert_eq!(&buf[..PREFIX_LEN], &(CEILING as u32).to_le_bytes(), "compaction kept the partial record");
        assert!(buf.len() - at >= ARMED, "and the tail still takes a whole armed read");
    }

    /// A peer that has lost a record boundary cannot be re-synchronised by guessing where the next
    /// one starts, so a reset drops everything buffered.
    #[test]
    fn a_reset_drops_a_partial_record() {
        let mut buf = vec![0u8; buffer_len(64, 16)];
        let mut r = Reassembler::new(64);
        buf[0..PREFIX_LEN].copy_from_slice(&40u32.to_le_bytes());
        r.filled(10);
        assert_eq!(r.buffered(), 10);
        r.reset();
        assert_eq!(r.buffered(), 0);
        assert_eq!(r.take(&buf), Ok(None));
    }
}
