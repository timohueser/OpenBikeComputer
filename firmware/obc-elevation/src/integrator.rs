//! [`ProfileIntegrator`]: the dead-banded ascent and descent accumulator over a
//! `(distance, elevation)` stream, the one place a polyline turns into the two numbers everything
//! downstream displays.
//!
//! [`DeadBand`] alone answers how much a signal climbed. A profile also needs over what length,
//! and every consumer that wants one wants the other: the packer stores per-edge ascent next to
//! that edge's length, route emit re-derives the same totals the imported-GPX path derives, and
//! the profile and ride ledger carry both.
//!
//! Sampling ascent is not the same as differencing endpoints: a pass road between two 500 m
//! junctions has enormous climb and zero net. That is why this is a stream fold and why the
//! dead-band lives inside it, applied to the samples and not to the result.
//!
//! The distance channel is also the ordering guard: distances must not go backwards, and a repeat
//! at the same distance contributes nothing.

use crate::deadband::{DeadBand, Elev};

/// Running ascent, descent and length over a `(distance_m, elevation_m)` stream.
///
/// Feed samples in travel order and read the totals at any point. It holds four numbers, so a
/// caller integrating thousands of edges keeps one on the stack per edge.
#[derive(Debug, Clone, Copy)]
pub struct ProfileIntegrator<T: Elev> {
    band: DeadBand<T>,
    /// Distance of the last accepted sample; `None` until the first push.
    last_dist_m: Option<f32>,
    /// Distance from the first accepted sample to the last, m.
    length_m: f32,
}

impl<T: Elev> ProfileIntegrator<T> {
    /// A fresh integrator at the shared [`ELE_DEADBAND_M`](crate::ELE_DEADBAND_M) dead-band.
    pub fn new() -> Self {
        Self::with_band(DeadBand::new())
    }

    /// A fresh integrator over a caller-configured [`DeadBand`], for a consumer that has measured
    /// its own noise floor.
    pub fn with_band(band: DeadBand<T>) -> Self {
        ProfileIntegrator { band, last_dist_m: None, length_m: 0.0 }
    }

    /// Integrate one sample. `dist_m` is the cumulative distance along the line, not a step.
    ///
    /// A sample at or before the previous distance is not rejected: its elevation still
    /// integrates, because a doubled vertex is common in real geometry and its height is real, but
    /// it cannot shorten the line. Non-monotone input adds no length rather than a negative one.
    pub fn push(&mut self, dist_m: f32, elevation_m: T) {
        match self.last_dist_m {
            None => self.last_dist_m = Some(dist_m),
            Some(prev) if dist_m > prev => {
                self.length_m += dist_m - prev;
                self.last_dist_m = Some(dist_m);
            }
            Some(_) => {}
        }
        self.band.push(elevation_m);
    }

    /// Cumulative dead-banded climb (m).
    #[inline]
    pub fn ascent(&self) -> T {
        self.band.ascent()
    }

    /// Cumulative dead-banded drop (m), as a positive quantity.
    #[inline]
    pub fn descent(&self) -> T {
        self.band.descent()
    }

    /// Length of the integrated line in metres: the distance spanned by the accepted samples.
    #[inline]
    pub fn length_m(&self) -> f32 {
        self.length_m
    }

    /// The dead-band underneath, for a caller that also wants the smoothed height or has to pause
    /// it across a gap.
    #[inline]
    pub fn band(&mut self) -> &mut DeadBand<T> {
        &mut self.band
    }
}

impl<T: Elev> Default for ProfileIntegrator<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl ProfileIntegrator<f32> {
    /// Ascent as the `uint16` metres an OBCM neighbour entry carries, saturating. Saturation is
    /// the safe direction for a router: an absurd edge becomes maximally expensive instead of
    /// free, and 65,535 m of climb on one edge only happens on corrupt input.
    #[inline]
    pub fn ascent_u16(&self) -> u16 {
        let a = self.ascent();
        if a <= 0.0 {
            0
        } else if a >= u16::MAX as f32 {
            u16::MAX
        } else {
            a as u16
        }
    }
}
