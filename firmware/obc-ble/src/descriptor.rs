/// The result of a `command` write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CommandStatus {
    Ok = 0,
    UnknownCommand = 1,
    NotFound = 2,
    Busy = 3,
    Error = 4,
}

/// The result notified after a `command` write (`msg = 3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandResult {
    /// Echoes the command byte.
    pub command: u8,
    pub status: CommandStatus,
    /// Command-specific; 0 unless documented.
    pub detail: u8,
}

impl CommandResult {
    /// `detail` carries a command's own extra answer byte.
    pub fn with_detail(command: u8, status: CommandStatus, detail: u8) -> Self {
        Self { command, status, detail }
    }
}

/// `forgetBond`: the `cmd` byte only. The device answers `commandResult(ok)`, then clears its side
/// of the bond, drops the link, and advertises for open pairing again. The gated `command`
/// characteristic needs the encrypted link, so only the bonded phone can send it.
pub const CMD_FORGET_BOND: u8 = 4;
pub const CMD_SET_CLOCK: u8 = 5;
pub const SET_CLOCK_MIN_UTC: u32 = 1_577_836_800;
/// The magnitude bound on a `setClock` UTC offset: 14 h, the real-world offset span. A write
/// outside it is rejected.
pub const SET_CLOCK_MAX_OFFSET_MIN: i16 = 14 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetClock {
    /// The phone's current UTC time, unix seconds.
    pub utc: u32,
    /// The phone's current local UTC offset in minutes (`+02:00` → `120`), DST already folded in.
    pub offset_min: i16,
}

impl SetClock {
    /// The wire length: `cmd u8 · utc u32 · offset_min i16`.
    pub const ENCODED_LEN: usize = 7;

    /// Decode a full `command` write, starting at the command byte. The write must be exactly 7
    /// bytes: `setClock` has no variable tail, so trailing bytes are malformed.
    pub fn decode(data: &[u8]) -> Option<Self> {
        let bytes: [u8; Self::ENCODED_LEN] = data.try_into().ok()?;
        if bytes[0] != CMD_SET_CLOCK {
            return None;
        }
        let utc = u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
        let offset_min = i16::from_le_bytes([bytes[5], bytes[6]]);
        // `unsigned_abs`, not `abs`: the field can decode to `i16::MIN`, whose `abs` overflows and
        // panics in a debug build. `unsigned_abs` gives 32768, over the bound, so the decode rejects.
        if utc < SET_CLOCK_MIN_UTC || offset_min.unsigned_abs() > SET_CLOCK_MAX_OFFSET_MIN as u16 {
            return None;
        }
        Some(Self { utc, offset_min })
    }
}
/// One `status` characteristic notification: a `u8` discriminator and a fixed body. The app ignores
/// unknown discriminators and never fails the link over one. This is the only device-to-app control
/// channel, so every message shares one subscription and one ordering domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusMessage {
    /// `msg = 3`, 4 bytes.
    CommandResult(CommandResult),
}

impl StatusMessage {
    /// A notify buffer of this size fits any message.
    pub const MAX_ENCODED_LEN: usize = 4;

    /// Encode into a fixed buffer; the returned length is the slice to notify (`&buf[..len]`).
    pub fn encode(&self) -> ([u8; Self::MAX_ENCODED_LEN], usize) {
        let mut b = [0u8; Self::MAX_ENCODED_LEN];
        let len = match self {
            Self::CommandResult(c) => {
                b[0] = 3;
                b[1] = c.command;
                b[2] = c.status as u8;
                b[3] = c.detail;
                4
            }
        };
        (b, len)
    }
}
