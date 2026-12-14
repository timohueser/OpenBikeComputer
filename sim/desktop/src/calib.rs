//! 1:1 physical-size calibration for the device window.
//!
//! How big one millimetre is on this screen is a monitor property the host cannot know, so it is
//! measured once with a ruler on an on-screen reference bar and the points-per-millimetre is
//! persisted. With that and the panel's known physical size, the GUI renders the framebuffer at
//! true size.
//!
//! Everything stays in egui points rather than physical pixels, so the calibration folds in the OS
//! display scaling and nothing queries DPI. A different monitor needs a new calibration.

use std::path::PathBuf;

/// The reflective panel's active-area dimensions in millimetres, derived from the diagonal at
/// square pixels. It is the one number that cannot be measured on the host, so correct it here if
/// the datasheet's active area differs.
pub const PANEL_W_MM: f32 = 32.46;
pub const PANEL_H_MM: f32 = 43.28;

/// Width in egui points of the calibration reference bar. The drawn width is clamped to the
/// window and points-per-mm is computed from what was drawn, so this is only a target.
pub const REF_BAR_POINTS: f32 = 500.0;

/// Config file holding the one calibrated number, so 1:1 survives restarts.
fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(config_path_under(base))
}

/// The same layout under an explicit config base, so the tests can point at a scratch directory
/// instead of writing `XDG_CONFIG_HOME`, which is a process-global mutation.
fn config_path_under(base: PathBuf) -> PathBuf {
    base.join("obc-sim").join("calibration")
}

/// Load the saved points-per-mm, or `None` when it was never calibrated or cannot be read.
pub fn load() -> Option<f32> {
    load_from(config_path()?)
}

fn load_from(path: PathBuf) -> Option<f32> {
    let s = std::fs::read_to_string(path).ok()?;
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

/// Persist points-per-mm. It answers a message the panel can show on failure and never panics.
pub fn save(points_per_mm: f32) -> Result<(), String> {
    save_to(config_path().ok_or("no $HOME / $XDG_CONFIG_HOME for the config dir")?, points_per_mm)
}

fn save_to(path: PathBuf, points_per_mm: f32) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("create config dir: {e}"))?;
    }
    std::fs::write(&path, format!("{points_per_mm}\n")).map_err(|e| format!("write {}: {e}", path.display()))
}
