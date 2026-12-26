//! Semantic UI colours and their device theme mapping.
//!
//! Screen code selects a role from this module. The frame policy resolves that role once per
//! primitive. Authored map and photo colours bypass this mapping.

use crate::settings::Theme;

/// Pack 8-bit RGB into RGB565.
pub const fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((b as u16) >> 3)
}

// Device-64 has no warm off-white. The trailing comments name the quantized panel colour.
pub const PARCHMENT: u16 = rgb565(245, 243, 238); // → (255,255,255) white
pub const PARCHMENT_SHADE: u16 = rgb565(180, 170, 105); // → (170,170,85) tan
pub const RECESSED_BASE: u16 = rgb565(174, 174, 174); // → (170,170,170) grey
pub const HUD: u16 = rgb565(46, 37, 26); // → (0,0,0) near-black frame
pub const WOOD: u16 = rgb565(150, 100, 40); // → (170,85,0) wood brown
pub const WOOD_LIGHT: u16 = rgb565(180, 168, 100); // → (170,170,85) tan
pub const INK: u16 = rgb565(44, 33, 20); // → (0,0,0) text black
pub const BAR_TEXT: u16 = rgb565(255, 255, 255); // → (255,255,255) white
pub const ON_ACCENT: u16 = rgb565(0, 0, 0); // → (0,0,0) black
pub const SUBTEXT_ON_ACCENT: u16 = rgb565(110, 95, 58); // → (85,85,0) olive
pub const GUARD_BASE: u16 = rgb565(186, 174, 112); // → (170,170,85) tan
pub const ON_GUARD: u16 = rgb565(8, 4, 1); // → (0,0,0) black
pub const SUBTEXT_ON_GUARD: u16 = rgb565(16, 8, 2); // → (0,0,0) black
pub const SUBTEXT: u16 = rgb565(110, 90, 58); // → (85,85,0) olive
pub const RULE: u16 = rgb565(180, 170, 100); // → (170,170,85) tan
pub const AMBER: u16 = rgb565(227, 165, 43); // → (255,170,0) accent
pub const WARNING: u16 = rgb565(192, 73, 46); // → (255,85,0) warning
pub const CONTOUR: u16 = rgb565(96, 96, 96); // → (85,85,85) grey
pub const ON: u16 = rgb565(0, 170, 0); // → (0,170,0) green
pub const YELLOW: u16 = rgb565(255, 255, 0); // → (255,255,0) yellow
pub const RED: u16 = rgb565(255, 0, 0); // → (255,0,0) red
pub const CLIMB_TILE: u16 = rgb565(255, 170, 85); // → (255,170,85) apricot
pub const ROUTE: u16 = rgb565(255, 0, 255); // → (255,0,255) magenta
pub const DETOUR: u16 = rgb565(0, 90, 255); // → (0,85,255) blue
pub const BREADCRUMB: u16 = rgb565(0, 0, 170); // → (0,0,170) navy
pub const TRACK_START: u16 = rgb565(0, 90, 0); // → (0,85,0) dark green
pub const TRACK_END: u16 = rgb565(170, 0, 0); // → (170,0,0) dark red
pub const TRAIL: u16 = rgb565(170, 0, 0); // → (170,0,0) dark red
/// The grade bands of a climb, flat to steep. Each value is off the UI role with the same panel
/// colour, so a theme can map the scale apart from the accents.
pub const GRADE: [u16; 5] = [
    rgb565(8, 170, 8),   // → (0,170,0) green
    rgb565(255, 255, 8), // → (255,255,0) yellow
    rgb565(255, 170, 8), // → (255,170,0) amber
    rgb565(255, 85, 8),  // → (255,85,0) orange
    rgb565(255, 8, 8),   // → (255,0,0) red
];
/// The effort zones Z1..Z5, one scale for heart rate and power. They are content, so Dark keeps
/// them: Z1's grey is off the exact value that [`dark`] flips.
pub const ZONE: [u16; 5] = [
    rgb565(178, 178, 178), // → (170,170,170) grey
    rgb565(85, 170, 255),  // → (85,170,255) blue
    rgb565(85, 170, 85),   // → (85,170,85) green
    rgb565(255, 170, 0),   // → (255,170,0) amber
    rgb565(255, 85, 85),   // → (255,85,85) red
];
/// Stable white for authored symbols such as national flags.
pub const ART_WHITE: u16 = rgb565(250, 250, 250); // → (255,255,255) white

/// Dark counterparts for roles that change. Accent, warning, map-overlay, and grade colours stay
/// fixed. The common Light path is one branch and adds no allocation or state.
#[inline]
pub(crate) fn resolve(theme: Theme, color: u16) -> u16 {
    match theme {
        Theme::Light => color,
        Theme::Dark => dark(color),
        Theme::Smyck => smyck(color),
    }
}

fn dark(color: u16) -> u16 {
    match color {
        PARCHMENT | RECESSED_BASE => rgb565(0, 0, 0),
        PARCHMENT_SHADE | WOOD_LIGHT => rgb565(85, 85, 0),
        INK | BAR_TEXT => rgb565(255, 255, 255),
        SUBTEXT => rgb565(170, 170, 85),
        CONTOUR => rgb565(170, 170, 170),
        CLIMB_TILE => rgb565(85, 0, 0),
        color if color == rgb565(170, 170, 170) => rgb565(85, 85, 85),
        color if color == rgb565(85, 85, 85) => rgb565(170, 170, 170),
        _ => color,
    }
}

/// The normal, not the bright, colours of the Smyck terminal scheme (<https://color.smyck.org>),
/// each at a near step of device-64. Roles it does not name resolve as in Dark.
fn smyck(color: u16) -> u16 {
    if let Some(i) = ZONE.iter().position(|&zone| zone == color) {
        return [SMYCK_GREY, SMYCK_BLUE, SMYCK_GREEN, SMYCK_KHAKI, SMYCK_RED][i];
    }
    if let Some(i) = GRADE.iter().position(|&grade| grade == color) {
        return [SMYCK_GREEN, SMYCK_BLUE, SMYCK_KHAKI, SMYCK_RED, rgb565(170, 0, 0)][i];
    }
    match color {
        AMBER => SMYCK_BLUE,
        WOOD => SMYCK_CYAN,
        ON => SMYCK_GREEN,
        WARNING => SMYCK_WARNING,
        GUARD_BASE | SUBTEXT => SMYCK_GREY,
        SUBTEXT_ON_ACCENT => ON_ACCENT,
        PARCHMENT_SHADE | WOOD_LIGHT | CLIMB_TILE => rgb565(85, 85, 85),
        ROUTE => SMYCK_ROUTE,
        _ => dark(color),
    }
}

const SMYCK_GREY: u16 = rgb565(170, 170, 170); // #A1A1A1
const SMYCK_BLUE: u16 = rgb565(85, 170, 170); // #62A3C4
const SMYCK_CYAN: u16 = rgb565(0, 85, 85); // #207383
const SMYCK_GREEN: u16 = rgb565(85, 170, 85); // #7DA900
const SMYCK_KHAKI: u16 = rgb565(170, 170, 85); // #C4A500
const SMYCK_RED: u16 = rgb565(170, 85, 85); // #B84131
const SMYCK_ROUTE: u16 = rgb565(170, 85, 170); // #BA8ACC
/// Brighter than [`SMYCK_RED`], so a warning stands out. Off the zone red of the same panel colour:
/// the pan HUD resolves the off-route marker a second time.
const SMYCK_WARNING: u16 = rgb565(255, 90, 90); // → (255,85,85)

/// The colour of a map style in `theme`. The map file holds a Light and a Dark style set, and
/// Smyck softens the Dark one, matched on the panel colour.
pub(crate) fn resolve_map(theme: Theme, color: u16) -> u16 {
    if theme != Theme::Smyck {
        return color;
    }
    match obc_reader::rgb565_to_device64(color) {
        (85, 85, 0) => rgb565(0, 0, 0),          // open land
        (85, 170, 255) => SMYCK_BLUE,            // streams
        (170, 85, 255) => rgb565(170, 170, 255), // cycleways
        (255, 85, 0) => SMYCK_RED,               // motorways
        (255, 170, 0 | 85) => SMYCK_KHAKI,       // primary roads and paths
        (170, 170, 85) => SMYCK_GREY,            // secondary roads
        (255, 255, 85) => SMYCK_GREEN,           // tracks
        (255, 255, 0) => rgb565(255, 255, 255),  // the rider
        (255, 0, 255) => SMYCK_ROUTE,
        _ => color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_is_identity_and_dark_keeps_fixed_accents() {
        for color in [PARCHMENT, INK, SUBTEXT, WOOD, AMBER, WARNING, ROUTE, DETOUR, BREADCRUMB] {
            assert_eq!(resolve(Theme::Light, color), color);
        }
        for color in [WOOD, AMBER, WARNING, ROUTE, DETOUR, BREADCRUMB, ON_ACCENT, SUBTEXT_ON_ACCENT] {
            assert_eq!(resolve(Theme::Dark, color), color);
        }
        for color in ZONE {
            assert_eq!(resolve(Theme::Dark, color), color, "a zone colour is content");
        }
        assert_eq!(resolve(Theme::Dark, PARCHMENT), rgb565(0, 0, 0));
        assert_eq!(resolve(Theme::Dark, INK), rgb565(255, 255, 255));
        assert_eq!(resolve(Theme::Smyck, PARCHMENT), rgb565(0, 0, 0));
        assert_eq!(resolve(Theme::Smyck, AMBER), SMYCK_BLUE);
        assert_eq!(resolve(Theme::Smyck, YELLOW), YELLOW, "a flag keeps its colours");
        assert_eq!(resolve(Theme::Smyck, SMYCK_WARNING), SMYCK_WARNING, "the HUD keeps the marker's colour");
        for scale in [GRADE, ZONE] {
            let mut steps = scale.map(|color| resolve(Theme::Smyck, color));
            steps.sort_unstable();
            assert!(steps.windows(2).all(|pair| pair[0] != pair[1]), "the steps of a scale stay apart");
        }
    }

    #[test]
    fn only_smyck_recolours_the_map() {
        let (stream, lake, glacier) = (rgb565(85, 170, 255), rgb565(0, 85, 170), rgb565(0, 85, 85));
        assert_eq!(resolve_map(Theme::Light, stream), stream);
        assert_eq!(resolve_map(Theme::Dark, stream), stream);
        assert_eq!(resolve_map(Theme::Smyck, stream), SMYCK_BLUE);
        assert_ne!(resolve_map(Theme::Smyck, lake), resolve_map(Theme::Smyck, glacier));
    }
}
