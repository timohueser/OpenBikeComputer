//! The dead-band and the profile integrator, as rules that hold after every sample of a random
//! stream. The heights and distances are whole numbers, so every sum is exact.

use obc_elevation::{DeadBand, ProfileIntegrator, ELE_DEADBAND_M};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A whole number in `lo..=hi`.
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
}

/// A move of at least the threshold books its whole delta and moves the reference to the sample;
/// a smaller move changes nothing. The first sample after a start, a pause or restored totals is
/// only a reference.
#[test]
fn the_dead_band_books_whole_moves_from_its_reference_and_nothing_else() {
    assert_eq!(DeadBand::<f64>::new().threshold(), ELE_DEADBAND_M);
    assert_eq!(DeadBand::<f32>::new().threshold(), ELE_DEADBAND_M as f32);
    let mut booked = 0;
    for seed in 0..64 {
        let mut rng = Rng(seed);
        let (mut band, threshold) = match seed % 4 {
            0 => (DeadBand::<f64>::new(), ELE_DEADBAND_M),
            1 => (DeadBand::default(), ELE_DEADBAND_M),
            2 => (DeadBand::from_totals(42.0, 7.0), ELE_DEADBAND_M),
            _ => (DeadBand::with_threshold(seed as f64), seed as f64),
        };
        assert_eq!(band.threshold(), threshold);
        assert_eq!(band.smoothed(), None);
        if seed % 4 == 2 {
            assert_eq!((band.ascent(), band.descent()), (42.0, 7.0));
        }
        let mut height = 500.0;
        for _ in 0..200 {
            let (reference, ascent, descent) = (band.smoothed(), band.ascent(), band.descent());
            if rng.range(0, 19) == 0 {
                band.pause();
                assert_eq!((band.smoothed(), band.ascent(), band.descent()), (None, ascent, descent));
                height += 1000.0;
                continue;
            }
            height += rng.range(-2 * threshold as i64 - 2, 2 * threshold as i64 + 2) as f64;
            band.push(height);
            let (up, down) = (band.ascent() - ascent, band.descent() - descent);
            let delta = reference.map_or(0.0, |r| height - r);
            if delta.abs() >= threshold && reference.is_some() {
                assert_eq!((up, down), (delta.max(0.0), (-delta).max(0.0)), "seed {seed}: a move of {delta}");
                assert_eq!(band.smoothed(), Some(height));
                booked += 1;
            } else {
                assert_eq!((up, down), (0.0, 0.0), "seed {seed}: a move of {delta}");
                assert_eq!(band.smoothed(), reference.or(Some(height)));
            }
        }
    }
    assert!(booked > 2000, "{booked} moves were booked");
}

/// The integrator books what its dead-band books from the same heights, whatever the distances
/// are. Its length is the furthest distance less the first: a repeated or backward sample adds
/// none. The `uint16` ascent is the ascent in whole metres, held at the ends of the type.
#[test]
fn the_integrator_adds_a_length_to_the_dead_band_and_never_shortens_it() {
    let empty = ProfileIntegrator::<f32>::default();
    assert_eq!((empty.ascent(), empty.descent(), empty.length_m(), empty.ascent_u16()), (0.0, 0.0, 0.0, 0));
    let mut backward = 0;
    for seed in 0..64 {
        let mut rng = Rng(seed);
        let band = if seed % 2 == 0 { DeadBand::<f32>::new() } else { DeadBand::with_threshold(10.0) };
        let mut profile = if seed % 4 == 0 { ProfileIntegrator::new() } else { ProfileIntegrator::with_band(band) };
        let mut alone = band;
        // Every eighth stream climbs past the `uint16` range.
        let climb = if seed % 8 == 7 { 4000 } else { 12 };
        let (mut dist, mut height) = (rng.range(0, 5000) as f32, 300.0f32);
        let (first, mut furthest) = (dist, dist);
        for _ in 0..100 {
            profile.push(dist, height);
            alone.push(height);
            furthest = furthest.max(dist);
            assert_eq!(profile.length_m(), furthest - first, "seed {seed}");
            assert_eq!((profile.ascent(), profile.descent()), (alone.ascent(), alone.descent()), "seed {seed}");
            assert_eq!(profile.band().smoothed(), alone.smoothed());
            assert_eq!(profile.ascent_u16(), profile.ascent().min(65_535.0) as u16);
            let step = rng.range(-60, 200).min(120);
            backward += (step <= 0) as u32;
            dist += step as f32;
            height += rng.range(-climb / 2, climb) as f32;
        }
        assert_eq!(profile.ascent_u16() == u16::MAX, climb == 4000, "seed {seed}: {} m", profile.ascent());
    }
    assert!(backward > 500, "{backward} samples did not advance");
}
