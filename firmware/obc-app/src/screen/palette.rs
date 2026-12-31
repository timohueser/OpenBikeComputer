//! The device's colour themes: one table with a row a role and a column a theme.
//!
//! Screen code draws with a role from this module, and the frame policy resolves the role once
//! per primitive. A role's Light value is also its key, so no two roles may share one: their low
//! bits can differ, because the panel drops them. The compiler reports a shared key as an
//! unreachable pattern. A colour that is not a role, such as one of a photo, a map style or a
//! flag, is the same in every theme.

use crate::settings::Theme;
use obc_reader::MapStyleSet;

/// Pack 8-bit RGB into RGB565.
pub const fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((b as u16) >> 3)
}

// The steps of device-64 that the dark columns are made of.
const BLACK: u16 = rgb565(0, 0, 0);
const WHITE: u16 = rgb565(255, 255, 255);
const GREY_DARK: u16 = rgb565(85, 85, 85);
const GREY_LIGHT: u16 = rgb565(170, 170, 170);
const OLIVE: u16 = rgb565(85, 85, 0);
const TAN: u16 = rgb565(170, 170, 85);
const SKY: u16 = rgb565(0, 170, 255);
const AZURE: u16 = rgb565(0, 85, 255);
const BROWN: u16 = rgb565(170, 85, 0);
const ORANGE: u16 = rgb565(255, 170, 0);
const VERMILION: u16 = rgb565(255, 85, 0);
const MAGENTA: u16 = rgb565(255, 0, 255);
const GREEN: u16 = rgb565(0, 170, 0);
const GREEN_DARK: u16 = rgb565(0, 85, 0);
const RED_DARK: u16 = rgb565(170, 0, 0);

// The normal, not the bright, colours of the Smyck terminal scheme by John-Paul Bader
// (<https://color.smyck.org>), each at a near step of device-64.
const SMYCK_GREY: u16 = rgb565(170, 170, 170); // #A1A1A1
const SMYCK_BLUE: u16 = rgb565(85, 170, 170); // #62A3C4
const SMYCK_CYAN: u16 = rgb565(0, 85, 85); // #207383
const SMYCK_GREEN: u16 = rgb565(85, 170, 85); // #7DA900
const SMYCK_KHAKI: u16 = rgb565(170, 170, 85); // #C4A500
const SMYCK_RED: u16 = rgb565(170, 85, 85); // #B84131
const SMYCK_ROUTE: u16 = rgb565(170, 85, 170); // #BA8ACC
/// Brighter than [`SMYCK_RED`], so a warning stands out. Off the key of [`ZONE_5`], because the
/// off-route marker leaves the map scene resolved, and the pan HUD and the place review resolve it
/// again.
const SMYCK_WARNING: u16 = rgb565(255, 90, 90);
/// Brighter than [`SMYCK_KHAKI`], so a warning sign stands out.
const SMYCK_CAUTION: u16 = rgb565(255, 170, 85);

macro_rules! roles {
    ($($(#[$doc:meta])* $role:ident: $light:expr, $dark:expr, $smyck:expr;)+) => {
        $($(#[$doc])* pub const $role: u16 = $light;)+

        /// The colour of a role in `theme`. Any other colour comes back as it is.
        #[inline]
        pub(crate) fn resolve(theme: Theme, color: u16) -> u16 {
            if theme == Theme::Light {
                return color;
            }
            let row: &[u16; Theme::COUNT] = match color {
                $($role => &[$light, $dark, $smyck],)+
                _ => return color,
            };
            row[theme as usize]
        }

        #[cfg(test)]
        const ROLES: &[u16] = &[$($role),+];
    };
}

// The columns are in the order of [`Theme`]. Device-64 has no warm off-white, so the paper of
// Light is white on the panel.
roles! {
    //                 Light                    Dark                    Smyck
    PARCHMENT:         rgb565(245, 243, 238),   BLACK,                  BLACK;
    PARCHMENT_SHADE:   rgb565(180, 170, 105),   OLIVE,                  GREY_DARK;
    INK:               rgb565(44, 33, 20),      WHITE,                  WHITE;
    SUBTEXT:           rgb565(110, 90, 58),     TAN,                    SMYCK_GREY;
    RULE:              rgb565(180, 170, 90),    OLIVE,                  GREY_DARK;
    CONTOUR:           rgb565(96, 96, 96),      GREY_LIGHT,             GREY_LIGHT;
    /// The light metal of a drawing. It swaps with [`CONTOUR`], so the two greys stay apart.
    STEEL:             rgb565(170, 170, 170),   GREY_DARK,              GREY_DARK;
    HUD:               rgb565(46, 37, 26),      BLACK,                  BLACK;

    /// The frame and the title bar, which carry [`BAR_TEXT`].
    WOOD:              rgb565(150, 100, 40),    BROWN,                  SMYCK_CYAN;
    /// The frame's colour as ink on the paper: a heading, a tick, an arrow.
    WOOD_INK:          rgb565(150, 100, 48),    BROWN,                  SMYCK_BLUE;
    WOOD_LIGHT:        rgb565(180, 168, 100),   OLIVE,                  GREY_DARK;
    BAR_TEXT:          rgb565(255, 255, 255),   WHITE,                  WHITE;
    /// A mark on the bar, weaker than [`BAR_TEXT`].
    BAR_MARK:          rgb565(180, 164, 100),   OLIVE,                  SMYCK_GREY;

    /// The accent: the face of what is selected.
    AMBER:             rgb565(227, 165, 43),    ORANGE,                 SMYCK_BLUE;
    /// The accent's face below a drawer: a step down, if [`ON_ACCENT`] still reads on it.
    AMBER_RECESSED:    rgb565(170, 85, 0),      BROWN,                  SMYCK_BLUE;
    ON_ACCENT:         rgb565(0, 0, 0),         BLACK,                  BLACK;
    SUBTEXT_ON_ACCENT: rgb565(110, 95, 58),     OLIVE,                  BLACK;
    GUARD_BASE:        rgb565(186, 174, 112),   TAN,                    SMYCK_GREY;
    ON_GUARD:          rgb565(8, 4, 1),         BLACK,                  BLACK;
    SUBTEXT_ON_GUARD:  rgb565(16, 8, 2),        BLACK,                  BLACK;

    ON:                rgb565(0, 170, 0),       GREEN,                  SMYCK_GREEN;
    WARNING:           rgb565(192, 73, 46),     VERMILION,              SMYCK_WARNING;
    /// The face of a warning triangle.
    CAUTION:           rgb565(227, 165, 51),    ORANGE,                 SMYCK_CAUTION;

    ROUTE:             rgb565(255, 0, 255),     MAGENTA,                SMYCK_ROUTE;
    DETOUR:            rgb565(0, 90, 255),      AZURE,                  AZURE;
    /// The recorded track. The dark maps take a bright step, which stands out from their black.
    BREADCRUMB:        rgb565(0, 0, 170),       SKY,                    SKY;
    WAYPOINT:          rgb565(44, 33, 28),      WHITE,                  WHITE;
    TRACK_START:       rgb565(0, 90, 0),        GREEN_DARK,             GREEN_DARK;
    TRACK_END:         rgb565(170, 0, 8),       RED_DARK,               RED_DARK;
    TRAIL:             rgb565(170, 0, 0),       RED_DARK,               RED_DARK;

    CLIMB_TILE:        rgb565(255, 170, 85),    rgb565(85, 0, 0),       GREY_DARK;
    GRADE_1:           rgb565(8, 170, 8),       GREEN,                  SMYCK_GREEN;
    GRADE_2:           rgb565(255, 255, 8),     rgb565(255, 255, 0),    SMYCK_BLUE;
    GRADE_3:           rgb565(255, 170, 8),     ORANGE,                 SMYCK_KHAKI;
    GRADE_4:           rgb565(255, 85, 8),      VERMILION,              SMYCK_RED;
    GRADE_5:           rgb565(255, 8, 8),       rgb565(255, 0, 0),      RED_DARK;
    ZONE_1:            rgb565(178, 178, 178),   GREY_LIGHT,             SMYCK_GREY;
    ZONE_2:            rgb565(85, 170, 255),    rgb565(85, 170, 255),   SMYCK_BLUE;
    ZONE_3:            rgb565(85, 170, 85),     rgb565(85, 170, 85),    SMYCK_GREEN;
    ZONE_4:            rgb565(255, 170, 0),     ORANGE,                 SMYCK_KHAKI;
    ZONE_5:            rgb565(255, 85, 85),     rgb565(255, 85, 85),    SMYCK_RED;
}

/// The grade bands of a climb, flat to steep.
pub const GRADE: [u16; 5] = [GRADE_1, GRADE_2, GRADE_3, GRADE_4, GRADE_5];
/// The effort zones Z1..Z5, one scale for heart rate and power.
pub const ZONE: [u16; 5] = [ZONE_1, ZONE_2, ZONE_3, ZONE_4, ZONE_5];

/// The colours of the flags and of the white parts of a drawing. They are not roles.
pub const RED: u16 = rgb565(255, 0, 0);
pub const YELLOW: u16 = rgb565(255, 255, 0);
pub const FLAG_BLUE: u16 = rgb565(0, 0, 160);
pub const ART_WHITE: u16 = rgb565(250, 250, 250);

/// The style set of the map file that `theme` starts from. [`resolve_map`] recolours it.
pub(crate) fn map_style_set(theme: Theme) -> MapStyleSet {
    match theme {
        Theme::Light => MapStyleSet::Light,
        Theme::Dark | Theme::Smyck => MapStyleSet::Dark,
    }
}

/// The colour of a map style in `theme`. The file holds only a Light and a Dark set, so Smyck
/// softens the Dark one, matched on the panel colour.
pub(crate) fn resolve_map(theme: Theme, color: u16) -> u16 {
    if theme != Theme::Smyck {
        return color;
    }
    match obc_reader::rgb565_to_device64(color) {
        (85, 85, 0) => BLACK,                    // open land
        (85, 170, 255) => SMYCK_BLUE,            // rivers and streams
        (170, 85, 255) => rgb565(170, 170, 255), // cycleways
        (255, 85, 0) => SMYCK_RED,               // motorways
        (255, 170, 0 | 85) => SMYCK_KHAKI,       // primary roads and paths
        (170, 170, 85) => SMYCK_GREY,            // secondary roads and index contours
        (170, 85, 170) => rgb565(85, 85, 170),   // country borders, off the route
        (255, 255, 85) => SMYCK_GREEN,           // tracks
        (255, 255, 0) => WHITE,                  // the rider
        _ => color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obc_reader::rgb565_to_device64 as panel;

    #[test]
    fn a_role_keeps_its_light_colour_and_takes_its_column_in_the_dark_themes() {
        for &role in ROLES {
            assert_eq!(resolve(Theme::Light, role), role);
        }
        for (role, dark, smyck) in [(PARCHMENT, BLACK, BLACK), (INK, WHITE, WHITE), (AMBER, ORANGE, SMYCK_BLUE)] {
            assert_eq!((resolve(Theme::Dark, role), resolve(Theme::Smyck, role)), (dark, smyck));
        }
    }

    #[test]
    fn a_colour_that_is_not_a_role_is_the_same_in_every_theme() {
        for theme in Theme::ALL {
            for color in [RED, YELLOW, FLAG_BLUE, ART_WHITE] {
                assert_eq!(resolve(theme, color), color);
            }
        }
    }

    #[test]
    fn every_theme_keeps_what_must_read_apart() {
        for theme in Theme::ALL {
            let shown = |role| panel(resolve(theme, role));
            for scale in [GRADE, ZONE] {
                let mut steps = scale.map(shown);
                steps.sort_unstable();
                assert!(steps.windows(2).all(|pair| pair[0] != pair[1]), "{theme:?}: the steps of a scale");
            }
            for (ink, face) in [
                (INK, PARCHMENT),
                (SUBTEXT, PARCHMENT),
                (WOOD_INK, PARCHMENT),
                (BAR_TEXT, WOOD),
                (ON_ACCENT, AMBER),
                (ON_ACCENT, CAUTION),
                (ON_GUARD, GUARD_BASE),
                (WARNING, PARCHMENT),
                (WARNING, ROUTE),
                (ROUTE, DETOUR),
                (CONTOUR, STEEL),
                (WOOD_INK, RULE),
            ] {
                assert_ne!(shown(ink), shown(face), "{theme:?}: {ink:#06x} on {face:#06x}");
            }
        }
    }

    #[test]
    fn the_off_route_marker_keeps_its_colour_when_it_resolves_again() {
        for theme in Theme::ALL {
            let marker = resolve(theme, WARNING);
            assert_eq!(resolve(theme, marker), marker);
        }
    }

    #[test]
    fn only_smyck_recolours_the_map() {
        let (stream, lake, glacier) = (rgb565(85, 170, 255), rgb565(0, 85, 170), rgb565(0, 85, 85));
        assert_eq!(resolve_map(Theme::Light, stream), stream);
        assert_eq!(resolve_map(Theme::Dark, stream), stream);
        assert_eq!(resolve_map(Theme::Smyck, stream), SMYCK_BLUE);
        assert_ne!(resolve_map(Theme::Smyck, lake), resolve_map(Theme::Smyck, glacier));
        assert_ne!(resolve_map(Theme::Smyck, rgb565(170, 85, 170)), resolve(Theme::Smyck, ROUTE), "a border");
    }
}
