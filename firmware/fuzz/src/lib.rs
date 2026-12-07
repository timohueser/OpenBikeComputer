//! The fuzz targets as plain functions: each module has `run`, the body of its libFuzzer target,
//! and `seeds`, the small valid inputs its corpus starts from. Keeping the bodies in a library
//! lets the `seeds` example replay them on any toolchain, without the fuzzer.
//!
//! An input starts with the bytes that steer the harness (a mode, a fault position) and ends with
//! the bytes under test, so a seed is a short prefix in front of a valid file.

use core::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use obc_formats::io::{ByteSource, Error};

pub mod app_frame;
pub mod att;
pub mod boot;
pub mod codecs;
pub mod dfu_armer;
pub mod link;
pub mod map;
pub mod map_nav;
pub mod map_render;
pub mod ride_trip;
pub mod route;
pub mod store_metadata;
pub mod store_mount;
pub mod terrain;

/// A target by name: the body and the seeds.
pub type Target = (&'static str, fn(&[u8]), fn() -> Vec<Vec<u8>>);

pub const TARGETS: &[Target] = &[
    ("link", link::run, link::seeds),
    ("codecs", codecs::run, codecs::seeds),
    ("boot", boot::run, boot::seeds),
    ("dfu_armer", dfu_armer::run, dfu_armer::seeds),
    ("store_mount", store_mount::run, store_mount::seeds),
    ("store_metadata", store_metadata::run, store_metadata::seeds),
    ("map", map::run, map::seeds),
    ("map_render", map_render::run, map_render::seeds),
    ("map_nav", map_nav::run, map_nav::seeds),
    ("terrain", terrain::run, terrain::seeds),
    ("route", route::run, route::seeds),
    ("ride_trip", ride_trip::run, ride_trip::seeds),
    ("app_frame", app_frame::run, app_frame::seeds),
    ("att", att::run, att::seeds),
];

/// The steering bytes at the front of an input. A read past the end gives zeros, so every input
/// is a valid one.
pub struct Input<'a>(pub &'a [u8]);

impl<'a> Input<'a> {
    pub fn u8(&mut self) -> u8 {
        self.take(1).first().copied().unwrap_or(0)
    }

    pub fn u16(&mut self) -> u16 {
        u16::from_le_bytes([self.u8(), self.u8()])
    }

    pub fn u32(&mut self) -> u32 {
        u32::from_le_bytes([self.u8(), self.u8(), self.u8(), self.u8()])
    }

    pub fn i32(&mut self) -> i32 {
        self.u32() as i32
    }

    /// The next `n` bytes, or as many as are left.
    pub fn take(&mut self, n: usize) -> &'a [u8] {
        let (head, tail) = self.0.split_at(n.min(self.0.len()));
        self.0 = tail;
        head
    }

    /// Everything that is left: the bytes under test.
    pub fn rest(&mut self) -> &'a [u8] {
        core::mem::take(&mut self.0)
    }
}

/// The largest `bytes served / bytes held`, in percent, over every [`Source`] of this process.
/// The `seeds` example prints it, and each target's read budget is set from it.
pub static PEAK_READ_PERCENT: AtomicU64 = AtomicU64::new(0);

/// A fixed allowance on top of the factor, so a tiny input can still read its header a few times.
const READ_ALLOWANCE: u64 = 64 * 1024;

/// A [`ByteSource`] over the input that plays a flaky card and counts what it serves.
///
/// - It fails the `fail_at`-th read (0 = never) after filling half the buffer, as a card that dies
///   in the middle of a transfer does.
/// - It panics when it has served more than `factor` times its length: a reader that asks for the
///   same bytes without end is a hang on the device, whatever the host's speed.
pub struct Source<'a> {
    bytes: &'a [u8],
    fail_at: u32,
    factor: u64,
    reads: Cell<u32>,
    served: Cell<u64>,
}

impl<'a> Source<'a> {
    pub fn new(bytes: &'a [u8], fail_at: u16, factor: u64) -> Self {
        Source { bytes, fail_at: fail_at as u32, factor, reads: Cell::new(0), served: Cell::new(0) }
    }
}

impl ByteSource for Source<'_> {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
        let start = usize::try_from(offset).map_err(|_| Error::BadOffset)?;
        let end = start.checked_add(buf.len()).ok_or(Error::BadOffset)?;
        let bytes = self.bytes.get(start..end).ok_or(Error::BadOffset)?;
        self.reads.set(self.reads.get() + 1);
        if self.reads.get() == self.fail_at {
            let half = buf.len() / 2;
            buf[..half].copy_from_slice(&bytes[..half]);
            return Err(Error::Io);
        }
        buf.copy_from_slice(bytes);
        let served = self.served.get() + buf.len() as u64;
        self.served.set(served);
        let held = self.bytes.len() as u64 + READ_ALLOWANCE;
        assert!(served <= self.factor * held, "read budget: {served} bytes served from {} held", self.bytes.len());
        Ok(())
    }

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
}

impl Drop for Source<'_> {
    fn drop(&mut self) {
        let held = self.bytes.len() as u64 + READ_ALLOWANCE;
        PEAK_READ_PERCENT.fetch_max(self.served.get() * 100 / held, Ordering::Relaxed);
    }
}
