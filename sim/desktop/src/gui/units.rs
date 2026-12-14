//! Value formatting for the control panel: the zoom bounds, and the distance and clock strings.

/// Loosely clamp zoom, in pixels per microdegree of latitude, so scroll cannot drive it to zero or
/// infinity and produce a degenerate projection.
pub(super) const MIN_ZOOM: f32 = 1e-6;
pub(super) const MAX_ZOOM: f32 = 1e4;

/// Practical bounds for the zoom slider, in meters per pixel. The mouse can still scroll past
/// them, because the slider writes back only when dragged, so they do not cap the camera.
pub(super) const MPP_MIN: f32 = 0.02;
pub(super) const MPP_MAX: f32 = 20_000.0;

/// A ground distance in meters as a short human string.
pub(super) fn format_distance(m: f32) -> String {
    if m < 1.0 {
        format!("{m:.2} m")
    } else if m < 1000.0 {
        format!("{m:.0} m")
    } else {
        format!("{:.1} km", m / 1000.0)
    }
}

/// Seconds as a playback clock: `M:SS`, or `H:MM:SS` past an hour.
pub(super) fn format_clock(sec: f64) -> String {
    let s = sec.max(0.0) as u64;
    let (h, m, s) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}
