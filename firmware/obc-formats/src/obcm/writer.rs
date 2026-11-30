use super::{OffsetScale, FILLER, NAV_CHUNK_SIZE, OFFSET_SCALE_MAX};

/// One run of [`FILLER`], long enough for any single gap a producer emits: the nav alignment run
/// is a whole sector and a section boundary's gap is at most `U − 1`.
pub const FILLER_RUN: [u8; 512] = [FILLER; 512];
const _: () = assert!(FILLER_RUN.len() as u64 == 1 << OFFSET_SCALE_MAX);
const _: () = assert!(FILLER_RUN.len() == NAV_CHUNK_SIZE);

/// A file position that only moves by writing, and that knows where the next unit boundary is.
///
/// [`begin_section`](Self::begin_section) is the rounding, the filler write and the scaling as one
/// call, so the position a field names and the position the bytes landed at cannot drift apart.
/// The sink is a closure, so a writer that discards its bytes still moves the cursor, which is how
/// a producer projects a layout with the code that emits it.
pub struct UnitWriter<'a, E> {
    at: u64,
    scale: OffsetScale,
    sink: &'a mut dyn FnMut(&[u8]) -> Result<(), E>,
}

impl<'a, E> UnitWriter<'a, E> {
    /// A cursor at byte `at`, counting `scale`'s units. `at` need not be a boundary.
    #[inline]
    pub fn new(scale: OffsetScale, at: u64, sink: &'a mut dyn FnMut(&[u8]) -> Result<(), E>) -> UnitWriter<'a, E> {
        UnitWriter { at, scale, sink }
    }

    /// The byte the next write lands on.
    #[inline]
    pub const fn at(&self) -> u64 {
        self.at
    }

    #[inline]
    pub const fn scale(&self) -> OffsetScale {
        self.scale
    }

    /// Append `bytes`, advancing the cursor by their length.
    #[inline]
    pub fn put(&mut self, bytes: &[u8]) -> Result<(), E> {
        (self.sink)(bytes)?;
        self.at += bytes.len() as u64;
        Ok(())
    }

    /// Append `len` bytes of [`FILLER`], where a gap's length is computed rather than found.
    pub fn pad(&mut self, len: u64) -> Result<(), E> {
        let mut left = len;
        while left > 0 {
            let run = if left > FILLER_RUN.len() as u64 { FILLER_RUN.len() } else { left as usize };
            self.put(&FILLER_RUN[..run])?;
            left -= run as u64;
        }
        Ok(())
    }

    /// Move the cursor past `len` bytes without writing them.
    ///
    /// A projection's tool that a writer must never reach for. A layout walked over a discarding
    /// sink still has to account for bodies it is not holding, and padding past gigabytes one run
    /// at a time would be millions of no-op calls. A writer that skips instead of putting emits a
    /// file with a hole, so a producer using this must check the bytes its sink received.
    #[inline]
    pub fn advance(&mut self, len: u64) {
        self.at += len;
    }

    /// Start a structure a scaled offset names: pad to the next unit boundary and return that
    /// boundary's byte offset. It is a byte offset rather than a [`super::ScaledOffset`] because a
    /// producer past the interior its scale addresses refuses in its own words.
    pub fn begin_section(&mut self) -> Result<u64, E> {
        let boundary = self.scale.align_up(self.at).expect("a layout cursor never approaches u64::MAX");
        self.pad(boundary - self.at)?;
        Ok(boundary)
    }
}
