use core::ops::{Add, Neg, Sub};

/// Default elevation dead-band in metres: a smaller move is noise, so it neither counts toward
/// ascent or descent nor moves the reference. The single source of truth for every
/// [`DeadBand::new`].
pub const ELE_DEADBAND_M: f64 = 3.0;

/// A float usable as an elevation sample, implemented for `f64` and `f32`. Both take the same
/// [`ELE_DEADBAND_M`], cast to the sample type.
pub trait Elev: Copy + PartialOrd + Add<Output = Self> + Sub<Output = Self> + Neg<Output = Self> {
    /// The additive identity for this type (`0.0`).
    const ZERO: Self;
    /// [`ELE_DEADBAND_M`] in this sample type.
    const DEADBAND: Self;
}

impl Elev for f32 {
    const ZERO: f32 = 0.0;
    const DEADBAND: f32 = ELE_DEADBAND_M as f32;
}

impl Elev for f64 {
    const ZERO: f64 = 0.0;
    const DEADBAND: f64 = ELE_DEADBAND_M;
}

/// Hysteresis integrator over a stream of elevations. Feed samples in route or time order and read
/// the running totals at any point. A caller wanting only climb ignores `descent`.
#[derive(Debug, Clone, Copy)]
pub struct DeadBand<T: Elev> {
    /// Reference the next sample is measured against; `None` until the first sample.
    ref_ele: Option<T>,
    /// The hysteresis threshold this integrator books against.
    threshold: T,
    ascent: T,
    descent: T,
}

impl<T: Elev> DeadBand<T> {
    /// A fresh integrator at the shared [`ELE_DEADBAND_M`] threshold: no reference, zero totals.
    pub fn new() -> Self {
        Self::with_threshold(T::DEADBAND)
    }

    /// A fresh integrator at a caller-chosen threshold in metres. Use it only with a measured
    /// error model: a total booked at a different dead-band is not comparable with the
    /// rider-facing ones.
    pub fn with_threshold(threshold: T) -> Self {
        DeadBand { ref_ele: None, threshold, ascent: T::ZERO, descent: T::ZERO }
    }

    /// Restore already-booked totals after a persistence boundary, deliberately without restoring
    /// the elevation reference. The next sample re-anchors, so an altitude change while the device
    /// was off is never booked as one giant climb.
    pub fn from_totals(ascent: T, descent: T) -> Self {
        DeadBand { ref_ele: None, threshold: T::DEADBAND, ascent, descent }
    }

    /// Integrate one elevation sample. A move of at least the threshold books the whole delta and
    /// re-anchors the reference; a smaller move is ignored.
    pub fn push(&mut self, e: T) {
        match self.ref_ele {
            None => self.ref_ele = Some(e),
            Some(r) => {
                let d = e - r;
                if d >= self.threshold {
                    self.ascent = self.ascent + d;
                    self.ref_ele = Some(e);
                } else if d <= -self.threshold {
                    self.descent = self.descent + (-d);
                    self.ref_ele = Some(e);
                }
            }
        }
    }

    /// The current smoothed elevation: the last sample that moved at least the threshold. `None`
    /// until the first push. This staircase view is what callers segment on, so a sub-band wiggle
    /// cannot spuriously open or close a segment.
    #[inline]
    pub fn smoothed(&self) -> Option<T> {
        self.ref_ele
    }

    /// Cumulative climb (m) booked so far.
    #[inline]
    pub fn ascent(&self) -> T {
        self.ascent
    }

    /// Cumulative drop (m) booked so far, as a positive quantity.
    #[inline]
    pub fn descent(&self) -> T {
        self.descent
    }

    /// The threshold this integrator books against (m).
    #[inline]
    pub fn threshold(&self) -> T {
        self.threshold
    }

    /// Drop the reference but keep the accumulated totals, for a tracking pause, so an elevation
    /// change during the gap is not booked when sampling resumes.
    #[inline]
    pub fn pause(&mut self) {
        self.ref_ele = None;
    }
}

impl<T: Elev> Default for DeadBand<T> {
    fn default() -> Self {
        Self::new()
    }
}
