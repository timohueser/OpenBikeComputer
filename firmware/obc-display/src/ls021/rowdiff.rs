//! [`RowDiff`]: the self-diffing present core. It keeps a per-row hash of the last presented
//! framebuffer, so the present path pushes only the rows that changed.
//!
//! Screens are immediate-mode, so tracking writes would mark everything dirty. Instead the present
//! layer re-hashes each row, pushes only the contiguous spans whose hash changed, and updates the
//! store. A Home clock ticking a minute re-presents a handful of rows instead of all 320.
//!
//! The only failure mode, a changed row hashing equal and so being skipped, is about 2⁻³² per row
//! change and self-heals. [`spans_missed_changes`] is the exact-diff oracle for hosts.
//!
//! Pixel-format-agnostic: the diff is over raw row bytes with a caller-supplied stride, and the
//! hash pass runs a word at a time.

/// FNV-1a (32-bit) over one framebuffer row, mixed a pre-avalanched `u32` word at a time. It runs
/// over the whole framebuffer on every map-dirty present, so folding four bytes per multiply
/// instead of one cuts the pass about fourfold.
///
/// The pre-mix is load-bearing. Plain word-FNV only moves information toward higher bits, so two
/// rows differing only in the top byte of their words, pixel columns `x % 4 == 3`, keep their hash
/// difference in bits 24..32, and a second such word cancels it with probability about 2⁻⁸ rather
/// than 2⁻³². Real frames hit that family constantly, and on a static screen the skipped row never
/// self-heals. The golden-ratio multiply and shift-xor avalanche the difference before it meets
/// the accumulator, so a cancellation again needs a full 32-bit match.
#[inline]
pub fn row_hash(row: &[u8]) -> u32 {
    /// Avalanche one injected word, so no sparse difference stays confined to a byte lane.
    #[inline(always)]
    fn premix(w: u32) -> u32 {
        let k = w.wrapping_mul(0x9e37_79b1);
        k ^ (k >> 15)
    }
    let mut h: u32 = 0x811c_9dc5; // FNV-1a offset basis
    let (words, remainder) = row.as_chunks::<4>();
    for w in words {
        h ^= premix(u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
        h = h.wrapping_mul(0x0100_0193); // FNV prime
    }
    // Byte tail for strides that are not a multiple of 4; the real strides are both exact.
    for &b in remainder {
        h ^= premix(b as u32);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// The self-diff core: re-hash each row of `fb`, compare to `prev`, update it in place, and emit
/// each maximal run of changed rows as one span through `push_span(y0, rows)`. An unchanged row
/// between two changed ones splits the run.
///
/// `hash` is the per-row hash, with a colliding stub for the oracle, and `force_all` treats every
/// row as changed, for glass the store cannot vouch for, such as an unconfirmed [`RowDiff`]. The
/// store's length is the row count.
pub fn diff_rows(
    fb: &[u8],
    stride: usize,
    prev: &mut [u32],
    force_all: bool,
    hash: impl Fn(&[u8]) -> u32,
    mut push_span: impl FnMut(u16, u16),
) {
    let rows = prev.len();
    debug_assert!(fb.len() >= rows * stride, "framebuffer shorter than rows*stride");
    // Walk the rows tracking the current changed run, and emit it as soon as a row closes it.
    let mut run_start: Option<usize> = None;
    for y in 0..rows {
        let h = hash(&fb[y * stride..y * stride + stride]);
        let changed = force_all || h != prev[y];
        prev[y] = h; // the store always tracks the latest frame, pushed or not (self-healing).
        match run_start {
            None if changed => run_start = Some(y),
            Some(s) if !changed => {
                push_span(s as u16, (y - s) as u16);
                run_start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = run_start {
        push_span(s as u16, (rows - s) as u16);
    }
}

/// A fixed-height per-row hash store, the [`diff_rows`] wrapper a board owns in `.bss`.
///
/// Rows that [`diff_clipped`](RowDiff::diff_clipped) returns are owed to the glass until the
/// caller [`confirm`](RowDiff::confirm)s their push. While a push is unconfirmed, the next
/// `diff_clipped` returns every row outside its `exclude`, so a failed, skipped or dropped push
/// costs a full push and never strands rows.
pub struct RowDiff<const H: usize> {
    /// Last-diffed per-row hashes. They track the frame whether or not its rows reached glass.
    prev: [u32; H],
    /// `true` when every row outside the last `exclude` is on glass as `prev` records it. `false`
    /// after [`new`](RowDiff::new), after [`reset`](RowDiff::reset), and while returned spans wait
    /// for [`confirm`](RowDiff::confirm).
    confirmed: bool,
}

impl<const H: usize> RowDiff<H> {
    /// An unconfirmed, all-zero store: the first [`diff_clipped`](RowDiff::diff_clipped) returns
    /// every row outside its `exclude`.
    pub const fn new() -> Self {
        Self { prev: [0; H], confirmed: false }
    }

    /// Mark the glass as unknown, so the next diff returns every row outside its `exclude`.
    pub fn reset(&mut self) {
        self.confirmed = false;
    }

    /// The spans the last [`diff_clipped`](RowDiff::diff_clipped) returned reached glass.
    pub fn confirm(&mut self) {
        self.confirmed = true;
    }

    /// Diff `fb` against the store, update the store, and return the changed-row spans with a live
    /// overlay's `exclude` rows clipped out: the present skeleton of the board and the host double.
    /// Returned spans leave the store unconfirmed until [`confirm`](RowDiff::confirm); an empty
    /// result leaves the confirmation as it was.
    ///
    /// It diffs the whole frame, excluded rows included, because the store tracks the clean
    /// framebuffer and the overlay's rows must re-push clean when it goes quiet. Each changed span
    /// is clipped around the exclude interval and collected into `spans`; if they do not fit, it
    /// falls back to the whole frame minus the exclude rather than dropping rows. `spans` must
    /// hold at least 2 entries, the fallback's worst case.
    pub fn diff_clipped<'s>(
        &mut self,
        fb: &[u8],
        stride: usize,
        exclude: Option<(u16, u16)>,
        spans: &'s mut [(u16, u16)],
    ) -> &'s [(u16, u16)] {
        debug_assert!(spans.len() >= 2, "span scratch too small for the whole-frame fallback");
        // Half-open exclude interval [e0, e1) the clip removes from each changed span.
        let ex = exclude.map(|(y0, rows)| (y0, y0 + rows));
        let mut n = 0;
        let mut overflow = false;
        diff_rows(fb, stride, &mut self.prev, !self.confirmed, row_hash, |y0, cnt| {
            clip_span(y0, cnt, ex, &mut |s, c| {
                if n < spans.len() {
                    spans[n] = (s, c);
                    n += 1;
                } else {
                    overflow = true;
                }
            });
        });
        if overflow {
            n = 0;
            clip_span(0, H as u16, ex, &mut |s, c| {
                spans[n] = (s, c);
                n += 1;
            });
        }
        if n > 0 {
            self.confirmed = false;
        }
        &spans[..n]
    }
}

impl<const H: usize> Default for RowDiff<H> {
    fn default() -> Self {
        Self::new()
    }
}

/// Emit the changed-row span `[y0, y0+n)` with the half-open `exclude` interval removed, as up to
/// two ascending, disjoint sub-spans.
///
/// When the hold bulge is live, the map present pushes the changed rows around it and leaves the
/// bulge's rows to the overlay composite, because presenting them clean here would blank the bulge
/// until the composite repaints them. `None` means no live bulge.
pub fn clip_span(y0: u16, n: u16, exclude: Option<(u16, u16)>, emit: &mut impl FnMut(u16, u16)) {
    let (a, b) = (y0, y0 + n); // the changed span [a, b)
    let (e0, e1) = match exclude {
        Some(e) => e,
        None => return emit(a, n),
    };
    // Left piece: rows of [a, b) below the bulge start.
    let left_end = b.min(e0);
    if a < left_end {
        emit(a, left_end - a);
    }
    // Right piece: rows of [a, b) at/after the bulge end.
    let right_start = a.max(e1);
    if right_start < b {
        emit(right_start, b - right_start);
    }
}

/// The exact-diff oracle: count how many really changed rows the hash-diff's `spans` failed to
/// cover. Non-zero means a systematic miss for CI to fail on, because a real device only sees
/// random, self-healing collisions. A full byte compare, never run on the device.
pub fn spans_missed_changes(
    prev_fb: &[u8],
    cur_fb: &[u8],
    stride: usize,
    rows: usize,
    spans: &[(u16, u16)],
    covered: &mut [bool],
) -> usize {
    debug_assert!(prev_fb.len() >= rows * stride && cur_fb.len() >= rows * stride, "frame shorter than rows*stride");
    debug_assert!(covered.len() >= rows, "covered scratch shorter than rows");
    covered[..rows].fill(false);
    for &(y0, n) in spans {
        for c in covered[y0 as usize..y0 as usize + n as usize].iter_mut() {
            *c = true;
        }
    }
    let mut missed = 0;
    for (y, &cov) in covered[..rows].iter().enumerate() {
        let r = y * stride..y * stride + stride;
        if !cov && prev_fb[r.clone()] != cur_fb[r] {
            missed += 1;
        }
    }
    missed
}

#[cfg(test)]
mod tests {
    use super::*;

    // Tests run on the host, so a `Vec` span sink is fine even though the crate is no_std.
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    /// Run the production diff and return the emitted spans, exercising the hash compare.
    fn diff(prev: &mut [u32], fb: &[u8], stride: usize) -> Vec<(u16, u16)> {
        let mut spans = Vec::new();
        diff_rows(fb, stride, prev, false, row_hash, |y0, n| spans.push((y0, n)));
        spans
    }

    /// A small deterministic generator, so a failure names its case.
    struct Lcg(u32);
    impl Lcg {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as usize % n
        }
    }

    /// The maximal runs of `true` in `rows`, as `(first row, count)`: the naive version of the
    /// span walk.
    fn runs(rows: &[bool]) -> Vec<(u16, u16)> {
        let mut out: Vec<(u16, u16)> = Vec::new();
        for (y, &on) in rows.iter().enumerate() {
            match out.last_mut() {
                Some((y0, n)) if on && (*y0 + *n) as usize == y => *n += 1,
                _ if on => out.push((y as u16, 1)),
                _ => {}
            }
        }
        out
    }

    /// A frame of `rows` rows, and a copy in which each row that `changed` marks differs: one byte
    /// changed, or two neighbouring unequal bytes swapped. The place varies, so the word loop, the
    /// byte order within a word and the byte tail of the hash all decide a row.
    fn frames(rng: &mut Lcg, rows: usize, stride: usize, changed: &[bool]) -> (Vec<u8>, Vec<u8>) {
        let mut before: Vec<u8> = (0..rows * stride).map(|_| rng.below(64) as u8).collect();
        let mut after = before.clone();
        for y in (0..rows).filter(|&y| changed[y]) {
            let i = y * stride + rng.below(stride);
            if stride > 1 && rng.below(2) == 0 {
                let (i, j) = if i + 1 < (y + 1) * stride { (i, i + 1) } else { (i - 1, i) };
                let (a, b) = (before[i], before[i] ^ (1 + rng.below(63) as u8));
                before[j] = b;
                (after[i], after[j]) = (b, a);
            } else {
                after[i] ^= 1 + rng.below(63) as u8;
            }
        }
        (before, after)
    }

    /// The spans are exactly the maximal runs of changed rows, for every frame shape: no row is
    /// missed, none is pushed without a change, and a second diff of the same frame is empty.
    #[test]
    fn diff_spans_are_the_maximal_runs_of_changed_rows() {
        let mut rng = Lcg(0x0bc0_d1ff);
        for case in 0..2_000 {
            let (rows, stride) = (1 + rng.below(20), [1, 2, 3, 4, 6, 8, 11][rng.below(7)]);
            // All, none, and three densities of changed rows.
            let density = rng.below(5);
            let changed: Vec<bool> = (0..rows).map(|_| rng.below(4) < density).collect();
            let (before, after) = frames(&mut rng, rows, stride, &changed);

            let mut store = vec![0u32; rows];
            let _ = diff(&mut store, &before, stride);
            let spans = diff(&mut store, &after, stride);
            assert_eq!(spans, runs(&changed), "case {case}: {rows} rows of {stride} bytes");
            let mut covered = vec![false; rows];
            assert_eq!(spans_missed_changes(&before, &after, stride, rows, &spans, &mut covered), 0, "case {case}");
            assert_eq!(diff(&mut store, &after, stride), Vec::new(), "case {case}: nothing changed since");
        }
    }

    /// With a live overlay, the spans are the changed rows outside the excluded rows, and the
    /// store still tracks the excluded rows: after the push, nothing is owed.
    #[test]
    fn diff_clipped_spans_are_the_changed_rows_outside_the_exclude() {
        const H: usize = 12;
        let mut rng = Lcg(0x5ca1_ab1e);
        for case in 0..2_000 {
            let stride = [1, 2, 4, 5][rng.below(4)];
            let density = rng.below(5);
            let changed: Vec<bool> = (0..H).map(|_| rng.below(4) < density).collect();
            let (before, after) = frames(&mut rng, H, stride, &changed);
            // No overlay, or one anywhere in the frame, the first and the last row included.
            let exclude = (rng.below(4) > 0).then(|| {
                let y0 = rng.below(H);
                (y0 as u16, 1 + rng.below(H - y0) as u16)
            });
            let outside: Vec<bool> = (0..H)
                .map(|y| changed[y] && !exclude.is_some_and(|(y0, n)| (y0..y0 + n).contains(&(y as u16))))
                .collect();

            let mut rd = RowDiff::<H>::new();
            let mut scratch = [(0u16, 0u16); 16];
            let _ = rd.diff_clipped(&before, stride, None, &mut scratch);
            rd.confirm();
            let spans = rd.diff_clipped(&after, stride, exclude, &mut scratch).to_vec();
            assert_eq!(spans, runs(&outside), "case {case}: exclude {exclude:?}");
            rd.confirm();
            assert_eq!(rd.diff_clipped(&after, stride, None, &mut scratch), [], "case {case}: excluded rows tracked");
        }
    }

    /// `clip_span` emits the span minus the half-open exclude interval, for every small span and
    /// non-empty interval: clear of it, touching it, straddling it, inside it and equal to it.
    #[test]
    fn clip_span_is_the_span_minus_the_exclude() {
        const ROWS: u16 = 10;
        for y0 in 0..ROWS {
            for n in 1..=ROWS - y0 {
                assert_eq!(clip(y0, n, None), vec![(y0, n)]);
                for e0 in 0..ROWS {
                    for e1 in e0 + 1..=ROWS {
                        let kept: Vec<bool> =
                            (0..ROWS).map(|y| (y0..y0 + n).contains(&y) && !(e0..e1).contains(&y)).collect();
                        assert_eq!(clip(y0, n, Some((e0, e1))), runs(&kept), "[{y0}, +{n}) minus [{e0}, {e1})");
                    }
                }
            }
        }
    }

    /// The pre-fix hash collided on rows differing only in the top byte of their words, so the
    /// self-diff skipped a genuinely changed row. Pin the measured pair, then require the whole
    /// two-pixel family, every byte lane, to be collision-free.
    #[test]
    fn byte_lane_confined_changes_never_collide() {
        use std::collections::HashSet;

        // A pair that collides under plain word-FNV.
        let zero = [0u8; 8];
        let mut pair = zero;
        pair[3] = 0x02;
        pair[7] = 0x2E;
        assert_ne!(row_hash(&pair), row_hash(&zero), "the word-FNV pair must not collide");

        // Every two-word row whose device-64 pixels vary only in one byte lane hashes uniquely.
        for lane in 0..4 {
            let mut seen = HashSet::new();
            for a in 0u8..64 {
                for b in 0u8..64 {
                    let mut r = [0u8; 8];
                    r[lane] = a;
                    r[4 + lane] = b;
                    assert!(seen.insert(row_hash(&r)), "lane {lane} collision at a={a:#x} b={b:#x}");
                }
            }
        }
    }

    /// Collect [`clip_span`]'s emitted sub-spans for `[y0, y0+n)` minus `exclude`.
    fn clip(y0: u16, n: u16, exclude: Option<(u16, u16)>) -> Vec<(u16, u16)> {
        let mut out = Vec::new();
        clip_span(y0, n, exclude, &mut |s, c| out.push((s, c)));
        out
    }

    /// Run `diff_clipped` over a 6-row × 2-byte frame with a 16-slot scratch (the device shape).
    fn diff_clipped(rd: &mut RowDiff<6>, fb: &[u8], exclude: Option<(u16, u16)>) -> Vec<(u16, u16)> {
        let mut scratch = [(0u16, 0u16); 16];
        rd.diff_clipped(fb, 2, exclude, &mut scratch).to_vec()
    }

    /// `diff_clipped`, then confirm the push, as a present that reached glass does.
    fn pushed(rd: &mut RowDiff<6>, fb: &[u8], exclude: Option<(u16, u16)>) -> Vec<(u16, u16)> {
        let spans = diff_clipped(rd, fb, exclude);
        rd.confirm();
        spans
    }

    #[test]
    fn unconfirmed_spans_come_again_and_confirmed_spans_do_not() {
        let mut rd = RowDiff::<6>::new();
        let fb = [7u8; 6 * 2];
        assert_eq!(diff_clipped(&mut rd, &fb, None), vec![(0, 6)], "a new store returns every row");
        assert_eq!(diff_clipped(&mut rd, &fb, Some((2, 2))), vec![(0, 2), (4, 2)], "unconfirmed: every row again");
        rd.confirm();
        assert_eq!(diff_clipped(&mut rd, &fb, None), Vec::new(), "confirmed: nothing is owed");
        rd.reset();
        assert_eq!(diff_clipped(&mut rd, &fb, None), vec![(0, 6)], "reset: every row again");
    }

    #[test]
    fn a_diff_with_no_spans_keeps_the_store_confirmed() {
        let mut rd = RowDiff::<6>::new();
        let fb0 = [0u8; 6 * 2];
        let _ = pushed(&mut rd, &fb0, None);
        assert_eq!(diff_clipped(&mut rd, &fb0, None), Vec::new());
        // Only an excluded row changes: no spans, and the store stays confirmed.
        let mut fb1 = fb0;
        fb1[3 * 2] = 0x77;
        assert_eq!(diff_clipped(&mut rd, &fb1, Some((3, 1))), Vec::new());
        assert_eq!(diff_clipped(&mut rd, &fb1, Some((3, 1))), Vec::new(), "no full push follows");
    }

    #[test]
    fn diff_clipped_overflow_falls_back_to_whole_frame_minus_exclude() {
        let mut rd = RowDiff::<6>::new();
        let fb0 = [0u8; 6 * 2];
        let _ = pushed(&mut rd, &fb0, None);
        let mut fb1 = fb0;
        // Three disjoint spans overflow a 2-slot scratch, so the fallback covers the whole frame.
        fb1[0] = 1;
        fb1[2 * 2] = 1;
        fb1[4 * 2] = 1;
        let mut scratch = [(0u16, 0u16); 2];
        let spans = rd.diff_clipped(&fb1, 2, Some((1, 1)), &mut scratch).to_vec();
        assert_eq!(spans, vec![(0, 1), (2, 4)]);
    }

    #[test]
    fn oracle_catches_a_systematic_miss_from_a_colliding_hash() {
        // A deliberately colliding hash: the diff sees no change and emits no spans, yet rows
        // really did change, so the oracle must catch the miss.
        let stride = 2;
        let rows = 4;
        let prev_fb = [0u8; 4 * 2];
        let mut cur_fb = prev_fb;
        cur_fb[2 * 2] = 0xFF; // row 2 genuinely changes

        let mut store = [0u32; 4];
        // Seed + diff through the colliding stub instead of `row_hash`.
        diff_rows(&prev_fb, stride, &mut store, false, |_| 0, |_, _| {});
        let mut spans = Vec::new();
        diff_rows(&cur_fb, stride, &mut store, false, |_| 0, |y0, n| spans.push((y0, n)));
        assert_eq!(spans, Vec::new(), "the colliding hash sees no change");

        let mut covered = [false; 4];
        let missed = spans_missed_changes(&prev_fb, &cur_fb, stride, rows, &spans, &mut covered);
        assert_eq!(missed, 1, "the oracle flags the one row the colliding hash skipped");
    }
}
